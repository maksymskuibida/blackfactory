//! The simple commands of a line with their shells and what feeds them, for the guard's path rules.

use super::feeds::*;
use super::find::exec_commands_at;
use super::scan::{parse, Cmd};
use super::wrappers::{resolve, shell_command_string};
use super::{basename, Parsed, SHELLS};

pub(super) fn read_commands(cmd: &str) -> Vec<Parsed> {
    let mut counter = 0usize;
    let mut cmds = Vec::new();
    parse(cmd, None, 0, &mut counter, &mut cmds);
    let mut out = Vec::new();
    let mut next_scope = 1usize;
    flatten(cmds, 0, 0, &mut next_scope, 0, &mut out);
    out
}

pub(super) fn flatten(
    cmds: Vec<Cmd>,
    scope: usize,
    parent: usize,
    next_scope: &mut usize,
    depth: usize,
    out: &mut Vec<Parsed>,
) {
    flatten_bound(cmds, scope, parent, next_scope, depth, out, None)
}

pub(super) fn flatten_bound(
    cmds: Vec<Cmd>,
    scope: usize,
    parent: usize,
    next_scope: &mut usize,
    depth: usize,
    out: &mut Vec<Parsed>,
    bound: Option<Vec<String>>,
) {
    if depth > 8 {
        return;
    }
    let texts = producer_texts(&cmds);
    for cmd in cmds {
        let idx = resolve(&cmd.words).map(|(i, _)| i);
        out.push(Parsed {
            words: cmd.words.clone(),
            redirects: cmd.redirs.clone(),
            reads: cmd.reads.clone(),
            heredoc: cmd.heredoc.as_ref().map(|(b, _)| b.clone()),
            input: cmd
                .heredoc
                .as_ref()
                .map(|(b, _)| b.clone())
                .or_else(|| cmd.pipe_from.and_then(|id| texts.get(&id).cloned())),
            scope,
            parent,
            frame: cmd.frame.clone(),
            bound: bound.clone(),
            piped: cmd.pipe_from.is_some(),
            script_unknown: idx.is_some_and(|i| {
                let prog = basename(&cmd.words[i]);
                // A script file named by its path is not read from the input.
                let operand = cmd.words[i + 1..]
                    .iter()
                    .find(|a| !a.starts_with('-') || a.as_str() == "-");
                // With `-s` the script comes from the input whatever words follow.
                let dash_s = cmd.words[i + 1..]
                    .iter()
                    .take_while(|a| a.starts_with('-') || a.starts_with('+'))
                    .any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains('s'));
                let from_input = dash_s
                    || operand.is_none_or(|a| {
                        matches!(a.as_str(), "-" | "/dev/stdin" | "/dev/fd/0" | "<(..)")
                    });
                (SHELLS.contains(&prog) || matches!(prog, "source" | "."))
                    && from_input
                    && shell_command_string(&cmd.words, i).is_none()
                    && (cmd.pipe_from.is_some() || cmd.words[i + 1..].iter().any(|w| w == "<(..)"))
                    && script_text(&cmd, &texts).is_none()
            }),
        });
        // A quoted program word with spaces is read for calls of the engine only: as a path it is still
        // the one program the path rules judge.
        for (line, _) in handed_lines(&cmd.words)
            .into_iter()
            .filter(|(_, how)| !is_quoted_command(how))
        {
            let mut c2 = 0usize;
            let mut inner = Vec::new();
            parse(&line, None, depth + 1, &mut c2, &mut inner);
            let id = *next_scope;
            *next_scope += 1;
            flatten(inner, id, scope, next_scope, depth + 1, out);
        }
        let Some(i) = idx else { continue };
        let prog = basename(&cmd.words[i]);
        if prog == "find" {
            // The command after an execute flag is a command of its own.
            for words in exec_commands_at(&cmd.words[i + 1..]) {
                let inner = vec![Cmd::of(words)];
                flatten(inner, scope, parent, next_scope, depth + 1, out);
            }
        }
        if SHELLS.contains(&prog) {
            let mut found = false;
            if let Some(j) = shell_command_string(&cmd.words, i) {
                let s = &cmd.words[j];
                let mut c2 = 0usize;
                let mut inner = Vec::new();
                parse(s, None, depth + 1, &mut c2, &mut inner);
                let id = *next_scope;
                *next_scope += 1;
                let rest: Vec<String> = cmd.words[(j + 1).min(cmd.words.len())..].to_vec();
                flatten_bound(inner, id, scope, next_scope, depth + 1, out, Some(rest));
                found = true;
            }
            if !found {
                let script = script_text(&cmd, &texts);
                if let Some(body) = &script {
                    let mut c2 = 0usize;
                    let mut inner = Vec::new();
                    parse(body, None, depth + 1, &mut c2, &mut inner);
                    let id = *next_scope;
                    *next_scope += 1;
                    // `$0`, `$1`, ... of the script are the words after the script operand
                    // (`<(..)`, `/dev/stdin`, `-`), or after `-s`.
                    let args = &cmd.words[i + 1..];
                    let mut bound_words: Vec<String> = vec!["_".to_string()];
                    let mut k = 0;
                    while k < args.len() && args[k].starts_with('-') && args[k] != "-" {
                        k += 1;
                    }
                    if k < args.len() {
                        if args.iter().take(k).any(|a| a == "-s") {
                            bound_words.extend(args[k..].iter().cloned());
                        } else {
                            bound_words = args[k..].to_vec();
                        }
                    }
                    flatten_bound(
                        inner,
                        id,
                        scope,
                        next_scope,
                        depth + 1,
                        out,
                        Some(bound_words),
                    );
                }
            }
        } else if matches!(prog, "source" | ".") && reads_input(&cmd.words[i + 1..]) {
            // `source /dev/stdin <<< '...'`, `. <(echo '...')`: the text runs in this shell.
            if let Some(body) = script_text(&cmd, &texts) {
                let mut c2 = 0usize;
                let mut inner = Vec::new();
                parse(&body, None, depth + 1, &mut c2, &mut inner);
                flatten(inner, scope, parent, next_scope, depth + 1, out);
            }
        } else if prog == "trap" {
            if let Some(s) = trap_command(&cmd.words[i + 1..]) {
                let mut c2 = 0usize;
                let mut inner = Vec::new();
                parse(&s, None, depth + 1, &mut c2, &mut inner);
                flatten(inner, scope, parent, next_scope, depth + 1, out);
            }
        } else if prog == "eval" {
            let s = cmd.words[i + 1..].join(" ");
            let mut c2 = 0usize;
            let mut inner = Vec::new();
            parse(&s, None, depth + 1, &mut c2, &mut inner);
            flatten(inner, scope, parent, next_scope, depth + 1, out);
        }
    }
}

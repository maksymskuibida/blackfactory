//! Which commands of a line are calls of the engine.

use super::feeds::*;
use super::find::exec_commands;
use super::patterns::pattern_matches;
use super::scan::{parse, Cmd};
use super::words::program_index;
use super::wrappers::*;
use super::{basename, commands, is_engine, Call, SHELLS};

pub(super) fn read_calls(cmd: &str) -> Vec<Call> {
    let mut counter = 0usize;
    let mut cmds = Vec::new();
    parse(cmd, None, 0, &mut counter, &mut cmds);
    let mut calls = Vec::new();
    collect(cmds, None, 0, &mut calls);
    // `export CARGO_ALIAS_X='run --'; cargo x ...`: an alias the line sets reaches every cargo call.
    let parsed = commands(cmd);
    // Any word that names CARGO_ALIAS_ (with or without `=`), or a run-time word in the name position of
    // `export`, `declare`, `typeset`, `read` or `printf -v`, may set an alias the line cannot show.
    let line_alias = parsed.iter().any(|p| {
        p.words
            .iter()
            .any(|w| w.to_ascii_uppercase().contains("CARGO_ALIAS_"))
            || sets_run_time_name(&p.words)
    });
    if line_alias {
        for p in &parsed {
            if let Some(i) = program_index(&p.words) {
                if basename(&p.words[i]) == "cargo" {
                    let mut words = vec!["bf".to_string()];
                    words.extend(p.words[i + 1..].iter().cloned());
                    calls.push(Call {
                        words,
                        via: None,
                        group: true,
                        cargo: true,
                    });
                }
            }
        }
    }
    calls
}

/// Does a command name a variable by a run-time word: `export $N=..`, `declare $N`, `typeset $N`,
/// `readonly $N`, `local $N`, `read $N`, `printf -v $N ..`, or `env "$N=.." cmd`?
pub fn sets_run_time_name(words: &[String]) -> bool {
    let run_time = |w: &str| w.contains(['$', '`']);
    let Some(i) = program_index(words) else {
        // `env "$N=.."` with no command after it prints the environment and sets nothing.
        return false;
    };
    // A word with `=` before the program is an assignment only when `env` gives it: the shell's own
    // assignments have a literal name.
    if words[..i]
        .iter()
        .any(|w| w.split_once('=').is_some_and(|(n, _)| run_time(n)))
    {
        return true;
    }
    let args = &words[i + 1..];
    match basename(&words[i]) {
        "export" | "declare" | "typeset" | "readonly" | "local" | "read" => args
            .iter()
            .filter(|a| !a.starts_with('-'))
            .any(|a| run_time(a.split('=').next().unwrap_or(a))),
        "printf" => args
            .iter()
            .position(|a| a == "-v")
            .and_then(|k| args.get(k + 1))
            .is_some_and(|a| run_time(a)),
        _ => false,
    }
}

/// The command of `bf verify run ... -- <command>`, `bf duty run ... -- <command>` or `bf evidence run <check> ... --
/// <command>`, when `words` (with `bf` first) is such a call: the words after the first `--`, read as the engine's
/// parser reads the subcommand.
pub fn checked_command(words: &[String]) -> Option<Vec<String>> {
    let a = crate::cli::Args::parse(words.get(1..).unwrap_or(&[]));
    (matches!(
        a.pos.first().map(|s| s.as_str()),
        Some("verify" | "duty" | "evidence")
    ) && a.pos.get(1).map(|s| s.as_str()) == Some("run")
        && !a.rest.is_empty())
    .then_some(a.rest)
}

/// Is there a command whose program is built at run time (`$B`, `` `x` ``) and which has the word
/// `word` among its arguments? (`B=bf; $B human-turn`.)
pub fn runtime_program_with_word(cmd: &str, word: &str) -> bool {
    let mut counter = 0usize;
    let mut cmds = Vec::new();
    parse(cmd, None, 0, &mut counter, &mut cmds);
    cmds.iter().any(|c| {
        resolve(&c.words)
            .map(|(i, _)| c.words[i].contains('$') || c.words[i].contains('`'))
            .unwrap_or(false)
            && c.words.iter().skip(1).any(|w| w == word)
    })
}

/// Does `cargo` or a shell get an argument that holds `phrase`? The body of a heredoc is not an argument.
/// (Code given to a language interpreter is judged by the guard for a call, not for the phrase alone.)
pub fn interpreter_arg_with_phrase(cmd: &str, phrase: &str) -> bool {
    let mut counter = 0usize;
    let mut cmds = Vec::new();
    parse(cmd, None, 0, &mut counter, &mut cmds);
    cmds.iter().any(|c| {
        resolve(&c.words)
            .map(|(i, _)| {
                matches!(basename(&c.words[i]), "cargo" | "sh" | "bash" | "zsh")
                    && c.words[i + 1..].iter().any(|w| w.contains(phrase))
            })
            .unwrap_or(false)
    })
}

pub(super) fn collect(cmds: Vec<Cmd>, via: Option<&str>, depth: usize, calls: &mut Vec<Call>) {
    if depth > 8 {
        return;
    }
    let texts = producer_texts(&cmds);
    for cmd in cmds {
        for (line, how) in handed_lines(&cmd.words) {
            let mut c2 = 0usize;
            let mut inner = Vec::new();
            parse(&line, None, depth + 1, &mut c2, &mut inner);
            collect(inner, Some(&how), depth + 1, calls);
        }
        let Some((i, wrap)) = resolve(&cmd.words) else {
            continue;
        };
        if basename(&cmd.words[i]) == "find" {
            for words in exec_commands(&cmd.words[i + 1..]) {
                let inner = vec![Cmd::of(words)];
                collect(inner, Some("find -exec"), depth + 1, calls);
            }
        }
        let eff: Option<String> = cmd
            .via
            .clone()
            .or_else(|| via.map(|v| v.to_string()))
            .or(wrap);
        // zsh's `=bf` (with `equals` set) is the path of `bf`.
        let prog = basename(cmd.words[i].strip_prefix('=').unwrap_or(&cmd.words[i])).to_string();
        let engine = is_engine(&cmd.words[i]);
        // A program that is a pattern or a brace group may become `bf` (`b?`, `b[f]`, `b(f)` where a
        // file `bf` exists, `{bf,x}`): it is a call that cannot be read. Case is ignored.
        let lower = prog.to_ascii_lowercase();
        let pattern_prog = cmd.group_word == Some(i)
            || (lower.contains(['*', '?', '[']) && pattern_matches(&lower, "bf"))
            || (lower.contains('{') && (lower.contains(',') || lower.contains("..")));
        if pattern_prog && !engine {
            let mut words = vec!["bf".to_string()];
            words.extend(cmd.words[i + 1..].iter().cloned());
            calls.push(Call {
                words,
                via: Some(via_text("pattern")),
                group: true,
                cargo: false,
            });
        }
        // `hash q=/path/bf` (zsh) or `hash -p /path/bf q` (bash) names the engine under another name;
        // a value built at run time may be it too. (`hash -d` names a folder.)
        if prog == "hash"
            && !cmd.words[i + 1..].iter().any(|a| a == "-d")
            && cmd.words[i + 1..].iter().any(|a| {
                let v = a.split_once('=').map(|(_, v)| v).unwrap_or(a);
                is_engine(v) || v.contains('$') || v.contains('`')
            })
        {
            calls.push(Call {
                words: vec!["bf".to_string()],
                via: Some("hash".to_string()),
                group: cmd.group,
                cargo: false,
            });
        }
        if let Some(args) = cargo_run_args(&cmd.words) {
            let mut words = vec!["bf".to_string()];
            words.extend(args);
            calls.push(Call {
                words,
                via: eff.clone(),
                group: cmd.group,
                cargo: true,
            });
        } else if let Some(args) = cargo_alias_args(&cmd.words) {
            // An alias may be `run`: its words cannot be read, as after a pattern group.
            let mut words = vec!["bf".to_string()];
            words.extend(args);
            calls.push(Call {
                words,
                via: eff.clone(),
                group: true,
                cargo: true,
            });
        }
        if engine {
            let words: Vec<String> = cmd.words[i..].to_vec();
            // `bf verify run ... -- <command>`: the command after `--` is a command line of
            // its own, read by the same rule. Flags may stand anywhere (`bf -C . verify run`), as the
            // engine's own parser reads them.
            if let Some(rest) = checked_command(&words) {
                let inner = vec![Cmd::of(rest)];
                collect(inner, None, depth + 1, calls);
            }
            calls.push(Call {
                words,
                via: eff,
                group: cmd.group,
                cargo: false,
            });
        } else if SHELLS.contains(&prog.as_str()) {
            // `sh -c '<string>'`: the string is a command line.
            let mut found = false;
            if let Some(j) = shell_command_string(&cmd.words, i) {
                let mut c2 = 0usize;
                let mut inner = Vec::new();
                parse(&cmd.words[j], None, depth + 1, &mut c2, &mut inner);
                collect(inner, Some("sh -c"), depth + 1, calls);
                found = true;
            }
            if !found {
                // A heredoc, a pipe or a process substitution fed to a shell is a script: its lines
                // are commands.
                let script = script_text(&cmd, &texts);
                if let Some(body) = &script {
                    let mut c2 = 0usize;
                    let mut inner = Vec::new();
                    parse(body, None, depth + 1, &mut c2, &mut inner);
                    collect(inner, None, depth + 1, calls);
                }
            }
        } else if matches!(prog.as_str(), "source" | ".") && reads_input(&cmd.words[i + 1..]) {
            if let Some(body) = script_text(&cmd, &texts) {
                let mut c2 = 0usize;
                let mut inner = Vec::new();
                parse(&body, None, depth + 1, &mut c2, &mut inner);
                collect(inner, Some("source"), depth + 1, calls);
            }
        } else if prog == "trap" {
            if let Some(s) = trap_command(&cmd.words[i + 1..]) {
                let mut c2 = 0usize;
                let mut inner = Vec::new();
                parse(&s, None, depth + 1, &mut c2, &mut inner);
                collect(inner, Some("trap"), depth + 1, calls);
            }
        } else if prog == "eval" {
            let s = cmd.words[i + 1..].join(" ");
            let mut c2 = 0usize;
            let mut inner = Vec::new();
            parse(&s, None, depth + 1, &mut c2, &mut inner);
            collect(inner, Some("eval"), depth + 1, calls);
        }
    }
}

//! Text that one command hands to another: a line for a shell, a script on standard input, a `trap`.

use super::quotes::printf_text;
use super::scan::Cmd;
use super::words::program_index;
use super::wrappers::resolve;
use super::{basename, is_engine};
use std::collections::HashMap;

/// The text a via phrase stands for, from the strings files.
pub(super) fn via_text(key: &str) -> String {
    crate::strings::t(&format!("guard.via.{key}"), &[])
}

/// Command lines a command hands to a shell or splits into a command of its own, read the same way:
/// `env -S '<line>'`, `script|flock|su|runuser|sg ... -c '<line>'`, a quoted program that holds a
/// whole line (`watch 'bf status'`), and the value of `alias name='<line>'`. With how each is reached.
pub(super) fn handed_lines(words: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let pi = program_index(words);
    for (k, w) in words.iter().enumerate() {
        // Only the program and the wrappers before it.
        if pi.is_some_and(|p| k > p) {
            break;
        }
        let base = basename(w);
        let rest = &words[k + 1..];
        match base {
            "env" => {
                for (j, o) in rest.iter().enumerate() {
                    let tail = rest[j + 1..].join(" ");
                    let line = if o == "-S" || o == "--split-string" {
                        rest.get(j + 1)
                            .map(|v| format!("{v} {}", rest[(j + 2).min(rest.len())..].join(" ")))
                    } else if let Some(v) = o.strip_prefix("--split-string=") {
                        Some(format!("{v} {tail}"))
                    } else if o.starts_with("-S") && o.len() > 2 {
                        Some(format!("{} {tail}", &o[2..]))
                    } else {
                        None
                    };
                    if let Some(l) = line {
                        out.push((l, "env -S".to_string()));
                        break;
                    }
                }
            }
            "script" | "flock" | "su" | "runuser" | "sg" => {
                for (j, o) in rest.iter().enumerate() {
                    let line = if o == "-c" || o == "--command" {
                        rest.get(j + 1).cloned()
                    } else {
                        o.strip_prefix("--command=").map(|v| v.to_string())
                    };
                    if let Some(l) = line {
                        out.push((l, format!("{base} -c")));
                        break;
                    }
                }
            }
            "alias" if pi == Some(k) => {
                for a in rest {
                    if let Some((_, v)) = a.split_once('=') {
                        out.push((v.to_string(), "alias".to_string()));
                    }
                }
            }
            // zsh's `zpty NAME 'cmd ...'` runs its words after the name as a command line; BSD's
            // `apply 'cmd %1' args` runs its first word with the arguments put in.
            "zpty" if pi == Some(k) => {
                let plain: Vec<&String> = rest.iter().filter(|a| !a.starts_with('-')).collect();
                if plain.len() > 1 {
                    let line: Vec<String> = plain[1..].iter().map(|s| s.to_string()).collect();
                    out.push((line.join(" "), "zpty".to_string()));
                }
            }
            "apply" if pi == Some(k) => {
                if let Some(first) = rest.iter().find(|a| !a.starts_with('-')) {
                    let mut line = first.clone();
                    for a in rest.iter().skip_while(|a| *a != first).skip(1) {
                        line.push(' ');
                        line.push_str(a);
                    }
                    out.push((line, "apply".to_string()));
                }
            }
            _ => {}
        }
    }
    // A program word that holds a whole command line is a line some wrapper hands to a shell.
    if let Some(i) = program_index(words) {
        let p = &words[i];
        if !is_engine(p) && p.contains([' ', '\t', '\n', ';', '|', '&']) {
            out.push((words[i..].join(" "), via_text("quoted_command")));
        }
    }
    out
}

/// Does a handed line come from a quoted program word (read for calls only, not by the path rules)?
pub(super) fn is_quoted_command(how: &str) -> bool {
    how == via_text("quoted_command")
}

/// What each command writes to a pipe, when it is text a shell could read as a script: the body of a
/// heredoc, or the arguments of `echo` and `printf`.
pub(super) fn producer_texts(cmds: &[Cmd]) -> HashMap<usize, String> {
    let mut out = HashMap::new();
    for c in cmds {
        let mut text = String::new();
        if let Some((b, _)) = &c.heredoc {
            text.push_str(b);
        }
        if let Some((i, _)) = resolve(&c.words) {
            // zsh's `print` writes its words like `echo`, one on each line with `-l`. `printf` puts its
            // arguments into its format (`printf 'bf unit unbl%s' ock`).
            let prog = basename(&c.words[i]);
            if prog == "printf" {
                let args: Vec<String> = c.words[i + 1..]
                    .iter()
                    .skip_while(|a| a.starts_with('-') && a.len() > 1)
                    .cloned()
                    .collect();
                match args
                    .split_first()
                    .and_then(|(f, rest)| printf_text(f, rest))
                {
                    Some(t) => text.push_str(&t),
                    // Read the words as written, as before; that only reads more.
                    None => text.push_str(&args.join(" ").replace("\\n", "\n")),
                }
            } else if matches!(prog, "echo" | "print") {
                let args: Vec<&str> = c.words[i + 1..]
                    .iter()
                    .filter(|a| !(a.starts_with('-') && a.len() > 1))
                    .map(|s| s.as_str())
                    .collect();
                let lines = prog == "print"
                    && c.words[i + 1..]
                        .iter()
                        .any(|a| a.starts_with('-') && a.contains('l'));
                let sep = if lines { "\n" } else { " " };
                // A newline written as `\n` is a line break to `echo -e`, `print` and `printf`.
                text.push_str(&args.join(sep).replace("\\n", "\n"));
            }
        }
        if !text.is_empty() {
            out.insert(c.id, text);
        }
    }
    out
}

/// The text a shell reads as a script from standard input: a heredoc or here string, what is piped in,
/// or what a process substitution prints.
pub(super) fn script_text(cmd: &Cmd, texts: &HashMap<usize, String>) -> Option<String> {
    cmd.heredoc
        .as_ref()
        .map(|(b, _)| b.clone())
        .or_else(|| cmd.pipe_from.and_then(|id| texts.get(&id).cloned()))
        .or_else(|| (!cmd.procs.is_empty()).then(|| cmd.procs.join("\n")))
}

/// Does `source` (or `.`) read its script from standard input or a process substitution?
pub(super) fn reads_input(args: &[String]) -> bool {
    match args
        .iter()
        .find(|a| !a.starts_with('-') || a.as_str() == "-")
    {
        Some(a) => a == "/dev/stdin" || a == "/dev/fd/0" || a == "-" || a.starts_with("<("),
        // `source <(...)` written with the substitution as a redirect: no word follows.
        None => true,
    }
}

/// The command string of `trap 'cmd' SIGNAL ...`; `None` for `trap -p`, `trap -l` and the reset form.
pub(super) fn trap_command(args: &[String]) -> Option<String> {
    let mut it = args.iter().filter(|a| !a.starts_with('-') || a.len() == 1);
    if args.iter().any(|a| a == "-p" || a == "-l") {
        return None;
    }
    it.next().filter(|s| !s.is_empty()).cloned()
}

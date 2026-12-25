//! Which word of a simple command is its program: behind assignments, keywords and wrappers, in the string of a shell,
//! and behind `cargo run`.

use super::basename;
use super::words::program_index;

pub(super) fn is_assignment(w: &str) -> bool {
    match w.split_once('=') {
        Some((k, _)) => {
            !k.is_empty()
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !k.chars().next().unwrap().is_ascii_digit()
        }
        None => false,
    }
}

pub(super) const KEYWORDS: &[&str] = &[
    "{", "}", "!", "if", "then", "else", "elif", "fi", "do", "done", "while", "until", "case",
    "esac",
];

/// The words after cargo's own options when the line gives cargo an alias it cannot read here: a
/// `CARGO_ALIAS_*` assignment before it, or a `--config` value that names an alias
/// (`--config 'alias.x="run --"'`), or a `--config` that is not KEY=VALUE (a path to a TOML file whose
/// aliases the line cannot read). Such a call may be `cargo run`.
pub fn cargo_alias_args(words: &[String]) -> Option<Vec<String>> {
    let i = program_index(words)?;
    if basename(&words[i]) != "cargo" {
        return None;
    }
    // `CARGO_ALIAS_X=.. cargo`, `env CARGO_ALIAS_X=.. cargo`, and `env "$N=.." cargo`, whose name is
    // read at run time and may be an alias.
    let assigned = words[..i].iter().any(|w| {
        w.to_ascii_uppercase().starts_with("CARGO_ALIAS_")
            || w.split_once('=')
                .is_some_and(|(n, _)| n.contains(['$', '`']))
    });
    let mut configured = false;
    let mut k = i + 1;
    while k < words.len() && (words[k].starts_with('-') || words[k].starts_with('+')) {
        let w = words[k].as_str();
        if w == "--config" {
            configured |= words
                .get(k + 1)
                .is_some_and(|v| v.contains("alias") || !v.contains('='));
            k += 2;
        } else if let Some(v) = w.strip_prefix("--config=") {
            configured |= v.contains("alias") || !v.contains('=');
            k += 1;
        } else if matches!(w, "--color" | "-Z" | "-C" | "--explain") {
            k += 2;
        } else {
            k += 1;
        }
    }
    (assigned || configured).then(|| words[k.min(words.len())..].to_vec())
}

/// The words `cargo run` hands to the program it builds, when `words` is such a call. Cargo's own
/// options and a `+toolchain` may come before `run` (`cargo -q run`, `cargo +stable run`).
pub fn cargo_run_args(words: &[String]) -> Option<Vec<String>> {
    let i = program_index(words)?;
    if basename(&words[i]) != "cargo" {
        return None;
    }
    const OWN_WITH_VALUE: &[&str] = &["--color", "--config", "-Z", "-C", "--explain"];
    let mut k = i + 1;
    while k < words.len() && (words[k].starts_with('-') || words[k].starts_with('+')) {
        k += if OWN_WITH_VALUE.contains(&words[k].as_str()) {
            2
        } else {
            1
        };
    }
    if !matches!(words.get(k)?.as_str(), "run" | "r") {
        return None;
    }
    let rest = &words[k + 1..];
    if let Some(d) = rest.iter().position(|w| w == "--") {
        return Some(rest[d + 1..].to_vec());
    }
    const WITH_VALUE: &[&str] = &[
        "--bin",
        "-p",
        "--package",
        "--features",
        "-F",
        "--manifest-path",
        "--target",
        "--target-dir",
        "--profile",
        "-j",
        "--jobs",
        "--example",
        "--color",
        "--config",
        "-Z",
        "--message-format",
        "--lockfile-path",
    ];
    let mut j = 0;
    while j < rest.len() && rest[j].starts_with('-') {
        j += if WITH_VALUE.contains(&rest[j].as_str()) {
            2
        } else {
            1
        };
    }
    Some(rest[j.min(rest.len())..].to_vec())
}

/// Split the words of one simple command where a zsh short form starts a command of its own: after the
/// `]]` of `if|elif|while|until [[ ... ]]`, and at a `{` after a command that starts with a keyword,
/// `for`, `select`, `foreach`, `coproc`, `always`, `function` (zsh's `function f g { ... }` names two)
/// or `time`. (A quoted `{` is split too; that only reads more.)
pub(super) fn split_short_forms(words: Vec<String>) -> Vec<Vec<String>> {
    let mut parts = Vec::new();
    let mut rest = words;
    loop {
        let starts_kw = rest.first().is_some_and(|w| {
            KEYWORDS.contains(&w.as_str())
                || matches!(
                    w.as_str(),
                    "for" | "select" | "foreach" | "coproc" | "always" | "function" | "time"
                )
        });
        let mut at = None;
        if starts_kw {
            let s = rest
                .iter()
                .position(|w| !KEYWORDS.contains(&w.as_str()))
                .unwrap_or(rest.len());
            if rest.get(s).is_some_and(|w| w == "[[") {
                if let Some(e) = rest[s..].iter().position(|w| w == "]]") {
                    if s + e + 1 < rest.len() {
                        at = Some(s + e + 1);
                    }
                }
            }
            if at.is_none() {
                at = rest.iter().skip(1).position(|w| w == "{").map(|k| k + 1);
            }
        }
        match at {
            Some(k) if k > 0 && k < rest.len() => {
                let tail = rest.split_off(k);
                parts.push(rest);
                rest = tail;
            }
            _ => break,
        }
    }
    parts.push(rest);
    parts
}

/// The index of the command string of a shell run with `-c` (`words[i]` is the shell): the first word
/// after all the options, as bash and zsh read them (`bash -c -e 'cmd'`, `bash --norc -c 'cmd'`,
/// `bash -o posix -c 'cmd'`, `bash +x -c 'cmd'`). `None` when there is no `-c`.
pub(super) fn shell_command_string(words: &[String], i: usize) -> Option<usize> {
    let mut j = i + 1;
    let mut dash_c = false;
    while j < words.len() {
        let w = words[j].as_str();
        if w == "--" || w == "-" {
            j += 1;
            break;
        }
        if w.starts_with("--") {
            j += if matches!(w, "--rcfile" | "--init-file" | "--emulate") {
                2
            } else {
                1
            };
            continue;
        }
        if (w.starts_with('-') || w.starts_with('+')) && w.len() > 1 {
            let flags = &w[1..];
            if w.starts_with('-') && flags.contains('c') {
                dash_c = true;
            }
            // `-o name`, `+o name`, `-O name`, `+O name` take the next word.
            j += if flags.contains(['o', 'O']) { 2 } else { 1 };
            continue;
        }
        break;
    }
    (dash_c && j < words.len()).then_some(j)
}

/// The index of the program word of a simple command and the wrapper it was reached through, skipping
/// assignments, shell keywords and the wrappers the guard knows. `None` when the command is not a
/// call of anything (or the reading is unsure).
pub(super) fn resolve(words: &[String]) -> Option<(usize, Option<String>)> {
    let mut i = 0;
    let mut via: Option<String> = None;
    loop {
        while i < words.len() && (is_assignment(&words[i]) || KEYWORDS.contains(&words[i].as_str()))
        {
            i += 1;
        }
        let w = words.get(i)?;
        let base = basename(w);
        let wrapper_at = i;
        // Options that take an argument, per wrapper.
        // The last number is how many plain words follow the options before the command (a time limit,
        // a lock file, a mask, a pseudo terminal's log file).
        let (kind, with_arg, skip_pos): (&str, &[&str], usize) = match base {
            "env" => ("env", &["-u", "-C", "-S", "--unset", "--chdir"], 0),
            "command" => ("command", &[], 0),
            "exec" => ("exec", &["-a"], 0),
            "builtin" => ("builtin", &[], 0),
            "xargs" => (
                "xargs",
                &["-n", "-I", "-P", "-L", "-s", "-d", "-E", "-a", "-l", "-i"],
                0,
            ),
            "time" => ("", &[], 0),
            "nohup" => ("", &[], 0),
            "nice" => ("", &["-n"], 0),
            "sudo" | "doas" => ("", &["-u", "-g", "-C", "-h", "-p", "-r", "-t", "-U"], 0),
            "timeout" => ("", &["-s", "-k", "--signal", "--kill-after"], 1),
            "gtimeout" => ("", &["-s", "-k", "--signal", "--kill-after"], 1),
            "stdbuf" => ("", &["-i", "-o", "-e"], 0),
            "flock" => ("", &["-w", "-E", "--timeout"], 1),
            "setsid" | "unbuffer" | "caffeinate" | "dtruss" | "strace" | "ltrace" | "arch"
            | "time-limit" | "winpty" => ("", &[], 0),
            "ionice" => ("", &["-c", "-n", "-p"], 0),
            "chrt" => ("", &[], 1),
            "taskset" => ("", &[], 1),
            "script" => ("", &["-t", "-F"], 1),
            "watch" => ("", &["-n", "-d"], 0),
            "chroot" => ("", &[], 1),
            // zsh's precommand modifiers and bash's and zsh's `coproc` run the words after them.
            "noglob" | "nocorrect" | "-" | "coproc" => ("", &[], 0),
            // zsh's `repeat N cmd` and `function name { ... }`: the count or the name comes first.
            "repeat" | "function" => ("", &[], 1),
            // `rustup run <toolchain> cmd`: the word `run` and the toolchain come first.
            // Only `run` runs a command; any other subcommand (`component add clippy`) is not a wrapper.
            "rustup" => {
                let sub = words[i + 1..]
                    .iter()
                    .find(|a| !a.starts_with('-') && !a.starts_with('+'));
                if sub.map(String::as_str) != Some("run") {
                    return Some((i, via));
                }
                ("", &[], 0)
            }
            "sandbox-exec" => ("", &["-f", "-n", "-p", "-D"], 0),
            "pkexec" => ("", &["--user"], 0),
            "runuser" => ("", &["-u", "-g", "-G", "-s", "-w"], 0),
            "unshare" | "fakeroot" => ("", &[], 0),
            "nsenter" => ("", &["-t", "--target"], 0),
            "systemd-run" => ("", &["-p", "--property", "-u", "--unit"], 0),
            "parallel" => (
                "parallel",
                &[
                    "-j",
                    "--jobs",
                    "-S",
                    "--sshlogin",
                    "-a",
                    "--arg-file",
                    "-d",
                    "--delimiter",
                    "--colsep",
                    "-I",
                    "--joblog",
                    "--results",
                    "--tmpdir",
                ],
                0,
            ),
            _ => return Some((i, via)),
        };
        i += 1;
        // `command -v bf` asks whether it exists; it does not run it.
        if base == "command"
            && words
                .get(i)
                .map(|s| s.starts_with("-v") || s.starts_with("-V"))
                == Some(true)
        {
            return None;
        }
        while i < words.len() {
            let o = &words[i];
            if with_arg.contains(&o.as_str()) {
                i += 2;
            } else if (o.starts_with('-') && o.len() > 1)
                // `env` takes every word with `=` before the command as an assignment, a name read at
                // run time (`env "$N=x" cmd`) too.
                || (kind == "env" && o.contains('='))
            {
                i += 1;
            } else {
                break;
            }
        }
        if base == "rustup" {
            // Find the word `run` itself (rustup's own options and a `+toolchain` may come before it),
            // then run's own options (`--install`, `-h`), the toolchain and an optional `--`.
            i = wrapper_at + 1;
            while i < words.len() && words[i] != "run" {
                i += 1;
            }
            i += 1;
            // Run's options, `--` and the toolchain may come in any order; the first other word after
            // the toolchain is the program.
            let mut toolchain = false;
            while i < words.len() {
                let w = words[i].as_str();
                if w.starts_with('-') {
                    i += 1;
                } else if !toolchain {
                    toolchain = true;
                    i += 1;
                } else {
                    break;
                }
            }
        }
        i += skip_pos;
        if !kind.is_empty() {
            via = Some(kind.to_string());
        }
    }
}

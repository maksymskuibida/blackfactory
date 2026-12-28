//! A line that runs the engine: what poses as the human, and what sets a session's variable.

use super::budget::spend;
use super::files::speaks;
use super::programs::{basename, commit_message_words, is_flag};
use super::refusals::{No, Unread};
use super::variables::subst_vars;
use crate::shell::Parsed;
use serde_json::Value;
use std::collections::HashMap;

/// Programs whose arguments are text to print, search or list, never a command to run. `bf human-turn`
/// as separate words after one of these is data.
const DATA_PROGRAMS: &[&str] = &[
    "echo", "printf", "grep", "egrep", "fgrep", "rg", "ag", "cat", "head", "tail", "less", "more",
    "ls", "wc", "which", "type", "whereis", "man", "stat", "diff", "test", "[", "true", "false",
    "cd", "git", "sed", "awk", "gawk", "mawk",
];

/// Programs with subcommands and names of their own that run no word of the line as a command: `cargo test -p bf
/// guard` names a crate and a test. (`cargo run` and an alias of it are read as calls of the engine.)
const OWN_WORDS_PROGRAMS: &[&str] = &[
    "cargo", "make", "gh", "go", "rustc", "rustfmt", "cp", "mv", "rm", "mkdir", "touch", "tar",
    "zip", "curl", "wget", "pytest", "tsc", "eslint",
];

/// Whether the words after a program are its data, and never a command that it runs.
fn takes_words_as_data(program: &str) -> bool {
    let b = basename(program);
    DATA_PROGRAMS.contains(&b) || OWN_WORDS_PROGRAMS.contains(&b)
}

/// Does a command hold the engine's name followed later by the word `human-turn`, as separate words,
/// where the program is not one that only prints text? The engine's name may be a variable.
pub(super) fn names_human_turn_call(words: &[String]) -> bool {
    names_bf_word_call(words, "human-turn")
}

/// The same for any word of the engine's command line: the engine's name followed later by `word`.
fn names_bf_word_call(words: &[String], word: &str) -> bool {
    let Some(i) = crate::shell::program_index(words) else {
        return false;
    };
    if takes_words_as_data(&words[i]) {
        return false;
    }
    let words = own_words(words);
    let Some(h) = words.iter().rposition(|w| w == word) else {
        return false;
    };
    words[i..h]
        .iter()
        .any(|w| crate::shell::is_engine(w) || w.contains('$') || w.contains('`'))
}

/// A call of `bf` that cannot be read, or that only the harness may make.
pub(super) fn judge_call(c: &crate::shell::Call) -> Option<No> {
    let w = &c.words;
    let read = as_the_engine_reads(w);
    let sub = read.first();
    // A call through another program (`$( )`, `sh -c`, `env`, `xargs`) is read like any other. One whose
    // subcommand does not stand in the line may be the one that speaks as the human.
    let plain = |s: &String| s.chars().all(|c| c.is_ascii_lowercase() || c == '-');
    // A call that asks for the version or the help runs nothing, whatever a wrapper adds to it.
    let asks_only = |w: &String| matches!(w.as_str(), "--version" | "--help");
    if let Some(v) = &c.via {
        if c.group || !(sub.is_some_and(plain) || (sub.is_none() && w.iter().any(asks_only))) {
            return Some(No::UnreadCall(Unread::Through(v.clone())));
        }
    }
    if c.group {
        return Some(No::UnreadCall(Unread::Group));
    }
    let sub = sub?;
    // The words that pose as the human: the prompt hook, and in the one flow the other hooks too (the
    // question box's answer is a word of the human).
    if sub == "human-turn" || sub == "hook" {
        return Some(No::PosesAsHuman);
    }
    if sub.contains('$') || sub.contains('`') {
        return Some(No::UnreadCall(Unread::Subcommand));
    }
    None
}

/// Words of a command with their quotes kept apart: split on spaces, quotes and shell punctuation.
pub(super) fn tokens(s: &str) -> Vec<String> {
    s.split(|c: char| c.is_whitespace() || "\"'`()<>|&;=,{}[]".contains(c))
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

/// The names of the session variables the guard watches: the table's, and the adapter's and the
/// engine's own, so a table of today's form names them too.
fn session_variable_names(table: &Value) -> Vec<String> {
    let mut names: Vec<String> = table["harness"]["variables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(|x| x.to_string()))
        .collect();
    names.push(crate::adapter::DATA.fallback_variable.to_string());
    names.push("BF_SESSION".to_string());
    names.retain(|n| !n.is_empty());
    names.sort();
    names.dedup();
    names
}

/// Does the line assign (`V=x`, `V+=x`, `${V:=x}`), export, declare or unset (`unset V`, `env -u V`) one of the session
/// variables? Only a word that does it counts: a text that holds `V=x` changes nothing.
pub(super) fn assigns_session_variable(table: &Value, parsed: &[crate::shell::Parsed]) -> bool {
    const SETS: &[&str] = &[
        "unset",
        "export",
        "declare",
        "typeset",
        "readonly",
        "local",
        "env",
        "sudo",
        "doas",
        "read",
        "mapfile",
        "readarray",
        "getopts",
        "let",
        "for",
        "select",
        "make",
        "gmake",
        "eval",
    ];
    let names = session_variable_names(table);
    let sets = |w: &str| {
        names.iter().any(|n| {
            let rest = w.trim_start_matches('-').strip_prefix(n.as_str());
            let rest = rest.or_else(|| w.strip_prefix("--unset=")?.strip_prefix(n.as_str()));
            let rest = rest.or_else(|| w.strip_prefix("-u")?.strip_prefix(n.as_str()));
            rest.is_some_and(|r| r.is_empty() || r.starts_with('=') || r.starts_with("+="))
        })
    };
    let by_default = |w: &str| {
        names
            .iter()
            .any(|n| w.contains(&["${", n, ":="].concat()) || w.contains(&["${", n, "="].concat()))
    };
    parsed.iter().any(|p| {
        if !spend(1 + p.words.len()) {
            return true;
        }
        let program = crate::shell::program_index(&p.words);
        let name = program.map_or("", |i| basename(&p.words[i]));
        // Before the program stand its assignments and the wrappers with their own words.
        let before = match program {
            Some(i) if !SETS.contains(&name) => i,
            _ => p.words.len(),
        };
        let printf = name == "printf";
        p.words[..before]
            .iter()
            .flat_map(|w| w.split_whitespace())
            .any(sets)
            || (printf && p.words.windows(2).any(|w| w[0] == "-v" && sets(&w[1])))
            || p.named().any(|w| by_default(w))
    })
}

/// The words that only the harness says to the engine: the two that record a word of the human, and the one that
/// seals who makes a call.
pub(super) const HARNESS_WORDS: [&str; 3] = ["human-turn", "hook", "guard"];

/// The arguments of a call of the engine, read by its own parser.
pub(super) fn engine_args(w: &[String]) -> crate::cli::Args {
    crate::cli::Args::parse(w.get(1..).unwrap_or(&[]))
}

/// The words of a call with every value that the line gives its variables.
pub(super) fn with_values(w: &[String], readings: &[HashMap<String, String>]) -> Vec<Vec<String>> {
    if !w.iter().any(|x| x.contains('$')) {
        return vec![w.to_vec()];
    }
    let mut out: Vec<Vec<String>> = readings
        .iter()
        .map(|r| w.iter().map(|x| subst_vars(x, r)).collect())
        .collect();
    out.dedup();
    out
}

/// The words of a call as the engine itself reads them, without its program and its options, wherever those
/// stand.
pub(super) fn as_the_engine_reads(w: &[String]) -> Vec<String> {
    engine_args(w).pos
}

/// The words of a call that are the call's own: without the command after `--` that the engine is given to run, which
/// is judged as a line of its own.
fn own_words(words: &[String]) -> &[String] {
    let engine = crate::shell::program_index(words)
        .filter(|i| crate::shell::is_engine(&words[*i]))
        .filter(|i| crate::shell::checked_command(&words[*i..]).is_some());
    let end = engine.and_then(|i| words[i..].iter().position(|w| w == "--").map(|k| i + k));
    &words[..end.unwrap_or(words.len())]
}

/// A word of a parsed line as it stands in a new line. One with a sign of the shell in it was quoted. A wildcard and
/// a variable stay open: the parse does not say whether they were quoted, and the shell may have read them.
pub(super) fn shell_word(w: &str) -> String {
    if w.is_empty() || w.contains(|c: char| c.is_whitespace() || ";|&<>()'\"\\#".contains(c)) {
        return format!("'{}'", w.replace('\'', "'\\''"));
    }
    w.to_string()
}

/// Do the words after `hook` name an event? A command of another program that has a word `hook` does not
/// record a turn.
fn hook_words(words: &[String]) -> bool {
    words
        .iter()
        .enumerate()
        .filter(|(_, w)| *w == "hook")
        .any(|(k, _)| words.get(k + 1).is_none_or(|e| speaks(e)))
}

/// A call of the command that records a turn, or of a hook of the engine, behind any program the parse does
/// not know, behind a variable, through cargo, or under another name of the engine's file.
pub(super) fn posing_denial(cmd: &str, parsed: &[Parsed]) -> Option<No> {
    use crate::shell as sp;
    for p in parsed {
        let Some(i) = sp::program_index(&p.words) else {
            continue;
        };
        let words = own_words(&p.words);
        let w = &words[i..];
        let prog = basename(&w[0]);
        if DATA_PROGRAMS.contains(&prog) {
            continue;
        }
        let cargo = prog == "cargo"
            && (w.get(1).is_some_and(|a| a == "run" || a == "r")
                || sp::cargo_run_args(&p.words).is_some());
        let behind = names_bf_word_call(words, "hook") && hook_words(w);
        // A program with a name of its own has words of its own (`fd --hidden human-turn`); a file named by its path or
        // by a variable may be the engine under another name.
        let said = match w[0].contains(['/', '$', '`']) {
            true => as_the_engine_reads(w),
            false => Vec::new(),
        };
        let renamed = match said.first().map(String::as_str) {
            Some("human-turn") => true,
            Some("hook") => {
                // These two write what the human picked, or pressed on a page.
                said.get(1)
                    .is_some_and(|e| ["ask-answer", "post-tool"].contains(&e.as_str()))
            }
            _ => false,
        };
        if behind || renamed || (cargo && hook_words(w)) {
            return Some(No::PosesAsHuman);
        }
    }
    let through_cargo = sp::engine_calls(cmd)
        .iter()
        .any(|c| c.cargo && hook_words(&c.words));
    through_cargo.then_some(No::PosesAsHuman)
}

/// Does a command run `bf guard`? That command seals the pass that says who makes a call, from the payload it
/// is given, so whoever runs it by hand can be any session and any agent. The word `guard` is an ordinary one,
/// so it counts only as the subcommand of the engine: straight after its name and its flags.
pub(super) fn makes_a_pass(cmd: &str, parsed: &[Parsed]) -> bool {
    use crate::shell as sp;
    let is_guard = |w: &[String]| as_the_engine_reads(w).first().is_some_and(|s| s == "guard");
    if sp::engine_calls(cmd).iter().any(|c| is_guard(&c.words)) {
        return true;
    }
    let dynamic = |w: &str| w.contains(['$', '`']);
    // A variable of the line that may hold the engine's name.
    let engine_in_a_variable = parsed.iter().flat_map(|p| &p.words).any(|w| {
        w.split_once('=')
            .is_some_and(|(_, v)| sp::is_engine(v) || dynamic(v))
    });
    // A line that names the engine, or a file the guard cannot tell, may put the engine's file under another name.
    let copies_the_engine = parsed
        .iter()
        .flat_map(|p| &p.words)
        .any(|w| sp::is_engine(w) || dynamic(w));
    parsed.iter().any(|p| {
        let Some(i) = sp::program_index(&p.words) else {
            return false;
        };
        let w = &p.words[i..];
        if takes_words_as_data(&w[0]) {
            return false;
        }
        (0..w.len()).any(|k| {
            let engine =
                sp::is_engine(&w[k]) || (dynamic(&w[k]) && (k == 0 || engine_in_a_variable));
            engine && is_guard(&w[k..])
        }) || (is_guard(w) && may_be_the_engine(&w[0], copies_the_engine))
    })
}

/// May a program named by a path be the engine's own file under another name? One of the engine's length is taken for
/// it, and one that is not there yet when the same line could make it from the engine (`made`).
fn may_be_the_engine(program: &str, made: bool) -> bool {
    if !program.contains('/') {
        return false;
    }
    let Ok(there) = std::fs::metadata(program) else {
        return made;
    };
    std::env::current_exe()
        .and_then(std::fs::metadata)
        .is_ok_and(|own| own.len() == there.len())
}

/// The command lines that a simple command carries in a setting: a git alias, a pager or an editor given
/// by an option or a variable, the line of `git rebase --exec`, `git bisect run` and
/// `git submodule foreach`. Only those that could pose as the human are given.
pub(super) fn carried_lines(words: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let start = crate::shell::program_index(words).unwrap_or(words.len());
    for w in &words[..start.min(words.len())] {
        out.extend(w.split_once('=').map(|(_, v)| v.to_string()));
    }
    if words.get(start).is_some_and(|p| basename(p) == "git") {
        let messages = commit_message_words(words);
        let args = &words[start + 1..];
        let after = |names: &[&str]| args.iter().position(|a| names.contains(&a.as_str()));
        for (k, a) in args.iter().enumerate() {
            if messages.contains(&(start + 1 + k)) {
                continue;
            }
            // The value of these is a text to look for or to print.
            const TEXTS: [&str; 6] = [
                "--grep=",
                "--author=",
                "--committer=",
                "--format=",
                "--pretty=",
                "--trailer=",
            ];
            if !TEXTS.iter().any(|t| a.starts_with(t)) {
                out.extend(a.split_once('=').map(|(_, v)| v.to_string()));
            }
            if matches!(a.as_str(), "--exec" | "-x") {
                out.extend(args.get(k + 1).cloned());
            }
        }
        if let Some(k) = after(&["config"]) {
            out.extend(args[k + 1..].iter().filter(|a| !is_flag(a)).cloned());
        }
        if after(&["bisect", "submodule"]).is_some() {
            if let Some(k) = after(&["run", "foreach"]) {
                out.push(args[k + 1..].join(" "));
            }
        }
    }
    out.into_iter()
        .map(|l| l.trim_start_matches('!').to_string())
        .filter(|l| {
            let low = l.to_lowercase();
            l.contains(char::is_whitespace)
                && (HARNESS_WORDS.iter().any(|w| low.contains(w))
                    || crate::adapter::DATA
                        .programs
                        .iter()
                        .any(|p| low.contains(p)))
        })
        .collect()
}

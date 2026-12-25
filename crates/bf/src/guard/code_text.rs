//! What a piece of code or a text names: paths, calls, and what it writes. The calls of a language are read in `code`.

use super::engine_calls::HARNESS_WORDS;
use super::programs::{basename, COMPRESSORS, COPIERS, EDITORS, WRITERS};
use super::refusals::No;
use super::state_reach::{above_state, absolute_pattern, is_pattern, pattern_in_state};
use super::targets::target_abs;
use crate::base::paths::expand_home;
use serde_json::Value;

/// The words of a text that look like a real path: absolute, from home, or climbing out of the folder.
/// Plain words, relative names and source text are not paths.
fn text_paths(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || "\"'`()<>|&;=,{}[]:".contains(c))
        .filter(|t| {
            t.starts_with('/')
                || *t == "~"
                || t.starts_with("~/")
                || t.starts_with("$HOME/")
                || (t.starts_with("../") && !t.trim_end_matches('/').ends_with(".."))
        })
        .map(|t| t.to_string())
        .collect()
}

/// Can the code that a shell is handed in these arguments write what it is given? It holds a redirect or a
/// program that writes. Code for another interpreter is not read for this.
pub(super) fn shell_text_writes(rest: &[String]) -> bool {
    let joined = rest.join(" ");
    if joined.contains('>') {
        return true;
    }
    let toks: Vec<&str> = joined
        .split(|c: char| c.is_whitespace() || "\"'`;|&(){}$".contains(c))
        .filter(|t| !t.is_empty())
        .collect();
    toks.iter().any(|t| {
        let b = basename(t);
        WRITERS.contains(&b)
            || COPIERS.contains(&b)
            || matches!(b, "mv" | "dd" | "tar" | "unzip")
            || COMPRESSORS.contains(&b)
            || EDITORS.contains(&b)
            || (b == "sed"
                && toks
                    .iter()
                    .any(|x| x.starts_with("-i") || *x == "--in-place"))
    })
}

/// The paths an interpreter's command holds as text: its arguments and the script fed to it.
/// Only real paths count (absolute, from home, or climbing out of the folder). A relative word such as
/// a record's name is a file a tool only reads or a string of data; code that writes one is caught by
/// `code::judge`, which resolves the path against the working directory.
pub(super) fn interpreter_paths(p: &crate::shell::Parsed, args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut texts: Vec<&String> = args.iter().collect();
    if let Some(h) = &p.input {
        texts.push(h);
    }
    for a in texts {
        out.extend(text_paths(a));
    }
    out
}

/// Does code given to an interpreter call the command that records a human message? A call is a
/// system call, a process start or a shell-out that holds the engine's name and `human-turn`; the
/// phrase in a string that is only printed is not.
pub(super) fn code_calls_human_turn(code: &str) -> bool {
    let code = without_comment_lines(code);
    // The engine's name in any case (`BF` opens the same file on a volume that ignores case).
    if !code.contains("human-turn") || !code.to_ascii_lowercase().contains("bf") {
        return false;
    }
    code_has_call(&code)
}

/// Code without its comment lines: a comment line is not code.
pub(super) fn without_comment_lines(code: &str) -> String {
    code.lines()
        .filter(|l| {
            let l = l.trim_start();
            !(l.starts_with('#') || l.starts_with("//"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Does code hold a system call, a process start or a shell-out?
pub(super) fn code_has_call(code: &str) -> bool {
    const CALLS: &[&str] = &[
        "system",
        "popen",
        "exec",
        "spawn",
        "subprocess",
        "check_call",
        "check_output",
        "qx",
        "shell_exec",
        "passthru",
        "Open3",
        "`",
        "%x",
        "Deno.run",
        "Deno.Command",
        "child_process",
        "Process",
        "getoutput",
        "getstatusoutput",
        "pty.",
    ];
    if CALLS.iter().any(|c| code.contains(c)) || code.contains("proc_open") {
        return true;
    }
    pipe_open_calls(code)
}

/// The string literals of code as (text, index of the opening quote, index just past the closing
/// quote), counted in characters.
pub(super) fn literal_spans(c: &[char]) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '"' || c[i] == '\'' {
            let q = c[i];
            if let Some(e) = c[i + 1..].iter().position(|x| *x == q) {
                let lit: String = c[i + 1..i + 1 + e].iter().collect();
                out.push((lit, i, i + 2 + e));
                i += e + 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The files an awk program prints to: `print > "a"`, `print >> "a"` and `printf(...) > "a"`, where the
/// path is a string literal. A `>` that is a comparison (no `print` before it in its statement) is not a
/// redirect.
pub(super) fn awk_written(code: &str) -> Vec<String> {
    let c: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    for (i, ch) in c.iter().enumerate() {
        if *ch != '>' {
            continue;
        }
        let stmt_start = c[..i]
            .iter()
            .rposition(|x| matches!(x, '{' | ';' | '\n'))
            .map(|k| k + 1)
            .unwrap_or(0);
        let stmt: String = c[stmt_start..i].iter().collect();
        if !stmt.contains("print") {
            continue;
        }
        let mut j = i + 1;
        if c.get(j) == Some(&'>') {
            j += 1;
        }
        while c.get(j).is_some_and(|x| x.is_whitespace()) {
            j += 1;
        }
        if c.get(j) == Some(&'"') {
            let lit: String = c[j + 1..].iter().take_while(|x| **x != '"').collect();
            if !lit.is_empty() {
                out.push(lit);
            }
        }
    }
    out
}

/// A program started without a call word: a pipe open (a string that starts or ends with `|` given
/// to `open`, the `-|` and `|-` modes) and the pipe forms of awk (`"cmd" | getline`, `print | "cmd"`).
fn pipe_open_calls(code: &str) -> bool {
    let c: Vec<char> = code.chars().collect();
    let lits = literal_spans(&c);
    if code.contains("open")
        && lits
            .iter()
            .any(|(l, _, _)| l.trim() == "-|" || l.trim() == "|-")
    {
        return true;
    }
    lits.iter().any(|(l, s, e)| {
        let t = l.trim();
        let speaks = HARNESS_WORDS.iter().any(|s| l.contains(s));
        if !(speaks && l.to_ascii_lowercase().contains("bf")) {
            return false;
        }
        t.starts_with('|')
            || t.ends_with('|')
            || c[..*s]
                .iter()
                .rev()
                .find(|x| !x.is_whitespace())
                .is_some_and(|x| *x == '|')
            || c[*e..]
                .iter()
                .find(|x| !x.is_whitespace())
                .is_some_and(|x| *x == '|')
    })
}

/// Code for an interpreter that names the state folder by a pattern, or walks a folder above it.
pub(super) fn code_state_denial(
    table: &Value,
    code: &str,
    paths: &[String],
    dir: &Option<String>,
) -> Option<No> {
    const WALKS: &[&str] = &[
        "copytree",
        "os.walk",
        "rglob",
        "rmtree",
        "make_archive",
        "cpSync",
        "cp_r",
        "rm_rf",
        "recursive",
    ];
    let walks = WALKS.iter().any(|w| code.contains(w));
    let hit = paths.iter().any(|t| {
        let t = expand_home(t);
        if is_pattern(&t) {
            return absolute_pattern(&t, dir).is_some_and(|a| pattern_in_state(table, &a));
        }
        walks && target_abs(&t, dir).is_some_and(|a| above_state(table, &a))
    });
    hit.then_some(No::StateFolder)
}

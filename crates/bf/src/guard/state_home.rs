//! `BF_STATE_HOME`, the variable that says where the engine keeps its state. A line may set it for another program, and for
//! the engine outside the project, as a test does with a folder that it throws away. In the project the engine would work
//! without the key and still write to the log. A line may print the variable and speak of it, and not open what it names.

use super::engine_calls::{engine_args, takes_words_as_data, tokens};
use super::places::{under, worktree_copies};
use super::programs::{basename, sought_word};
use super::refusals::No;
use super::variables::subst_vars;
use crate::base::paths::{expand_home, resolve};
use crate::shell::{is_engine, is_shell, program_index, Parsed};
use crate::store::layout;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

const NAME: &str = "BF_STATE_HOME";

fn sets(w: &str) -> bool {
    let rest = w.strip_prefix(NAME);
    rest.is_some_and(|r| r.starts_with('=') || r.starts_with("+="))
}

fn opens(w: &str) -> bool {
    w.contains("$BF_STATE_HOME") || w.contains("${BF_STATE_HOME")
}

/// Whether a command uses what the variable names for more than to print it, to test it or to speak of it. `feeds` tells that
/// another command of the line gets names that one prints, so a printed path may be opened there.
pub(super) fn uses(p: &Parsed, feeds: bool) -> bool {
    let program = program_index(&p.words);
    let name = program.map_or("", |i| basename(&p.words[i]));
    let to_a_file = p.redirects.iter().any(|t| !t.starts_with("/dev/"));
    let keeps = name == "printf" && p.words.iter().any(|w| w.starts_with("-v"));
    let only_says =
        matches!(name, "echo" | "printf" | "test" | "[" | "[[") && !feeds && !to_a_file && !keeps;
    let sought = sought_word(&p.words).filter(|k| p.words.len() > k + 1);
    p.named().enumerate().any(|(k, w)| {
        if !opens(w) {
            return false;
        }
        let is_word = k < p.words.len() && program.is_some_and(|i| k > i);
        let is_text = sought == Some(k) || is_text_of_an_option(name, &p.words, k);
        let is_said = only_says && !w.contains(['*', '?', '[']);
        !(is_word && (is_text || is_said))
    })
}

/// Whether the word is the value of an option that takes a text, and no file.
fn is_text_of_an_option(program: &str, words: &[String], at: usize) -> bool {
    let options: &[&str] = match program {
        "gh" => &["--body", "-b", "--title", "-t", "--notes"],
        "git" => &["--message", "-m", "--grep"],
        _ if is_engine(program) => &["--what", "--why", "--quote", "--undo", "--redo-cost"],
        _ => return false,
    };
    let Some(w) = words.get(at) else {
        return false;
    };
    match w.split_once('=').filter(|_| w.starts_with("--")) {
        Some((option, _)) => options.contains(&option),
        None if program == "git" && w.starts_with("-S") => true,
        None => at > 0 && options.contains(&words[at - 1].as_str()),
    }
}

/// Whether the line sets the variable for more than one command: on its own, by `export`, or for a shell.
pub(super) fn sets_for_the_line(parsed: &[Parsed]) -> bool {
    parsed.iter().any(|p| {
        let Some(i) = program_index(&p.words) else {
            return p.words.iter().any(|w| sets(w));
        };
        match basename(&p.words[i]) {
            "export" | "declare" | "typeset" | "readonly" | "local" => {
                p.words.iter().any(|w| sets(w))
            }
            "eval" => p.words.iter().any(|w| w.contains(NAME)),
            _ => is_shell(&p.words[i]) && p.words[..i].iter().any(|w| sets(w)),
        }
    })
}

/// The refusal of a command that would run the engine in the project, or where the guard cannot tell, with another state.
pub(super) fn denial(
    table: &Value,
    p: &Parsed,
    for_the_line: bool,
    start: &Option<String>,
    readings: &[HashMap<String, String>],
) -> Option<No> {
    let i = program_index(&p.words)?;
    if !for_the_line && !p.words[..i].iter().any(|w| sets(w)) {
        return None;
    }
    let call = &p.words[i..];
    let wrong = match is_engine(&call[0]) {
        true => !runs_outside(table, call, start, readings),
        false => may_run_the_engine(p, call, readings),
    };
    wrong.then_some(No::StateFolder)
}

/// Whether a call of the engine surely works outside the project and its linked checkouts.
fn runs_outside(
    table: &Value,
    call: &[String],
    start: &Option<String>,
    readings: &[HashMap<String, String>],
) -> bool {
    let root = table["root"].as_str().unwrap_or("").trim_end_matches('/');
    let mut closed = worktree_copies(table);
    closed.push(root.to_string());
    closed.retain(|c| !c.is_empty());
    let args = engine_args(call);
    let sent = args.flag("C").unwrap_or(".");
    let is_outside = |dir: &str| !closed.iter().any(|c| under(dir, c).is_some());
    readings.iter().all(|r| {
        let to = expand_home(&subst_vars(sent, r));
        if to.contains(['$', '`', '*', '?', '[', '{']) {
            return false;
        }
        let stands = match start {
            Some(from) => resolve(&to, from),
            None if to.starts_with('/') => resolve(&to, "/"),
            None => return false,
        };
        let works_on = layout::project_root(Path::new(&stands));
        is_outside(&stands) && works_on.is_none_or(|d| is_outside(&d.to_string_lossy()))
    })
}

/// Whether another program may be the engine, or runs it by a word of the line. What a script runs is not read.
fn may_run_the_engine(p: &Parsed, call: &[String], readings: &[HashMap<String, String>]) -> bool {
    let program = &call[0];
    if program.contains(['$', '`']) {
        return readings.iter().any(|r| {
            let said = subst_vars(program, r);
            said.contains(['$', '`']) || is_engine(&said)
        });
    }
    if crate::shell::cargo_run_args(&p.words).is_some() {
        return true;
    }
    // These take a program to run among words that are else their data.
    let runs_words = matches!(basename(program), "git" | "sed" | "awk" | "gawk" | "mawk");
    if takes_words_as_data(program) && !runs_words {
        return false;
    }
    let fed = p.input.iter().chain(&p.heredoc);
    call[1..]
        .iter()
        .chain(fed)
        .any(|w| tokens(w).iter().any(|t| is_engine(t)))
}

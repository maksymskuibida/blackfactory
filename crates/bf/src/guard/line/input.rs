//! The arguments of a command behind `xargs`, which adds its input to them.

use super::super::programs::{basename, COPIERS};
use super::Command;

/// Whether `xargs` starts the command.
pub(super) fn via_xargs(c: &Command) -> bool {
    c.p.words[..c.at].iter().any(|w| basename(w) == "xargs")
}

/// The arguments with those that `xargs` adds, or puts where the replacement string stands.
pub(super) fn arguments(c: &Command) -> Vec<String> {
    let args = c.args;
    if !via_xargs(c) {
        return args.to_vec();
    }
    let before = &c.p.words[..c.at];
    // `-a FILE` and `--arg-file=FILE` read the input from a file, not the pipe.
    let arg_file = before
        .iter()
        .any(|w| w == "-a" || w == "--arg-file" || w.starts_with("--arg-file="));
    let known_input = if arg_file { &None } else { &c.p.input };
    let Some(text) = known_input else {
        let mut out = args.to_vec();
        // Unknown names handed to a copy into a folder land in that folder as a
        // wildcard: judged like `dir/*`.
        if c.prog == "mv" || COPIERS.contains(&c.prog.as_str()) {
            out.push("\u{1}xargs-input".to_string());
        }
        return out;
    };
    let text = text.replace("\\0", "\n");
    let toks = text.split_whitespace();
    match replacement(&c.p.words, c.at) {
        Some(r) => toks
            .flat_map(|t| args.iter().map(|a| a.replace(&r, t)).collect::<Vec<_>>())
            .collect(),
        None => args
            .iter()
            .cloned()
            .chain(toks.map(str::to_string))
            .collect(),
    }
}

/// The replacement string of `xargs`, by its options before the program at `at`; the last one counts.
fn replacement(words: &[String], at: usize) -> Option<String> {
    let mut repl: Option<String> = None;
    for (k, w) in words[..at].iter().enumerate() {
        if w == "-I" {
            repl = words.get(k + 1).cloned();
        } else if let Some(r) = w.strip_prefix("-I").filter(|r| !r.is_empty()) {
            repl = Some(r.to_string());
        } else if w == "-i" || w == "--replace" {
            repl = Some("{}".to_string());
        } else if let Some(r) = w
            .strip_prefix("--replace=")
            .or_else(|| w.strip_prefix("-i"))
            .filter(|r| !r.is_empty())
        {
            repl = Some(r.to_string());
        }
    }
    repl
}

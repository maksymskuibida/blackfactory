//! Code that a command is fed: a makefile on its standard input, and what an interpreter is given.

use super::super::code;
use super::super::programs::is_interpreter;
use super::super::refusals::No;
use super::{judged, Command, Line, Write};

/// Gives what the code would write.
pub(super) fn judge(line: &Line, c: &Command) -> Result<Vec<Write>, No> {
    if let Some(recipe) = recipe_from_stdin(c) {
        judged(line.table, &c.here.dir, &recipe)?;
    }
    if !is_interpreter(&c.prog) {
        return Ok(Vec::new());
    }
    let folders = (&c.here.start, c.here.dir.as_str());
    code::judge(line.table, c.p, &c.prog, c.args, folders)
}

/// A makefile read from standard input: its recipe lines are shell commands that run.
fn recipe_from_stdin(c: &Command) -> Option<String> {
    if !matches!(c.prog.as_str(), "make" | "gmake") {
        return None;
    }
    let from_stdin = c.args.windows(2).any(|w| {
        (w[0] == "-f" || w[0] == "--file" || w[0] == "--makefile")
            && (w[1] == "/dev/stdin" || w[1] == "-")
    }) || c
        .args
        .iter()
        .any(|a| a == "-f/dev/stdin" || a == "-f-" || a == "--file=/dev/stdin" || a == "--file=-");
    let text = c.p.input.as_ref().filter(|_| from_stdin)?;
    let recipe: String = text
        .lines()
        .filter(|l| l.starts_with('\t'))
        .map(|l| l.trim_start_matches(['\t', '@', '-', '+']))
        .collect::<Vec<_>>()
        .join("\n");
    (!recipe.trim().is_empty()).then_some(recipe)
}

//! One line of the shell, check after check. The rules work on the parsed line (see `shell`): the programs, their arguments, the
//! redirects and the working directory after each `cd`. They ask where a command would write, delete or run, each resolved to a
//! path, and never whether a word occurs in the text. Heredoc bodies and quoted strings are data.
//!
//! [`judged`] is the order of the checks. The first "no" is the answer, so the order decides which text a reader gets.

mod carried;
mod fed;
mod folder;
mod input;
mod whole;
mod words;
mod writes;

use super::budget::{budget_spent, spend};
use super::engine_folders::with_the_folder_named;
use super::programs::basename;
use super::refusals::{No, Reach};
use super::state_home;
use super::state_reach::{feeds_names, state_reach_denial};
use super::temp_names::mktemp_names;
use super::variables::{assigned_vars, var_readings};
use crate::shell::words::git_sub;
use crate::shell::Parsed;
use folder::{Folders, Here};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// A target that a command would write, its name in a refusal, and what happens to it.
type Write = (String, String, Reach);

/// What is known of a line before its commands are judged one by one.
struct Line<'a> {
    table: &'a Value,
    /// Every value that the line gives a variable, the last one, and the readings that these make.
    all_vars: HashMap<String, Vec<String>>,
    vars: HashMap<String, String>,
    readings: Vec<HashMap<String, String>>,
    /// A substitution (or a variable it filled) that a command not known to only read is handed.
    feeds_names: bool,
    /// Whether the line can bring files that are not there now: it runs the engine, git or a program that unpacks.
    brings_files: bool,
    /// The shells whose code sets its own positional parameters with `set --`.
    sets_positional: HashSet<usize>,
}

/// One command of a line: its program, where that stands among the words, and the words after it.
struct Command<'a> {
    p: &'a Parsed,
    at: usize,
    prog: String,
    args: &'a [String],
    here: &'a Here,
}

pub(super) fn judged(table: &Value, cwd: &str, cmd: &str) -> Result<(), No> {
    let cmd = &with_the_folder_named(cmd, cwd);
    // Where would a shell really run `bf`? Only a word in command position counts; the word `bf` as an
    // argument, in a pattern or in a heredoc for another program is data.
    let calls = crate::shell::bf_calls(cmd);
    let parsed = whole::poses(cmd, &calls)?;
    whole::names_the_state(table, cmd, &parsed, !calls.is_empty())?;
    whole::chooses_the_session(table, &parsed, !calls.is_empty())?;
    let line = Line::of(table, cmd, &parsed)?;
    let sets_the_state_home = state_home::sets_for_the_line(&parsed);
    let mut folders = Folders::at(cwd);
    for p in &parsed {
        spent(1 + p.words.len())?;
        let here = folders.enter(p, &line.vars)?;
        no(state_home::denial(
            table,
            p,
            sets_the_state_home,
            &here.start,
            &line.readings,
        ))?;
        carried::judge(&line, p, &here)?;
        no(state_reach_denial(
            table,
            p,
            &here.start,
            &line.readings,
            line.feeds_names,
        ))?;
        words::judge(&line, p, &here)?;
        let mut writes = writes::of_redirects(p);
        if let Some(c) = Command::of(p, &here) {
            folders.follow(&c, &line.vars);
            folder::judge_operands(&line, &c)?;
            writes.extend(fed::judge(&line, &c)?);
            writes.extend(writes::of_arguments(&line, &c)?);
        }
        writes::judge(&line, p, &here, writes)?;
        folders.leave(p);
    }
    Ok(())
}

/// What a line brings before a pattern of it is read cannot be told from the disk as it is now.
fn brings_files(cmd: &str, parsed: &[Parsed]) -> bool {
    const UNPACK: [&str; 7] = ["tar", "bsdtar", "gtar", "unzip", "7z", "7za", "rsync"];
    const ONLY_READ: [&str; 12] = [
        "status",
        "diff",
        "log",
        "show",
        "add",
        "grep",
        "ls-files",
        "commit",
        "rev-parse",
        "branch",
        "fetch",
        "push",
    ];
    !crate::shell::engine_calls(cmd).is_empty()
        || parsed.iter().any(|p| {
            crate::shell::program_index(&p.words).is_some_and(|i| {
                let program = basename(&p.words[i]);
                let git_brings = program == "git"
                    && git_sub(&p.words[i..]).is_none_or(|(_, s)| !ONLY_READ.contains(&s));
                git_brings || program.contains(['$', '`']) || UNPACK.contains(&program)
            })
        })
}

/// Take steps from the budget of the call, or refuse when it is spent.
fn spent(steps: usize) -> Result<(), No> {
    match spend(steps) {
        true => Ok(()),
        false => Err(No::Budget),
    }
}

/// A check's "no" ends the line.
fn no(said: Option<No>) -> Result<(), No> {
    said.map_or(Ok(()), Err)
}

impl<'a> Line<'a> {
    fn of(table: &'a Value, cmd: &str, parsed: &[Parsed]) -> Result<Line<'a>, No> {
        let mut all_vars = assigned_vars(parsed);
        // A name set from `mktemp` (`T=$(mktemp -d)`) holds a temporary path, outside the project: a write
        // into it is an ordinary one. (The parse keeps no text of a substitution, so the line is read.)
        for name in mktemp_names(cmd) {
            if let Some(values) = all_vars.get_mut(&name) {
                for v in values
                    .iter_mut()
                    .filter(|v| v.contains("$(..)") || v.contains("`..`"))
                {
                    *v = "/tmp/bf-mktemp".to_string();
                }
            }
        }
        let vars = all_vars
            .iter()
            .filter_map(|(k, v)| v.last().map(|x| (k.clone(), x.clone())))
            .collect();
        let readings = var_readings(&all_vars);
        let feeds_names = feeds_names(cmd, parsed);
        if budget_spent() {
            return Err(No::Budget);
        }
        let sets_positional = parsed
            .iter()
            .filter(|q| {
                crate::shell::program_index(&q.words).is_some_and(|i| {
                    crate::shell::basename(&q.words[i]) == "set"
                        && q.words.get(i + 1).is_some_and(|a| a == "--")
                })
            })
            .map(|q| q.scope)
            .collect();
        Ok(Line {
            table,
            all_vars,
            vars,
            readings,
            feeds_names,
            brings_files: brings_files(cmd, parsed),
            sets_positional,
        })
    }
}

impl<'a> Command<'a> {
    /// The command of a program that is not the engine.
    fn of(p: &'a Parsed, here: &'a Here) -> Option<Command<'a>> {
        let at = crate::shell::program_index(&p.words)?;
        if crate::shell::is_engine(&p.words[at]) {
            return None;
        }
        Some(Command {
            p,
            at,
            prog: basename(&p.words[at]).to_string(),
            args: &p.words[at + 1..],
            here,
        })
    }
}

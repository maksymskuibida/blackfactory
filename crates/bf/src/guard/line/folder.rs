//! Where a command runs, followed along the line: `cd`, `pushd`, `popd`, the shells inside it and `env -C`. And the folders that
//! a program is told to run in or to look in.

use super::super::engine_folders::folder_of_env;
use super::super::places::in_state_or_base;
use super::super::programs::is_flag;
use super::super::refusals::No;
use super::super::targets::target_abs;
use super::super::variables::subst_vars;
use super::super::writers::folder_operands;
use super::{spent, Command, Line};
use crate::base::paths::{expand_home, resolve};
use crate::shell::Parsed;
use std::collections::HashMap;

/// The folder that one command runs in.
pub(super) struct Here {
    /// None is a folder the guard cannot know (after `cd -`, `popd`, `cd $(...)`): the command is judged as if
    /// it ran in the engine's folder, where a bare lock name and any write are refused.
    pub(super) start: Option<String>,
    /// The same with the engine's folder for one that is not known.
    pub(super) dir: String,
}

/// The folders of the shells of a line.
pub(super) struct Folders<'a> {
    cwd: &'a str,
    /// By the scope of a shell.
    dirs: HashMap<usize, Option<String>>,
    /// The last folder (`cd -`) and the folders `pushd` left (`popd`), as far as the line shows them.
    prev_dir: Option<String>,
    dir_stack: Vec<Option<String>>,
    /// The folder that `env -C` gives a shell, for the commands of its line, which follow it.
    lent: HashMap<usize, Option<String>>,
    /// The folder of the shell after the command that is judged now.
    after: Option<String>,
}

impl<'a> Folders<'a> {
    pub(super) fn at(cwd: &'a str) -> Folders<'a> {
        Folders {
            cwd,
            dirs: HashMap::from([(0, Some(cwd.to_string()))]),
            prev_dir: None,
            dir_stack: Vec::new(),
            lent: HashMap::new(),
            after: None,
        }
    }

    /// Where this command runs.
    pub(super) fn enter(&mut self, p: &Parsed, vars: &HashMap<String, String>) -> Result<Here, No> {
        let start: Option<String> = match (self.dirs.get(&p.scope), self.lent.get(&p.parent)) {
            (Some(d), _) => d.clone(),
            (None, Some(d)) => d.clone(),
            (None, None) => self
                .dirs
                .get(&p.parent)
                .cloned()
                .unwrap_or_else(|| Some(self.cwd.to_string())),
        };
        // `env` moves its own command and not the shell.
        self.after = start.clone();
        let program = crate::shell::program_index(&p.words);
        let by_env = program.and_then(|i| folder_of_env(&p.words, i, vars, &start));
        self.lent.remove(&p.scope);
        if let (Some(i), Some(dir)) = (program, &by_env) {
            // What stands in a substitution runs in the shell's own folder.
            let plain = !p.words.iter().any(|w| w.contains("$(") || w.contains('`'));
            if plain && crate::shell::is_shell(&p.words[i]) {
                self.lent.insert(p.scope, dir.clone());
            }
        }
        let start = by_env.unwrap_or(start);
        let dir = start.clone().unwrap_or_else(|| self.cwd.to_string());
        // A long chain of `cd` makes a long folder, and each later command works on it.
        spent(dir.len() / 16)?;
        Ok(Here { start, dir })
    }

    /// Follow a `cd`, a `pushd` or a `popd`.
    pub(super) fn follow(&mut self, c: &Command, vars: &HashMap<String, String>) {
        let prog = c.prog.as_str();
        if !matches!(prog, "cd" | "pushd" | "popd") {
            return;
        }
        let given = c
            .args
            .iter()
            .find(|a| !is_flag(a))
            // `cd $HOME` goes where `cd ~` goes.
            .map(|s| expand_home(&subst_vars(s, vars)));
        let none = if prog == "cd" { "~" } else { "" };
        let target_text = given.unwrap_or_else(|| none.to_string());
        let target = target_text.as_str();
        // The folder the line is in before this command, when the guard knows it.
        let here_now = c.here.start.clone();
        // `cd -` goes back to the last folder, `popd` to the one `pushd` left: the guard
        // follows both along the line, and does not know a folder it was not told of.
        let stack_move = prog == "popd"
            || (prog == "cd" && target == "-")
            || (prog == "pushd" && (target.is_empty() || target.starts_with(['+', '-'])));
        // The folder the line is in after this command: followed when the guard knows it, and
        // unknown (so judged as the engine's folder) when it does not (a variable, a
        // substitution, a stack it was not told of).
        self.after = if stack_move {
            if prog == "popd" && target.is_empty() {
                self.dir_stack.pop().flatten()
            } else if prog == "cd" {
                self.prev_dir.clone()
            } else {
                None
            }
        } else if target.contains(['$', '`'])
            || target.starts_with("~-")
            || target.starts_with("~+")
        {
            None
        } else {
            target_abs(target, &c.here.start)
        };
        // What `cd -` and `popd` go back to.
        if prog == "pushd" && !stack_move {
            self.dir_stack.push(here_now.clone());
        }
        self.prev_dir = here_now;
    }

    /// The command is judged: the next one of its shell runs where this one left it.
    pub(super) fn leave(&mut self, p: &Parsed) {
        self.dirs.insert(p.scope, self.after.take());
    }
}

/// A program told to run in, or to look in, another folder (`env -C`, `make -C`,
/// `git -C`, `tar -C`, `npm --prefix`, `cargo --manifest-path`, ...) is judged for that
/// folder as a `cd` is, from inside a working copy and from outside one alike.
pub(super) fn judge_operands(line: &Line, c: &Command) -> Result<(), No> {
    let mut folders = folder_operands(&c.prog, &c.p.words, c.at);
    // `export CARGO_TARGET_DIR=...` (or `declare -x`) on an earlier command of the line
    // is judged as the prefix and `env` forms are.
    if c.prog == "cargo" {
        if let Some(vals) = line.all_vars.get("CARGO_TARGET_DIR") {
            folders.extend(vals.iter().cloned());
        }
    }
    for d in folders {
        spent(1)?;
        let d = subst_vars(&d, &line.vars);
        // A folder under the temporary folder is a temporary one.
        let is_temporary = ["$TMPDIR", "${TMPDIR}", "$TMP/"]
            .iter()
            .any(|t| d.starts_with(t));
        if is_temporary || d.contains(['$', '`', '*', '?', '[', '{']) {
            continue;
        }
        if in_state_or_base(line.table, &resolve(&d, &c.here.dir)) {
            return Err(No::StateFolder);
        }
    }
    Ok(())
}

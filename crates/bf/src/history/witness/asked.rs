//! The branches of the remote that are asked about a log, and the versions of a file that their history names.

use super::{recorded_branch, state_ref, How};
use crate::events::Place;
use crate::log::lines::lines;
use crate::project::factory;
use crate::project::factory::{any_remote, Factory};
use crate::refusal::R;
use crate::store::Project;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// The branches of the remote whose history is asked about a log.
pub(super) struct Asked {
    /// The state branch, when the clone holds it.
    pub(super) state: Option<String>,
    /// The branches where commits wait for a sync of this state branch, and all others. Both are empty once a sealed
    /// line names the state branch, and on a machine that has its state.
    waiting: Vec<String>,
    others: Vec<String>,
}

impl Asked {
    pub(super) fn of(f: &Factory) -> R<Asked> {
        // A machine that has its state took its state branch from its own work, not from what was pushed.
        let works = !crate::store::machine::is_due(f.p);
        Asked::by(f, works && state_ref(f)?.is_some())
    }

    /// `state_alone` leaves out all but the state branch.
    fn by(f: &Factory, state_alone: bool) -> R<Asked> {
        let state = state_ref(f)?;
        let mut asked = Asked {
            state,
            waiting: Vec::new(),
            others: Vec::new(),
        };
        if state_alone || recorded_branch(f.p)?.is_some() {
            return Ok(asked);
        }
        // Nothing says which branch is the right one, so each that the clone holds is asked.
        let branch = match f.state_branch() {
            Some(b) => Some(b),
            None => f.current_branch()?,
        };
        let waiting = branch.map(|b| format!("/{}/{b}/", factory::WAITING_FOLDER));
        let format = "--format=%(refname) %(symref)";
        for line in f.must(&["for-each-ref", format, "refs/remotes/"])?.lines() {
            let (name, other) = line.split_once(' ').unwrap_or((line, ""));
            if !other.is_empty() || asked.state.as_deref() == Some(name) {
                continue;
            }
            match waiting.as_ref().is_some_and(|w| name.contains(w.as_str())) {
                true => asked.waiting.push(name.to_string()),
                false => asked.others.push(name.to_string()),
            }
        }
        Ok(asked)
    }

    /// Those that hold what is there to stay.
    pub(super) fn settled(&self) -> Vec<String> {
        self.state.iter().chain(&self.others).cloned().collect()
    }

    pub(super) fn all(&self) -> Vec<String> {
        let mut all = self.settled();
        all.extend(self.waiting.iter().cloned());
        all
    }

    /// How a version of this commit is not the log here, once it is known where the commit lies.
    pub(super) fn how(&self, f: &Factory, commit: &str, how: How) -> R<How> {
        let lies_in = |of: &String| -> R<bool> {
            Ok(f.git(&["merge-base", "--is-ancestor", commit, of])?.ok)
        };
        if how != How::Cut && lies_in(&"HEAD".to_string())? {
            return Ok(How::Beside);
        }
        if let Some(true) = self.state.as_ref().map(lies_in).transpose()? {
            return Ok(how);
        }
        for of in &self.waiting {
            // The sync takes those in.
            if lies_in(of)? {
                return Ok(How::Apart);
            }
        }
        // No sync brings anything from another branch.
        Ok(match how {
            How::Cut => How::Cut,
            _ => How::Beside,
        })
    }
}

/// Whether git takes this as the name of a branch. Outside a repository nothing can tell, and nothing uses it.
pub fn is_branch_name(p: &Project, name: &str) -> bool {
    let f = Factory::open(p).ok().flatten();
    f.is_none_or(|f| factory::is_branch_name(&f, name))
}

/// The name of the remote, for a command that is printed.
pub fn remote_name(p: &Project) -> String {
    let find = || {
        Factory::open(p)
            .ok()
            .flatten()
            .and_then(|f| any_remote(&f).ok()?)
    };
    find().unwrap_or_else(|| "origin".to_string())
}

/// The name of the remote that holds a branch, for a command that pushes: left open when nothing says which it is.
pub fn remote_to_push(p: &Project, branch: &str) -> R<String> {
    let known = match Factory::open(p)? {
        Some(f) => factory::pushed_to(&f, branch)?,
        None => None,
    };
    Ok(known.unwrap_or_else(|| crate::strings::t("rebuild.command.open_remote", &[])))
}

/// Whether the clone holds a branch of the remote that can be asked about the logs.
pub fn any_to_ask(p: &Project) -> R<bool> {
    let Some(f) = Factory::open(p)? else {
        return Ok(false);
    };
    Ok(!Asked::of(&f)?.all().is_empty())
}

/// The commits of the branches that are asked, as far as their lines of the log of `place` were here. A fetch may have
/// brought commits that nobody took in: for such a branch it is the newest commit that the last commit here holds too.
/// When the log begins with all that the branch holds of it, its lines are here all the same.
///
/// A branch that no sync brings in is named as it stands when `was_told`: the "no" to this log named the lines that such
/// branches hold and that the human gives up. Not while the state branch has lines that were not here, because the other one may hold those too.
pub fn commits_known(p: &Project, place: Place, was_told: bool) -> Vec<String> {
    let find = || -> R<Vec<String>> {
        let Some(f) = Factory::open(p)? else {
            return Ok(Vec::new());
        };
        let name = from_top(&f, &place.log_path(p));
        let text = fs::read(place.log_path(p)).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        let here = lines(Some(&text));
        let mut out: Vec<String> = Vec::new();
        // A new machine may ask all of them later, so each is looked at.
        let asked = Asked::by(&f, false)?;
        let mut all_is_known = true;
        for of in asked.all() {
            let Some(there) = f.commit_of(&of)? else {
                continue;
            };
            let held = match &name {
                Some(name) => f.blob(&there, name)?,
                None => None,
            };
            let held = lines(held.as_deref());
            let known = match !held.is_empty() && here.starts_with(&held) {
                true => Some(there.clone()),
                false => {
                    let both = f.git(&["merge-base", "HEAD", &there])?;
                    both.ok.then_some(both.stdout)
                }
            };
            let is_whole = known.as_ref() == Some(&there);
            if asked.state.as_ref() == Some(&of) {
                all_is_known = is_whole;
            }
            let known = match was_told && all_is_known && asked.others.contains(&of) {
                true => Some(there),
                false => known,
            };
            out.extend(known.filter(|c| !c.is_empty() && !out.contains(c)));
        }
        Ok(out)
    };
    find().unwrap_or_default()
}

/// The path of a file from the top of the factory's repository.
pub(super) fn from_top(f: &Factory, path: &Path) -> Option<String> {
    let below = path.strip_prefix(&f.p.root).ok()?;
    Some(format!("{}{}", f.prefix, below.to_string_lossy()))
}

/// The id of the content that a line of `git log --raw` gives a path, `<mode> <mode> <old id> <new id> <what>`. None when
/// the path was deleted, and when what stands there is no file: a submodule or a link is no version of a log.
fn file_in(raw: &str) -> Option<&str> {
    let mut parts = raw.split_whitespace().skip(1);
    let (mode, id) = (parts.next()?, parts.nth(1)?);
    mode.starts_with("100").then_some(id)
}

/// The versions of a file, newest first and each once, as (commit, the id of its content).
type Versions = Vec<(String, String)>;

/// Every version of a file in the history, newest first and each once, as (commit, the id of its content). What is
/// reachable from the commits `but` is left out.
pub(super) fn versions(
    f: &Factory,
    of: &[String],
    path: &str,
    but: &[String],
) -> R<Vec<(String, String)>> {
    let but: Vec<String> = but.iter().map(|c| format!("^{c}")).collect();
    let mut args = vec![
        "--literal-pathspecs",
        "log",
        "--format=commit %H",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "--full-history",
        "-m",
    ];
    if of.is_empty() {
        return Ok(Vec::new());
    }
    args.extend(of.iter().map(String::as_str));
    args.extend(but.iter().map(String::as_str));
    args.extend(["--", path]);
    let mut out: Vec<(String, String)> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut commit = "";
    let text = f.must(&args)?;
    for line in text.lines() {
        if let Some(c) = line.strip_prefix("commit ") {
            commit = c;
        } else if let Some(raw) = line.strip_prefix(':') {
            if let Some(id) = file_in(raw).filter(|id| seen.insert(*id)) {
                out.push((commit.to_string(), id.to_string()));
            }
        }
    }
    Ok(out)
}

/// Every path below a folder that was the log of an intent in some commit, with its versions.
pub(super) fn logs_in_history(
    f: &Factory,
    of: &[String],
    below: &str,
) -> R<BTreeMap<String, Versions>> {
    if of.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut args = vec![
        "--literal-pathspecs",
        "log",
        "-z",
        "--format=commit %H",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "--full-history",
        "-m",
    ];
    args.extend(of.iter().map(String::as_str));
    args.extend(["--", below]);
    let mut out: BTreeMap<String, Versions> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut commit = String::new();
    let parts = f.list(&args)?;
    let mut parts = parts.iter().map(|part| part.trim_start_matches('\n'));
    while let Some(part) = parts.next() {
        if let Some(c) = part.strip_prefix("commit ") {
            commit = c.to_string();
        } else if let Some(raw) = part.strip_prefix(':') {
            let path = parts.next().unwrap_or("");
            let id = file_in(raw).filter(|_| path.ends_with("log/events.jsonl"));
            if let Some(id) = id.filter(|id| seen.insert((path.to_string(), id.to_string()))) {
                let all = out.entry(path.to_string()).or_default();
                all.push((commit.clone(), id.to_string()));
            }
        }
    }
    Ok(out)
}

/// The versions of a file that a clone without old contents lacks, by the id of their content.
pub(super) fn lacking(f: &Factory, of: &[String], path: &str) -> R<BTreeSet<String>> {
    let mut args = vec!["rev-list", "--objects", "--missing=print"];
    args.extend(of.iter().map(String::as_str));
    args.extend(["--", path]);
    let text = f.must(&args)?;
    let ids = text.lines().filter_map(|l| l.strip_prefix('?'));
    Ok(ids.map(str::to_string).collect())
}

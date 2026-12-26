//! The waiting branch: where the commits of a machine go that may not push to the state branch. Only that machine
//! writes it. The next sync on a machine with the project's key takes it in and deletes it, where the remote lets it.

use super::{Factory, Upstream};
use crate::events::{event_hash, WAITING_TAKEN};
use crate::refusal::R;
use crate::store::{layout, Project};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub use crate::project::factory::WAITING_FOLDER as FOLDER;

/// A waiting branch as the last fetch left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// `bf-waiting/<state branch>/<machine>`.
    pub name: String,
    pub commit: String,
}

impl Branch {
    pub fn on_remote(&self) -> String {
        format!("refs/heads/{}", self.name)
    }
}

/// The state branch by its name on the remote.
fn state(up: &Upstream) -> &str {
    up.merge.strip_prefix("refs/heads/").unwrap_or(&up.merge)
}

/// The waiting branch of this machine.
pub fn own_name(p: &Project, up: &Upstream) -> R<String> {
    let machine = crate::facts::own_lines::machine(p)?;
    Ok([FOLDER, state(up), &machine].join("/"))
}

/// What the remote is asked for besides the state branch.
pub fn pattern(up: &Upstream) -> String {
    format!("refs/heads/{FOLDER}/{}/*", state(up))
}

fn tracking_folder(up: &Upstream) -> String {
    format!("refs/remotes/{}/{FOLDER}/{}/", up.remote, state(up))
}

pub fn tracking(up: &Upstream, name: &str) -> String {
    format!("refs/remotes/{}/{name}", up.remote)
}

/// The refspec of a fetch that brings the waiting branches as they are now.
pub fn refspec(up: &Upstream) -> String {
    format!("+{}:{}*", pattern(up), tracking_folder(up))
}

/// The waiting branches as of the last fetch, the oldest first.
pub fn known(f: &Factory, up: &Upstream) -> R<Vec<Branch>> {
    let prefix = format!("refs/remotes/{}/", up.remote);
    let rows = f.must(&[
        "for-each-ref",
        "--sort=committerdate",
        "--format=%(objectname) %(refname)",
        &tracking_folder(up),
    ])?;
    Ok(rows
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter_map(|(commit, name)| {
            Some(Branch {
                name: name.strip_prefix(&prefix)?.to_string(),
                commit: commit.to_string(),
            })
        })
        .collect())
}

/// The waiting branches of the last fetch that still bring something: `tip`, a commit of the state branch, neither holds
/// their commit nor says that a sync took it in. A host may refuse to delete a branch, and then it stands there with
/// nothing new.
pub fn still(f: &Factory, up: &Upstream, tip: &str) -> R<Vec<Branch>> {
    let all = known(f, up)?;
    if all.is_empty() {
        return Ok(all);
    }
    let taken = taken_at(f, tip)?;
    let mut out = Vec::new();
    for branch in all {
        if !taken.contains(&branch.commit) && !f.holds(tip, &branch.commit)? {
            out.push(branch);
        }
    }
    Ok(out)
}

/// The same as of the last fetch, also of the state branch. All of them when that is not known.
pub fn still_known(f: &Factory, up: &Upstream) -> R<Vec<Branch>> {
    match f.commit_of(&up.tracking)? {
        Some(tip) => still(f, up, &tip),
        None => known(f, up),
    }
}

/// Whether this machine's waiting branch holds the commit `head`, as of the last push or fetch.
pub fn holds(f: &Factory, up: &Upstream, head: &str) -> R<bool> {
    let name = own_name(f.p, up)?;
    Ok(f.commit_of(&tracking(up, &name))?.as_deref() == Some(head))
}

/// The names of the waiting branches a reader knows of, for its checklist. A machine with the key takes them in, so
/// it is told nothing. What cannot be found out is none.
pub fn for_checklist(p: &Project) -> Vec<String> {
    let find = || -> R<Vec<String>> {
        let Some(f) = Factory::open(p)? else {
            return Ok(Vec::new());
        };
        let Some(branch) = f.state_branch() else {
            return Ok(Vec::new());
        };
        let Some(up) = f.upstream(&branch)? else {
            return Ok(Vec::new());
        };
        Ok(still_known(&f, &up)?.into_iter().map(|b| b.name).collect())
    };
    match crate::reader::is_reader(p) {
        true => find().unwrap_or_default(),
        false => Vec::new(),
    }
}

/// The path of the workspace log in the repository.
pub fn workspace_path(f: &Factory) -> String {
    let log = layout::workspace_log(&f.p.root);
    let rel = log.strip_prefix(&f.p.root).unwrap_or(&log);
    format!("{}{}", f.prefix, rel.to_string_lossy())
}

/// The commits of waiting branches that the workspace log of a commit says were taken in. A machine without the key
/// cannot check that line, so it takes none for true.
pub fn taken_at(f: &Factory, commit: &str) -> R<Vec<String>> {
    let Some(key) = f.p.read_key() else {
        return Ok(Vec::new());
    };
    let log = f.blob(commit, &workspace_path(f))?;
    Ok(taken_in(&key, &log.unwrap_or_default()))
}

/// The commits of waiting branches that a workspace log says were taken in, the newest first. Only a line that the key
/// sealed counts, so nobody without it can say that a branch was taken.
fn taken_in(key: &str, workspace_log: &str) -> Vec<String> {
    workspace_log
        .lines()
        .rev()
        .filter(|l| l.contains(WAITING_TAKEN))
        .filter_map(|l| serde_json::from_str::<Map<String, Value>>(l).ok())
        .filter(|e| {
            let text = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or("");
            text("kind") == WAITING_TAKEN && text("h") == event_hash(key, text("prev"), e)
        })
        .filter_map(|e| e.get("commit")?.as_str().map(str::to_string))
        .filter(|c| c.len() >= 40 && c.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect()
}

/// The commits that `ls-remote` prints, by the name of the ref.
pub fn refs(listing: &str) -> BTreeMap<String, String> {
    listing
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(commit, name)| (name.trim().to_string(), commit.trim().to_string()))
        .collect()
}

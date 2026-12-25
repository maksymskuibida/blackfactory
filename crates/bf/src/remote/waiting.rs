//! The waiting branch: where the commits of a machine go that may not push to the state branch. Only that machine
//! writes it. The next sync on a machine with the project's key takes it in and deletes it.

use super::{Factory, Upstream};
use crate::events::{event_hash, WAITING_TAKEN};
use crate::refusal::R;
use crate::store::Project;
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
        Ok(known(&f, &up)?.into_iter().map(|b| b.name).collect())
    };
    match crate::reader::is_reader(p) {
        true => find().unwrap_or_default(),
        false => Vec::new(),
    }
}

/// The commits of waiting branches that a workspace log says were taken in, the newest first. Only a line that the key
/// sealed counts, so nobody without it can say that a branch was taken.
pub fn taken_in(key: &str, workspace_log: &str) -> Vec<String> {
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

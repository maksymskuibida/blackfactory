//! The workspace log (component: events workspace, D-49): the place of the events that belong to no
//! intent. Its file is `factory/spaces/log/events.jsonl`, its head lies in the state folder, and it is
//! sealed with the one key of the workspace. A project of an old kind gets this log only when its
//! first event of the workspace is written. Replaying it gives the state of the spaces, the accepted
//! hashes of their files, the change that waits and the writes put back, with no read of the log of
//! any intent (D-65).

use crate::refusal::R;
use crate::store::Project;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The count of events in the workspace log, which a human turn stores to tell what came before it
/// (D-52). A workspace with no log yet has a count of zero.
pub fn workspace_count(p: &Project) -> R<u64> {
    Ok(super::load_workspace_log(p)?.events.len() as u64)
}

/// One space as the workspace log last left it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceSt {
    pub archived: bool,
}

/// One intent as the workspace log last left it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentSt {
    pub archived: bool,
}

/// A change of a space's files that waits to be accepted or dropped: its number and its paths.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingChange {
    pub change: String,
    pub paths: Vec<String>,
    /// The recorded time the change was listed.
    pub at: String,
}

/// A note of code knowledge as the workspace log last left it, for one space and repository.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSt {
    /// Whether a note was taken.
    pub taken: bool,
    /// The commit the engine read for the note taken, and the hash of its file as taken.
    pub commit: String,
    pub hash: String,
    pub at: String,
    /// The human asked for a rewrite since the note was taken.
    pub marked: bool,
    /// The write that is in flight, if any.
    pub asked: Option<AskedSt>,
}

/// A write of a note that was asked for and not yet taken.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedSt {
    pub intent: String,
    pub commit: String,
    pub copy: String,
    pub at: String,
}

/// The state the workspace log replays into.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceState {
    pub spaces: BTreeMap<String, SpaceSt>,
    /// Keyed by space and intent.
    pub intents: BTreeMap<(String, String), IntentSt>,
    /// The accepted hash of each file of a space: space, then path.
    pub accepted: BTreeMap<String, BTreeMap<String, String>>,
    /// The accepted size in bytes of each file of a space, where the event that wrote it gave it.
    pub accepted_sizes: BTreeMap<String, BTreeMap<String, u64>>,
    /// The change of a space that waits, if any.
    pub waiting: BTreeMap<String, WaitingChange>,
    /// The notes of code knowledge, by space and repository.
    pub notes: BTreeMap<(String, String), NoteSt>,
    /// The writes put back, as space and path, in the order they happened.
    pub put_back: Vec<(String, String)>,
    pub chain_ok: bool,
    pub chain_error: Option<String>,
    pub head_error: Option<String>,
    pub count: u64,
}

fn text(ev: &serde_json::Value, key: &str) -> String {
    ev[key].as_str().unwrap_or("").to_string()
}

fn paths_of(ev: &serde_json::Value) -> Vec<String> {
    paths_in(ev, "paths")
}

/// The files an event wrote into a space: their hashes and sizes, and the paths it removed.
fn accept_files(st: &mut WorkspaceState, space: &str, ev: &serde_json::Value) {
    if let Some(h) = ev["hashes"].as_object() {
        let files = st.accepted.entry(space.to_string()).or_default();
        for (path, hash) in h {
            if let Some(h) = hash.as_str() {
                files.insert(path.clone(), h.to_string());
            }
        }
    }
    if let Some(h) = ev["sizes"].as_object() {
        let files = st.accepted_sizes.entry(space.to_string()).or_default();
        for (path, n) in h {
            if let Some(n) = n.as_u64() {
                files.insert(path.clone(), n);
            }
        }
    }
    for gone in paths_in(ev, "removed") {
        if let Some(f) = st.accepted.get_mut(space) {
            f.remove(&gone);
        }
        if let Some(f) = st.accepted_sizes.get_mut(space) {
            f.remove(&gone);
        }
    }
}

fn paths_in(ev: &serde_json::Value, key: &str) -> Vec<String> {
    ev[key]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// Replay the workspace log into the state of the spaces. It reads the workspace log only.
/// A replay remembered from an earlier command is used when the log still begins with the very bytes
/// it was made from: only the lines after them are checked and replayed (T-15).
pub fn replay_workspace(p: &Project) -> R<WorkspaceState> {
    super::memo::replay_workspace(p)
}

/// The state of the spaces from a workspace log already loaded, so one read serves several uses.
pub fn replay_log(log: &super::Log) -> WorkspaceState {
    let mut st = WorkspaceState {
        chain_ok: log.chain_ok,
        chain_error: log.chain_error.clone(),
        head_error: log.head_error.clone(),
        count: log.events.len() as u64,
        ..Default::default()
    };
    for ev in &log.events {
        apply(&mut st, ev);
    }
    st
}

/// One event of the workspace log replayed onto the state before it.
pub(crate) fn apply(st: &mut WorkspaceState, ev: &serde_json::Value) {
    let kind = ev["kind"].as_str().unwrap_or("");
    let space = text(ev, "space");
    let intent = text(ev, "intent");
    match kind {
        "space.created" => {
            st.spaces.entry(space.clone()).or_default();
            accept_files(st, &space, ev);
        }
        // A rule's block written or removed by the engine moves its layer file's accepted hash.
        "rule.accepted" | "rule.retired" => accept_files(st, &space, ev),
        "space.archived" => {
            st.spaces.entry(space).or_default().archived = true;
        }
        "space.unarchived" => {
            st.spaces.entry(space).or_default().archived = false;
        }
        "intent.created" => {
            st.intents.entry((space, intent)).or_default();
        }
        "intent.archived" => {
            st.intents.entry((space, intent)).or_default().archived = true;
        }
        "intent.unarchived" => {
            st.intents.entry((space, intent)).or_default().archived = false;
        }
        "space.edit.listed" => {
            st.waiting.insert(
                space,
                WaitingChange {
                    change: text(ev, "change"),
                    paths: paths_of(ev),
                    at: text(ev, "at"),
                },
            );
        }
        "space.edit.accepted" => {
            accept_files(st, &space, ev);
            st.waiting.remove(&space);
        }
        "space.edit.dropped" => {
            st.waiting.remove(&space);
        }
        "knowledge.asked" => {
            let n = st.notes.entry((space, text(ev, "repo"))).or_default();
            n.asked = Some(AskedSt {
                intent,
                commit: text(ev, "commit"),
                copy: text(ev, "copy"),
                at: text(ev, "at"),
            });
        }
        "knowledge.refreshed" => {
            st.notes
                .entry((space, text(ev, "repo")))
                .or_default()
                .marked = true;
        }
        "knowledge.put" => {
            accept_files(st, &space, ev);
            let n = st.notes.entry((space, text(ev, "repo"))).or_default();
            n.taken = true;
            n.commit = text(ev, "commit");
            n.hash = text(ev, "hash");
            n.at = text(ev, "at");
            n.marked = false;
            n.asked = None;
        }
        "space.edit.put_back" => {
            st.put_back.push((space, text(ev, "path")));
        }
        _ => {}
    }
}

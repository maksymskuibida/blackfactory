//! What the heads of the logs say. A head is one small file for each log, kept in the state folder outside the project.
//! How a head is written, and the locks of a log, stand in `project::head`.

use super::Project;
use serde_json::Value;
use std::fs;

/// The word that the sealed content of every event of the workspace log holds in place of a space
/// and an intent.
pub const WORKSPACE_WORD: &str = "workspace";

/// The key inside a sealed event that names the place it belongs to (TH-9).
pub const PLACE_KEY: &str = "_in";

/// A log of the workspace: the log of the intent in hand, or the workspace log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Intent,
    Workspace,
}

impl From<Place> for crate::loadstats::Side {
    fn from(place: Place) -> Self {
        match place {
            Place::Intent => Self::Intent,
            Place::Workspace => Self::Workspace,
        }
    }
}

impl Place {
    pub fn log_path(self, p: &Project) -> std::path::PathBuf {
        match self {
            Place::Intent => p.log_path(),
            Place::Workspace => p.workspace_log_path(),
        }
    }

    pub fn head_path(self, p: &Project) -> std::path::PathBuf {
        match self {
            Place::Intent => p.head_path(),
            Place::Workspace => p.workspace_head_path(),
        }
    }

    /// The name that every line sealed for this place holds, or `None` for the flat first intent of
    /// an old project, whose lines hold no name and keep verifying (TH-9, R-9).
    pub fn seal_name(self, p: &Project) -> Option<String> {
        match self {
            Place::Workspace => Some(WORKSPACE_WORD.to_string()),
            Place::Intent if p.layout.is_flat() => None,
            Place::Intent => Some(format!("{}/{}", p.space(), p.intent())),
        }
    }

    /// The text of the place for a message: the intent or the workspace.
    pub fn show(self, p: &Project) -> String {
        match self {
            Place::Workspace => WORKSPACE_WORD.to_string(),
            Place::Intent => format!("{}/{}", p.space(), p.intent()),
        }
    }
}

/// The log's head, kept outside the project: how many events there are and the hash of the last.
/// A log that is shorter than the head, or whose event at that place differs, was rolled back.
#[derive(Clone, Debug, Default)]
pub struct Head {
    pub count: u64,
    pub last_hash: String,
    /// Per code repository: the main branch watched and the commit the engine last put there or the
    /// human accepted. (A project with one repository at `.` has one entry.)
    pub repos: std::collections::BTreeMap<String, RepoHead>,
    /// SHA-256 of the policy the human accepted, and when (seconds since the epoch).
    pub policy_hash: Option<String>,
    pub policy_at: Option<u64>,
    /// The sequence and hash of the last event that may change the guard table (D-232). A head with
    /// none counts its count as the sequence.
    pub input_seq: Option<u64>,
    pub input_hash: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct RepoHead {
    /// The branch watched. It is kept here, outside the project, so an edit of `factory/config.toml` or
    /// `factory/workspace.toml` cannot move the watch; `bf head accept` takes the file's value.
    pub branch: Option<String>,
    pub commit: Option<String>,
    /// The intent (`space/intent`) whose merge or sync put the commit there; none when the project's
    /// start or the human's acceptance did (D-55).
    pub by: Option<String>,
}

/// The head of the intent in hand.
pub fn read_head(p: &Project) -> Option<Head> {
    read_head_at(p, Place::Intent)
}

/// The count and last hash a head file's text holds: what a check of the log compares with. `None` for
/// a text that is no head, as `read_head_at` gives none for it.
pub(crate) fn mark_of(text: &str) -> Option<(u64, String)> {
    let v: Value = serde_json::from_str(text).ok()?;
    Some((v["count"].as_u64()?, v["last_hash"].as_str()?.to_string()))
}

pub fn read_head_at(p: &Project, place: Place) -> Option<Head> {
    let v: Value = serde_json::from_str(&fs::read_to_string(place.head_path(p)).ok()?).ok()?;
    Some(Head {
        count: v["count"].as_u64()?,
        last_hash: v["last_hash"].as_str()?.to_string(),
        repos: {
            let mut m = std::collections::BTreeMap::new();
            if let Some(o) = v["repos"].as_object() {
                for (k, r) in o {
                    m.insert(
                        k.clone(),
                        RepoHead {
                            branch: r["branch"].as_str().map(|s| s.to_string()),
                            commit: r["commit"].as_str().map(|s| s.to_string()),
                            by: None,
                        },
                    );
                }
            } else if v["main_commit"].is_string() || v["main_branch"].is_string() {
                // The older shape: one repository.
                m.insert(
                    crate::store::CLASSIC_REPO.to_string(),
                    RepoHead {
                        branch: v["main_branch"].as_str().map(|s| s.to_string()),
                        commit: v["main_commit"].as_str().map(|s| s.to_string()),
                        by: None,
                    },
                );
            }
            // The note of the workspace comes before the copy an intent's head keeps (D-55).
            if place == Place::Intent {
                for (k, r) in read_note(p) {
                    let e: &mut RepoHead = m.entry(k).or_default();
                    if r.branch.is_some() {
                        e.branch = r.branch;
                    }
                    if r.commit.is_some() {
                        e.commit = r.commit;
                        e.by = r.by;
                    }
                }
            }
            m
        },
        policy_hash: v["policy_hash"].as_str().map(|s| s.to_string()),
        policy_at: v["policy_at"].as_u64(),
        input_seq: v["input_seq"].as_u64(),
        input_hash: v["input_hash"].as_str().map(|s| s.to_string()),
    })
}

/// The note of where each repository's main branch stands, one for the workspace (D-55). A note that
/// was never written reads as empty, and the copy in an intent's head is used instead.
pub fn read_note(p: &Project) -> std::collections::BTreeMap<String, RepoHead> {
    let mut m = std::collections::BTreeMap::new();
    let Some(v) = fs::read_to_string(p.main_note_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return m;
    };
    if let Some(o) = v["repos"].as_object() {
        for (k, r) in o {
            m.insert(
                k.clone(),
                RepoHead {
                    branch: r["branch"].as_str().map(|s| s.to_string()),
                    commit: r["commit"].as_str().map(|s| s.to_string()),
                    by: r["by"].as_str().map(|s| s.to_string()),
                },
            );
        }
    }
    m
}

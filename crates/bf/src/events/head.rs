//! The heads of the logs (component: events head, D-49): one head for each log, kept in the state
//! folder outside the project, with the log's count and last hash. A log that is shorter than its
//! head, or whose event at that place differs, was rolled back. An intent's head is written when
//! the intent is created, with a count of zero.

use crate::refusal::R;
use crate::store::Project;
use crate::util;
use serde_json::{json, Value};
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

    /// Hold the lock of this log: the intent's log lock, or the workspace lock.
    pub fn lock(self, p: &Project) -> R<crate::lock::EngineLock> {
        match self {
            Place::Intent => {
                crate::lock::intent_log(p, &crate::strings::t("lock.step.write_run_log", &[]))
            }
            Place::Workspace => {
                crate::lock::workspace(p, &crate::strings::t("lock.step.write_workspace_log", &[]))
            }
        }
    }

    /// A shared hold of this log's lock for a read.
    pub fn lock_shared(self, p: &Project) -> R<crate::lock::EngineLock> {
        match self {
            Place::Intent => {
                crate::lock::intent_log_shared(p, &crate::strings::t("lock.step.read_run_log", &[]))
            }
            Place::Workspace => crate::lock::workspace_shared(
                p,
                &crate::strings::t("lock.step.read_workspace_log", &[]),
            ),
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
}

#[derive(Clone, Debug, Default)]
pub struct RepoHead {
    /// The branch watched. It is kept here, outside the project, so an edit of `factory/config.toml` or
    /// `factory/workspace.toml` cannot move the watch; `bf head accept` takes the file's value.
    pub branch: Option<String>,
    pub commit: Option<String>,
}

impl Head {
    pub fn commit_of(&self, repo: &str) -> Option<String> {
        self.repos.get(repo).and_then(|r| r.commit.clone())
    }
    pub fn set_commit(&mut self, repo: &str, commit: Option<String>) {
        self.repos.entry(repo.to_string()).or_default().commit = commit;
    }
}

/// The head of the intent in hand.
pub fn read_head(p: &Project) -> Option<Head> {
    read_head_at(p, Place::Intent)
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
                    },
                );
            }
            m
        },
        policy_hash: v["policy_hash"].as_str().map(|s| s.to_string()),
        policy_at: v["policy_at"].as_u64(),
    })
}

pub fn write_head(p: &Project, h: &Head) -> R<()> {
    write_head_at(p, Place::Intent, h)
}

pub fn write_head_at(p: &Project, place: Place, h: &Head) -> R<()> {
    let repos: serde_json::Map<String, Value> = h
        .repos
        .iter()
        .map(|(k, r)| (k.clone(), json!({"branch": r.branch, "commit": r.commit})))
        .collect();
    let v = json!({"count": h.count, "last_hash": h.last_hash, "repos": repos,
        "policy_hash": h.policy_hash, "policy_at": h.policy_at});
    if let Some(dir) = place.head_path(p).parent() {
        fs::create_dir_all(dir)?;
    }
    util::atomic_write(&place.head_path(p), serde_json::to_string(&v)?.as_bytes())?;
    Ok(())
}

/// Write the head of an intent at its creation, with a count of zero, under the locks of the event
/// that creates it. A head that is already there is left as it is.
pub fn create_head(p: &Project) -> R<()> {
    let _lock = Place::Intent.lock(p)?;
    if read_head(p).is_none() {
        // The count is zero. The policy the human accepted and the watched main branches are the
        // workspace's, so they are carried over from the flat first intent's head when one exists.
        let mut h = Head::default();
        if p.layout.flat_exists && !p.layout.is_flat() {
            if let Ok(flat) = p.clone().with_intent(
                crate::store::layout::DEFAULT_SPACE,
                crate::store::layout::FIRST_INTENT,
            ) {
                if let Some(f) = read_head(&flat) {
                    h.repos = f.repos;
                    h.policy_hash = f.policy_hash;
                    h.policy_at = f.policy_at;
                }
            }
        }
        write_head(p, &h)?;
    }
    Ok(())
}

/// Record where repositories' main branches stand in the head, under each repository's lock (the
/// note of the main branch, D-55) and then the log's lock, so an append at the same moment cannot
/// write an old value back. Each pair is a repository name and a commit.
pub fn set_commits(p: &Project, commits: &[(String, String)]) -> R<()> {
    let mut names: Vec<&str> = commits.iter().map(|(r, _)| r.as_str()).collect();
    names.sort();
    names.dedup();
    let mut locks = Vec::new();
    for n in names {
        locks.push(crate::lock::repo(
            p,
            n,
            &crate::strings::t("lock.step.note_main_branch", &[]),
        )?);
    }
    update_head(p, |h| {
        for (repo, commit) in commits {
            h.set_commit(repo, Some(commit.clone()));
        }
        true
    })
}

/// Change the head under the log's lock: read it, let `f` change it, and write it back when `f`
/// answers true. Any head change that is not an append goes through here, so an append at the same
/// moment cannot put an old value back.
pub fn update_head(p: &Project, f: impl FnOnce(&mut Head) -> bool) -> R<()> {
    let _lock = Place::Intent.lock(p)?;
    let mut h = read_head(p).unwrap_or_default();
    if f(&mut h) {
        write_head(p, &h)
    } else {
        Ok(())
    }
}

/// Upgrade path for `bf init` on an existing project: write the head if the state folder has none yet
/// and the log verifies under the current key.
pub fn ensure_head(p: &Project) -> R<()> {
    if read_head(p).is_some() {
        return Ok(());
    }
    let log = super::load_log(p)?;
    if log.chain_ok {
        write_head(
            p,
            &Head {
                count: log.events.len() as u64,
                last_hash: log.last_hash,
                ..Default::default()
            },
        )?;
    }
    Ok(())
}

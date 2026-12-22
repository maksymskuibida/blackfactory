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
                crate::lock::raw::intent_log(p, &crate::strings::t("lock.step.write_run_log", &[]))
            }
            Place::Workspace => crate::lock::raw::workspace(
                p,
                &crate::strings::t("lock.step.write_workspace_log", &[]),
            ),
        }
    }

    /// A shared hold of this log's lock for a read.
    pub fn lock_shared(self, p: &Project) -> R<crate::lock::EngineLock> {
        match self {
            Place::Intent => crate::lock::raw::intent_log_shared(
                p,
                &crate::strings::t("lock.step.read_run_log", &[]),
            ),
            Place::Workspace => crate::lock::raw::workspace_shared(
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

pub fn write_head(p: &Project, h: &Head) -> R<()> {
    write_head_at(p, Place::Intent, h)
}

pub fn write_head_at(p: &Project, place: Place, h: &Head) -> R<()> {
    let repos: serde_json::Map<String, Value> = h
        .repos
        .iter()
        .map(|(k, r)| (k.clone(), json!({"branch": r.branch, "commit": r.commit})))
        .collect();
    let mut v = json!({"count": h.count, "last_hash": h.last_hash, "repos": repos,
        "policy_hash": h.policy_hash, "policy_at": h.policy_at});
    if let Some(n) = h.input_seq {
        v["input_seq"] = json!(n);
    }
    if let Some(x) = &h.input_hash {
        v["input_hash"] = json!(x);
    }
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
        locks.push(crate::lock::raw::repo(
            p,
            n,
            &crate::strings::t("lock.step.note_main_branch", &[]),
        )?);
    }
    let by = p
        .layout
        .has_intent()
        .then(|| format!("{}/{}", p.space(), p.intent()));
    update_head_by(p, by, |h| {
        for (repo, commit) in commits {
            // The note never goes back: a commit read before the lock was taken may be older than
            // what another intent's merge wrote meanwhile, and that one stays (D-55).
            let older = h.commit_of(repo).is_some_and(|cur| {
                cur != *commit
                    && p.repos
                        .iter()
                        .find(|r| &r.name == repo)
                        .is_some_and(|r| crate::gitx::is_ancestor(&r.path, commit, &cur))
            });
            if !older {
                h.set_commit(repo, Some(commit.clone()));
            }
        }
        true
    })
}

/// Change the head under the log's lock: read it, let `f` change it, and write it back when `f`
/// answers true. Any head change that is not an append goes through here, so an append at the same
/// moment cannot put an old value back.
pub fn update_head(p: &Project, f: impl FnOnce(&mut Head) -> bool) -> R<()> {
    update_head_by(p, None, f)
}

fn update_head_by(p: &Project, by: Option<String>, f: impl FnOnce(&mut Head) -> bool) -> R<()> {
    // The repositories' locks come before the log's lock, as everywhere (D-50).
    let _repo_locks = if crate::lock::repo_held() {
        Vec::new()
    } else {
        crate::run::lock_repos(p, &p.repos, "lock.step.note_main_branch")?
    };
    let _lock = Place::Intent.lock(p)?;
    let _hold = crate::loadstats::hold();
    let mut h = read_head(p).unwrap_or_default();
    let before = h.repos.clone();
    if f(&mut h) {
        write_note(p, &before, &h.repos, by)?;
        write_head(p, &h)
    } else {
        Ok(())
    }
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

/// Write to the note each repository whose branch or commit differs between `before` and `after`.
/// The caller holds the repository's lock where the engine merges or syncs (D-55).
pub fn write_note(
    p: &Project,
    before: &std::collections::BTreeMap<String, RepoHead>,
    after: &std::collections::BTreeMap<String, RepoHead>,
    by: Option<String>,
) -> R<()> {
    write_note_with(p, before, after, by, true)
}

/// The same for the human's `bf head accept`, which may take the main branch back to an older commit
/// they put it at by hand: the note then goes back on purpose.
pub fn write_note_accepted(
    p: &Project,
    before: &std::collections::BTreeMap<String, RepoHead>,
    after: &std::collections::BTreeMap<String, RepoHead>,
) -> R<()> {
    write_note_with(p, before, after, None, false)
}

/// With `monotone`, an entry whose new commit is an ancestor of the commit the note already holds is
/// left as it is: a write made from a read taken before another intent merged never winds the note
/// back, whichever command made it.
fn write_note_with(
    p: &Project,
    before: &std::collections::BTreeMap<String, RepoHead>,
    after: &std::collections::BTreeMap<String, RepoHead>,
    by: Option<String>,
    monotone: bool,
) -> R<()> {
    // The whole file is read and written again under its own lock, so two intents writing entries of
    // different repositories never lose each other's entry (D-55).
    let _file_lock =
        crate::lock::raw::main_note_file(p, &crate::strings::t("lock.step.note_main_branch", &[]))?;
    let mut note = read_note(p);
    let mut changed = false;
    for (k, r) in after {
        let was = before.get(k);
        if was.map(|w| (&w.branch, &w.commit)) == Some((&r.branch, &r.commit)) {
            continue;
        }
        let older = monotone
            && match (note.get(k).and_then(|n| n.commit.clone()), &r.commit) {
                (Some(cur), Some(new)) if &cur != new => p
                    .repos
                    .iter()
                    .find(|x| &x.name == k)
                    .is_some_and(|x| crate::gitx::is_ancestor(&x.path, new, &cur)),
                _ => false,
            };
        if older {
            continue;
        }
        note.insert(
            k.clone(),
            RepoHead {
                branch: r.branch.clone(),
                commit: r.commit.clone(),
                by: by.clone(),
            },
        );
        changed = true;
    }
    if !changed {
        return Ok(());
    }
    let repos: serde_json::Map<String, Value> = note
        .iter()
        .map(|(k, r)| {
            (
                k.clone(),
                json!({"branch": r.branch, "commit": r.commit, "by": r.by}),
            )
        })
        .collect();
    let path = p.main_note_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    util::atomic_write(
        &path,
        serde_json::to_string(&json!({"repos": repos}))?.as_bytes(),
    )?;
    Ok(())
}

/// Upgrade path for `bf init` on an existing project: write the head if the state folder has none yet
/// and the log verifies under the current key.
pub fn ensure_head(p: &Project) -> R<()> {
    if read_head(p).is_some() {
        return Ok(());
    }
    let log = crate::statecache::loaded::log_whole(p)?;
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

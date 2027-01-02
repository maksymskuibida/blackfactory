//! The heads of the logs (component: events head): one head for each log, kept in the state
//! folder outside the project, with the log's count and last hash. A log that is shorter than its
//! head, or whose event at that place differs, was rolled back. An intent's head is written when
//! the intent is created, with a count of zero.

use crate::refusal::R;
use crate::store::Project;
use crate::store::Repo;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;

use crate::store::head::{read_head, read_note, Head, Place, RepoHead};

impl Place {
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
    let text = serde_json::to_string(&v)?;
    util::atomic_write_of("seal", &place.head_path(p), text.as_bytes())?;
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

/// The locks of several repositories, taken in the order of their lock files' names. Held
/// until the guards are dropped, for one step only.
pub(crate) fn lock_repos(
    p: &Project,
    repos: &[Repo],
    step_key: &str,
) -> R<Vec<crate::lock::EngineLock>> {
    let mut by_lock: Vec<&Repo> = repos.iter().collect();
    by_lock.sort_by_key(|r| p.repo_lock_path(&r.name));
    by_lock
        .iter()
        .map(|r| crate::lock::raw::repo(p, &r.name, &crate::strings::t(step_key, &[])))
        .collect()
}

/// Change the head under the log's lock: read it, let `f` change it, and write it back when `f`
/// answers true. Any head change that is not an append goes through here, so an append at the same
/// moment cannot put an old value back.
pub fn update_head(p: &Project, f: impl FnOnce(&mut Head) -> bool) -> R<()> {
    update_head_by(p, None, f)
}

fn update_head_by(p: &Project, by: Option<String>, f: impl FnOnce(&mut Head) -> bool) -> R<()> {
    // The repositories' locks come before the log's lock, as everywhere.
    let _repo_locks = if crate::lock::repo_held() {
        Vec::new()
    } else {
        lock_repos(p, &p.repos, "lock.step.note_main_branch")?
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

/// Write to the note each repository whose branch or commit differs between `before` and `after`.
/// The caller holds the repository's lock where the engine merges or syncs.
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
    // different repositories never lose each other's entry.
    let _file_lock =
        crate::lock::raw::main_note_file(p, &crate::strings::t("lock.step.note_main_branch", &[]))?;
    let mut note = read_note(p);
    let mut changed = false;
    for (k, r) in after {
        let was = before.get(k);
        if was.map(|w| (&w.branch, &w.commit)) == Some((&r.branch, &r.commit)) {
            continue;
        }
        // Another branch is no older place of the same one.
        let same_branch = note.get(k).is_some_and(|n| n.branch == r.branch);
        let older = monotone
            && match (note.get(k).and_then(|n| n.commit.clone()), &r.commit) {
                (Some(cur), Some(new)) if &cur != new && same_branch => p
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

/// Where the main branch of each repository stands now.
pub(crate) fn repos_now(p: &Project) -> BTreeMap<String, RepoHead> {
    let mut out = BTreeMap::new();
    for r in &p.repos {
        let commit = crate::gitx::branch_exists(&r.path, &r.configured)
            .then(|| crate::gitx::must(&r.path, &["rev-parse", &r.configured]).ok())
            .flatten();
        let head = RepoHead {
            branch: Some(r.configured.clone()),
            commit,
            by: None,
        };
        out.insert(r.name.clone(), head);
    }
    out
}

/// The head of an intent that this machine sees for the first time: what it knows of the main branches.
pub(crate) fn fresh_head(p: &Project) -> Head {
    Head {
        repos: repos_now(p),
        ..Head::default()
    }
}

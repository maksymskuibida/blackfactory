//! What the state folder keeps of the cleanup lists: the paths that each intent's list names, and the sizes measured last.
//! And what those lists leave out: the worktrees that no entry names.

use super::cleanup::{self, Entry, OldRuns, Presence};
use super::old_runs::Move;
use super::own::{self, CleanupList};
use super::sizes::Size;
use crate::project::worktrees;
use crate::store::Project;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub(crate) fn path_of(e: &Entry) -> Option<PathBuf> {
    cleanup::names_a_path(&e.kind).then(|| PathBuf::from(&e.target))
}

fn targets_file(p: &Project) -> PathBuf {
    p.state_dir().join("cleanup-targets.json")
}

type Targets = std::collections::BTreeMap<String, std::collections::BTreeSet<String>>;

/// The paths each intent's list names: a worktree another intent's list holds is not nobody's.
pub(crate) fn kept_targets(p: &Project) -> Targets {
    let text = std::fs::read_to_string(targets_file(p)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// The paths on this machine that the list still names: not what was taken off, and nothing of another machine.
pub(crate) fn named(p: &Project, list: &CleanupList) -> Vec<PathBuf> {
    let entries = list.entries.iter();
    entries
        .filter(|e| e.state != cleanup::State::Done && !own::elsewhere(p, list, e))
        .filter_map(path_of)
        .collect()
}

/// Keeps what the list of the intent in hand names now. Every read of the list calls it, so that entries
/// made before, or brought by sync, are known too.
pub(crate) fn keep_targets(p: &Project, list: &CleanupList) {
    let mine: std::collections::BTreeSet<String> = named(p, list)
        .iter()
        .map(|x| x.to_string_lossy().into_owned())
        .collect();
    let mut all = kept_targets(p);
    let intent = [p.space(), p.intent()].join("/");
    // An old project is read and nothing of it changes, and a list that never held a path leaves no file.
    let nothing = mine.is_empty() && !all.contains_key(&intent);
    if nothing || all.get(&intent) == Some(&mine) || !crate::store::shape::writable(p) {
        return;
    }
    all.insert(intent, mine);
    // Without the kept copy the worktree shows as nobody's in the other intents, and no more.
    let _ = std::fs::create_dir_all(p.state_dir());
    let _ = crate::util::atomic_write(&targets_file(p), json!(all).to_string().as_bytes());
}

fn sizes_file(p: &Project) -> PathBuf {
    let name = ["cleanup-sizes", p.space(), p.intent(), "json"].join(".");
    p.state_dir().join(name)
}

/// The sizes the last `bf cleanup list` measured, by key: the status is polled and never measures.
pub(crate) fn kept_sizes(p: &Project) -> std::collections::BTreeMap<String, Size> {
    let text = std::fs::read_to_string(sizes_file(p)).unwrap_or_default();
    let kept: std::collections::BTreeMap<String, (u64, bool)> =
        serde_json::from_str(&text).unwrap_or_default();
    kept.into_iter()
        .map(|(key, (bytes, partial))| {
            let size = Size {
                bytes,
                files: 0,
                partial,
            };
            (key, size)
        })
        .collect()
}

pub(crate) fn keep_sizes(p: &Project, entries: &[Entry], measured: &[Option<Size>]) {
    let kept: std::collections::BTreeMap<&str, (u64, bool)> = entries
        .iter()
        .zip(measured)
        .filter_map(|(e, s)| s.map(|s| (e.key.as_str(), (s.bytes, s.partial))))
        .collect();
    // Without the kept copy the status names no sizes, and no more.
    let _ = std::fs::create_dir_all(p.state_dir());
    let text = json!(kept).to_string();
    let _ = crate::util::atomic_write(&sizes_file(p), text.as_bytes());
}

/// What is left on the cleanup list, one line each, for a hook: who said it and that it has no seal where
/// that is so, and no look at a path of another machine. No size is measured.
pub(crate) fn left_lines(p: &Project, log: &[Value]) -> Vec<String> {
    let joined = own::cleanup_list(&own::sealed_cleanup(log), log, &own::read(p));
    joined
        .entries
        .iter()
        .filter(|e| e.state == cleanup::State::Left)
        .map(|e| {
            let present = if !cleanup::names_a_path(&e.kind) || own::elsewhere(p, &joined, e) {
                Presence::NoPath
            } else if Path::new(&e.target).exists() {
                Presence::Still
            } else {
                Presence::Gone
            };
            own::row_words(p, &joined, e, cleanup::line(e, None, present))
        })
        .collect()
}

/// A worktree that no entry names.
pub(crate) struct Nobodys {
    pub path: String,
    /// The old runs it belongs to.
    pub runs: Vec<String>,
    pub old: OldRuns,
}

/// The worktrees of the project's repositories that no entry names, each with the old runs it belongs to. A repository
/// git cannot list is skipped.
pub(crate) fn nobodys(p: &Project, named: &[PathBuf]) -> Vec<Nobodys> {
    let mut named = named.to_vec();
    named.extend(kept_targets(p).into_values().flatten().map(PathBuf::from));
    let named = named.as_slice();
    let mut found = Vec::new();
    for repo in &p.repos {
        let Ok(listing) = crate::gitx::run(&repo.path, &["worktree", "list", "--porcelain"], &[])
        else {
            continue;
        };
        if !listing.ok {
            continue;
        }
        let all = worktrees::parse_porcelain(&listing.stdout);
        let main: &Path = &repo.path;
        let of = worktrees::nobodys(&all, named).into_iter();
        found.extend(of.filter(|w| w.path != main).cloned());
    }
    let asked: Vec<&worktrees::Worktree> = found.iter().collect();
    let mut runs = super::old_places::runs(&p.root, &p.state_dir(), &asked);
    let moves = match runs.is_empty() {
        true => Default::default(),
        false => super::old_runs::moves_of(p),
    };
    let one = |w: &worktrees::Worktree| {
        let runs: Vec<String> = runs.remove(&w.path).unwrap_or_default();
        // One that nobody began to move can still be moved, unless the engine that wrote it closed it.
        let waits = |run: &String| match moves.get(run) {
            Some(state) => *state == Move::Started,
            None => super::old_runs::is_unclosed(&p.root, run),
        };
        let is_aside = |run: &String| moves.get(run) == Some(&Move::SetAside);
        let old = match (runs.iter().any(waits), runs.iter().any(is_aside)) {
            (true, _) => OldRuns::Waiting,
            (_, true) => OldRuns::SetAside,
            _ => OldRuns::Past,
        };
        Nobodys {
            path: w.path.to_string_lossy().into_owned(),
            runs,
            old,
        }
    };
    found.iter().map(one).collect()
}

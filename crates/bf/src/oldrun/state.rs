//! What the engine remembers about the runs of the old flow: `old-runs.json` and the told marks, both in
//! the state folder, which agents cannot write. Only the `bf oldrun` commands write the state file; the
//! stop hook writes the told mark and nothing else. Neither is ever read from the repository.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// How long a run that was told about stays quiet, in seconds.
pub const TOLD_QUIET_SECONDS: u64 = 30 * 60;

const FILE: &str = "old-runs.json";
const TOLD_DIR: &str = "old-run-told";

/// Where a run stands once a command has dealt with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Entry {
    /// The new intent `to` was made and the migration began.
    Started { to: String, at: u64 },
    /// The human accepted the migration of the run, or it was finished by hand.
    Done { at: u64 },
    /// The run is left as it is, for the reason given.
    Aside {
        why: String,
        at: u64,
        /// No intent has taken it for the human's list yet.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unfiled: bool,
    },
}

impl Entry {
    /// The state as a word, for lists and tests.
    pub fn word(&self) -> &'static str {
        match self {
            Entry::Started { .. } => "started",
            Entry::Done { .. } => "done",
            Entry::Aside { .. } => "aside",
        }
    }

    pub fn at(&self) -> u64 {
        match self {
            Entry::Started { at, .. } | Entry::Done { at } | Entry::Aside { at, .. } => *at,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    runs: BTreeMap<String, Entry>,
}

fn file(state_dir: &Path) -> PathBuf {
    state_dir.join(FILE)
}

/// The runs a command has dealt with. A missing or unreadable file reads as none: a reminder that is
/// too many costs less than a run that is missed.
pub fn read(state_dir: &Path) -> BTreeMap<String, Entry> {
    fs::read_to_string(file(state_dir))
        .ok()
        .and_then(|t| serde_json::from_str::<File>(&t).ok())
        .map(|f| f.runs)
        .unwrap_or_default()
}

/// What the state file says about one run.
pub fn entry(state_dir: &Path, run: &str) -> Option<Entry> {
    read(state_dir).remove(run)
}

/// Set the entry of a run (atomically) and clear its told mark. The caller holds the state lock.
pub fn set(state_dir: &Path, run: &str, e: Entry) -> std::io::Result<()> {
    let mut f = File {
        runs: read(state_dir),
    };
    f.runs.insert(run.to_string(), e);
    let text = serde_json::to_string_pretty(&f).map_err(std::io::Error::other)?;
    crate::util::atomic_write(&file(state_dir), text.as_bytes())?;
    clear_told(state_dir, run);
    Ok(())
}

/// The runs that were set aside and are not on the human's list yet.
pub fn unfiled(state_dir: &Path) -> Vec<String> {
    read(state_dir)
        .into_iter()
        .filter(|(_, e)| matches!(e, Entry::Aside { unfiled: true, .. }))
        .map(|(run, _)| run)
        .collect()
}

/// Set the entry of a run back to what it was before, or take it out. The caller holds the state lock.
pub fn put_back(state_dir: &Path, run: &str, was: Option<Entry>) -> std::io::Result<()> {
    let mut f = File {
        runs: read(state_dir),
    };
    match was {
        Some(e) => f.runs.insert(run.to_string(), e),
        None => f.runs.remove(run),
    };
    let text = serde_json::to_string_pretty(&f).map_err(std::io::Error::other)?;
    crate::util::atomic_write(&file(state_dir), text.as_bytes())
}

/// A run named `space/intent`, split. Each part is a name as the old engine allowed it.
pub fn split_run(run: &str) -> Option<(&str, &str)> {
    let (space, intent) = run.split_once('/')?;
    let ok = |s: &str| {
        !s.is_empty()
            && s.len() <= 64
            && s != "."
            && s != ".."
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    };
    (ok(space) && ok(intent)).then_some((space, intent))
}

fn told_path(state_dir: &Path, run: &str) -> Option<PathBuf> {
    let (space, intent) = split_run(run)?;
    Some(state_dir.join(TOLD_DIR).join(format!("{space}-{intent}")))
}

/// Whether the run was told about less than half an hour before `now`.
pub fn told_recently(state_dir: &Path, run: &str, now: u64) -> bool {
    let Some(p) = told_path(state_dir, run) else {
        return false;
    };
    fs::metadata(&p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .is_some_and(|t| now.saturating_sub(t.as_secs()) < TOLD_QUIET_SECONDS)
}

/// Write the told mark: an empty file whose modification time is the time of the telling.
pub fn mark_told(state_dir: &Path, run: &str) {
    if let Some(p) = told_path(state_dir, run) {
        let _ = crate::util::atomic_write(&p, b"");
    }
}

/// Remove the told mark, so the next turn end may tell again.
pub fn clear_told(state_dir: &Path, run: &str) {
    if let Some(p) = told_path(state_dir, run) {
        let _ = fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn a_missing_or_broken_file_reads_as_no_runs() {
        let d = dir();
        assert!(read(d.path()).is_empty());
        fs::write(d.path().join(FILE), "not json").unwrap();
        assert!(read(d.path()).is_empty());
    }

    #[test]
    fn an_entry_is_set_and_read_back_and_the_last_one_wins() {
        let d = dir();
        set(
            d.path(),
            "default/first",
            Entry::Started {
                to: "next".into(),
                at: 5,
            },
        )
        .unwrap();
        assert_eq!(entry(d.path(), "default/first").unwrap().word(), "started");
        set(d.path(), "default/first", Entry::Done { at: 9 }).unwrap();
        set(
            d.path(),
            "default/docs",
            Entry::Aside {
                why: "finished".into(),
                unfiled: false,
                at: 10,
            },
        )
        .unwrap();
        let all = read(d.path());
        assert_eq!(all.len(), 2);
        assert_eq!(all["default/first"], Entry::Done { at: 9 });
        assert_eq!(all["default/docs"].word(), "aside");
    }

    #[test]
    fn the_told_mark_holds_for_half_an_hour_and_a_command_clears_it() {
        let d = dir();
        let now = crate::util::now_secs();
        assert!(!told_recently(d.path(), "default/first", now));
        mark_told(d.path(), "default/first");
        assert!(told_recently(d.path(), "default/first", now));
        assert!(!told_recently(d.path(), "default/other", now));
        assert!(!told_recently(
            d.path(),
            "default/first",
            now + TOLD_QUIET_SECONDS + 5
        ));
        set(d.path(), "default/first", Entry::Done { at: now }).unwrap();
        assert!(!told_recently(d.path(), "default/first", now));
    }

    #[test]
    fn a_run_name_is_a_space_and_an_intent_and_nothing_that_climbs() {
        assert_eq!(split_run("default/first"), Some(("default", "first")));
        for bad in [
            "", "first", "a/", "/b", "a/b/c", "../x", "a/..", "a b/c", "a/b\n",
        ] {
            assert!(split_run(bad).is_none(), "{bad:?}");
        }
        let d = dir();
        mark_told(d.path(), "../../x/y");
        assert!(!d.path().join(TOLD_DIR).exists());
    }
}

//! Where each working copy of an intent lies. A copy that a command of a session in a git worktree of
//! the workspace makes lies below that worktree's `.bf/work`, at the same place as in the main checkout,
//! because the host refuses that session's writes into the main checkout. The engine keeps the real path
//! of such a copy in the intent's state folder (`copies.json`), and every later command, from any
//! session or checkout, reads the copy there. A copy with no entry lies in the main checkout, as before.

use super::{layout, Project};
use crate::refusal::R;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

impl Project {
    /// The file that holds the real path of every copy of the intent in hand that lies in a worktree.
    fn copies_file(&self) -> PathBuf {
        self.layout
            .intent_state(&self.state_dir())
            .join("copies.json")
    }

    /// The copies of the intent in hand that lie in a worktree, by id, with their real paths.
    pub fn recorded_copies(&self) -> BTreeMap<String, PathBuf> {
        if !self.layout.has_intent() {
            return BTreeMap::new();
        }
        fs::read_to_string(self.copies_file())
            .ok()
            .and_then(|t| serde_json::from_str::<BTreeMap<String, String>>(&t).ok())
            .map(|m| m.into_iter().map(|(k, v)| (k, PathBuf::from(v))).collect())
            .unwrap_or_default()
    }

    /// The working copy `id` (a unit, a checkpoint, a review or wave copy) of the intent in hand: where
    /// the engine recorded it, else its place in the main checkout.
    pub fn copy_dir(&self, id: impl AsRef<str>) -> PathBuf {
        let id = id.as_ref();
        self.recorded_copies()
            .remove(id)
            .unwrap_or_else(|| self.work_dir().join(id))
    }

    /// Where a copy made now by the process that runs lies: below the `.bf/work` of the worktree the
    /// process runs in, at the main checkout's place `main`, or `main` itself.
    pub fn session_place(&self, main: &Path) -> PathBuf {
        layout::session_copy(&self.root)
            .and_then(|c| layout::same_place_in(&self.root, &c, main))
            .unwrap_or_else(|| main.to_path_buf())
    }

    /// The folder where the copy `id` is made: an existing copy stays where it is; a missing one is made
    /// at this session's place (`session_place`), which is recorded.
    pub fn place_copy(&self, id: impl AsRef<str>) -> R<PathBuf> {
        let id = id.as_ref();
        let at = self.copy_dir(id);
        if at.exists() {
            return Ok(at);
        }
        let here = self.session_place(&self.work_dir().join(id));
        self.record_copy(id, &here)?;
        Ok(here)
    }

    /// Record that the copy `id` lies at `path`; a path in the main checkout needs no entry.
    pub fn record_copy(&self, id: &str, path: &Path) -> R<()> {
        let mut m = self.recorded_copies();
        let had = m.get(id).cloned();
        if path == self.work_dir().join(id) {
            m.remove(id);
        } else {
            m.insert(id.to_string(), path.to_path_buf());
        }
        if had.as_deref() == m.get(id).map(|p| p.as_path()) {
            return Ok(());
        }
        self.write_copies(&m)
    }

    /// Drop the entry of a copy the engine removed.
    pub fn forget_copy(&self, id: &str) {
        let mut m = self.recorded_copies();
        if m.remove(id).is_some() {
            let _ = self.write_copies(&m);
        }
    }

    fn write_copies(&self, m: &BTreeMap<String, PathBuf>) -> R<()> {
        let text: BTreeMap<&String, String> = m
            .iter()
            .map(|(k, v)| (k, v.to_string_lossy().to_string()))
            .collect();
        crate::util::atomic_write(
            &self.copies_file(),
            serde_json::to_string_pretty(&text)?.as_bytes(),
        )?;
        Ok(())
    }

    /// The copies of the intent in hand recorded in a worktree whose folder is gone, as (id, path).
    pub fn lost_copies(&self) -> Vec<(String, PathBuf)> {
        self.recorded_copies()
            .into_iter()
            .filter(|(_, p)| !p.exists())
            .collect()
    }

    /// The `.bf/work` folders of worktrees that hold a recorded copy of the intent in hand.
    pub fn worktree_work_roots(&self) -> Vec<PathBuf> {
        let main = self.work_root();
        let mut out: Vec<PathBuf> = Vec::new();
        for c in layout::worktree_copies(&self.root) {
            let w = layout::work_root(&c);
            if w != main
                && self.recorded_copies().values().any(|p| p.starts_with(&w))
                && !out.contains(&w)
            {
                out.push(w);
            }
        }
        out
    }
}

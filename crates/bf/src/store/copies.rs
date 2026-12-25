//! Where each working copy of an intent lies. A copy that a command of a session in a git worktree of
//! the workspace makes lies below that worktree's `.bf/work`, at the same place as in the main checkout,
//! because the host refuses that session's writes into the main checkout. The engine keeps the real path
//! of such a copy in the intent's state folder (`copies.json`), and every later command, from any
//! session or checkout, reads the copy there. A copy with no entry lies in the main checkout, as before.

use super::{layout, Project};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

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

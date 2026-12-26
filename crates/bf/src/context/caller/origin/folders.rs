//! Folders of transcripts that the policy does not name. Claude Code keeps them elsewhere when its own folder is moved, and
//! the prompt hook is told where. The note lies in the state folder, never in the repository, because it is a place of
//! this machine.

use super::{name_of, root_of};
use crate::store::Project;
use crate::util;
use std::path::{Path, PathBuf};

const FILE: &str = "transcript-folders.json";
/// How many are kept, the newest.
const KEPT: usize = 8;

pub(super) fn noted(p: &Project) -> Vec<PathBuf> {
    let text = std::fs::read(p.state_dir().join(FILE)).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

/// Best effort: a note that cannot be written costs the words a refusal, and never the hook its record.
pub(super) fn note(p: &Project, transcript: &str, session: &str) {
    let file = Path::new(transcript);
    let is_named = file.file_name().is_some_and(|n| *n == *name_of(session));
    let Some(root) = file.parent().and_then(Path::parent) else {
        return;
    };
    if !is_named || !file.is_absolute() || is_same(root, &root_of(p)) {
        return;
    }
    let mut all = noted(p);
    if all.iter().any(|known| known == root) {
        return;
    }
    all.push(root.into());
    let from = all.len().saturating_sub(KEPT);
    if let Ok(text) = serde_json::to_vec(&all[from..]) {
        let _ = std::fs::create_dir_all(p.state_dir());
        let _ = util::atomic_write(&p.state_dir().join(FILE), &text);
    }
}

fn is_same(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    a == b || real(a) == real(b)
}

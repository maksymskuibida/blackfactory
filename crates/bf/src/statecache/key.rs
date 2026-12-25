//! The origin of an intent and the key of a file.
//!
//! The origin names where the intent's items lie: `flat` (the old layout), `moving` (the move to the new layout has
//! begun and has not finished), `moved` (finished) or `folder` (an intent that was never flat). A part
//! names the origin it was written under and is thrown away under any other, and no part is read or
//! written while the origin is `moving`.
//!
//! The key of a file is its size, change time with nanoseconds and inode. A file whose change time is not
//! at least two seconds older than the time of the walk that saw it may be rewritten at the same size in
//! the same tick of the file system clock, so the walk keeps a hash of its content, reads it in full on
//! the next walk and compares.

use crate::store::layout;
use crate::store::Project;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The name of the marker the layout move writes in the first intent's folder while the move runs and leaves
/// after it.
pub const MOVE_MARKER: &str = "moved-from-flat";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Flat,
    Moving,
    Moved,
    Folder,
}

/// The path of the marker of the move: in the folder of the first intent after the move.
pub fn marker_path(p: &Project) -> PathBuf {
    layout::workspace_git(&p.root)
        .join("spaces")
        .join(layout::DEFAULT_SPACE)
        .join("intents")
        .join(layout::FIRST_INTENT)
        .join(MOVE_MARKER)
}

/// The origin of the intent in hand, from the marker, the sequence of the first `intent.moved` of the
/// workspace state (`moved_first`) and the layout.
pub fn origin_with(p: &Project, moved_first: Option<u64>) -> Origin {
    if marker_path(p).exists() {
        if moved_first.is_none() {
            Origin::Moving
        } else {
            Origin::Moved
        }
    } else if p.layout.is_flat() {
        Origin::Flat
    } else {
        Origin::Folder
    }
}

#[cfg(not(unix))]
fn key_of(m: &fs::Metadata) -> FileKey {
    let t = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    FileKey {
        size: m.len(),
        ctime: t,
        ino: 0,
    }
}

/// Now, in nanoseconds since the epoch.
pub fn now_ns() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

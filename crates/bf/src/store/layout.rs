//! Where the engine keeps canvas snapshot files (C-31, D-66): one file per hash, under the factory folder.

use super::Project;
use std::path::PathBuf;

/// The folder of snapshot files.
pub fn snapshots_dir(p: &Project) -> PathBuf {
    p.factory().join("mockups")
}

/// The file of the snapshot with this hash, or `None` unless the hash is 64 lower-case hex digits, so no
/// other text can ever name a path (TH-6).
pub fn snapshot_path(p: &Project, hash: &str) -> Option<PathBuf> {
    let ok = hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    ok.then(|| snapshots_dir(p).join(format!("{hash}.json")))
}

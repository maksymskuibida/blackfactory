//! What a pattern stands for now, read from the disk, for a command that only touches files that are there.

use super::budget::spend;
use super::patterns::{pattern_segments, seg_matches};
use super::places::{closed_rel, under, ENGINE_FOLDERS};
use crate::store::layout;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The most files of the engine that are looked at for one pattern. Where there are more, the guard cannot tell.
const MOST: usize = 20_000;

/// Whether the pattern (an absolute path with wildcards) matches no closed file of the project now, and no folder above one.
/// False where the guard cannot tell: no project on the disk, signs of a pattern that it does not read, or too many files.
/// A name that begins with a dot is taken as matched too, and `**` as any number of folders: a shell can be set to both.
pub(super) fn matches_nothing_closed(table: &Value, pattern: &str) -> bool {
    let root = table["root"].as_str().unwrap_or("").trim_end_matches('/');
    if root.is_empty()
        || !Path::new(root).is_dir()
        || pattern.contains(['(', ')', '|', '<', '>', '^', '#', '~', '{', '$', '`', '\\'])
        || under(pattern, root).is_some_and(closed_rel)
    {
        return false;
    }
    let segs = pattern_segments(pattern);
    let mut left = MOST;
    closed_folders(root).iter().all(|place| {
        let parts = pattern_segments(place);
        !Path::new(place).exists()
            || ((1..=parts.len()).all(|n| !matches(&segs, &parts[..n]))
                && nothing_below(root, place, &segs, &mut left))
    })
}

/// The closed folders of a workspace folder as it lies on the disk, whatever a run in it is called.
pub(super) fn closed_folders(root: &str) -> Vec<String> {
    let factory = layout::workspace_git(Path::new(root));
    let names = |at: &Path| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(at).into_iter().flatten().flatten();
        entries.map(|e| e.path()).collect()
    };
    let spaces = factory.join("spaces");
    let mut out = vec![layout::workspace_bf(Path::new(root)), spaces.join("log")];
    let mut runs = vec![factory];
    for space in names(&spaces) {
        runs.extend(names(&space.join("intents")));
    }
    for run in runs {
        out.extend(ENGINE_FOLDERS.iter().map(|f| run.join(f)));
    }
    out.iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

fn nothing_below(root: &str, folder: &str, segs: &[String], left: &mut usize) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        // A link, or a file in the place of a folder, is judged by its name above.
        return !Path::new(folder).is_dir();
    };
    for entry in entries {
        let Ok(entry) = entry else {
            return false;
        };
        if *left == 0 || !spend(1) {
            return false;
        }
        *left -= 1;
        let path = format!("{folder}/{}", entry.file_name().to_string_lossy());
        let is_closed = under(&path, root).is_some_and(closed_rel);
        if is_closed && matches(segs, &pattern_segments(&path)) {
            return false;
        }
        let is_folder = entry.file_type().is_ok_and(|t| t.is_dir());
        if is_closed && is_folder && !nothing_below(root, &path, segs, left) {
            return false;
        }
    }
    true
}

/// Whether the segments of a pattern match the whole path.
fn matches(segs: &[String], path: &[String]) -> bool {
    // One row for each segment, so that many `**` cost no more than the product of the two lengths.
    let mut now = vec![false; path.len() + 1];
    now[0] = true;
    for s in segs {
        let mut next = vec![false; path.len() + 1];
        if s == "**" {
            let mut seen = false;
            for (k, n) in next.iter_mut().enumerate() {
                seen |= now[k];
                *n = seen;
            }
        } else {
            for (k, name) in path.iter().enumerate() {
                next[k + 1] = now[k] && seg_matches(s, name);
            }
        }
        now = next;
    }
    now[path.len()]
}

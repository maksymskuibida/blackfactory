//! Which intents are runs of the old flow, by the first line of their logs.

use crate::store::layout::Layout;
use crate::store::shape;
use crate::store::Project;
use std::path::{Path, PathBuf};

/// The log of a run named by its space and intent, as the store lays it out (the flat first intent keeps
/// its log directly under the workspace folder). A name the store refuses has no log.
pub fn log_file(root: &Path, space: &str, intent: &str) -> Option<PathBuf> {
    Layout::new(root.to_path_buf())
        .with_intent(space, intent)
        .ok()
        .map(|l| l.log_file())
}

/// Whether an intent is a run of the old flow, to which the shipped engine writes nothing.
pub fn is_old(root: &Path, space: &str, intent: &str) -> bool {
    log_file(root, space, intent).is_some_and(|log| shape::of_log(&log) == shape::Shape::Old)
}

/// Where the human's words lie for a session in `place`. An old run takes none, so a session on one has
/// them in the workspace log, where the commands that take the run over read them.
pub fn words_place(
    root: &Path,
    place: Option<(String, Option<String>)>,
) -> Option<(String, Option<String>)> {
    match place {
        Some((space, Some(intent))) if is_old(root, &space, &intent) => Some((space, None)),
        other => other,
    }
}

/// Take the file away in which an engine of before kept the text of the tokens of the intent in hand. The lines
/// of the log hold their hashes.
pub(crate) fn forget_old_tokens(p: &Project) {
    let _ = std::fs::remove_file(p.tokens_path());
}

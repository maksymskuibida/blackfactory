//! Runs of the old flow: what is read from them and what is remembered about them. Nothing here
//! writes to an old run.

pub mod by_hand;
pub mod check;
pub mod detect;
pub mod facts;
pub mod readback;
pub mod rules;
pub mod state;

use std::path::Path;

/// Whether an intent is a run of the old flow, to which the shipped engine writes nothing.
pub fn is_old(root: &Path, space: &str, intent: &str) -> bool {
    detect::log_file(root, space, intent)
        .is_some_and(|log| crate::hook::shape::of_log(&log) == crate::hook::shape::Shape::Old)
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

/// Every run of the project that was started on the old flow, as `space/intent`, with its log.
pub fn old_runs(root: &Path) -> Vec<(String, std::path::PathBuf)> {
    crate::store::layout::intents_of(root)
        .into_iter()
        .filter_map(|(space, intent)| {
            let log = detect::log_file(root, &space, &intent)?;
            (crate::hook::shape::of_log(&log) == crate::hook::shape::Shape::Old)
                .then(|| (format!("{space}/{intent}"), log))
        })
        .collect()
}

/// The old runs that still wait: neither marked moved nor set aside, not closed by the old engine, and holding
/// something to move.
pub fn unhandled(root: &Path, state_dir: &Path) -> Vec<String> {
    old_runs(root)
        .into_iter()
        .filter(|(run, log)| {
            !matches!(
                state::entry(state_dir, run),
                Some(state::Entry::Done { .. } | state::Entry::Aside { .. })
            ) && detect::last_other_kind(log).as_deref() != Some("run.stop")
                && !detect::never_used(log, state_dir, run)
        })
        .map(|(run, _)| run)
        .collect()
}

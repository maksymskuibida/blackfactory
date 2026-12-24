//! Runs of the old flow: what is read from them and what is remembered about them. Nothing here
//! writes to an old run.

pub mod answers;
pub mod blind;
pub mod by_hand;
pub mod check;
pub mod coverage;
pub mod detect;
pub mod facts;
pub mod gatepage;
pub mod idea;
mod keeping;
pub mod narrow;
pub mod on_main;
pub mod outside_git;
pub mod pairs;
pub mod places;
pub mod plan_fields;
pub mod questions;
pub mod readback;
pub mod reading;
pub mod rules;
pub mod sentences;
pub mod state;
pub mod units;

use crate::events::{load_whole, Place};
use crate::store::Project;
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

/// The intent that the old run `run` moves to or moved to, by the workspace log, which every machine has, and else by what
/// this machine kept.
pub fn moves_to(p: &Project, run: &str) -> Option<String> {
    // Without the key the log is taken as it reads.
    let log = load_whole(p, Place::Workspace).ok();
    let lines = log.map(|log| log.events).unwrap_or_default();
    let mut mine = lines.iter().rev().filter(|l| l["run"] == run);
    let last = mine.find(|l| l["kind"] == "oldrun.started" || l["kind"] == "oldrun.aside");
    if let Some(line) = last {
        return line["to"].as_str().map(str::to_string);
    }
    match state::entry(&p.state_dir(), run) {
        Some(state::Entry::Started { to, .. }) => Some(to),
        _ => None,
    }
}

/// The old runs that are being moved into the intent `p` is open on: started to it, and since then neither done nor set aside.
pub fn moving_here(p: &Project) -> Vec<String> {
    let runs = old_runs(&p.root);
    if runs.is_empty() || !p.layout.has_intent() {
        return Vec::new();
    }
    let here = format!("{}/{}", p.space(), p.intent());
    let log = load_whole(p, Place::Workspace).ok();
    let lines = log.map(|log| log.events).unwrap_or_default();
    let of_a_move = |l: &&serde_json::Value| {
        let kind = l["kind"].as_str().unwrap_or("");
        matches!(kind, "oldrun.started" | "oldrun.done" | "oldrun.aside")
    };
    let is_here = |run: &String| {
        let mut mine = lines.iter().rev().filter(|l| l["run"] == *run);
        match mine.find(of_a_move) {
            Some(last) => last["kind"] == "oldrun.started" && last["to"] == here,
            None => matches!(state::entry(&p.state_dir(), run),
                Some(state::Entry::Started { to, .. }) if to == here),
        }
    };
    let runs = runs.into_iter().map(|(run, _)| run);
    runs.filter(is_here).collect()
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

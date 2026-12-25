//! Runs of the old flow: what is read from them and what is remembered about them. Nothing here
//! writes to an old run.

pub mod answers;
pub mod blind;
pub mod by_hand;
pub mod check;
pub mod closed;
pub mod coverage;
pub mod detect;
pub mod facts;
pub mod gatepage;
pub mod idea;
mod keeping;
pub mod kept;
pub mod narrow;
pub mod on_main;
pub mod outside_git;
pub mod pairs;
pub use crate::standing::old_places as places;
pub mod plan_fields;
pub mod questions;
pub mod readback;
pub mod reading;
pub mod rules;
pub mod sentences;
pub mod state;
pub mod units;

pub use crate::project::runs::{is_old, words_place};
pub use crate::standing::old_runs::{old_runs, unhandled};

use crate::events::{load_whole, Place};
use crate::store::Project;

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

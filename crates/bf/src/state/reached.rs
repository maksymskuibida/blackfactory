//! Which events of the harness ever called the engine in this project.

use crate::adapter::{HookEvent, DATA};
use crate::base::names::safe_name;
use crate::store::Project;
use std::path::Path;

/// Marks that the harness called an event, once. One `stat` when it is marked already.
pub fn mark_reached(state: &Path, event: &str) {
    let Some(name) = safe_name(event) else {
        return;
    };
    let dir = state.join("hooks.reached");
    let file = dir.join(name);
    if file.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(file);
}

/// The events that the harness has never called, among the engine's own.
pub fn never_called(state: &Path, events: &[&'static str]) -> Vec<&'static str> {
    events
        .iter()
        .copied()
        .filter(|e| !state.join("hooks.reached").join(e).exists())
        .collect()
}

/// The events of the adapter that the harness has never called for this project.
pub fn unreached(p: &Project) -> Vec<&'static HookEvent> {
    let events: Vec<&'static str> = DATA.hook_events.iter().map(|e| e.event).collect();
    let never = never_called(&p.state_dir(), &events);
    DATA.hook_events
        .iter()
        .filter(|e| never.contains(&e.event))
        .collect()
}

/// The events never reached, as the words of a message: the engine's name and the harness's.
pub fn unreached_list(p: &Project) -> String {
    unreached(p)
        .iter()
        .map(|e| format!("{} ({})", e.event, e.harness))
        .collect::<Vec<_>>()
        .join(", ")
}

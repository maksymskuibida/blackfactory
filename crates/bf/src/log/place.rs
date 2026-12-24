//! Which log a file of the repository is.

use crate::project::factory::Factory;
use crate::store::head::Place;
use crate::store::{layout, Project};

/// The log a path of the repository is, with the project opened on its intent. None for any other file.
pub fn log_at(f: &Factory, path: &str) -> Option<(Project, Place)> {
    let rel = path.strip_prefix(&f.prefix)?;
    let parts: Vec<&str> = rel.split('/').collect();
    let on = |space: &str, intent: &str| f.p.clone().with_intent(space, intent).ok();
    match parts.as_slice() {
        ["factory", "spaces", "log", "events.jsonl"] => Some((f.p.clone(), Place::Workspace)),
        ["factory", "spaces", space, "intents", intent, "log", "events.jsonl"] => {
            Some((on(space, intent)?, Place::Intent))
        }
        ["factory", "log", "events.jsonl"] => {
            let p = on(layout::DEFAULT_SPACE, layout::FIRST_INTENT)?;
            Some((p, Place::Intent))
        }
        _ => None,
    }
}

//! The intent summaries (component: summaries, C-11): the one place the lists of intents and spaces
//! read. For now `list()` replays the logs; a later unit makes it read the sealed summaries, and the
//! lists keep calling this function.

use crate::intents::{derive, Registry, State};
use crate::refusal::R;
use crate::store::Project;
use std::collections::BTreeMap;

/// One intent as the lists show it.
#[derive(Clone, Debug)]
pub struct IntentRow {
    pub space: String,
    pub name: String,
    /// The state the intent has, or had when it was archived.
    pub state: State,
    pub archived: bool,
    pub merged: bool,
    /// The kinds of what it waits for.
    pub waits: Vec<String>,
}

/// One space as the lists show it. A cost that no unit reads yet is unknown (`spend` is `None`).
#[derive(Clone, Debug)]
pub struct SpaceRow {
    pub name: String,
    pub archived: bool,
    pub design: usize,
    pub building: usize,
    pub complete: usize,
    pub intents_archived: usize,
    pub cap: Option<f64>,
    pub spend: Option<f64>,
    pub policy_waits: bool,
    pub change_waits: bool,
}

/// Every intent of the registry, archived ones included, with its derived state.
pub fn list(p: &Project) -> R<Vec<IntentRow>> {
    let reg = Registry::load(p)?;
    let mut out = Vec::new();
    for ((space, name), info) in &reg.intents {
        let d = derive(p, space, name)?;
        out.push(IntentRow {
            space: space.clone(),
            name: name.clone(),
            state: d.state,
            archived: info.archived,
            merged: d.merged,
            waits: d.waits,
        });
    }
    Ok(out)
}

/// Every space of the registry with the numbers of its intents by state.
pub fn spaces(p: &Project) -> R<Vec<SpaceRow>> {
    let reg = Registry::load(p)?;
    let rows = list(p)?;
    let mut by: BTreeMap<&str, Vec<&IntentRow>> = BTreeMap::new();
    for r in &rows {
        by.entry(r.space.as_str()).or_default().push(r);
    }
    let mut out = Vec::new();
    for (name, info) in &reg.spaces {
        let mine = by.get(name.as_str()).cloned().unwrap_or_default();
        let count = |s: State| mine.iter().filter(|r| !r.archived && r.state == s).count();
        out.push(SpaceRow {
            name: name.clone(),
            archived: info.archived,
            design: count(State::Design),
            building: count(State::Building),
            complete: count(State::Complete),
            intents_archived: mine.iter().filter(|r| r.archived).count(),
            cap: None,
            spend: None,
            policy_waits: false,
            change_waits: reg.change_waits.contains(name),
        });
    }
    Ok(out)
}

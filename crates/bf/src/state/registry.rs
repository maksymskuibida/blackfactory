//! The spaces and intents that exist, as the workspace log and the disk give them.

use super::workspace::WorkspaceState;
use crate::events;
use crate::refusal::R;
use crate::store::layout::{DEFAULT_SPACE, FIRST_INTENT};
use crate::store::Project;
use std::collections::{BTreeMap, BTreeSet};

/// One space of the registry.
#[derive(Clone, Debug, Default)]
pub struct SpaceInfo {
    pub archived: bool,
}

/// One intent of the registry.
#[derive(Clone, Debug, Default)]
pub struct IntentInfo {
    pub archived: bool,
    /// The flat first intent of an old project: it has no event.
    pub flat: bool,
}

/// The spaces and intents that exist.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub spaces: BTreeMap<String, SpaceInfo>,
    pub intents: BTreeMap<(String, String), IntentInfo>,
    /// Spaces holding a change of their files that waits.
    pub change_waits: BTreeSet<String>,
}

impl Registry {
    /// The replay of the workspace log, with `default` and the flat first intent added.
    pub fn load(p: &Project) -> R<Registry> {
        let ws = super::workspace::replay_workspace(p)?;
        Registry::from_state(p, &ws)
    }

    /// The registry a workspace state gives, with `default` and the flat first intent added: what `load`
    /// gives over the state it replays, for a command's context that holds the state already.
    pub fn from_state(p: &Project, ws: &WorkspaceState) -> R<Registry> {
        // A reader cannot check the seals, so it takes the log as it reads.
        if (!ws.chain_ok || ws.head_error.is_some()) && !crate::store::machine::is_reader(p) {
            let why = ws
                .chain_error
                .clone()
                .or_else(|| ws.head_error.clone())
                .unwrap_or_default();
            return Err(events::damaged(events::Place::Workspace, &why));
        }
        let mut r = Registry::default();
        r.spaces
            .insert(DEFAULT_SPACE.to_string(), SpaceInfo::default());
        for (name, s) in &ws.spaces {
            r.spaces.entry(name.clone()).or_default().archived = s.archived;
        }
        if p.layout.flat_exists {
            r.intents.insert(
                (DEFAULT_SPACE.to_string(), FIRST_INTENT.to_string()),
                IntentInfo {
                    archived: false,
                    flat: true,
                },
            );
        }
        for ((space, intent), st) in &ws.intents {
            let e = r
                .intents
                .entry((space.clone(), intent.clone()))
                .or_default();
            e.archived = st.archived;
        }
        r.change_waits = ws.waiting.keys().cloned().collect();
        Ok(r)
    }

    pub fn intent(&self, space: &str, name: &str) -> Option<&IntentInfo> {
        self.intents.get(&(space.to_string(), name.to_string()))
    }

    /// How many intents and spaces have this name.
    pub fn named(&self, name: &str) -> usize {
        let intents = self.intents.keys().filter(|(_, intent)| intent == name);
        intents.count() + usize::from(self.spaces.contains_key(name))
    }

    /// The intents of a space, not archived first by name.
    pub fn of_space(&self, space: &str) -> Vec<(String, IntentInfo)> {
        self.intents
            .iter()
            .filter(|((s, _), _)| s == space)
            .map(|((_, i), v)| (i.clone(), v.clone()))
            .collect()
    }
}

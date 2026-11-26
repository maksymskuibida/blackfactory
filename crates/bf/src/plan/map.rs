//! The checkpoint model (D-61, H-14): each unit's wave within its checkpoint, each checkpoint's state
//! worked out from the replayed run log, the missing links and the current checkpoint. The map page data
//! shows what this module works out and adds no rule of its own.

use super::Plan;
use crate::events::State;
use crate::store::{s, str_list};
use std::collections::HashMap;

/// The states a checkpoint can have, in the order of the rules that give them (R-33).
pub const STATES: [&str; 7] = [
    "landed",
    "parked",
    "fixing",
    "review",
    "verification",
    "building",
    "planned",
];

/// Where a unit stands on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct UnitPlace {
    pub id: String,
    pub checkpoint: String,
    /// 1 when the unit waits for no unit of its checkpoint, otherwise one more than the highest wave it
    /// depends on there. A checkpoint, or a unit of an earlier checkpoint, raises no wave.
    pub wave: u32,
    /// The checkpoint just before the unit's own, when the unit does not list it in `depends_on`.
    pub missing_link: Option<String>,
}

/// One checkpoint of the model.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckpointPlace {
    pub id: String,
    pub state: &'static str,
    /// Its units in ID order.
    pub units: Vec<String>,
    /// The highest wave of its units; 0 for a checkpoint with no unit.
    pub waves: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    /// Every unit, in ID order.
    pub units: Vec<UnitPlace>,
    /// Every checkpoint, in plan order.
    pub checkpoints: Vec<CheckpointPlace>,
    /// The first checkpoint in flight, else the first planned, else the last; None for no checkpoint.
    pub current: Option<String>,
}

impl Model {
    pub fn unit(&self, id: &str) -> Option<&UnitPlace> {
        self.units.iter().find(|u| u.id == id)
    }
    pub fn checkpoint(&self, id: &str) -> Option<&CheckpointPlace> {
        self.checkpoints.iter().find(|c| c.id == id)
    }
}

/// Unit IDs in the order of their numbers, so U-2 comes before U-10; IDs with no number go by text.
pub fn id_order(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |x: &str| {
        let n = x.rsplit('-').next().and_then(|d| d.parse::<u64>().ok());
        (
            x.split('-').next().unwrap_or("").to_string(),
            n,
            x.to_string(),
        )
    };
    key(a).cmp(&key(b))
}

/// The checkpoint model of a plan on a replayed run log.
pub fn model(pl: &Plan, st: &State) -> Model {
    let waves = unit_waves(pl);
    let mut units: Vec<UnitPlace> = pl
        .units
        .iter()
        .map(|u| {
            let id = s(u, "id").to_string();
            let k = s(u, "checkpoint").to_string();
            let missing_link = previous(pl, &k)
                .filter(|prev| !str_list(u, "depends_on").iter().any(|d| d == prev));
            UnitPlace {
                wave: waves.get(&id).copied().unwrap_or(1),
                id,
                checkpoint: k,
                missing_link,
            }
        })
        .collect();
    units.sort_by(|a, b| id_order(&a.id, &b.id));
    let checkpoints: Vec<CheckpointPlace> = pl
        .checkpoints
        .iter()
        .map(|c| {
            let id = s(c, "id").to_string();
            let mine: Vec<&UnitPlace> = units.iter().filter(|u| u.checkpoint == id).collect();
            CheckpointPlace {
                state: checkpoint_state(pl, st, &id),
                waves: mine.iter().map(|u| u.wave).max().unwrap_or(0),
                units: mine.iter().map(|u| u.id.clone()).collect(),
                id,
            }
        })
        .collect();
    let in_flight = |c: &&CheckpointPlace| !matches!(c.state, "planned" | "landed");
    let current = checkpoints
        .iter()
        .find(in_flight)
        .or_else(|| checkpoints.iter().find(|c| c.state == "planned"))
        .or_else(|| checkpoints.last())
        .map(|c| c.id.clone());
    Model {
        units,
        checkpoints,
        current,
    }
}

/// The checkpoint just before `k` in plan order.
pub fn previous(pl: &Plan, k: &str) -> Option<String> {
    let i = pl.checkpoints.iter().position(|c| s(c, "id") == k)?;
    i.checked_sub(1)
        .map(|j| s(&pl.checkpoints[j], "id").to_string())
}

/// The first of the seven ordered rules of R-33 that holds on the run log.
pub fn checkpoint_state(pl: &Plan, st: &State, k: &str) -> &'static str {
    if st.closed.contains_key(k) {
        return "landed";
    }
    let sync = st.sync_open.as_ref().filter(|o| o.checkpoint == k);
    let fix = st.ck_fix.as_ref().filter(|f| f.checkpoint == k);
    let parked_fix = fix.is_some_and(|f| matches!(f.phase.as_str(), "parked" | "low"));
    let parked_sync = sync.is_some_and(|o| o.phase == "parked");
    if st.ck_review_parked.contains(k) || parked_fix || parked_sync {
        return "parked";
    }
    if fix.is_some() || sync.is_some() {
        return "fixing";
    }
    if st.ck_review_open.contains_key(k) {
        return "review";
    }
    let mine: Vec<&str> = pl
        .units
        .iter()
        .filter(|u| s(u, "checkpoint") == k)
        .map(|u| s(u, "id"))
        .collect();
    if !mine.is_empty() && mine.iter().all(|u| st.unit_state(u) == "landed") {
        return "verification";
    }
    if mine.iter().any(|u| !st.unit_state(u).is_empty()) {
        return "building";
    }
    "planned"
}

/// Each unit's wave within its checkpoint.
fn unit_waves(pl: &Plan) -> HashMap<String, u32> {
    let cp: HashMap<&str, &str> = pl
        .units
        .iter()
        .map(|u| (s(u, "id"), s(u, "checkpoint")))
        .collect();
    let deps: HashMap<&str, Vec<String>> = pl
        .units
        .iter()
        .map(|u| {
            let id = s(u, "id");
            let same = str_list(u, "depends_on")
                .into_iter()
                .filter(|d| d != id && cp.get(d.as_str()) == cp.get(id))
                .collect();
            (id, same)
        })
        .collect();
    fn wave(
        id: &str,
        deps: &HashMap<&str, Vec<String>>,
        memo: &mut HashMap<String, u32>,
        open: &mut Vec<String>,
    ) -> u32 {
        if let Some(w) = memo.get(id) {
            return *w;
        }
        if open.iter().any(|o| o == id) {
            return 0; // a cycle: the plan check refuses it, the model stays total
        }
        open.push(id.to_string());
        let w = deps
            .get(id)
            .into_iter()
            .flatten()
            .map(|d| wave(d, deps, memo, open))
            .max()
            .unwrap_or(0)
            + 1;
        open.pop();
        memo.insert(id.to_string(), w);
        w
    }
    let mut memo = HashMap::new();
    for id in deps.keys() {
        wave(id, &deps, &mut memo, &mut Vec::new());
    }
    memo
}

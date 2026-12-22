//! The human's standing targets (R-110, D-206, C-36): the measures the engine computes from a plan or
//! from an amendment, and each target of the space's `[targets]` policy section read against them.
//! A target acts only when the space sets it; a space with none sees no change.

use super::Plan;
use crate::policy::Policy;
use crate::refusal::{refuse_owned, R};
use crate::store::{s, str_list};
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Which side of its bound a measure must stay on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    AtLeast,
    AtMost,
}

impl Direction {
    /// The words a person reads.
    pub fn words(self) -> String {
        match self {
            Direction::AtLeast => t("standing_targets.direction.at_least", &[]),
            Direction::AtMost => t("standing_targets.direction.at_most", &[]),
        }
    }
}

pub const PLAN_WAVE_WIDTH: &str = "plan_wave_width";
pub const UNIT_ESTIMATE: &str = "unit_estimate";
pub const AMENDMENT_UNITS: &str = "amendment_units";

/// The list of measures the engine computes, each with its direction.
pub const MEASURES: [(&str, Direction); 3] = [
    (PLAN_WAVE_WIDTH, Direction::AtLeast),
    (UNIT_ESTIMATE, Direction::AtMost),
    (AMENDMENT_UNITS, Direction::AtMost),
];

/// The direction of a measure of the list, or `None` for a name that is not on it.
pub fn direction_of(measure: &str) -> Option<Direction> {
    MEASURES
        .iter()
        .find(|(m, _)| *m == measure)
        .map(|(_, d)| *d)
}

/// The names on the list, as a person reads them.
pub fn measure_names() -> String {
    MEASURES
        .iter()
        .map(|(m, _)| *m)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A bound as the policy check wants it: a whole number above zero.
pub fn whole_bound(v: &toml::Value) -> Option<i64> {
    match v {
        toml::Value::Integer(i) if *i > 0 => Some(*i),
        _ => None,
    }
}

/// One standing target read against a plan or an amendment.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub measure: &'static str,
    pub direction: Direction,
    pub bound: i64,
    /// `None` when there is nothing to measure here: an empty plan, a plan whose units hold no estimate,
    /// or the amendment's measure read where no amendment is in hand.
    pub value: Option<i64>,
    pub met: bool,
}

impl Reading {
    fn new(measure: &'static str, direction: Direction, bound: i64, value: Option<i64>) -> Reading {
        let met = match (value, direction) {
            (None, _) => true,
            (Some(v), Direction::AtLeast) => v >= bound,
            (Some(v), Direction::AtMost) => v <= bound,
        };
        Reading {
            measure,
            direction,
            bound,
            value,
            met,
        }
    }

    /// The line `bf plan check` prints.
    pub fn line(&self) -> String {
        let value = match self.value {
            Some(v) => v.to_string(),
            None if self.measure == AMENDMENT_UNITS => {
                return t(
                    "standing_targets.line.amendment",
                    &[
                        ("measure", self.measure),
                        ("direction", &self.direction.words()),
                        ("bound", &self.bound.to_string()),
                    ],
                )
            }
            None => t("standing_targets.value.none", &[]),
        };
        let state = if self.met {
            t("standing_targets.state.met", &[])
        } else {
            t("standing_targets.state.missed", &[])
        };
        t(
            "standing_targets.line",
            &[
                ("measure", self.measure),
                ("value", &value),
                ("direction", &self.direction.words()),
                ("bound", &self.bound.to_string()),
                ("state", &state),
            ],
        )
    }

    /// The target and its value, as a refusal names them.
    fn missed_text(&self) -> String {
        t(
            "standing_targets.missed.item",
            &[
                ("measure", self.measure),
                ("value", &self.value.unwrap_or_default().to_string()),
                ("direction", &self.direction.words()),
                ("bound", &self.bound.to_string()),
            ],
        )
    }

    pub fn json(&self) -> Value {
        json!({
            "measure": self.measure,
            "direction": match self.direction { Direction::AtLeast => "at_least", Direction::AtMost => "at_most" },
            "bound": self.bound,
            "value": self.value,
            "met": self.met,
        })
    }
}

/// The waves of a plan as `(units that have a wave, number of waves)`. A loaded plan keeps its waves;
/// a plan an amendment would leave (`Plan::edited`) has none worked out, so they are numbered here by the
/// same rule: a unit's wave is one more than the highest wave among the units it depends on.
fn wave_counts(pl: &Plan) -> (usize, usize) {
    if !pl.wave.is_empty() {
        let w = pl.waves();
        return (w.values().map(|v| v.len()).sum(), w.len());
    }
    let ids: BTreeSet<String> = pl.units.iter().map(|u| s(u, "id").to_string()).collect();
    let deps: BTreeMap<String, Vec<String>> = pl
        .units
        .iter()
        .map(|u| {
            let id = s(u, "id").to_string();
            let d = str_list(u, "depends_on")
                .into_iter()
                .filter(|x| ids.contains(x) && *x != id)
                .collect();
            (id, d)
        })
        .collect();
    let mut wave: HashMap<String, u32> = HashMap::new();
    let mut remaining: Vec<&String> = deps.keys().collect();
    loop {
        let before = remaining.len();
        let mut next = Vec::new();
        for id in remaining {
            if deps[id].iter().all(|d| wave.contains_key(d)) {
                let w = deps[id].iter().map(|d| wave[d]).max().unwrap_or(0) + 1;
                wave.insert(id.clone(), w);
            } else {
                next.push(id);
            }
        }
        remaining = next;
        if remaining.is_empty() || remaining.len() == before {
            break;
        }
    }
    let distinct: BTreeSet<u32> = wave.values().copied().collect();
    (wave.len(), distinct.len())
}

/// `plan_wave_width` (at least): the units of the plan divided by the number of its waves, rounded
/// down. `None` for a plan with no wave.
pub fn plan_wave_width(pl: &Plan) -> Option<i64> {
    let (units, waves) = wave_counts(pl);
    (waves > 0).then(|| (units / waves) as i64)
}

/// `unit_estimate` (at most): the `estimate` of the largest unit. `None` when no unit has one.
pub fn unit_estimate(pl: &Plan) -> Option<i64> {
    pl.units
        .iter()
        .filter_map(|u| u.get("estimate").and_then(|e| e.as_u64()))
        .max()
        .map(|e| e as i64)
}

/// `amendment_units` (at most): the unit IDs the amendment adds, changes or removes against the
/// approved plan's units. The amendment is read through the plan it would leave (`leaving`: the records
/// of `amend::Edit::load`, with the amendment's operations applied, over the approved plan): a unit
/// only one of the two holds is added or removed, and a unit both hold that differs is changed.
pub fn amendment_units(approved: &Plan, leaving: &Plan) -> i64 {
    let by_id = |pl: &'_ Plan| -> BTreeMap<String, Value> {
        pl.units
            .iter()
            .map(|u| (s(u, "id").to_string(), u.clone()))
            .collect()
    };
    let (was, now) = (by_id(approved), by_id(leaving));
    let ids: BTreeSet<&String> = was.keys().chain(now.keys()).collect();
    ids.into_iter()
        .filter(|id| was.get(*id) != now.get(*id))
        .count() as i64
}

/// Each target the policy holds, read against `pl`. With `approved` (the plan in force before an
/// amendment, `pl` being the plan the amendment would leave) `amendment_units` is measured too; without
/// it that target has no value to read. A name not on the list or a bound that is not a whole number
/// above zero is left out: the policy check refuses both when the file is accepted.
pub fn readings(pol: &Policy, pl: &Plan, approved: Option<&Plan>) -> Vec<Reading> {
    let mut out = Vec::new();
    for (measure, direction) in MEASURES {
        let Some(bound) = pol.targets.get(measure).and_then(whole_bound) else {
            continue;
        };
        let value = match measure {
            PLAN_WAVE_WIDTH => plan_wave_width(pl),
            UNIT_ESTIMATE => unit_estimate(pl),
            _ => approved.map(|a| amendment_units(a, pl)),
        };
        out.push(Reading::new(measure, direction, bound, value));
    }
    out
}

/// The refusal of a plan or an amendment's plan that misses a target, naming each target and its value;
/// `Ok` when every one is met. `amend` names the amendment when the plan is the one it would leave.
pub fn refuse_if_missed(readings: &[Reading], amend: Option<&str>) -> R<()> {
    let missed: Vec<&Reading> = readings.iter().filter(|r| !r.met).collect();
    if missed.is_empty() {
        return Ok(());
    }
    let list = missed
        .iter()
        .map(|r| r.missed_text())
        .collect::<Vec<_>>()
        .join("; ");
    let count = missed.len().to_string();
    let mut steps: Vec<String> = missed
        .iter()
        .map(|r| {
            let (key, amend) = match (r.measure, amend) {
                (AMENDMENT_UNITS, Some(a)) => ("standing_targets.missed.amendment_fix", a),
                _ => ("standing_targets.missed.fix", ""),
            };
            t(
                key,
                &[
                    ("measure", r.measure),
                    ("amend", amend),
                    ("direction", &r.direction.words()),
                    ("bound", &r.bound.to_string()),
                ],
            )
        })
        .collect();
    steps.push(t("standing_targets.missed.human", &[]));
    let (refused, worked) = match amend {
        Some(a) => (
            t("standing_targets.missed.refused.amend", &[("amend", a)]),
            t("standing_targets.missed.worked.amend", &[("amend", a)]),
        ),
        None => (
            t("standing_targets.missed.refused.plan", &[]),
            t("standing_targets.missed.worked.plan", &[]),
        ),
    };
    Err(refuse_owned(
        refused,
        t(
            "standing_targets.missed.because",
            &[("count", &count), ("list", &list)],
        ),
        steps,
        worked,
    ))
}

/// The plan's refusal for the plan gate and `bf plan check`: every target the space sets, read against
/// the plan.
pub fn refuse_if_plan_misses(p: &crate::store::Project, pl: &Plan) -> R<()> {
    refuse_if_missed(&readings(&p.policy, pl, None), None)
}

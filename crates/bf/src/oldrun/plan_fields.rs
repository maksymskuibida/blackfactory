//! The fields of an approved record that only served the plan of the old flow: which records it pointed at, how it was ranked, in
//! which stage it was made and by whom, and when a question was answered. A unit of such a field may be named like any other. One
//! that no item names is no gap when it is exactly what such a field was for: an id, a word of a fixed list, a number or a
//! time. It goes by this list then, and the facts, the check and the page of the gate say so, the page with its values.
//! Anything else in such a field was written by somebody and stays a gap.
//!
//! `title`, `layer`, `layers`, `protects`, `measure`, `options` and `rejected` are not in the list. They can say where a claim holds, or
//! what the human decided.

use super::facts::Facts;
use super::units::Unit;
use crate::strings::t;
use std::collections::{BTreeMap, BTreeSet};

/// What stands in a field.
#[derive(Clone, Copy)]
enum Holds {
    /// A list of ids. One of another intent has the name of that intent and a colon before it.
    Ids,
    Words(&'static [&'static str]),
    Number,
    Time,
}

/// The fields, each with what the old engine wrote there.
const FIELDS: &[(&str, Holds)] = &[
    ("links", Holds::Ids),
    (DEPENDS_ON, Holds::Ids),
    (
        "label",
        Holds::Words(&["critical", "high", "medium", "low", "core", "main", "minor"]),
    ),
    (
        // `close` is the stage of the questions that asked the human to accept a legal finding.
        "stage",
        Holds::Words(&[
            "idea",
            "requirements",
            "ui",
            "architecture",
            "plan",
            "build",
            "close",
        ]),
    ),
    ("maker", Holds::Words(&["human", "agent"])),
    ("answered_at", Holds::Time),
    ("answered_turn", Holds::Number),
    ("answer_kind", Holds::Words(&["single", "multi", "text"])),
];

/// The one field whose values can say something of a claim: what it needs has to hold too. So the page tells who needs what.
const DEPENDS_ON: &str = "depends_on";

/// Whether the unit only served the plan: it stands in one of these fields and is exactly what belongs there.
pub fn is_of_plan(unit: &Unit) -> bool {
    value(unit).is_some()
}

/// What the unit holds, when it only served the plan.
fn value(unit: &Unit) -> Option<&str> {
    let (_, holds) = FIELDS.iter().find(|(name, _)| *name == unit.field)?;
    let text = unit.text.as_str();
    let is = match holds {
        Holds::Ids => {
            let (number, id) = text.split_once(". ")?;
            return (is_number(number) && is_link(id) && unit.under.is_empty()).then_some(id);
        }
        Holds::Words(all) => all.contains(&text),
        Holds::Number => is_number(text),
        Holds::Time => {
            let plain = |c: char| c.is_ascii_digit() || "TZ:.+-".contains(c);
            text.chars().all(plain) && crate::util::secs_of(text).is_some()
        }
    };
    (is && unit.under.is_empty()).then_some(text)
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

fn is_id(text: &str) -> bool {
    text.split_once('-').is_some_and(|(letters, n)| {
        is_number(n) && !letters.is_empty() && letters.chars().all(|c| c.is_ascii_uppercase())
    })
}

fn is_link(text: &str) -> bool {
    let of_name = |c: char| c.is_ascii_alphanumeric() || "-_./".contains(c);
    match text.split_once(':') {
        Some((intent, id)) => !intent.is_empty() && intent.chars().all(of_name) && is_id(id),
        None => is_id(text),
    }
}

/// What a value is, for a sum of many.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    /// The id of an approved record of this kind.
    IdOf(String),
    /// The id of a record that a later approval left out.
    IdOfDropped,
    /// An id that is not among the approved ones of this run.
    IdOfOther,
    /// The word, number or time itself.
    Word(String),
}

/// The values of one kind: how many, and for ids each with how often it stands there.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Group {
    pub what: Value,
    pub units: usize,
    pub ids: BTreeMap<String, usize>,
}

/// How many units of a field no item names, and what they hold.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Sum {
    pub field: String,
    pub units: usize,
    /// The approved texts that they stand in.
    pub texts: usize,
    pub values: Vec<Group>,
    /// For `depends_on`, each record with the ids that it needs.
    pub needs: BTreeMap<String, Vec<String>>,
}

/// The sums of these units, one for each field that has any, in the order of the list. Each comes with the id of its text.
pub fn sums<'a>(facts: &Facts, units: impl Iterator<Item = (&'a str, &'a Unit)>) -> Vec<Sum> {
    let approved = facts
        .approved
        .iter()
        .map(|a| (a.id.as_str(), a.kind.as_str()));
    let kinds: BTreeMap<&str, &str> = approved.collect();
    let dropped: BTreeSet<&str> = facts.dropped.iter().map(|d| d.id.as_str()).collect();
    let what = |field: &str, value: &str| match kinds.get(value) {
        _ if !matches!(holds(field), Some(Holds::Ids)) => Value::Word(value.to_string()),
        Some(kind) => Value::IdOf(kind.to_string()),
        None if dropped.contains(value) => Value::IdOfDropped,
        None => Value::IdOfOther,
    };
    let mut of_field: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for (id, unit) in units {
        if let Some(value) = value(unit) {
            of_field.entry(&unit.field).or_default().push((id, value));
        }
    }
    let sum = |field: &'static str| {
        let all = of_field.get(field)?;
        let mut groups: BTreeMap<Value, BTreeMap<String, usize>> = BTreeMap::new();
        let mut needs: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (id, value) in all {
            let of = groups.entry(what(field, value)).or_default();
            *of.entry(value.to_string()).or_default() += 1;
            if field == DEPENDS_ON {
                needs
                    .entry(id.to_string())
                    .or_default()
                    .push(value.to_string());
            }
        }
        let group = |(what, ids): (Value, BTreeMap<String, usize>)| Group {
            units: ids.values().sum(),
            ids: match what {
                Value::Word(_) => BTreeMap::new(),
                _ => ids,
            },
            what,
        };
        let texts: BTreeSet<&str> = all.iter().map(|(id, _)| *id).collect();
        let mut sum = Sum {
            field: field.to_string(),
            units: all.len(),
            texts: texts.len(),
            values: groups.into_iter().map(group).collect(),
            needs,
        };
        sum.order();
        Some(sum)
    };
    FIELDS.iter().filter_map(|(field, _)| sum(field)).collect()
}

fn holds(field: &str) -> Option<Holds> {
    let found = FIELDS.iter().find(|(name, _)| *name == field);
    found.map(|(_, holds)| *holds)
}

/// The sums of two runs that move to one intent. No id is approved in both.
pub fn add(all: &mut Vec<Sum>, more: Vec<Sum>) {
    for sum in more {
        let Some(same) = all.iter_mut().find(|s| s.field == sum.field) else {
            all.push(sum);
            continue;
        };
        same.units += sum.units;
        same.texts += sum.texts;
        same.needs.extend(sum.needs);
        for group in sum.values {
            match same.values.iter_mut().find(|g| g.what == group.what) {
                Some(have) => {
                    have.units += group.units;
                    for (id, n) in group.ids {
                        *have.ids.entry(id).or_default() += n;
                    }
                }
                None => same.values.push(group),
            }
        }
        same.order();
    }
}

impl Sum {
    /// The values that stand there most often come first.
    fn order(&mut self) {
        self.values.sort_by_key(|g| std::cmp::Reverse(g.units));
    }

    /// The field with its counts, in one line.
    pub fn line(&self) -> String {
        let (n, texts) = (self.units.to_string(), self.texts.to_string());
        let of = [("field", &*self.field), ("n", &*n), ("texts", &*texts)];
        t("oldrun.plan_fields.sum", &of)
    }

    /// Each value with how often it stands there. Ids are on one line for each kind of record, and what a record needs has a line
    /// of its own.
    pub fn values(&self) -> String {
        let line = |g: &Group| {
            let ids = g.ids.iter().map(|(id, n)| match n {
                1 => id.clone(),
                _ => t(
                    "oldrun.plan_fields.times",
                    &[("id", id), ("n", &n.to_string())],
                ),
            });
            let ids = ids.collect::<Vec<_>>().join(", ");
            let (key, of) = match &g.what {
                Value::IdOf(kind) => ("oldrun.plan_fields.id_of", kind.as_str()),
                Value::IdOfDropped => ("oldrun.plan_fields.id_of_dropped", ""),
                Value::IdOfOther => ("oldrun.plan_fields.id_of_other", ""),
                Value::Word(word) => ("oldrun.plan_fields.word", word.as_str()),
            };
            t(
                key,
                &[("of", of), ("n", &g.units.to_string()), ("ids", &ids)],
            )
        };
        let need = |(id, all): (&String, &Vec<String>)| {
            t(
                "oldrun.plan_fields.needs",
                &[("id", id), ("ids", &all.join(", "))],
            )
        };
        let lines = self
            .values
            .iter()
            .map(line)
            .chain(self.needs.iter().map(need));
        lines.collect::<Vec<_>>().join("\n")
    }
}

/// The sums of all such fields of the run, whether an item names them or not.
pub fn of_run(facts: &Facts) -> Vec<Sum> {
    let texts = super::pairs::approved_texts(facts);
    let units = texts.iter();
    sums(
        facts,
        units.flat_map(|(id, old)| old.units.iter().map(move |u| (id.as_str(), u))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oldrun::facts::{Approved, Dropped};
    use serde_json::json;

    fn facts(record: serde_json::Value) -> Facts {
        let of = |id: &str, kind: &str, record| Approved {
            id: id.into(),
            kind: kind.into(),
            record: Some(record),
            ..Approved::default()
        };
        Facts {
            approved: vec![
                of("R-1", "requirement", record),
                of("D-1", "decision", json!({"title": "T", "label": "high"})),
            ],
            dropped: vec![Dropped {
                id: "R-9".into(),
                ..Dropped::default()
            }],
            ..Facts::default()
        }
    }

    #[test]
    fn the_values_are_counted_and_each_id_is_told_with_what_it_points_at() {
        let record = json!({"title": "T", "links": ["D-1", "D-1", "R-1", "R-9", "pay:TH-3"], "label": "high", "answered_turn": 12,
            "answered_at": "2026-02-03T08:00:00Z", "depends_on": ["D-1", "X-9"], "layer": "engine"});
        let all = of_run(&facts(record));
        let said: Vec<String> = all
            .iter()
            .map(|s| [s.line(), s.values()].join("\n"))
            .collect();
        let expected = [
            "links: 5 in 1 texts\nrecords of kind decision: 2 (D-1 2 times)\nrecords of kind requirement: 1 (R-1)\nrecords that a later approval left out: 1 (R-9)\nrecords that are not among the approved ones of this run: 1 (pay:TH-3)",
            "depends_on: 2 in 1 texts\nrecords of kind decision: 1 (D-1)\nrecords that are not among the approved ones of this run: 1 (X-9)\nR-1 depends on D-1, X-9",
            "label: 2 in 2 texts\nhigh: 2",
            "answered_at: 1 in 1 texts\n2026-02-03T08:00:00Z: 1",
            "answered_turn: 1 in 1 texts\n12: 1",
        ];
        assert_eq!(said, expected);
        let mut both = all.clone();
        add(&mut both, all.clone());
        assert_eq!(both.len(), 5);
        assert_eq!(
            (both[0].units, both[0].texts, both[0].values[0].units),
            (10, 2, 4)
        );
        assert_eq!(both[0].values[0].ids["D-1"], 4);
    }

    #[test]
    fn what_does_not_belong_in_such_a_field_is_no_plan() {
        let of_plan = |record: serde_json::Value| -> usize {
            let units = super::super::units::units(&facts(record).approved[0]);
            units.iter().filter(|u| is_of_plan(u)).count()
        };
        for record in [
            json!({"label": "only at night"}),
            json!({"label": "Never. Externally."}),
            json!({"label": {"Only at night": true}}),
            json!({"label": ["high"]}),
            json!({"label": "High"}),
            json!({"stage": "2024."}),
            json!({"stage": "never"}),
            json!({"stage": "close to never"}),
            json!({"label": "close"}),
            json!({"maker": "nobody"}),
            json!({"links": ["R-1, but not its limits", "R-", "-1", "r-1", ":R-1", "not this:R-1"]}),
            json!({"links": "R-1"}),
            json!({"depends_on": [{"but not its limits": "D-1"}, ["D-1"], {"R-1": null}]}),
            json!({"depends_on": ["Never:"]}),
            json!({"answered_turn": -3}),
            json!({"answered_turn": "12 or so"}),
            json!({"answered_at": "90-DAYS-NOT-LONGER"}),
            json!({"answered_at": "2026-02-03"}),
            json!({"answer_kind": "none"}),
            json!({"layer": "high"}),
        ] {
            assert_eq!(of_plan(record.clone()), 0, "{record}");
        }
        // What stands below a line that leads in to it is not alone any more.
        assert_eq!(of_plan(json!({"links": ["R-1", "Never these:", "R-2"]})), 1);
        for record in [
            json!({"links": ["R-1", "pay:TH-3"], "depends_on": ["C-2"]}),
            json!({"stage": "ui", "maker": "agent", "answer_kind": "multi"}),
            json!({"stage": "close", "answered_turn": 7, "answer_kind": "text"}),
            json!({"answered_turn": 7, "answered_at": "2026-02-03T08:00:00Z", "label": "core"}),
        ] {
            assert_eq!(of_plan(record.clone()), 3, "{record}");
        }
    }
}

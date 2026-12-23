//! The facts of some ids or of one kind. The facts of a large run are megabytes, and whoever writes one promise
//! needs those of a few ids.

use super::facts::{Checkpoints, Facts, Finding, Text, Unit, Units};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

/// What was asked for: any of these ids, and of this kind. With no id every id counts, and with no kind every kind.
#[derive(Debug, Clone, Default)]
pub struct Asked {
    pub ids: Vec<String>,
    pub kind: Option<String>,
}

/// The facts that hold neither ids nor a kind. They are left out of what is narrowed. What cannot be read is
/// not among them: a newer text of any id may be in it.
const OTHER: &[&str] = &["simulated_approvals", "pages", "absent", "unrecorded"];

impl Asked {
    pub fn all(&self) -> bool {
        self.ids.is_empty() && self.kind.is_none()
    }

    fn id(&self, id: &str) -> bool {
        self.ids.is_empty() || self.ids.iter().any(|x| x == id)
    }

    fn kind(&self, kind: &str) -> bool {
        let asked = self.kind.as_deref();
        asked.is_none_or(|k| k.trim().eq_ignore_ascii_case(kind))
    }

    /// A finding is named by its checkpoint, by its id or by both.
    fn finding(&self, f: &Finding) -> bool {
        self.id(&f.checkpoint) || self.id(&f.id) || self.id(&whole_id(f))
    }

    /// The facts that are left. An amendment, a decision and a verdict of the judge are found by each id they are about.
    pub fn of(&self, f: &Facts) -> Facts {
        let mut f = f.clone();
        f.approved.retain(|a| self.id(&a.id) && self.kind(&a.kind));
        f.changed_by_judge
            .retain(|c| self.id(&c.id) && self.kind(&c.kind));
        f.dropped.retain(|d| self.id(&d.id) && self.kind(&d.kind));
        f.gates.retain(|g| self.id(&g.gate) && self.kind("gate"));
        f.amendments.retain(|a| {
            let mut about = [&a.amend].into_iter().chain(&a.ids).chain(&a.covers);
            self.kind("amendment")
                && (about.any(|x| self.id(x)) || a.pending.iter().any(|e| self.id(&e.id)))
        });
        // The kind `decision` is that of a record of the design, so these are found by id only.
        f.decisions.retain(|d| {
            self.kind.is_none() && (self.ids.is_empty() || d.about.values().any(|v| self.about(v)))
        });
        f.answers
            .retain(|a| self.id(&a.question) && self.kind("question"));
        f.rules.retain(|r| self.id(&r.id) && self.kind("rule"));
        f.by_hand.retain(|x| self.id(&x.id) && self.kind("rule"));
        f.findings
            .retain(|x| self.finding(x) && self.kind("finding"));
        f.judged
            .retain(|j| self.kind.is_none() && self.id(&j.subject));
        f.units = self.units(f.units);
        f.checkpoints = self.checkpoints(f.checkpoints);
        f
    }

    fn about(&self, v: &Value) -> bool {
        match v {
            Value::String(x) => self.id(x),
            Value::Array(list) => list.iter().any(|x| self.about(x)),
            _ => false,
        }
    }

    fn units(&self, mut u: Units) -> Units {
        let unit = |u: &Unit| self.id(&u.unit) && self.kind("unit");
        u.landed.retain(unit);
        u.started_not_landed.retain(unit);
        u.parked.retain(unit);
        let id = |x: &String| self.id(x) && self.kind("unit");
        u.approved_never_started.retain(id);
        u.started_not_approved.retain(id);
        u
    }

    fn checkpoints(&self, mut c: Checkpoints) -> Checkpoints {
        let id = |x: &String| self.id(x) && self.kind("checkpoint");
        c.closed.retain(id);
        c.open.retain(id);
        c.not_started.retain(id);
        c.merged.retain(id);
        c.human_steps.retain(|h| id(&h.checkpoint));
        c
    }

    /// The ids asked for of which the run has nothing, of the kind asked for. `some` is what [`Asked::of`] left.
    pub fn missing(&self, some: &Facts) -> Vec<String> {
        let mut names = names(some);
        if self.kind.is_none() {
            names.extend(some.unread.iter().map(|x| x.id.clone()));
        }
        let nothing = |id: &&String| !names.contains(*id);
        self.ids.iter().filter(nothing).cloned().collect()
    }
}

/// Every id by which something of these facts is found.
fn names(f: &Facts) -> BTreeSet<String> {
    fn about(v: &Value, names: &mut BTreeSet<String>) {
        match v {
            Value::String(x) => {
                names.insert(x.clone());
            }
            Value::Array(list) => list.iter().for_each(|x| about(x, names)),
            _ => {}
        }
    }
    let mut names = BTreeSet::new();
    names.extend(f.approved.iter().map(|a| a.id.clone()));
    names.extend(f.changed_by_judge.iter().map(|c| c.id.clone()));
    names.extend(f.dropped.iter().map(|d| d.id.clone()));
    names.extend(f.gates.iter().map(|g| g.gate.clone()));
    for a in &f.amendments {
        names.insert(a.amend.clone());
        names.extend(a.ids.iter().chain(&a.covers).cloned());
        names.extend(a.pending.iter().map(|e| e.id.clone()));
    }
    let said = f.decisions.iter().flat_map(|d| d.about.values());
    said.for_each(|v| about(v, &mut names));
    names.extend(f.answers.iter().map(|a| a.question.clone()));
    names.extend(f.rules.iter().map(|r| r.id.clone()));
    names.extend(f.by_hand.iter().map(|x| x.id.clone()));
    for x in &f.findings {
        names.extend([x.checkpoint.clone(), x.id.clone(), whole_id(x)]);
    }
    names.extend(f.judged.iter().map(|j| j.subject.clone()));
    let u = &f.units;
    let units = [&u.landed, &u.started_not_landed, &u.parked];
    names.extend(units.into_iter().flatten().map(|u| u.unit.clone()));
    names.extend(u.approved_never_started.iter().cloned());
    names.extend(u.started_not_approved.iter().cloned());
    let c = &f.checkpoints;
    let checkpoints = [&c.closed, &c.open, &c.not_started, &c.merged];
    names.extend(checkpoints.into_iter().flatten().cloned());
    names
}

/// A finding with its checkpoint, as `K-5 r1.1`.
fn whole_id(f: &Finding) -> String {
    [f.checkpoint.as_str(), &f.id].join(" ")
}

/// Whether no list that can be narrowed holds anything.
pub fn empty(f: &Facts) -> bool {
    lists(f).is_empty()
}

/// Every kind the run has something of, as `--kind` takes it.
pub fn kinds(f: &Facts) -> Vec<String> {
    let mut kinds: BTreeSet<&str> = BTreeSet::new();
    kinds.extend(f.approved.iter().map(|a| a.kind.as_str()));
    kinds.extend(f.changed_by_judge.iter().map(|c| c.kind.as_str()));
    kinds.extend(f.dropped.iter().map(|d| d.kind.as_str()));
    let own = [
        "gate",
        "amendment",
        "question",
        "rule",
        "finding",
        "unit",
        "checkpoint",
    ];
    kinds.extend(own.into_iter().filter(|kind| {
        let one = Asked {
            ids: Vec::new(),
            kind: Some((*kind).to_string()),
        };
        !empty(&one.of(f))
    }));
    kinds.remove("");
    kinds.into_iter().map(str::to_string).collect()
}

/// The ids whose kind the log does not say, when a kind was asked for: each may be of that kind.
pub fn no_kind(f: &Facts, asked: &Asked) -> Vec<String> {
    let approved = f.approved.iter().map(|a| (&a.id, &a.kind));
    let changed = f.changed_by_judge.iter().map(|c| (&c.id, &c.kind));
    let dropped = f.dropped.iter().map(|d| (&d.id, &d.kind));
    let ids: BTreeSet<&String> = approved
        .chain(changed)
        .chain(dropped)
        .filter(|(id, kind)| asked.kind.is_some() && kind.is_empty() && asked.id(id))
        .map(|(id, _)| id)
        .collect();
    ids.into_iter().cloned().collect()
}

/// The narrowed facts as JSON, with what was asked for, the ids that were not found and those of no known kind.
pub fn to_json(f: &Facts, asked: &Asked, missing: &[String], no_kind: &[String]) -> Value {
    let mut v = super::facts::to_json(f);
    if let Some(map) = v.as_object_mut() {
        map.retain(|name, _| !OTHER.contains(&name.as_str()));
        map.insert(
            "asked".into(),
            json!({"ids": asked.ids, "kind": asked.kind}),
        );
        map.insert("not_found".into(), json!(missing));
        map.insert("no_kind".into(), json!(no_kind));
    }
    v
}

/// The lists that hold something, each with its name and its entries.
pub fn lists(f: &Facts) -> Vec<(&'static str, Vec<Value>)> {
    let c = &f.checkpoints;
    let checkpoints = [
        ("closed", &c.closed),
        ("open", &c.open),
        ("not_started", &c.not_started),
    ];
    let checkpoints = checkpoints.into_iter().flat_map(|(state, ids)| {
        ids.iter().map(move |id| {
            let mut v = json!({"id": id, "state": state, "merged": c.merged.contains(id)});
            if let Some(h) = c.human_steps.iter().find(|h| h.checkpoint == *id) {
                v["human_step"] =
                    json!({"step": h.step, "why": h.why, "approved_by": h.approved_by});
            }
            v
        })
    });
    let u = &f.units;
    let units = [
        ("landed", &u.landed),
        ("started_not_landed", &u.started_not_landed),
        ("parked", &u.parked),
    ];
    let units = units.into_iter().flat_map(|(state, list)| {
        list.iter().map(move |u| {
            let mut v = json!(u);
            v["state"] = json!(state);
            v
        })
    });
    let never = u.approved_never_started.iter();
    let units = units.chain(never.map(|id| json!({"unit": id, "state": "approved_never_started"})));
    let of = |v: Value| v.as_array().cloned().unwrap_or_default();
    let all = [
        ("approved", of(json!(f.approved))),
        ("changed_by_judge", of(json!(f.changed_by_judge))),
        ("dropped", of(json!(f.dropped))),
        ("texts", texts(f)),
        ("gates", of(json!(f.gates))),
        ("amendments", of(json!(f.amendments))),
        ("decisions", of(json!(f.decisions))),
        ("answers", of(json!(f.answers))),
        ("rules", of(json!(f.rules))),
        ("by_hand", of(json!(f.by_hand))),
        ("findings", of(json!(f.findings))),
        ("units", units.collect()),
        ("checkpoints", checkpoints.collect()),
        ("judged", of(json!(f.judged))),
    ];
    all.into_iter().filter(|(_, l)| !l.is_empty()).collect()
}

/// Every approved text of each id that had more than one, oldest first, with who approved it.
fn texts(f: &Facts) -> Vec<Value> {
    let approved = f.approved.iter().map(|a| (&a.id, &a.texts));
    let changed = f.changed_by_judge.iter().map(|c| (&c.id, &c.texts));
    let dropped = f.dropped.iter().map(|d| (&d.id, &d.texts));
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (id, list) in approved.chain(changed).chain(dropped) {
        if list.len() < 2 || !seen.insert(id) {
            continue;
        }
        out.extend(list.iter().map(|t| {
            let mut v = json!(t);
            v["id"] = json!(id);
            v
        }));
    }
    out
}

/// The record that gives an id its title and kind where its entry holds none: the newest one of the human's texts.
/// The judge's words are no title of the human's, so theirs count only where the human has no text at all.
pub(super) fn their_record(list: &[Text]) -> Option<&Value> {
    let best = list
        .iter()
        .max_by_key(|t| (t.by == "human", t.record.is_some()));
    best.and_then(|t| t.record.as_ref())
}

/// An entry as lines of text: each field that holds something, and under it what it holds.
pub fn entry_lines(entry: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Value::Object(map) = entry {
        let mut map = map.clone();
        // They have a list of their own, so that a text of the judge stands under no heading of the human.
        map.remove("texts");
        fields(&map, "  ", &mut out);
    }
    if let Some(first) = out.first_mut() {
        first.replace_range(..2, "- ");
    }
    out
}

fn fields(map: &Map<String, Value>, indent: &str, out: &mut Vec<String>) {
    for (name, value) in map {
        field(&format!("{name}:"), value, indent, out);
    }
}

fn field(name: &str, value: &Value, indent: &str, out: &mut Vec<String>) {
    let deeper = format!("{indent}  ");
    match value {
        Value::Null => {}
        Value::String(x) if x.is_empty() => {}
        Value::String(x) => {
            let mut lines = x.lines().map(crate::strings::clean);
            out.push(format!(
                "{indent}{name} {}",
                lines.next().unwrap_or_default()
            ));
            out.extend(lines.map(|l| format!("{deeper}{l}")));
        }
        Value::Array(list) if list.is_empty() => {}
        Value::Array(list) => {
            out.push(format!("{indent}{name}"));
            for x in list {
                let at = out.len();
                match x {
                    Value::Object(map) => {
                        fields(map, &format!("{deeper}  "), out);
                        if let Some(first) = out.get_mut(at) {
                            let mark = deeper.len();
                            first.replace_range(mark..mark + 2, "- ");
                        }
                    }
                    other => field("-", other, &deeper, out),
                }
            }
        }
        Value::Object(map) if map.is_empty() => {}
        Value::Object(map) => {
            out.push(format!("{indent}{name}"));
            fields(map, &deeper, out);
        }
        other => out.push(format!("{indent}{name} {other}")),
    }
}

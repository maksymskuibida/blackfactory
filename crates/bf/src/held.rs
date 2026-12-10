//! What an open amendment holds (FU-144): its checkpoint operations, worked out on the plan as it will read
//! once the amendment is approved. The map draws that plan and marks what the operations make or move; the
//! amendment page lists the records they leave. Nothing here writes: until the approval the records on disk
//! are the plan in force. Only the data is made here. The words of a mark belong to the page.

use crate::amend::{edit_of, Edit};
use crate::events::State;
use crate::plan::Plan;
use crate::refusal::{Fail, R};
use crate::store::{s, Project};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The open amendment's operations, applied in memory.
pub struct Held {
    pub amend: String,
    pub status: String,
    pub ops: usize,
    /// The plan after the operations; None when they no longer fit the plan as it stands.
    pub edit: Option<Edit>,
    /// Why they do not fit, in the engine's own words; empty when they do.
    pub problem: String,
}

/// The held operations of the open (or narrowed) amendment, if it holds any.
pub fn of(p: &Project, st: &State) -> R<Option<Held>> {
    let Some(a) = st
        .amends
        .iter()
        .find(|a| matches!(a.status.as_str(), "open" | "narrowed") && !a.ops.is_empty())
    else {
        return Ok(None);
    };
    let (edit, problem) = match edit_of(p, st, &a.ops) {
        Ok(e) => (Some(e), String::new()),
        Err(Fail::Refused(r)) => (None, r.because),
        Err(Fail::Error(e)) => return Err(Fail::Error(e)),
    };
    Ok(Some(Held {
        amend: a.id.clone(),
        status: a.status.clone(),
        ops: a.ops.len(),
        edit,
        problem,
    }))
}

impl Held {
    /// The plan as it will read after approval, built on the plan in force.
    pub fn plan(&self, base: &Plan) -> Option<Plan> {
        let e = self.edit.as_ref()?;
        Some(base.edited(e.units.clone(), e.cps.clone(), e.checks.clone()))
    }

    /// Where a checkpoint of the disk plan is numbered after the approval.
    fn now_number(e: &Edit, old: &str) -> String {
        e.renames
            .iter()
            .find(|(o, _)| o == old)
            .map(|(_, n)| n.clone())
            .unwrap_or_else(|| old.to_string())
    }

    /// Each unit an operation moves onto another checkpoint: `{how: "moved", from, from_was?}`, where `from` is
    /// the checkpoint it came from as numbered after the approval and `from_was` its number now, when that differs.
    pub fn unit_marks(&self) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        let Some(e) = &self.edit else { return out };
        for u in &e.units {
            let id = s(u, "id");
            let Some(old) = e.disk_record(id) else {
                continue;
            };
            let was = s(old, "checkpoint");
            let from = Self::now_number(e, was);
            if from == s(u, "checkpoint") {
                continue;
            }
            let mut m = json!({"how": "moved", "from": from});
            if from != was {
                m["from_was"] = json!(was);
            }
            out.insert(id.to_string(), m);
        }
        out
    }

    /// Each checkpoint an operation makes (`new`), renumbers (`renumbered`, with `was`) or changes (`changed`,
    /// with `out`, the units that left it).
    pub fn checkpoint_marks(&self) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        let Some(e) = &self.edit else { return out };
        let marks = self.unit_marks();
        for k in &e.cps {
            let id = s(k, "id");
            let left: Vec<&String> = marks
                .iter()
                .filter(|(_, m)| m["from"] == id)
                .map(|(u, _)| u)
                .collect();
            let mark = if e.created.iter().any(|c| c == id) {
                json!({"how": "new"})
            } else if let Some((o, _)) = e.renames.iter().find(|(_, n)| n == id) {
                let mut m = json!({"how": "renumbered", "was": o});
                if !left.is_empty() {
                    m["out"] = json!(left);
                }
                m
            } else if e.disk_record(id) != Some(k) || !left.is_empty() {
                json!({"how": "changed", "out": left})
            } else {
                continue;
            };
            out.insert(id.to_string(), mark);
        }
        out
    }

    /// The page-level block of the map: what is held, by which amendment, and whether it fits.
    pub fn page(&self) -> Value {
        let mut v = json!({"amendment": self.amend, "status": self.status, "ops": self.ops,
            "applies": self.edit.is_some()});
        if !self.problem.is_empty() {
            v["problem"] = json!(self.problem);
        }
        if let Some(e) = &self.edit {
            v["gone"] = json!(e.removed);
        }
        v
    }

    /// The records the operations leave that differ from the disk, in the shape of an amendment page's
    /// changed list, each with its `mark`. A renumbered checkpoint keeps its old number as its ID and a new one
    /// is `new-K-n`, as on the run page; a checkpoint with no place left is `removed`.
    pub fn changes(&self) -> Vec<Value> {
        let mut out = Vec::new();
        let Some(e) = &self.edit else { return out };
        let (um, km) = (self.unit_marks(), self.checkpoint_marks());
        for r in e.changed() {
            let id = s(&r, "id").to_string();
            let mark = um
                .get(&id)
                .or_else(|| km.get(&id))
                .cloned()
                .unwrap_or(Value::Null);
            let (eid, how, was) = if let Some((old, _)) = e.renames.iter().find(|(_, n)| *n == id) {
                (old.clone(), "changed", e.disk_record(old).cloned())
            } else if e.created.contains(&id) || e.disk_record(&id).is_none() {
                (format!("new-{id}"), "new", None)
            } else {
                (id.clone(), "changed", e.disk_record(&id).cloned())
            };
            let mut mark = if mark.is_null() {
                Map::new()
            } else {
                mark.as_object().cloned().unwrap_or_default()
            };
            if how == "changed" && mark.is_empty() {
                mark.insert("how".into(), json!("changed"));
            }
            if mark.get("how").is_none() {
                mark.insert("how".into(), json!(how));
            }
            out.push(json!({"id": eid, "how": how, "kept": false, "record": r,
                "was": was.unwrap_or(Value::Null), "mark": mark}));
        }
        // A unit an operation puts on a new checkpoint under the number it already names reads the same as on
        // disk; it is still moved.
        for (id, m) in &um {
            if out.iter().any(|c| c["id"] == id.as_str()) {
                continue;
            }
            if let Some(u) = e.units.iter().find(|u| s(u, "id") == id) {
                out.push(
                    json!({"id": id, "how": "changed", "kept": false, "record": u,
                    "was": e.disk_record(id).cloned().unwrap_or(Value::Null), "mark": m}),
                );
            }
        }
        for id in &e.removed {
            if let Some(old) = e.disk_record(id) {
                out.push(
                    json!({"id": id, "how": "removed", "kept": false, "record": Value::Null,
                    "was": old, "mark": {"how": "gone"}}),
                );
            }
        }
        out
    }
}

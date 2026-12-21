//! What an open amendment holds (FU-144): its checkpoint operations, worked out on the plan as it will read
//! once the amendment is approved. The map draws that plan and marks what the operations make or move; the
//! amendment page lists the records they leave. Nothing here writes: until the approval the records on disk
//! are the plan in force. Only the data is made here. The words of a mark belong to the page.

use crate::amend::{edit_of, Edit};
use crate::events::State;
use crate::plan::Plan;
use crate::refusal::{Fail, R};
use crate::store::{s, Project};
use serde_json::{json, Value};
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
    /// The approved record of each ID on disk, the "before" of the page. A record whose approval kept no
    /// text has none here and reads as the file.
    approved: BTreeMap<String, Value>,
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
    let approved: BTreeMap<String, Value> = edit
        .as_ref()
        .map(|e| {
            e.disk_ids()
                .filter_map(|id| crate::amend::before_record(st, id).map(|r| (id.clone(), r)))
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(Held {
        approved,
        amend: a.id.clone(),
        status: a.status.clone(),
        ops: a.ops.len(),
        edit,
        problem,
    }))
}

impl Held {
    /// The "before" of a record: the approved one, else the file as it is now.
    fn was(&self, e: &Edit, id: &str) -> Option<Value> {
        self.approved
            .get(id)
            .cloned()
            .or_else(|| e.disk_record(id).cloned())
    }

    /// The plan as it will read after approval, built on the plan in force.
    pub fn plan(&self, base: &Plan) -> Option<Plan> {
        let e = self.edit.as_ref()?;
        Some(base.edited(e.units.clone(), e.cps.clone(), e.checks.clone()))
    }

    /// The number a checkpoint of the plan after the operations has in the plan in force; None for a new one.
    fn origin(e: &Edit, now: &str) -> Option<String> {
        if e.created.iter().any(|c| c == now) {
            return None;
        }
        Some(
            e.renames
                .iter()
                .find(|(_, n)| n == now)
                .map(|(o, _)| o.clone())
                .unwrap_or_else(|| now.to_string()),
        )
    }

    /// Each unit an operation moves onto another checkpoint: `{how: "moved", from, from_now?}`, where `from` is
    /// the checkpoint it was on, numbered as in the plan in force (the numbers of the records now), and
    /// `from_now` the same checkpoint numbered after the approval, left out when a merge takes it away.
    pub fn unit_marks(&self) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        let Some(e) = &self.edit else { return out };
        for u in &e.units {
            let id = s(u, "id");
            let Some(old) = e.disk_record(id) else {
                continue;
            };
            let was = s(old, "checkpoint");
            if Self::origin(e, s(u, "checkpoint")).as_deref() == Some(was) {
                continue;
            }
            let mut m = json!({"how": "moved", "from": was});
            // The checkpoint it came from, as numbered after the approval; none when it is merged away.
            if let Some(k) = e
                .cps
                .iter()
                .find(|k| Self::origin(e, s(k, "id")).as_deref() == Some(was))
            {
                m["from_now"] = json!(s(k, "id"));
            }
            out.insert(id.to_string(), m);
        }
        out
    }

    /// Each checkpoint an operation makes (`new`), renumbers (`renumbered`, with `was`, its number in the plan
    /// in force) or changes (`changed`). `out` lists the units that left it, by their ID.
    pub fn checkpoint_marks(&self) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        let Some(e) = &self.edit else { return out };
        let marks = self.unit_marks();
        for k in &e.cps {
            let id = s(k, "id");
            let origin = Self::origin(e, id);
            let left: Vec<&String> = marks
                .iter()
                .filter(|(_, m)| origin.as_deref().is_some_and(|o| m["from"] == o))
                .map(|(u, _)| u)
                .collect();
            let mark = match &origin {
                None => json!({"how": "new"}),
                Some(o) if o != id => {
                    let mut m = json!({"how": "renumbered", "was": o});
                    if !left.is_empty() {
                        m["out"] = json!(left);
                    }
                    m
                }
                Some(_) if e.disk_record(id) != Some(k) || !left.is_empty() => {
                    json!({"how": "changed", "out": left})
                }
                Some(_) => continue,
            };
            out.insert(id.to_string(), mark);
        }
        out
    }

    /// The checkpoints of the plan in force that no checkpoint after the operations stands for (a merge takes
    /// one into the checkpoint before it), by their number in the plan in force.
    pub fn gone(&self) -> Vec<String> {
        let Some(e) = &self.edit else { return vec![] };
        let kept: Vec<String> = e
            .cps
            .iter()
            .filter_map(|k| Self::origin(e, s(k, "id")))
            .collect();
        let mut gone: Vec<String> = e
            .disk_ids()
            .filter(|id| id.starts_with("K-") && !kept.contains(id))
            .cloned()
            .collect();
        gone.sort_by_key(|id| id.trim_start_matches("K-").parse::<u64>().unwrap_or(0));
        gone.dedup();
        gone
    }

    /// The page-level block of the map: what is held, by which amendment, and whether it fits.
    pub fn page(&self) -> Value {
        let mut v = json!({"amendment": self.amend, "status": self.status, "ops": self.ops,
            "applies": self.edit.is_some()});
        if !self.problem.is_empty() {
            v["problem"] = json!(self.problem);
        }
        if self.edit.is_some() {
            v["gone"] = json!(self.gone());
        }
        v
    }

    /// The records the operations leave that differ from the disk, in the shape of an amendment page's
    /// changed list, each with its `mark`. A renumbered checkpoint keeps its number in the plan in force as its
    /// ID, a new record is `new-<ID>` and a checkpoint merged away is `gone-<number in force>`, as on the run page.
    pub fn changes(&self) -> Vec<Value> {
        let mut out = Vec::new();
        let Some(e) = &self.edit else { return out };
        let (um, km) = (self.unit_marks(), self.checkpoint_marks());
        for r in e.changed() {
            let id = s(&r, "id").to_string();
            let kind = s(&r, "kind").to_string();
            let mut mark = um
                .get(&id)
                .or_else(|| km.get(&id))
                .and_then(|m| m.as_object().cloned())
                .unwrap_or_default();
            let (eid, how, was) = if let Some((old, _)) = e.renames.iter().find(|(_, n)| *n == id) {
                (old.clone(), "changed", self.was(e, old))
            } else if e.created.contains(&id) || e.disk_record(&id).is_none() {
                (format!("new-{id}"), "new", None)
            } else {
                (id.clone(), "changed", self.was(e, &id))
            };
            if mark.get("how").is_none() {
                mark.insert("how".into(), json!(how));
            }
            if mark.get("how") == Some(&json!("renumbered")) {
                mark.insert("now".into(), json!(id));
            }
            mark.insert("kind".into(), json!(kind));
            out.push(json!({"id": eid, "how": how, "kept": false, "record": r,
                "was": was.unwrap_or(Value::Null), "mark": mark}));
        }
        // A unit an operation puts on a new checkpoint under the number it already names reads the same as on
        // disk; it is still moved.
        for (id, m) in &um {
            if out.iter().any(|c| c["record"]["id"] == id.as_str()) {
                continue;
            }
            if let Some(u) = e.units.iter().find(|u| s(u, "id") == id) {
                let mut mark = m.clone();
                mark["kind"] = json!("unit");
                out.push(
                    json!({"id": id, "how": "changed", "kept": false, "record": u,
                    "was": self.was(e, id).unwrap_or(Value::Null), "mark": mark}),
                );
            }
        }
        for id in self.gone() {
            if let Some(old) = self.was(e, &id) {
                out.push(json!({"id": format!("gone-{id}"), "how": "removed", "kept": false,
                    "record": Value::Null, "was": old, "mark": {"how": "gone", "kind": "checkpoint"}}));
            }
        }
        out
    }
}

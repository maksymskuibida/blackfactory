//! The map page data (U-19, C-23): each checkpoint's wave lines, unit cards, edges, missing-link marks,
//! state, landed count, waves summary counts and the current checkpoint. The checkpoint model of
//! `plan::map` (D-61) works out waves, states and `current`; this module only shows them. It gives only
//! IDs, titles, states, counts and edges, never working copy paths, branch names or artifact links
//! (TH-13). It makes no refusal of its own, and an empty plan gives an empty map.

use super::shared::*;
use crate::events::State;
use crate::evidence;
use crate::plan::{self, map as model, Plan};
use crate::refusal::R;
use crate::store::{s, str_list, Project};
use crate::strings::t;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};

pub(crate) fn build(p: &Project, st: &State) -> R<Value> {
    let pl = plan::load(p)?;
    let rc = evidence::load_receipts(p)?;
    let states = state_map(p, &pl, st, &rc);
    // An open amendment's checkpoint operations: the map draws the plan as it will read after the approval,
    // with what they make or move marked (FU-144). Unit states are the ones of the plan in force.
    let held = crate::held::of(p, st)?;
    let shown = held.as_ref().and_then(|h| h.plan(&pl));
    let mut v = base(
        p,
        "map",
        "map",
        vec![
            t("cli.design.questions.crumb.all", &[]),
            p.config.project.clone(),
            t("view.map.title", &[]),
        ],
        ("", "info"),
        &t("view.map.title", &[]),
        "",
        vec![],
    );
    if let Some(o) = fields(shown.as_ref().unwrap_or(&pl), st, &states).as_object() {
        for (k, x) in o {
            v[k] = x.clone();
        }
    }
    if let Some(h) = &held {
        v["held"] = h.page();
        if shown.is_some() {
            mark(&mut v["units"], &h.unit_marks());
            mark(&mut v["checkpoints"], &h.checkpoint_marks());
        }
    }
    Ok(v)
}

/// Put each mark on the card or checkpoint of its ID, as the field `held`.
fn mark(list: &mut Value, marks: &BTreeMap<String, Value>) {
    for item in list.as_array_mut().into_iter().flatten() {
        if let Some(m) = item["id"].as_str().and_then(|id| marks.get(id)) {
            item["held"] = m.clone();
        }
    }
}

/// The rows this page kind adds to the index's state section. None: the map is a page of its own.
pub(crate) fn index_rows(_p: &Project, _st: &State) -> R<Vec<Value>> {
    Ok(Vec::new())
}

/// The map's own page data fields: `checkpoints`, `units`, `edges` and, for a plan with a checkpoint,
/// `current`. `states` holds each unit's engine state; a unit it does not name reads as planned.
pub fn fields(pl: &Plan, st: &State, states: &HashMap<String, String>) -> Value {
    let m = model::model(pl, st);
    let unit_state = |id: &str| -> String {
        states
            .get(id)
            .cloned()
            .unwrap_or_else(|| "planned".to_string())
    };
    let ck_ids: Vec<&str> = pl.checkpoints.iter().map(|c| s(c, "id")).collect();
    let ck_index = |k: &str| ck_ids.iter().position(|c| *c == k);
    let rec = |id: &str| pl.units.iter().find(|u| s(u, "id") == id);

    // Who waits for whom, by unit.
    let mut waits: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for u in &pl.units {
        for d in str_list(u, "depends_on") {
            if rec(&d).is_some() {
                waits.entry(d).or_default().push(s(u, "id").to_string());
            }
        }
    }
    for w in waits.values_mut() {
        w.sort_by(|a, b| model::id_order(a, b));
    }

    let mut edges: Vec<Value> = Vec::new();
    let mut units: Vec<Value> = Vec::new();
    for up in &m.units {
        let u = match rec(&up.id) {
            Some(u) => u,
            None => continue,
        };
        let stt = unit_state(&up.id);
        let mut needs: Vec<Value> = Vec::new();
        for d in str_list(u, "depends_on") {
            if let Some(dr) = rec(&d) {
                let dk = s(dr, "checkpoint").to_string();
                needs.push(json!({"id": d, "kind": "unit", "checkpoint": dk}));
                if dk == up.checkpoint {
                    edges.push(json!({"from": d, "to": up.id, "kind": "need"}));
                } else {
                    let (a, b) = (ck_index(&dk), ck_index(&up.checkpoint));
                    let crosses: Vec<&str> = match (a, b) {
                        (Some(a), Some(b)) if a < b => ck_ids[a..b].to_vec(),
                        _ => Vec::new(),
                    };
                    edges.push(json!({"from": d, "to": up.id, "kind": "past", "crosses": crosses}));
                }
            } else if ck_index(&d).is_some() {
                needs.push(json!({"id": d, "kind": "checkpoint"}));
                edges.push(json!({"from": d, "to": up.id, "kind": "from_checkpoint"}));
            }
        }
        let mut card = json!({
            "id": up.id,
            "checkpoint": up.checkpoint,
            "wave": up.wave,
            "title": s(u, "title"),
            "state": stt,
            "file_count": str_list(u, "files").len(),
            "files": str_list(u, "files"),
            "needs": needs,
            "waits": waits.get(&up.id).cloned().unwrap_or_default(),
        });
        if let Some(k) = &up.missing_link {
            card["missing_link"] = json!(k);
        }
        if matches!(stt.as_str(), "parked" | "blocked") {
            if let Some(us) = st.units.get(&up.id) {
                let why = if !us.parked_reason.is_empty() {
                    us.parked_reason.clone()
                } else {
                    us.blocked_note.clone()
                };
                if !why.is_empty() {
                    card["why"] = json!(why);
                }
            }
        }
        units.push(card);
    }

    let mut checkpoints: Vec<Value> = Vec::new();
    for (i, cp) in m.checkpoints.iter().enumerate() {
        let k = pl.checkpoints.iter().find(|c| s(c, "id") == cp.id);
        let mine: Vec<&model::UnitPlace> =
            m.units.iter().filter(|u| u.checkpoint == cp.id).collect();
        let mut wave_lines: Vec<Value> = Vec::new();
        for n in 1..=cp.waves {
            let ids: Vec<&str> = mine
                .iter()
                .filter(|u| u.wave == n)
                .map(|u| u.id.as_str())
                .collect();
            if !ids.is_empty() {
                wave_lines.push(json!({"n": n, "units": ids}));
            }
        }
        // The units no other unit of the checkpoint depends on: an edge runs from each into the line.
        let sinks: Vec<&str> = mine
            .iter()
            .filter(|u| {
                !mine
                    .iter()
                    .any(|o| rec(&o.id).is_some_and(|r| str_list(r, "depends_on").contains(&u.id)))
            })
            .map(|u| u.id.as_str())
            .collect();
        for u in &sinks {
            edges.push(json!({"from": u, "to": cp.id, "kind": "to_checkpoint"}));
        }
        let mut counts: Map<String, Value> = Map::new();
        let mut landed = 0;
        for u in &mine {
            let stt = unit_state(&u.id);
            if stt == "landed" {
                landed += 1;
            }
            let n = counts.get(&stt).and_then(|x| x.as_u64()).unwrap_or(0) + 1;
            counts.insert(stt, json!(n));
        }
        let checks: Vec<Value> = k
            .map(|k| str_list(k, "checks"))
            .unwrap_or_default()
            .iter()
            .map(|c| {
                let title = pl
                    .checks
                    .iter()
                    .find(|x| s(x, "id") == c)
                    .map(|x| s(x, "title"))
                    .unwrap_or("");
                json!({"id": c, "title": title})
            })
            .collect();
        let next = m.checkpoints.get(i + 1).map(|n| n.id.clone());
        checkpoints.push(json!({
            "id": cp.id,
            "title": k.map(|k| s(k, "title")).unwrap_or(""),
            "state": cp.state,
            "stops": k.is_some_and(crate::enforce::stops),
            "wave_count": wave_lines.len(),
            "unit_count": mine.len(),
            "landed": landed,
            "unit_states": counts,
            "waves": wave_lines,
            "units": mine.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(),
            "edges_in": sinks,
            "follows_all": true,
            "checks": checks,
            "next": next,
            "last": i + 1 == m.checkpoints.len(),
        }));
    }

    let mut out = json!({"checkpoints": checkpoints, "units": units, "edges": edges});
    if let Some(c) = &m.current {
        out["current"] = json!(c);
    }
    out
}

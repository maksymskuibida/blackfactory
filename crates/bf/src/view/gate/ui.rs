//! The ui gate's own data (C-20): each screen's states with artboard links, the mockup check result with
//! its hashes, stale mark and gaps, and the pinned findings. The gate module calls it for the ui stage only.

use crate::checks::review;
use crate::events::{MockupAttach, State};
use crate::mockup::{self, Gap, GapKind, GapReport};
use crate::refusal::R;
use crate::schema;
use crate::store::{s, Project};
use serde_json::{json, Value};

/// The marker that starts an artboard fragment of the canvas link (R-27).
pub const FRAGMENT: &str = "#artboard-";

/// Percent-encodes an artboard path for a fragment. Letters, digits, `-`, `_`, `.`, `~` and `/` stay as
/// they are and every other byte becomes `%XX`, so `#`, `?`, quotes, spaces and the like cannot leave the
/// fragment (TH-8).
pub fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The link of one artboard: the canvas link, then `#artboard-`, then the encoded path (R-27).
pub fn artboard_link(canvas: &str, artboard: &str) -> String {
    format!("{canvas}{FRAGMENT}{}", encode_path(artboard))
}

fn gap_kind_name(g: &Gap) -> &'static str {
    match g.kind {
        GapKind::NoArtboard => "no_artboard",
        GapKind::NoStates => "no_states",
        GapKind::MissingBoard => "not_in_snapshot",
    }
}

fn gap_json(g: &Gap) -> Value {
    json!({
        "kind": gap_kind_name(g),
        "screen": g.screen,
        "state": g.state,
        "artboard": g.artboard,
        "text": g.text(),
    })
}

/// The canvas link: the current snapshot's, else the latest attach's. No snapshot ever attached leaves it
/// empty, and then no artboard link is built.
fn canvas_link(st: &State) -> String {
    st.current_mockup()
        .map(|a| a.canvas.clone())
        .unwrap_or_default()
}

fn attach_of<'a>(st: &'a State, hash: &str) -> Option<&'a MockupAttach> {
    st.mockups.iter().rev().find(|a| a.hash == hash)
}

/// The text a record field holds, a list joined with newlines.
fn field_text(rec: &Value, field: &str) -> String {
    match rec.get(field) {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// One open pinned finding, before it is placed.
struct Pin {
    id: String,
    title: String,
    level: String,
    pin: Value,
}

fn open_pins(p: &Project) -> R<Vec<Pin>> {
    let mut out = Vec::new();
    let mut open_ids: std::collections::HashMap<String, std::collections::HashSet<String>> =
        Default::default();
    for f in p.list_records(schema::kind_by_name("finding"))? {
        if !f.get("pin").is_some_and(|x| x.is_object()) {
            continue;
        }
        // Open the engine's way: fixed, and accepted with the human's words, are closed.
        let subject = match s(&f, "amendment") {
            "" => s(&f, "gate").to_string(),
            a => a.to_string(),
        };
        if !open_ids.contains_key(&subject) {
            let ids: std::collections::HashSet<String> = review::findings(p, &subject)?
                .into_iter()
                .filter(|x| x.outcome == "open")
                .map(|x| x.id)
                .collect();
            open_ids.insert(subject.clone(), ids);
        }
        if !open_ids[&subject].contains(s(&f, "id")) {
            continue;
        }
        let level = match s(&f, "severity") {
            "" => "medium",
            l => l,
        };
        out.push(Pin {
            id: s(&f, "id").to_string(),
            title: s(&f, "title").to_string(),
            level: level.to_string(),
            pin: f["pin"].clone(),
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

fn push_problem(row: &mut Value, problem: Value) {
    match row["problems"].as_array_mut() {
        Some(a) => a.push(problem),
        None => row["problems"] = json!([problem]),
    }
}

/// Adds the ui data to the page: the `ui` object, and the gaps and open pins as problems on the rows of
/// their screens or records.
pub fn place(p: &Project, st: &State, sections: &mut [Value], v: &mut Value) -> R<()> {
    let snap = mockup::read_current(p, st)?;
    let screens_in = mockup::screens_in(p)?;
    let result = mockup::latest_result(p, st)?;
    let canvas = canvas_link(st);
    let report = mockup::find_gaps(&screens_in, snap.as_ref());
    let live_gaps: Vec<Gap> = match &report {
        GapReport::Read { gaps, .. } => gaps.clone(),
        GapReport::NotRead => Vec::new(),
    };
    // Which result the page shows: no gap mark shows while the result is stale (R-25).
    let state = if result.canvas_not_read {
        "not_read"
    } else if result.stale {
        "stale"
    } else if result.receipt.is_none() {
        "not_checked"
    } else if live_gaps.is_empty() {
        "clean"
    } else {
        "gaps"
    };
    let gaps_shown: &[Gap] = if state == "stale" || state == "not_read" {
        &[]
    } else {
        &live_gaps
    };
    let count_known = state != "stale" && state != "not_read";

    let records = p.list_records(schema::kind_by_name("screen"))?;
    let pins = open_pins(p)?;
    let mut screens = Vec::new();
    let mut pin_list = Vec::new();
    let mut by_screen: Vec<(String, Vec<Value>)> = Vec::new();
    let mut ordered = records.clone();
    ordered.sort_by(|a, b| s(a, "id").cmp(s(b, "id")));

    for rec in &ordered {
        let sid = s(rec, "id");
        let mut states = Vec::new();
        let mut row_problems: Vec<Value> = Vec::new();
        let empty = Vec::new();
        for stt in rec["states"].as_array().unwrap_or(&empty) {
            let name = s(stt, "name");
            let artboard = stt
                .get("artboard")
                .and_then(|a| a.as_str())
                .filter(|a| !a.trim().is_empty());
            let link = match artboard {
                Some(a) if !canvas.is_empty() => Value::String(artboard_link(&canvas, a)),
                _ => Value::Null,
            };
            let gap = gaps_shown
                .iter()
                .find(|g| g.screen == sid && g.state.as_deref() == Some(name));
            if let Some(g) = gap {
                row_problems.push(json!({
                    "kind": "gap", "gap": gap_kind_name(g), "screen": sid,
                    "state": name, "artboard": g.artboard, "text": g.text(),
                }));
            }
            let mut mine = Vec::new();
            for pn in &pins {
                if pn.pin["screen"] == sid && pn.pin["state"] == name {
                    let entry = json!({
                        "finding": pn.id, "title": pn.title, "level": pn.level,
                        "element": pn.pin["element"], "found": true, "link": link,
                    });
                    mine.push(entry);
                }
            }
            states.push(json!({
                "name": name,
                "artboard": artboard,
                "link": link,
                "steps": stt.get("steps").cloned().unwrap_or_else(|| json!([])),
                "gap": gap.map(gap_json),
                "pins": mine,
            }));
        }
        // A screen with no states while others have them is a gap on the screen itself.
        for g in gaps_shown
            .iter()
            .filter(|g| g.screen == sid && g.state.is_none())
        {
            row_problems.push(json!({
                "kind": "gap", "gap": gap_kind_name(g), "screen": sid,
                "state": Value::Null, "artboard": Value::Null, "text": g.text(),
            }));
        }
        let gap_count = gaps_shown.iter().filter(|g| g.screen == sid).count();
        screens.push(json!({
            "id": sid,
            "title": s(rec, "title"),
            "state_count": states.len(),
            "gap_count": if count_known { json!(gap_count) } else { Value::Null },
            "states": states,
        }));
        by_screen.push((sid.to_string(), row_problems));
    }

    // Every open pin, placed or not found.
    for pn in &pins {
        if pn.pin.get("screen").is_some() {
            let sid = pn.pin["screen"].as_str().unwrap_or("");
            let name = pn.pin["state"].as_str().unwrap_or("");
            let found = screens
                .iter()
                .find(|sc| sc["id"] == sid)
                .and_then(|sc| sc["states"].as_array())
                .and_then(|a| a.iter().find(|x| x["name"] == name))
                .cloned();
            pin_list.push(json!({
                "finding": pn.id, "title": pn.title, "level": pn.level, "kind": "mockup",
                "screen": sid, "state": name, "element": pn.pin["element"],
                "found": found.is_some(),
                "link": found.map(|f| f["link"].clone()).unwrap_or(Value::Null),
            }));
        } else {
            let rid = pn.pin["record"].as_str().unwrap_or("");
            let field = pn.pin["field"].as_str().unwrap_or("");
            let phrase = pn.pin["phrase"].as_str().unwrap_or("");
            let found = p
                .list_records(schema::kind_by_name(
                    crate::schema::kind_of_id(rid)
                        .map(|k| k.name)
                        .unwrap_or("screen"),
                ))
                .ok()
                .and_then(|rs| rs.into_iter().find(|r| s(r, "id") == rid))
                .is_some_and(|r| !phrase.is_empty() && field_text(&r, field).contains(phrase));
            pin_list.push(json!({
                "finding": pn.id, "title": pn.title, "level": pn.level, "kind": "record",
                "record": rid, "field": field, "phrase": phrase, "found": found,
            }));
        }
    }

    // The problems on the rows: gaps and open pins, by the screen or record they name.
    for sec in sections.iter_mut() {
        let Some(rows) = sec["rows"].as_array_mut() else {
            continue;
        };
        for row in rows.iter_mut() {
            let id = row["id"].as_str().unwrap_or("").to_string();
            if let Some((_, ps)) = by_screen.iter().find(|(sid, _)| *sid == id) {
                for pr in ps {
                    push_problem(row, pr.clone());
                }
            }
            for pn in pin_list
                .iter()
                .filter(|x| x["screen"] == id.as_str() || x["record"] == id.as_str())
            {
                let mut pr = json!({
                    "kind": "finding", "id": pn["finding"], "title": pn["title"],
                    "level": pn["level"], "found": pn["found"],
                });
                if pn["kind"] == "record" {
                    pr["field"] = pn["field"].clone();
                    pr["phrase"] = pn["phrase"].clone();
                } else {
                    pr["state"] = pn["state"].clone();
                    pr["element"] = pn["element"].clone();
                }
                push_problem(row, pr);
            }
        }
    }

    let attached_at = |hash: &str| -> Value {
        attach_of(st, hash)
            .map(|a| json!(a.at))
            .unwrap_or(Value::Null)
    };
    let cur = st.current_mockup();
    v["ui"] = json!({
        "canvas": {
            "link": if canvas.is_empty() { Value::Null } else { json!(canvas) },
            "hash": cur.map(|a| json!(a.hash)).unwrap_or(Value::Null),
            "at": cur.map(|a| json!(a.at)).unwrap_or(Value::Null),
            "boards": snap.as_ref().map(|x| json!(x.boards.len())).unwrap_or(Value::Null),
        },
        "check": {
            "state": state,
            "receipt": result.receipt,
            "passed": result.passed,
            "gap_count": if count_known { json!(gaps_shown.len()) } else { Value::Null },
            "gaps": gaps_shown.iter().map(gap_json).collect::<Vec<_>>(),
            "stale": result.stale,
            "canvas_not_read": result.canvas_not_read,
            "ran_snapshot": result.ran_snapshot,
            "now_snapshot": result.now_snapshot,
            "ran_states": result.ran_states,
            "now_states": result.now_states,
            "checked_hash": if result.stale { json!(result.ran_snapshot) } else { Value::Null },
            "checked_at": if result.stale { attached_at(&result.ran_snapshot) } else { Value::Null },
            "new_hash": if result.stale { json!(result.now_snapshot) } else { Value::Null },
            "new_at": if result.stale { attached_at(&result.now_snapshot) } else { Value::Null },
            "settled_by": result.settled_by,
            "settled_at": if result.settled_by.is_some() {
                st.mockup_unreadable_at().map(|a| json!(a)).unwrap_or(Value::Null)
            } else {
                Value::Null
            },
        },
        "screens": screens,
        "pins": pin_list,
    });
    Ok(())
}

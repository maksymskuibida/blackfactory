//! Record rows, plan rows, proof rows and the blocks several page kinds share.

use super::text;
use crate::events::{self, State};
use crate::evidence::{self, Receipt};
use crate::ledger;
use crate::plan::{self, Plan};
use crate::refusal::R;
use crate::run;
use crate::store::{s, str_list, Project};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

pub use super::revision::{
    diff_words, gate_revisions, gate_revisions_with, plain_words, revision_changes, revision_list,
};

/// Put each record's change list on its row as `changes` (R-8). The page draws it and works out nothing.
pub fn attach_changes(rows: &mut [Value], changes: &BTreeMap<String, Vec<Value>>) {
    for row in rows.iter_mut() {
        let list = row["id"].as_str().and_then(|id| changes.get(id));
        row["changes"] = json!(list.cloned().unwrap_or_default());
    }
}

pub(crate) fn tone_of_state(state: &str) -> &'static str {
    match state {
        "landed" | "reviewed" => "ok",
        "parked" | "blocked" => "open",
        _ => "accepted",
    }
}

pub(crate) fn block_state(state: &str) -> &'static str {
    match state {
        "landed" => "landed",
        "parked" | "blocked" => "parked",
        "ready" => "ready",
        "planned" => "planned",
        _ => "running",
    }
}

pub(crate) fn wave_block(pl: &Plan, states: &HashMap<String, String>) -> Value {
    let mut waves = Vec::new();
    for (n, ids) in pl.waves() {
        let units: Vec<Value> = ids
            .iter()
            .map(|id| {
                let u = pl.unit(id).unwrap();
                let mut unit = json!({"id": id, "title": s(u, "title"), "state": block_state(states.get(id).map(|x| x.as_str()).unwrap_or("planned"))});
                if let Some(points) = u.get("estimate") {
                    unit["points"] = points.clone();
                }
                unit
            })
            .collect();
        waves.push(json!({"n": n, "units": units}));
    }
    let mut edges = Vec::new();
    for u in &pl.units {
        for d in str_list(u, "depends_on") {
            edges.push(json!([d, s(u, "id")]));
        }
    }
    json!({"type": "waves", "waves": waves, "edges": edges})
}

/// What a record's row says about who made it: the designer agent and the model it reported, or the
/// human's words that lifted the designer rule.
pub(crate) fn mark_made(rows: &mut [Value], made: &std::collections::BTreeMap<String, Value>) {
    for row in rows.iter_mut() {
        let Some(m) = row["id"].as_str().and_then(|id| made.get(id)) else {
            continue;
        };
        let model = m["model"].as_str().unwrap_or("");
        let lifted = m["lifted"].as_str().unwrap_or("");
        let (by, line) = if lifted.is_empty() {
            (
                "designer agent",
                format!(
                    "Made by the designer agent ({}) on the model it reported: {model}.",
                    m["role"].as_str().unwrap_or("designer")
                ),
            )
        } else {
            (
                "conductor",
                format!("Made without a designer: the human lifted the rule in their words: \"{lifted}\"."),
            )
        };
        row["made_by"] = json!({"by": by, "role": m["role"], "model": model, "subject": m["subject"], "lifted": lifted});
        if let Some(b) = row["body"].as_array_mut() {
            b.push(text(&line));
        }
    }
}

/// The policy in force for the run: the tier, the effort and any model of each kind of work.
pub(crate) fn policy_section(p: &Project) -> Value {
    let work = run::work_policy(p);
    let rows: Vec<Value> = crate::store::WORK_KINDS
        .iter()
        .map(|k| {
            let e = &work[*k];
            let model = e["model"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .map(|(h, v)| format!("{h}: {}", v.as_str().unwrap_or("")))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            json!({"id": k, "title": format!("{}: tier {}, effort {}", k.replace('_', " "), e["tier"].as_str().unwrap_or(""), e["effort"].as_str().unwrap_or("")),
                "tier": e["tier"], "effort": e["effort"], "model": e.get("model").cloned().unwrap_or(Value::Null),
                "handled": {"tone": "accepted", "text": if model.is_empty() { "tier of the harness".to_string() } else { model }},
                "body": []})
        })
        .collect();
    json!({"id": "policy", "title": "Policy in force", "hint": "The tier and effort for each kind of work; only the human changes it", "open": false, "blocks": [], "rows": rows})
}

pub fn design_row(rec: &Value, round: Option<(&str, String, Option<String>)>) -> Value {
    let mut body = Vec::new();
    if !s(rec, "text").is_empty() {
        body.push(text(s(rec, "text")));
    }
    let acc = str_list(rec, "acceptance");
    if !acc.is_empty() {
        body.push(json!({"type": "list", "items": acc}));
    }
    for (k, label) in [
        ("chosen", "Chosen"),
        ("rejected", "Rejected"),
        ("protects", "Protects"),
        ("attack", "Attacked by"),
        ("mitigation", "Answered by"),
        ("measure", "Measure"),
    ] {
        let line = match rec.get(k).and_then(|v| v.as_array()) {
            Some(_) => str_list(rec, k).join("; "),
            None => s(rec, k).to_string(),
        };
        if !line.is_empty() {
            body.push(text(&format!("{label}: {line}")));
        }
    }
    let mut row = json!({
        "id": s(rec, "id"),
        "title": s(rec, "title"),
        "label": rec.get("label").cloned().unwrap_or(Value::Null),
        "body": body,
        "refs": str_list(rec, "links").iter().map(|l| json!({"label": l, "tip": "", "target": null})).collect::<Vec<_>>(),
    });
    if let Some((r, note, was)) = round {
        row["round"] = json!(r);
        row["round_note"] = json!(note);
        if let Some(w) = was {
            row["body"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type": "was", "text": w}));
        }
    }
    row
}

/// A table of the IDs a check or checkpoint proves, each with what it is.
pub(crate) fn proved_table(pl: &Plan, ids: &[String]) -> Value {
    let title_of = |id: &str| -> String {
        if let Some(d) = pl.designed.iter().find(|d| s(d, "id") == id) {
            return s(d, "title").to_string();
        }
        if let Some(h) = pl.handoffs.iter().find(|h| s(h, "id") == id) {
            return format!(
                "Handoff: {} from {} to {}",
                s(h, "thing"),
                s(h, "from"),
                s(h, "to")
            );
        }
        String::new()
    };
    json!({"type": "table", "head": ["Proves", "What it is"],
        "rows": ids.iter().map(|i| vec![i.clone(), title_of(i)]).collect::<Vec<_>>()})
}

pub(crate) fn proves_refs(pl: &Plan, ids: &[String]) -> Vec<Value> {
    let tbl = proved_table(pl, ids);
    ids.iter()
        .enumerate()
        .map(|(i, id)| json!({"label": id, "tip": tbl["rows"][i][1], "target": null}))
        .collect()
}

/// The line of a unit's tests, its full-suite reason, or the note that it runs the full suite as a unit of an
/// old plan (R-62). The record may be a unit as the plan holds it or as an amendment changes it.
pub fn unit_tests_line(pl: &Plan, u: &Value) -> String {
    unit_tests_line_for(pl, u, false)
}

/// The same line; `becomes_new` is true for a unit an amendment adds or changes in `files`, `text` or
/// `delivers`: once approved it must name its tests, whatever the plan it belongs to.
pub(crate) fn unit_tests_line_for(pl: &Plan, u: &Value, becomes_new: bool) -> String {
    let t = s(u, "tests").trim();
    if !t.is_empty() {
        return crate::strings::t("pages.k2.unit.tests", &[("tests", t)]);
    }
    if u.get("full_suite").is_some() {
        return crate::strings::t("pages.k2.unit.full_suite", &[("why", s(u, "full_suite"))]);
    }
    let known = pl.units.iter().any(|x| s(x, "id") == s(u, "id"));
    if becomes_new || !known || pl.unit_knows_tests(s(u, "id")) {
        crate::strings::t("pages.k2.unit.neither", &[])
    } else {
        crate::strings::t("pages.k2.unit.old_plan", &[])
    }
}

pub(crate) fn plan_row(p: &Project, r: &Value, pl: &Plan) -> Value {
    let id = s(r, "id");
    let mut body = Vec::new();
    match s(r, "kind") {
        "unit" => {
            body.push(text(&format!(
                "Delivers {}. Checkpoint {}.",
                str_list(r, "delivers").join(", "),
                s(r, "checkpoint")
            )));
            // Where a row names a file, it says which repository the file is in (in a workspace).
            let repo = if p.workspace {
                p.repo_of_unit(r)
                    .map(|x| format!(" in {}", x.name))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            body.push(json!({"type": "list", "items": str_list(r, "files").iter().map(|f| format!("May touch {f}{repo}")).collect::<Vec<_>>()}));
            let deps = str_list(r, "depends_on");
            if !deps.is_empty() {
                body.push(text(&format!("Waits for {}.", deps.join(", "))));
            }
            body.push(text(&unit_tests_line(pl, r)));
        }
        "handoff" => {
            body.push(text(&format!(
                "{} hands {} to {}.",
                s(r, "from"),
                s(r, "thing"),
                s(r, "to")
            )));
            if !s(r, "contract").is_empty() {
                body.push(text(s(r, "contract")));
            }
        }
        "checkpoint" => {
            body.push(proved_table(pl, &str_list(r, "proves")));
            body.push(text(&format!(
                "Its checks: {}.",
                str_list(r, "checks").join(", ")
            )));
            if !s(r, "human_step").is_empty() {
                body.push(text(&format!("Human step: {}", s(r, "human_step"))));
            }
            // Every checkpoint either stops for the human or has no stop; the page says which is
            // proposed, and why when a reason is given.
            let stop = crate::enforce::stops(r);
            body.push(json!({"type": "text", "text": format!("{}{}",
                if stop { "Proposed: stops and waits for you." } else { "Proposed: no stop." },
                if s(r, "stop_why").is_empty() { String::new() } else { format!(" {}", s(r, "stop_why")) })}));
        }
        _ => {
            body.push(proved_table(pl, &str_list(r, "proves")));
            if let Some(c) = r.get("command") {
                body.push(json!({"type": "code", "text": match c { Value::String(x) => x.clone(), o => o.to_string() }}));
            }
        }
    }
    let title = if s(r, "title").is_empty() {
        format!("{} {} to {}", id, s(r, "from"), s(r, "to"))
    } else {
        s(r, "title").to_string()
    };
    let refs = if matches!(s(r, "kind"), "check" | "checkpoint") {
        proves_refs(pl, &str_list(r, "proves"))
    } else {
        vec![]
    };
    json!({"id": id, "title": title, "body": body, "refs": refs})
}

pub(crate) fn proof_row(
    p: &Project,
    pl: &Plan,
    rc: &[Receipt],
    id: &str,
    content: Option<&str>,
) -> Value {
    let rec = p.get_record(id).ok().flatten().unwrap_or(Value::Null);
    let checks: Vec<&Value> = pl
        .checks
        .iter()
        .filter(|c| str_list(c, "proves").iter().any(|x| x == id))
        .collect();
    let mut body = Vec::new();
    let mut proven = false;
    for c in &checks {
        for r in rc.iter().filter(|r| r.check() == s(c, "id")) {
            let current = content.map(|h| h == r.content()).unwrap_or(true);
            if r.passes() && current {
                proven = true;
            }
            if let Some(t) = judgment_text(r) {
                body.push(text(&t));
                continue;
            }
            body.push(evidence_row(r));
        }
    }
    // A verifier's standing outcome (failed or unreachable) means the human has to decide.
    let mut marked: Vec<String> = Vec::new();
    if let Some(h) = content {
        for c in &checks {
            if let Some(r) = evidence::standing_outcome(rc, s(c, "id"), h) {
                marked.push(format!(
                    "{} is {}: {}",
                    s(c, "id"),
                    r.outcome().unwrap_or(""),
                    s(&r.v, "reason")
                ));
            }
        }
    }
    for m in &marked {
        body.push(text(m));
    }
    if body.is_empty() {
        body.push(text("No receipt yet."));
    }
    let title = if rec.is_null() {
        id.to_string()
    } else {
        s(&rec, "title").to_string()
    };
    json!({"id": id, "title": title, "needs_you": !proven && !marked.is_empty(), "handled": {"tone": if proven { "ok" } else { "open" }, "text": if proven { "Proven".to_string() } else if marked.is_empty() { "No proof at this content".to_string() } else { "A check failed or is unreachable".to_string() }}, "body": body})
}

pub(crate) fn ledger_rows_view(p: &Project, with_evidence: bool) -> R<(Plan, Vec<ledger::Row>)> {
    let pl = plan::load(p)?;
    let rc = evidence::load_receipts(p)?;
    let st = events::replay(p)?;
    let rows = ledger::rows(&pl, &rc, with_evidence, &st);
    Ok((pl, rows))
}

pub(crate) fn coverage_state(r: &ledger::Row) -> &'static str {
    if !r.missing.is_empty() && (r.units.is_empty() || r.checks.is_empty()) {
        "gap"
    } else if r.evidence.is_empty() {
        "planned"
    } else {
        "proven"
    }
}

/// An evidence row of a page. A deliberate repeat (R-57) shows its attempt number and its reason.
pub fn evidence_row(r: &evidence::Receipt) -> Value {
    let mut row = json!({"type": "evidence", "check": r.check(), "command": s(&r.v, "command"), "exit": r.v["exit"].as_i64().unwrap_or(0),
        "commit": &r.content()[..r.content().len().min(12)], "at": s(&r.v, "at"), "output_tail": s(&r.v, "output_tail")});
    if let Some(a) = r.v["attempt"].as_u64() {
        let why = s(&r.v, "reason").trim();
        row["reason"] = json!(if why.is_empty() {
            format!("attempt {a}")
        } else {
            format!("attempt {a}, {why}")
        });
    }
    row
}

/// What a check judged by an agent says: the outcome, the sentence about what was looked at, and the
/// file kept with it. `None` for a receipt that is a command run.
pub(crate) fn judgment_text(r: &evidence::Receipt) -> Option<String> {
    let kind = match s(&r.v, "type") {
        "attach" => "met",
        "fail" if !s(&r.v, "file_hash").is_empty() => "failed",
        "unreachable" if !s(&r.v, "file_hash").is_empty() => "unreachable",
        "support" => "supporting file only (settles nothing)",
        _ => return None,
    };
    let file = format!(
        "{} ({})",
        s(&r.v, "file_name"),
        &s(&r.v, "file_hash")[..s(&r.v, "file_hash").len().min(12)]
    );
    Some(if s(&r.v, "reason").is_empty() {
        format!("{}: {kind}. File: {file}.", r.check())
    } else {
        format!("{}: {kind}. {} File: {file}.", r.check(), s(&r.v, "reason"))
    })
}

pub(crate) fn coverage_block(rows: &[ledger::Row]) -> Value {
    json!({"type": "coverage", "rows": rows.iter().map(|r| json!({
        "id": r.id, "title": r.title, "unit": r.units.first().cloned().unwrap_or_default(),
        "checkpoint": r.checkpoints.first().cloned().unwrap_or_default(), "checks": r.checks.len(), "state": coverage_state(r)})).collect::<Vec<_>>()})
}

/// A unit's row names its grants: number, files and whether it was withdrawn.
pub(crate) fn grants_line(st: &State, unit: &str) -> Option<String> {
    let sc = st.scope.get(unit).filter(|sc| !sc.grants.is_empty())?;
    Some(format!(
        "Files granted beyond the list: {}.",
        sc.grants
            .iter()
            .map(|g| format!(
                "grant {}{} ({})",
                g.n,
                if g.withdrawn.is_some() {
                    ", withdrawn"
                } else {
                    ""
                },
                g.files
                    .iter()
                    .map(|f| s(f, "path"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
            .collect::<Vec<_>>()
            .join("; ")
    ))
}

/// One line per review round: its number, the content it judged, what it covered and its result.
pub(crate) fn round_lines(rounds: &[Value]) -> Vec<Value> {
    rounds
        .iter()
        .map(|r| {
            let content = r["content"].as_str().unwrap_or("");
            let result = r["result"].as_str().unwrap_or("");
            if r["accepted"] == true {
                return text(&crate::strings::t(
                    "pages.k2.round.accepted",
                    &[("content", &content[..content.len().min(12)])],
                ));
            }
            text(&format!(
                "Review round {} judged content {}; covered: {}.{}",
                r["round"],
                &content[..content.len().min(12)],
                r["covered"].as_str().unwrap_or(""),
                if result.is_empty() {
                    String::new()
                } else {
                    format!(" Result: {result}.")
                }
            ))
        })
        .collect()
}

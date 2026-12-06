//! Page data in the view contract (version 1) and the template renderer.

pub mod intent;
pub mod workspace;

use crate::events::{self, Gate, State};
use crate::evidence::{self, Receipt};
use crate::gates::GATE_KINDS;
use crate::ledger;
use crate::plan::{self, Plan};
use crate::refusal::{refuse, R};
use crate::run;
use crate::schema;
use crate::store::{s, str_list, Project};
use crate::strings;
use crate::util;
use crate::waits::Kind;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub const KINDS: &[&str] = &[
    "index",
    "gate",
    "questions",
    "ledger",
    "plan",
    "run",
    "checkpoint",
    "coverage",
];

/// The body of an amendment's row: why it was withdrawn, and the findings it answers (R-38).
fn amendment_body(a: &Value) -> Vec<Value> {
    let mut body = Vec::new();
    if let Some(why) = a["withdrawn_why"].as_str().filter(|w| !w.is_empty()) {
        body.push(text(why));
    }
    let answers: Vec<&str> = a["answers"]
        .as_array()
        .map(|x| x.iter().filter_map(|i| i.as_str()).collect())
        .unwrap_or_default();
    if !answers.is_empty() {
        body.push(text(&crate::strings::t(
            "findings_message.page.answers",
            &[("ids", &answers.join(", "))],
        )));
    }
    body
}

/// The same, with what a withdrawn amendment put back and had created (R-44).
fn amendment_body_with(a: &Value, events: &[Value]) -> Vec<Value> {
    let mut b = amendment_body(a);
    if a["status"] == "withdrawn" {
        b.extend(intent::withdrawn_lines(
            events,
            a["id"].as_str().unwrap_or(""),
        ));
    }
    b
}

fn text(t: &str) -> Value {
    json!({"type": "text", "text": t})
}

fn plural(kind: &str) -> String {
    match kind {
        "decision" => strings::t("sweep_core.view.label.1", &[]),
        "threat" => strings::t("sweep_core.view.label.2", &[]),
        "markets" => strings::t("sweep_core.view.label.3", &[]),
        k => {
            let mut c = k.chars();
            let first = c
                .next()
                .map(|x| x.to_uppercase().to_string())
                .unwrap_or_default();
            format!("{first}{}s", c.as_str())
        }
    }
}

fn tone_of_state(state: &str) -> &'static str {
    match state {
        "landed" | "reviewed" => "ok",
        "parked" | "blocked" => "open",
        _ => "accepted",
    }
}

fn block_state(state: &str) -> &'static str {
    match state {
        "landed" => "landed",
        "parked" | "blocked" => "parked",
        "ready" => "ready",
        "planned" => "planned",
        _ => "running",
    }
}

fn wave_block(pl: &Plan, states: &HashMap<String, String>) -> Value {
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

fn record_toml(rec: &Value) -> String {
    toml::to_string_pretty(&crate::store::strip_nulls(rec.clone())).unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn base(
    p: &Project,
    kind: &str,
    id: &str,
    crumbs: Vec<String>,
    status: (&str, &str),
    title: &str,
    lede: &str,
    facts: Vec<Value>,
) -> Value {
    json!({
        "contract": 1,
        "kind": kind,
        "id": id,
        "project": p.config.project,
        "built_at": util::now(),
        "page": {
            "crumbs": crumbs,
            "status": {"text": status.0, "tone": status.1},
            "title": title,
            "lede": lede,
            "facts": facts,
        },
        "sections": [],
    })
}

fn fact(label: &str, value: impl ToString, sub: &str) -> Value {
    json!({"label": label, "value": value.to_string(), "sub": sub})
}

fn state_map(p: &Project, pl: &Plan, st: &State, rc: &[Receipt]) -> HashMap<String, String> {
    run::unit_states(p, pl, st, rc)
        .into_iter()
        .map(|(a, b, _)| (a, b))
        .collect()
}

/// What a record's row says about who made it: the designer agent and the model it reported, or the
/// human's words that lifted the designer rule.
fn mark_made(rows: &mut [Value], made: &std::collections::BTreeMap<String, Value>) {
    for row in rows.iter_mut() {
        let Some(m) = row["id"].as_str().and_then(|id| made.get(id)) else {
            continue;
        };
        let model = m["model"].as_str().unwrap_or("");
        let lifted = m["lifted"].as_str().unwrap_or("");
        let (by, line) = if lifted.is_empty() {
            (
                strings::t("sweep_core.view.mark_made.1", &[]),
                strings::t(
                    "sweep_core.view.mark_made.2",
                    &[
                        ("v1", &m["role"].as_str().unwrap_or("designer").to_string()),
                        ("model", &model.to_string()),
                    ],
                ),
            )
        } else {
            (
                "conductor".to_string(),
                strings::t(
                    "sweep_core.view.mark_made.3",
                    &[("lifted", &lifted.to_string())],
                ),
            )
        };
        row["made_by"] = json!({"by": by, "role": m["role"], "model": model, "subject": m["subject"], "lifted": lifted});
        if let Some(b) = row["body"].as_array_mut() {
            b.push(text(&line));
        }
    }
}

/// The policy in force for the run: the tier, the effort and any model of each kind of work.
fn policy_section(p: &Project) -> Value {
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
            json!({"id": k, "title": strings::t("sweep_core.view.policy_section.4", &[("v1", &k.replace('_', " ").to_string()), ("v2", &e["tier"].as_str().unwrap_or("").to_string()), ("v3", &e["effort"].as_str().unwrap_or("").to_string())]),
                "tier": e["tier"], "effort": e["effort"], "model": e.get("model").cloned().unwrap_or(Value::Null),
                "handled": {"tone": "accepted", "text": if model.is_empty() { strings::t("sweep_core.view.policy_section.1", &[]).to_string() } else { model }},
                "body": []})
        })
        .collect();
    json!({"id": "policy", "title": &strings::t("sweep_core.view.policy_section.2", &[]), "hint": &strings::t("sweep_core.view.policy_section.3", &[]), "open": false, "blocks": [], "rows": rows})
}

fn design_row(rec: &Value, round: Option<(&str, String, Option<String>)>) -> Value {
    let mut body = Vec::new();
    if !s(rec, "text").is_empty() {
        body.push(text(s(rec, "text")));
    }
    let acc = str_list(rec, "acceptance");
    if !acc.is_empty() {
        body.push(json!({"type": "list", "items": acc}));
    }
    for (k, label) in [
        ("chosen", &strings::t("sweep_core.view.label.4", &[])),
        ("rejected", &strings::t("sweep_core.view.label.5", &[])),
        ("protects", &strings::t("sweep_core.view.label.6", &[])),
        ("attack", &strings::t("sweep_core.view.design_row.1", &[])),
        (
            "mitigation",
            &strings::t("sweep_core.view.design_row.2", &[]),
        ),
        ("measure", &strings::t("sweep_core.view.label.7", &[])),
    ] {
        if !s(rec, k).is_empty() {
            body.push(text(&format!("{label}: {}", s(rec, k))));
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

/// Page for a gate. `arg` is a gate ID, a gate kind, or None for the latest gate.
fn gate_view(p: &Project, st: &State, arg: Option<&str>) -> R<Value> {
    let gate: Option<&Gate> = match arg {
        Some(a) => st
            .gate(a)
            .or_else(|| st.gates.iter().rev().find(|g| g.kind == a)),
        None => st.gates.last(),
    };
    let (kind, refr, round, status, gid, snapshot) = match gate {
        Some(g) => (
            g.kind.clone(),
            g.refr.clone(),
            g.round,
            g.status.clone(),
            g.id.clone(),
            g.snapshot.clone(),
        ),
        None => match arg {
            Some(a) if GATE_KINDS.contains(&a) => (
                a.to_string(),
                None,
                1,
                "draft".into(),
                format!("{a}-draft"),
                Value::Null,
            ),
            _ => {
                return Err(refuse(
                    &strings::t("sweep_core.view.gate_view.1", &[]),
                    &strings::t("sweep_core.view.gate_view.2", &[]),
                    &[&strings::t("sweep_core.view.gate_view.3", &[])],
                    &strings::t("sweep_core.view.gate_view.4", &[]),
                ))
            }
        },
    };
    let prev: Option<&Gate> = st
        .gates
        .iter()
        .rev()
        .find(|g| g.kind == kind && g.refr == refr && g.round + 1 == round);
    let prev_snap = prev.map(|g| g.snapshot.clone()).unwrap_or(Value::Null);
    let pl = plan::load(p)?;
    let made = crate::gates::made_by(p)?;
    let mut records: Vec<Value> = Vec::new();
    let mut sections = Vec::new();
    let (mut changed, mut new, mut removed) = (0, 0, 0);
    let kinds: Vec<&str> = match kind.as_str() {
        "idea" => vec!["idea"],
        "requirements" => vec!["requirement"],
        "ui" => vec!["screen", "journey"],
        "architecture" => vec!["component", "decision", "target", "threat", "markets"],
        "plan" => vec!["unit", "handoff", "checkpoint", "check", "plan_settings"],
        _ => vec![],
    };
    let cur_snapshot = if gate.is_some() {
        snapshot.clone()
    } else {
        crate::gates::snapshot(p, &kind, refr.as_deref()).unwrap_or(Value::Null)
    };
    for k in &kinds {
        let recs = p.list_records(schema::kind_by_name(k))?;
        let mut rows = Vec::new();
        for r in &recs {
            let id = s(r, "id");
            let mark = if prev.is_some() {
                match prev_snap.get(id) {
                    None => {
                        new += 1;
                        Some(("new", crate::strings::t("page.round.new", &[]), None))
                    }
                    Some(old) => {
                        let canon = serde_json::to_string(r).unwrap_or_default();
                        if old["h"].as_str() != Some(&util::sha256_hex(canon.as_bytes())) {
                            changed += 1;
                            let was = old["title"]
                                .as_str()
                                .filter(|t| *t != s(r, "title"))
                                .map(|t| t.to_string());
                            Some(("changed", crate::strings::t("page.round.changed", &[]), was))
                        } else {
                            None
                        }
                    }
                }
            } else {
                None
            };
            let mut row = if *k == "unit" || *k == "handoff" || *k == "checkpoint" || *k == "check"
            {
                plan_row(p, r, &pl)
            } else {
                let mut row = design_row(r, mark.clone());
                crate::intent_links::decorate_row(p, &mut row, r);
                // Under the record: the records of other intents it links to and the knowledge
                // documents it rests on (S-6, R-21, R-28).
                intent::linked_list(p, &mut row, r);
                if let Some((blocks, missing)) = intent::rests_on(p, r) {
                    if let Some(b) = row["body"].as_array_mut() {
                        b.extend(blocks);
                    }
                    if missing {
                        row["doc_missing"] = json!(true);
                    }
                }
                row
            };
            if *k == "plan_settings" {
                let line = match pl.heavy_limit() {
                    Some(n) => {
                        crate::strings::t("pages.k2.settings.row", &[("limit", &n.to_string())])
                    }
                    None => crate::strings::t("pages.k2.settings.row_none", &[]),
                };
                row["body"].as_array_mut().unwrap().push(text(&line));
            }
            for line in crate::spacefiles::layers::named_document_lines(p, p.space(), r) {
                if let Some(b) = row["body"].as_array_mut() {
                    b.push(text(&line));
                }
            }
            if let Some((rd, note, _)) = &mark {
                row["round"] = json!(rd);
                row["round_note"] = json!(note);
            }
            row["needs_you"] = json!(
                (status == "open" && (mark.is_some() || prev.is_none()) && *k != "check")
                    || row["doc_missing"] == true
            );
            rows.push(row);
            records.push(
                json!({"title": format!("{id}.toml"), "format": "toml", "text": record_toml(r)}),
            );
        }
        // Rows that were in the last round and are gone now.
        if let Some(obj) = prev_snap.as_object() {
            for (id, old) in obj {
                if schema::kind_of_id(id)
                    .map(|kk| kk.name == *k)
                    .unwrap_or(false)
                    && !recs.iter().any(|r| s(r, "id") == id)
                {
                    removed += 1;
                    rows.push(json!({"id": id, "title": old["title"], "round": "removed", "round_note": crate::strings::t("page.round.removed", &[]), "body": []}));
                }
            }
        }
        mark_made(&mut rows, &made);
        let (title, hint) = if *k == "plan_settings" {
            (
                crate::strings::t("pages.k2.settings.title", &[]),
                crate::strings::t("pages.k2.settings.hint", &[]),
            )
        } else {
            (
                plural(k),
                strings::t(
                    "sweep_core.view.gate_view.5",
                    &[("v1", &plural(k).to_lowercase().to_string())],
                ),
            )
        };
        sections.push(json!({"id": *k, "title": title, "hint": hint, "open": true, "blocks": [], "rows": rows}));
    }
    if kind == "idea" {
        if let Some((title, text)) = crate::gates::idea_brief(p) {
            let mark = if prev.is_some() {
                match prev_snap.get("idea.md") {
                    None => {
                        new += 1;
                        Some(("new", &strings::t("sweep_core.view.gate_view.6", &[])))
                    }
                    Some(old) if old["h"].as_str() != Some(&util::sha256_hex(text.as_bytes())) => {
                        changed += 1;
                        Some(("changed", &strings::t("sweep_core.view.gate_view.7", &[])))
                    }
                    _ => None,
                }
            } else {
                None
            };
            let mut row = json!({"id": "idea", "title": title, "needs_you": status == "open", "body": [{"type": "text", "text": text}]});
            if let Some((r, note)) = mark {
                row["round"] = json!(r);
                row["round_note"] = json!(note);
            }
            if sections.is_empty() {
                sections.push(json!({"id": "idea", "title": &strings::t("sweep_core.view.gate_view.8", &[]), "hint": &strings::t("sweep_core.view.gate_view.9", &[]), "open": true, "blocks": [], "rows": [row]}));
            } else {
                sections[0]["rows"].as_array_mut().unwrap().insert(0, row);
            }
            records.push(json!({"title": "idea.md", "format": "markdown", "text": text}));
        }
    }
    if kind == "plan" {
        let rc = evidence::load_receipts(p)?;
        let states = state_map(p, &pl, st, &rc);
        if let Some(sec) = sections.first_mut() {
            // What is being approved: the waves, and every designed ID with its unit, checkpoint,
            // checks and state (gaps marked).
            let cov = ledger::rows(&pl, &[], false, st);
            sec["blocks"] = json!([wave_block(&pl, &states), coverage_block(&cov)]);
        }
        // R-61 and R-76: the wave checks the run uses (or the plain statement that there are none) and the
        // checks every unit must pass, with each override and its reason, are approved with the plan.
        sections.push(crate::wavecheck::plan_section(&pl, st));
        sections.push(crate::wavecheck::unit_checks_section(p, &pl, st));
        if !pl.problems.is_empty() {
            sections.insert(0, json!({"id": "problems", "title": &strings::t("sweep_core.view.gate_view.10", &[]), "hint": &strings::t("sweep_core.view.gate_view.11", &[]), "open": true, "blocks": [],
                "rows": pl.problems.iter().enumerate().map(|(i, x)| json!({"id": format!("P-{}", i + 1), "title": x, "needs_you": false, "label": "high", "body": []})).collect::<Vec<_>>()}));
        }
    }
    if kind == "checkpoint-step" {
        if let Some(k) = &refr {
            let rec = p.require_record(k)?;
            let rc = evidence::load_receipts(p)?;
            let mut rows = Vec::new();
            for id in str_list(&rec, "proves") {
                let mut row = proof_row(p, st, &pl, &rc, k, &id, None);
                row["needs_you"] = json!(status == "open");
                rows.push(row);
            }
            sections.push(json!({"id": "proofs", "title": &strings::t("sweep_core.view.gate_view.12", &[]), "hint": s(&rec, "human_step"), "open": true, "blocks": [], "rows": rows}));
            records.push(
                json!({"title": format!("{k}.toml"), "format": "toml", "text": record_toml(&rec)}),
            );
        }
    }
    let _ = cur_snapshot;
    let (skey, tone) = match status.as_str() {
        "approved" => ("page.gate.status.approved", "ok"),
        "rejected" => ("page.gate.status.rejected", "info"),
        "open" => ("page.gate.status.open", "wait"),
        _ => ("page.gate.status.draft", "info"),
    };
    let kind_word = kind.replace('-', " ");
    let title = crate::strings::t(
        if status == "approved" {
            "page.gate.title.approved"
        } else {
            "page.gate.title.open"
        },
        &[("kind", &kind_word)],
    );
    // A gate never opened whose stage has no record yet says what is missing (S-6).
    if gate.is_none()
        && sections
            .iter()
            .all(|sec| sec["rows"].as_array().is_none_or(|r| r.is_empty()))
    {
        sections.push(json!({"id": "draft", "title": title, "open": true, "blocks": [],
            "rows": [{"id": "draft-missing", "title": crate::strings::t("page.gate.draft.missing", &[]), "needs_you": false, "body": []}]}));
    }
    let mut v = base(
        p,
        "gate",
        &gid,
        vec![],
        (&crate::strings::t(skey, &[("kind", &kind_word)]), tone),
        &title,
        &crate::strings::t("page.gate.lede", &[("round", &round.to_string())]),
        vec![
            fact(
                &crate::strings::t("page.gate.fact.round", &[]),
                round,
                &crate::strings::t(
                    if prev.is_some() {
                        "page.gate.fact.round_after"
                    } else {
                        "page.gate.fact.round_first"
                    },
                    &[],
                ),
            ),
            fact(
                &crate::strings::t("page.gate.fact.records", &[]),
                records.len(),
                &crate::strings::t("page.gate.fact.records_sub", &[]),
            ),
        ],
    );
    if kind == "architecture" {
        if let Some(q) = st.skipped_words("ui") {
            v["page"]["facts"].as_array_mut().unwrap().push(fact(
                &strings::t("sweep_core.view.gate_view.13", &[]),
                q,
                &strings::t("sweep_core.view.gate_view.14", &[]),
            ));
        }
        if p.list_records(schema::kind_by_name("threat"))?.is_empty() {
            v["page"]["facts"].as_array_mut().unwrap().push(fact(
                &strings::t("sweep_core.view.label.8", &[]),
                &strings::t("sweep_core.view.gate_view.15", &[]),
                &strings::t("sweep_core.view.gate_view.16", &[]),
            ));
        }
    }
    if let Some(g) = gate.filter(|g| !g.quote.is_empty()) {
        v["page"]["facts"].as_array_mut().unwrap().push(fact(
            &strings::t("sweep_core.view.gate_view.17", &[]),
            &g.quote,
            &strings::t("sweep_core.view.gate_view.18", &[]),
        ));
        v["page"]["facts"].as_array_mut().unwrap().push(fact(
            &strings::t("sweep_core.view.gate_view.19", &[]),
            &g.message,
            &strings::t("sweep_core.view.gate_view.20", &[]),
        ));
        if !g.transcript.is_empty() {
            v["page"]["facts"].as_array_mut().unwrap().push(fact(
                &strings::t("sweep_core.view.label.9", &[]),
                &g.transcript,
                &strings::t("sweep_core.view.gate_view.21", &[]),
            ));
        }
        if !g.caution.is_empty() {
            v["page"]["facts"].as_array_mut().unwrap().push(fact(
                &strings::t("sweep_core.view.label.10", &[]),
                &g.caution,
                &strings::t("sweep_core.view.gate_view.22", &[]),
            ));
        }
    }
    if crate::checks::review::GATES.contains(&kind.as_str()) {
        v["review"] = crate::checks::review::page_section(p, st, &kind)?;
    }
    sections.push(policy_section(p));
    v["policy"] = run::work_policy(p);
    v["page"]["round"] = json!({"n": round, "prev": if prev.is_some() { json!(round - 1) } else { Value::Null }, "changed": changed, "new": new, "removed": removed});
    v["sections"] = json!(sections);
    v["records"] = json!(records);
    v["answer"] = json!({"how": "chat", "prompt": crate::strings::t("page.gate.answer", &[("intent", p.intent())])});
    Ok(v)
}

/// A table of the IDs a check or checkpoint proves, each with what it is.
fn proved_table(pl: &Plan, ids: &[String]) -> Value {
    let title_of = |id: &str| -> String {
        if let Some(d) = pl.designed.iter().find(|d| s(d, "id") == id) {
            return s(d, "title").to_string();
        }
        if let Some(h) = pl.handoffs.iter().find(|h| s(h, "id") == id) {
            return strings::t(
                "sweep_core.view.proved_table.2",
                &[
                    ("v1", &s(h, "thing").to_string()),
                    ("v2", &s(h, "from").to_string()),
                    ("v3", &s(h, "to").to_string()),
                ],
            );
        }
        String::new()
    };
    json!({"type": "table", "head": [strings::t("sweep_core.view.label.11", &[]), &strings::t("sweep_core.view.proved_table.1", &[])],
        "rows": ids.iter().map(|i| vec![i.clone(), title_of(i)]).collect::<Vec<_>>()})
}

fn proves_refs(pl: &Plan, ids: &[String]) -> Vec<Value> {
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
fn unit_tests_line_for(pl: &Plan, u: &Value, becomes_new: bool) -> String {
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

/// The heavy limit and the checks marked heavy, as the section of the plan page (R-63).
fn heavy_section(pl: &Plan) -> Value {
    let heavy_entry = |v: &Value, list: &str| {
        v.get(list)
            .and_then(|a| a.as_array())
            .map(|a| a.iter().any(|x| x["heavy"].as_bool() == Some(true)))
            .unwrap_or(false)
    };
    let mut rows: Vec<Value> = Vec::new();
    let mut add = |key: &str, id: &str| {
        rows.push(
            json!({"id": id, "title": crate::strings::t(key, &[("id", id)]), "body": [],
            "tags": [{"text": crate::strings::t("page.plan.check.heavy", &[]), "tone": "info"}]}),
        );
    };
    for c in pl
        .checks
        .iter()
        .filter(|c| c["heavy"].as_bool() == Some(true))
    {
        add("pages.k2.heavy.row_check", s(c, "id"));
    }
    for u in pl.units.iter().filter(|u| heavy_entry(u, "own_checks")) {
        add("pages.k2.heavy.row_unit", s(u, "id"));
    }
    for k in pl
        .checkpoints
        .iter()
        .filter(|k| heavy_entry(k, "unit_checks"))
    {
        add("pages.k2.heavy.row_checkpoint", s(k, "id"));
    }
    let limit = match pl.heavy_limit() {
        Some(n) => crate::strings::t("pages.k2.heavy.limit", &[("limit", &n.to_string())]),
        None => crate::strings::t("pages.k2.heavy.no_limit", &[]),
    };
    let mut all = vec![json!({"id": "heavy-limit", "title": limit, "body": []})];
    if rows.is_empty() {
        all.push(json!({"id": "heavy-none", "title": crate::strings::t("pages.k2.heavy.none", &[]), "body": []}));
    }
    all.extend(rows);
    json!({"id": "heavy", "title": crate::strings::t("pages.k2.heavy.title", &[]),
        "hint": crate::strings::t("pages.k2.heavy.hint", &[]), "open": true, "blocks": [], "rows": all})
}

/// A section of the accepted findings, each with its level and the human's words (H-25, F-213).
fn accepted_section(items: &[&events::Accepted]) -> Value {
    let rows: Vec<Value> = items
        .iter()
        .map(|a| {
            let finding = if a.id.is_empty() {
                format!("{}.{}", a.round, a.index)
            } else {
                a.id.clone()
            };
            let unknown = crate::strings::t("pages.k2.accepted.level_unknown", &[]);
            let level = if a.level.is_empty() { unknown.as_str() } else { a.level.as_str() };
            if a.by == crate::judge::findings::BY {
                return json!({"id": format!("{}-{}", a.subject, finding), "title": crate::strings::t("judge_findings_flow.view.accepted_row", &[("finding", &finding), ("level", level)]),
                    "body": [text(&crate::strings::t("judge_findings_flow.view.accepted_words", &[("reason", &a.quote)]))]});
            }
            json!({"id": format!("{}-{}", a.subject, finding), "title": crate::strings::t("pages.k2.accepted.row", &[("finding", &finding), ("level", level)]),
                "body": [text(&crate::strings::t("pages.k2.accepted.words", &[("quote", &a.quote)]))]})
        })
        .collect();
    json!({"id": "accepted", "title": crate::strings::t("pages.k2.accepted.title", &[]),
        "hint": crate::strings::t("pages.k2.accepted.hint", &[]), "open": !rows.is_empty(), "blocks": [], "rows": rows})
}

/// The findings the judge accepted that the human has not yet seen, each with its subject, level and the
/// judge's reason (R-75 acceptance 9).
fn judged_findings_section(st: &State) -> Value {
    let rows: Vec<Value> = st
        .judged_findings
        .unseen
        .iter()
        .map(|u| {
            json!({"id": format!("judged-{}-{}", u.subject, u.finding),
                "title": crate::strings::t("judge_findings_flow.view.row",
                    &[("subject", &u.subject), ("finding", &u.finding), ("level", &u.level)]),
                "needs_you": true,
                "body": [text(&crate::strings::t("judge_findings_flow.view.reason", &[("reason", &u.reason)]))]})
        })
        .collect();
    json!({"id": "judged-findings", "title": crate::strings::t("judge_findings_flow.view.title", &[]),
        "hint": crate::strings::t("judge_findings_flow.view.hint", &[]), "open": !rows.is_empty(), "blocks": [], "rows": rows})
}

/// The grants of the open fix of a checkpoint, each with the reasons given (H-25).
fn fix_grants_section(st: &State, kid: &str) -> Value {
    let rows: Vec<Value> = st
        .ck_fix
        .iter()
        .filter(|f| f.checkpoint == kid)
        .flat_map(|f| f.grants.iter().enumerate())
        .map(|(i, g)| {
            let n = (i + 1).to_string();
            json!({"id": format!("{kid}-grant-{n}"), "title": crate::strings::t("pages.k2.fix.grant",
                &[("n", &n), ("files", &g.files.join(", ")), ("reasons", &g.reasons.join("; "))]), "body": []})
        })
        .collect();
    json!({"id": "fix-grants", "title": crate::strings::t("pages.k2.fix.grants_title", &[]),
        "hint": crate::strings::t("pages.k2.fix.grants_hint", &[]), "open": !rows.is_empty(), "blocks": [], "rows": rows})
}

/// The repairs the judge approved, and each `ask` and failed judge with its reasons, withdrawn ones
/// included, until the human marks it seen (F-213, H-25).
fn judged_section(st: &State) -> Value {
    let mut rows: Vec<Value> = Vec::new();
    for a in st.amends.iter().filter(|a| !a.seen) {
        let verdict = a
            .verdict
            .as_ref()
            .and_then(|v| v["verdict"].as_str())
            .unwrap_or("");
        let approved = a.judged && st.judged_unseen.contains(&a.id);
        let asked = verdict == "ask";
        if !(approved || asked || a.failed.is_some()) {
            continue;
        }
        let state = if a.status == "withdrawn" {
            crate::strings::t("pages.k2.judged.withdrawn", &[])
        } else {
            crate::strings::t("pages.k2.judged.open", &[("status", &a.status)])
        };
        let reasons = match a.verdict.as_ref().map(|v| &v["reasons"]) {
            Some(Value::String(x)) => x.clone(),
            Some(Value::Array(x)) => x
                .iter()
                .filter_map(|y| y.as_str())
                .collect::<Vec<_>>()
                .join("; "),
            _ => String::new(),
        };
        let title = if let Some(f) = &a.failed {
            crate::strings::t(
                "pages.k2.judged.failed",
                &[("id", &a.id), ("reason", s(f, "reason")), ("state", &state)],
            )
        } else if asked {
            crate::strings::t("pages.k2.judged.ask", &[("id", &a.id), ("state", &state)])
        } else {
            crate::strings::t(
                "pages.k2.judged.approved",
                &[("id", &a.id), ("state", &state)],
            )
        };
        let mut body = Vec::new();
        if !reasons.is_empty() {
            body.push(text(&crate::strings::t(
                "pages.k2.judged.reasons",
                &[("reasons", &reasons)],
            )));
        }
        let title = if st.judged_absent.contains(&a.id) {
            format!(
                "{title} ({})",
                crate::strings::t("absent_briefs.view.judged_mark", &[])
            )
        } else {
            title
        };
        rows.push(json!({"id": a.id, "title": title, "needs_you": true, "body": body}));
    }
    json!({"id": "judged-repairs", "title": crate::strings::t("pages.k2.judged.title", &[]),
        "hint": crate::strings::t("pages.k2.judged.hint", &[]), "open": !rows.is_empty(), "blocks": [], "rows": rows})
}

/// A unit's files and tests, shown beside each other on the amendment page (R-62).
fn unit_files_tests(pl: &Plan, u: &Value, becomes_new: bool) -> Vec<Value> {
    vec![
        text(&crate::strings::t(
            "pages.k2.unit.files",
            &[("files", &str_list(u, "files").join(", "))],
        )),
        text(&unit_tests_line_for(pl, u, becomes_new)),
    ]
}

/// Whether the amendment's narrowing adds this unit or changes its `files`, `text` or `delivers`, the
/// rule by which an approval makes a unit new (R-62).
fn amendment_makes_new(a: &crate::events::Amend, id: &str) -> bool {
    a.changes.iter().any(|c| {
        let rec = &c["record"];
        s(rec, "kind") == "unit"
            && s(rec, "id") == id
            && match c["how"].as_str() {
                Some("new") => true,
                Some("changed") => ["files", "text", "delivers"]
                    .iter()
                    .any(|f| rec.get(*f) != c["was"].get(*f)),
                _ => false,
            }
    })
}

fn plan_row(p: &Project, r: &Value, pl: &Plan) -> Value {
    let id = s(r, "id");
    let mut body = Vec::new();
    match s(r, "kind") {
        "unit" => {
            body.push(text(&strings::t(
                "sweep_core.view.plan_row.7",
                &[
                    ("v1", &str_list(r, "delivers").join(", ").to_string()),
                    ("v2", &s(r, "checkpoint").to_string()),
                ],
            )));
            // Where a row names a file, it says which repository the file is in (in a workspace).
            let repo = if p.workspace {
                p.repo_of_unit(r)
                    .map(|x| {
                        strings::t(
                            "sweep_core.view.plan_row.8",
                            &[("name", &x.name.to_string())],
                        )
                    })
                    .unwrap_or_default()
            } else {
                String::new()
            };
            body.push(json!({"type": "list", "items": str_list(r, "files").iter().map(|f| strings::t("sweep_core.view.plan_row.1", &[("f", &f.to_string()), ("repo", &repo.to_string())])).collect::<Vec<_>>()}));
            let deps = str_list(r, "depends_on");
            if !deps.is_empty() {
                body.push(text(&strings::t(
                    "sweep_core.view.plan_row.2",
                    &[("v1", &deps.join(", ").to_string())],
                )));
            }
            body.push(text(&unit_tests_line(pl, r)));
        }
        "handoff" => {
            body.push(text(&strings::t(
                "sweep_core.view.plan_row.9",
                &[
                    ("v1", &s(r, "from").to_string()),
                    ("v2", &s(r, "thing").to_string()),
                    ("v3", &s(r, "to").to_string()),
                ],
            )));
            if !s(r, "contract").is_empty() {
                body.push(text(s(r, "contract")));
            }
        }
        "checkpoint" => {
            body.push(proved_table(pl, &str_list(r, "proves")));
            body.push(text(&strings::t(
                "sweep_core.view.plan_row.3",
                &[("v1", &str_list(r, "checks").join(", ").to_string())],
            )));
            if !s(r, "human_step").is_empty() {
                body.push(text(&strings::t(
                    "sweep_core.view.plan_row.4",
                    &[("v1", &s(r, "human_step").to_string())],
                )));
            }
            // Every checkpoint either stops for the human or has no stop; the page says which is
            // proposed, and why when a reason is given.
            let stop = crate::enforce::stops(r);
            body.push(json!({"type": "text", "text": format!("{}{}",
                if stop { strings::t("sweep_core.view.plan_row.5", &[]) } else { strings::t("sweep_core.view.plan_row.6", &[]) },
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
        strings::t(
            "sweep_core.view.plan_row.10",
            &[
                ("id", &id.to_string()),
                ("v2", &s(r, "from").to_string()),
                ("v3", &s(r, "to").to_string()),
            ],
        )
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

fn proof_row(
    p: &Project,
    st: &State,
    pl: &Plan,
    rc: &[Receipt],
    kid: &str,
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
    // A check marked failed or unreachable waits for the human's decision: the tag of its kind and the
    // step of its mark (S-7, D-32).
    let mut wait_steps: Vec<String> = Vec::new();
    if let Some(h) = content {
        for c in &checks {
            if let Some(r) = evidence::standing_outcome(rc, s(c, "id"), h) {
                marked.push(strings::t(
                    "sweep_core.view.proof_row.1",
                    &[
                        ("v1", &s(c, "id").to_string()),
                        ("v2", &r.outcome().unwrap_or("").to_string()),
                        ("v3", &s(&r.v, "reason").to_string()),
                    ],
                ));
                // The human has not accepted the mark for this content: it waits for the decision.
                if evidence::standing_unaccepted(st, rc, kid, s(c, "id"), h).is_some() {
                    wait_steps.push(crate::waits::sentence(
                        Kind::Check,
                        if r.outcome() == Some("unreachable") {
                            "unreachable"
                        } else {
                            "failed"
                        },
                        s(c, "id"),
                        "",
                        &json!({}),
                    ));
                }
            }
        }
    }
    for m in &marked {
        body.push(text(m));
    }
    let waits = !wait_steps.is_empty();
    for step in &wait_steps {
        body.push(text(step));
    }
    if body.is_empty() {
        body.push(text(&crate::strings::t("page.proof.no_receipt", &[])));
    }
    let title = if rec.is_null() {
        id.to_string()
    } else {
        s(&rec, "title").to_string()
    };
    let tags = if waits {
        json!([{"text": crate::strings::t(&Kind::Check.page_word_key(), &[]), "tone": "wait"}])
    } else {
        json!([])
    };
    json!({"id": id, "title": title, "needs_you": waits, "tags": tags, "handled": {"tone": if proven { "ok" } else { "open" }, "text": crate::strings::t(if proven { "page.proof.proven" } else if marked.is_empty() { "page.proof.none" } else { "page.proof.check_waits" }, &[])}, "body": body})
}

/// The design stages a questions page is built for, in their order.
fn is_stage(name: &str) -> bool {
    crate::gates::DESIGN_ORDER.contains(&name)
}

/// The page of the questions of one stage (or of every question when no stage is named, the old page).
/// A time is shown only where the engine recorded the answer's (R-53): the page data holds no time of
/// its own, not even a build time.
fn questions_view(p: &Project, arg: Option<&str>) -> R<Value> {
    use crate::strings::t;
    let qs = p.list_records(schema::kind_by_name("question"))?;
    let stage = arg.filter(|a| is_stage(a));
    let mut out = Vec::new();
    for q in qs.iter().filter(|q| {
        arg.map(|a| s(q, "stage") == a || s(q, "id") == a)
            .unwrap_or(true)
    }) {
        let opts: Vec<Value> = q
            .get("options")
            .and_then(|o| o.as_array())
            .cloned()
            .unwrap_or_default();
        // An answer with an Other choice carries the human's text in `other`; an answer to a choice
        // question always has the field (empty when there is none).
        let mut answer = q.get("answer").cloned().unwrap_or(Value::Null);
        if let Value::Object(o) = &mut answer {
            if s(q, "answer_kind") != "text" {
                o.entry("other").or_insert_with(|| json!(""));
            }
        }
        let mut item = json!({
            "id": s(q, "id"), "title": s(q, "title"), "context": s(q, "context"), "kind": s(q, "answer_kind"),
            "options": opts, "answer": answer,
        });
        if s(q, "answer_kind") != "text" {
            item["other"] = json!(crate::store::question_takes_other(q));
        }
        // The time the engine recorded for the answer, and no other.
        if q.get("answer").is_some() && !s(q, "answered_at").is_empty() {
            item["answered_at"] = json!(s(q, "answered_at"));
        }
        out.push(item);
    }
    let open = out.iter().filter(|q| q["answer"].is_null()).count();
    let intent = p.config.project.clone();
    let mut crumbs = vec![
        t("cli.design.questions.crumb.all", &[]),
        p.config.project.clone(),
        t("cli.design.questions.crumb.questions", &[]),
    ];
    if let Some(st) = stage {
        crumbs.push(st.to_string());
    }
    let status = if out.is_empty() && stage.is_some() {
        (t("cli.design.questions.none", &[]), "ok")
    } else if open > 0 {
        (t("cli.design.questions.status.open", &[]), "wait")
    } else {
        (t("cli.design.questions.status.answered", &[]), "ok")
    };
    let (title, lede) = match stage {
        Some(st) => (
            t(
                "cli.design.questions.title",
                &[("stage", st), ("intent", &intent)],
            ),
            t("cli.design.questions.lede", &[]),
        ),
        None => (
            t("cli.design.questions.title_all", &[]),
            t("cli.design.questions.lede_all", &[]),
        ),
    };
    let id = match stage {
        Some(st) => format!("questions-{st}"),
        None => arg.unwrap_or("all").to_string(),
    };
    let mut v = base(
        p,
        "questions",
        &id,
        crumbs,
        (&status.0, status.1),
        &title,
        &lede,
        vec![
            fact(
                &t("cli.design.questions.fact.open", &[]),
                open,
                &t("cli.design.questions.fact.open_sub", &[]),
            ),
            fact(
                &t("cli.design.questions.fact.answered", &[]),
                out.len() - open,
                &t("cli.design.questions.fact.answered_sub", &[]),
            ),
        ],
    );
    if let Some(o) = v.as_object_mut() {
        o.remove("built_at");
    }
    if stage.is_some() {
        v["intent"] = json!(intent);
        v["stage"] = json!(stage);
        v["back"] =
            json!({"text": t("cli.design.questions.other_stages", &[]), "href": "index.html"});
    }
    v["questions"] = json!(out);
    v["answer"] = json!({"how": "form", "prompt": t("cli.design.questions.answer_prompt", &[])});
    Ok(v)
}

fn ledger_rows_view(p: &Project, with_evidence: bool) -> R<(Plan, Vec<ledger::Row>)> {
    let pl = plan::load(p)?;
    let rc = evidence::load_receipts(p)?;
    let st = events::replay(p)?;
    let rows = ledger::rows(&pl, &rc, with_evidence, &st);
    Ok((pl, rows))
}

fn coverage_state(r: &ledger::Row) -> &'static str {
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
            strings::t("sweep_core.view.evidence_row.1", &[("a", &a.to_string())])
        } else {
            strings::t(
                "sweep_core.view.evidence_row.2",
                &[("a", &a.to_string()), ("why", &why.to_string())],
            )
        });
    }
    row
}

/// What a check judged by an agent says: the outcome, the sentence about what was looked at, and the
/// file kept with it. `None` for a receipt that is a command run.
fn judgment_text(r: &evidence::Receipt) -> Option<String> {
    let kind = match s(&r.v, "type") {
        "attach" => "met",
        "fail" if !s(&r.v, "file_hash").is_empty() => "failed",
        "unreachable" if !s(&r.v, "file_hash").is_empty() => "unreachable",
        "support" => &strings::t("sweep_core.view.judgment_text.1", &[]),
        _ => return None,
    };
    let file = format!(
        "{} ({})",
        s(&r.v, "file_name"),
        &s(&r.v, "file_hash")[..s(&r.v, "file_hash").len().min(12)]
    );
    Some(if s(&r.v, "reason").is_empty() {
        strings::t(
            "sweep_core.view.judgment_text.2",
            &[
                ("check", &r.check().to_string()),
                ("kind", &kind.to_string()),
                ("file", &file.to_string()),
            ],
        )
    } else {
        strings::t(
            "sweep_core.view.judgment_text.3",
            &[
                ("check", &r.check().to_string()),
                ("kind", &kind.to_string()),
                ("v3", &s(&r.v, "reason").to_string()),
                ("file", &file.to_string()),
            ],
        )
    })
}

fn coverage_block(rows: &[ledger::Row]) -> Value {
    json!({"type": "coverage", "rows": rows.iter().map(|r| json!({
        "id": r.id, "title": r.title, "unit": r.units.first().cloned().unwrap_or_default(),
        "checkpoint": r.checkpoints.first().cloned().unwrap_or_default(), "checks": r.checks.len(), "state": coverage_state(r)})).collect::<Vec<_>>()})
}

fn ledger_view(p: &Project) -> R<Value> {
    let (_, rows) = ledger_rows_view(p, true)?;
    let gaps = rows.iter().filter(|r| !r.missing.is_empty()).count();
    let out_rows: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.id, "title": r.title, "needs_you": false,
                "handled": {"tone": if r.missing.is_empty() { "ok" } else { "open" }, "text": if r.missing.is_empty() { strings::t("sweep_core.view.label.12", &[]) } else { strings::t("sweep_core.view.ledger_view.8", &[("v1", &r.missing.join(", ").to_string())]) }},
                "body": [
                    {"type": "table", "head": [strings::t("sweep_core.view.label.13", &[]), strings::t("sweep_core.view.label.14", &[])], "rows": [
                        [strings::t("sweep_core.view.label.15", &[]), r.units.join(", ")], [strings::t("sweep_core.view.label.16", &[]), r.checkpoints.join(", ")],
                        [strings::t("sweep_core.view.label.17", &[]), r.checks.join(", ")], [strings::t("sweep_core.view.label.18", &[]), r.evidence.join(", ")]]}
                ],
            })
        })
        .collect();
    let status_text = if gaps == 0 {
        strings::t("sweep_core.view.ledger_view.2", &[])
    } else {
        strings::t("sweep_core.view.ledger_view.3", &[])
    };
    let mut v = base(
        p,
        "ledger",
        "ledger",
        vec![
            strings::t("sweep_core.view.ledger_view.1", &[]).into(),
            p.config.project.clone(),
            strings::t("sweep_core.view.label.19", &[]),
        ],
        (status_text.as_str(), if gaps == 0 { "ok" } else { "wait" }),
        &strings::t("sweep_core.view.ledger_view.4", &[]),
        &strings::t("sweep_core.view.ledger_view.5", &[]),
        vec![
            fact(
                &strings::t("sweep_core.view.label.20", &[]),
                rows.len(),
                &strings::t("sweep_core.view.label.21", &[]),
            ),
            fact(
                &strings::t("sweep_core.view.label.22", &[]),
                gaps,
                &strings::t("sweep_core.view.label.23", &[]),
            ),
        ],
    );
    v["sections"] = json!([{"id": "parts", "title": &strings::t("sweep_core.view.ledger_view.6", &[]), "hint": &strings::t("sweep_core.view.ledger_view.7", &[]), "open": true, "blocks": [], "rows": out_rows}]);
    Ok(v)
}

fn coverage_view(p: &Project) -> R<Value> {
    let (_, rows) = ledger_rows_view(p, true)?;
    let proven = rows
        .iter()
        .filter(|r| coverage_state(r) == "proven")
        .count();
    let mut v = base(
        p,
        "coverage",
        "coverage",
        vec![
            strings::t("sweep_core.view.coverage_view.1", &[]).into(),
            p.config.project.clone(),
            strings::t("sweep_core.view.label.24", &[]),
        ],
        (
            &strings::t(
                "sweep_core.view.coverage_view.8",
                &[
                    ("proven", &proven.to_string()),
                    ("len", &rows.len().to_string()),
                ],
            ),
            if proven == rows.len() && !rows.is_empty() {
                "ok"
            } else {
                "info"
            },
        ),
        &strings::t("sweep_core.view.label.25", &[]),
        &strings::t("sweep_core.view.coverage_view.2", &[]),
        vec![
            fact(
                &strings::t("sweep_core.view.label.26", &[]),
                proven,
                &strings::t("sweep_core.view.coverage_view.3", &[]),
            ),
            fact(
                &strings::t("sweep_core.view.label.27", &[]),
                rows.len(),
                &strings::t("sweep_core.view.coverage_view.4", &[]),
            ),
        ],
    );
    v["sections"] = json!([{"id": "coverage", "title": strings::t("sweep_core.view.label.28", &[]), "hint": &strings::t("sweep_core.view.coverage_view.5", &[]), "open": true,
        "blocks": [coverage_block(&rows), {"type": "meter", "label": strings::t("sweep_core.view.label.29", &[]), "value": proven, "max": rows.len(), "unit": strings::t("sweep_core.view.label.30", &[])}], "rows": []}]);
    // Checks judged by an agent: the outcome, what was looked at, and the file kept with it.
    let judged: Vec<Value> = evidence::load_receipts(p)?
        .iter()
        .filter_map(|r| {
            judgment_text(r).map(|t| json!({"id": r.id(), "title": r.check(), "needs_you": false, "body": [text(&t)]}))
        })
        .collect();
    if !judged.is_empty() {
        v["sections"].as_array_mut().unwrap().push(json!({"id": "judged", "title": &strings::t("sweep_core.view.coverage_view.6", &[]), "hint": &strings::t("sweep_core.view.coverage_view.7", &[]), "open": true, "blocks": [], "rows": judged}));
    }
    Ok(v)
}

fn plan_view(p: &Project, st: &State) -> R<Value> {
    let pl = plan::load(p)?;
    let rc = evidence::load_receipts(p)?;
    let states = state_map(p, &pl, st, &rc);
    let mut unit_rows = Vec::new();
    for u in &pl.units {
        let id = s(u, "id");
        let stt = states.get(id).cloned().unwrap_or_default();
        let mut row = plan_row(p, u, &pl);
        row["handled"] = json!({"tone": tone_of_state(&stt), "text": stt});
        // The tests the unit runs, each in the mono face, or the tag for the full suite (R-62).
        let tests = s(u, "tests").trim();
        let tl = crate::strings::t("page.plan.unit.tests.label", &[]);
        if let Some(b) = row["body"].as_array_mut() {
            if !tests.is_empty() {
                b.push(text(&tl));
                b.push(json!({"type": "code", "text": tests}));
            } else {
                b.push(text(&crate::strings::t(
                    "page.plan.unit.full_suite.line",
                    &[("label", &tl), ("reason", s(u, "full_suite"))],
                )));
                if u.get("full_suite").is_none() && !pl.unit_knows_tests(id) {
                    b.push(text(&crate::strings::t(
                        "page.plan.unit.full_suite.old_plan",
                        &[],
                    )));
                }
            }
        }
        if tests.is_empty() && (u.get("full_suite").is_some() || !pl.unit_knows_tests(id)) {
            row["tags"] = json!([{"text": crate::strings::t("page.plan.unit.full_suite", &[]), "tone": "info"}]);
        }
        unit_rows.push(row);
    }
    let heavy_ids: Vec<String> = pl
        .checks
        .iter()
        .filter(|c| c["heavy"].as_bool() == Some(true))
        .map(|c| s(c, "id").to_string())
        .collect();
    let mut sections = vec![
        json!({"id": "units", "title": crate::strings::t("page.plan.units.title", &[]), "hint": crate::strings::t("page.plan.units.hint", &[]), "open": true, "blocks": [wave_block(&pl, &states)], "rows": unit_rows}),
    ];
    // While the engine asks the two plan questions of a run, one row for each (R-18).
    if let Some(r) = st.active_run() {
        let mut rows = Vec::new();
        for (key, id, answer) in [
            ("page.plan.question.wave_checks", "plan-q-wave", &r.wave),
            (
                "page.plan.question.unit_checks",
                "plan-q-unit",
                &r.unit_checks,
            ),
        ] {
            let mut row = json!({"id": id, "title": crate::strings::t(key, &[]), "body": []});
            match answer {
                None => {
                    row["needs_you"] = json!(true);
                    row["tags"] = json!([{"text": crate::strings::t("page.waits.kind.plan_questions", &[]), "tone": "wait"}]);
                    row["body"] = json!([text(&crate::strings::t("page.plan.question.chat", &[]))]);
                }
                Some(a) => {
                    row["body"] = json!([text(&crate::strings::t(
                        "page.plan.question.answered",
                        &[("answer", &a.to_string())]
                    ))]);
                }
            }
            rows.push(row);
        }
        sections.insert(0, json!({"id": "plan-questions", "title": crate::strings::t("page.plan.question.title", &[]), "open": true, "blocks": [], "rows": rows}));
    }
    sections.push(json!({"id": "handoffs", "title": crate::strings::t("page.plan.handoffs.title", &[]), "hint": crate::strings::t("page.plan.handoffs.hint", &[]), "open": false, "blocks": [],
        "rows": pl.handoffs.iter().map(|h| plan_row(p, h, &pl)).collect::<Vec<_>>()}));
    sections.push(json!({"id": "checkpoints", "title": crate::strings::t("page.plan.checkpoints.title", &[]), "hint": crate::strings::t("page.plan.checkpoints.hint", &[]), "open": false, "blocks": [],
        "rows": pl.checkpoints.iter().map(|h| plan_row(p, h, &pl)).collect::<Vec<_>>()}));
    sections.push(heavy_section(&pl));
    sections.push(crate::wavecheck::plan_section(&pl, st));
    sections.push(crate::wavecheck::unit_checks_section(p, &pl, st));
    // The problems come first on the page: a unit of a new plan that names no tests, a heavy check with no
    // limit (R-62, R-63).
    let mut problems: Vec<String> = pl.problems.clone();
    if let Some(x) = plan::heavy_limit_problem(&pl) {
        if !problems.contains(&x) {
            problems.push(x);
        }
    }
    if !problems.is_empty() {
        sections.insert(0, json!({"id": "problems", "title": crate::strings::t("page.plan.problems.title", &[]),
            "hint": crate::strings::t("page.plan.problems.hint", &[]), "open": true, "blocks": [],
            "rows": problems.iter().enumerate().map(|(i, x)| json!({"id": format!("P-{}", i + 1), "title": x, "needs_you": false, "label": "high", "body": []})).collect::<Vec<_>>()}));
    }
    let heavy_value = match pl.heavy_limit() {
        Some(n) if !heavy_ids.is_empty() => n.to_string(),
        _ => crate::strings::t("page.plan.heavy.none", &[]),
    };
    let mut lede = crate::strings::t("page.plan.lede", &[]);
    if !heavy_ids.is_empty() {
        let line = match pl.heavy_limit() {
            Some(n) => crate::strings::t(
                "page.plan.heavy.line",
                &[("checks", &heavy_ids.join(", ")), ("limit", &n.to_string())],
            ),
            None => crate::strings::t(
                "page.plan.heavy.line_no_limit",
                &[("checks", &heavy_ids.join(", "))],
            ),
        };
        lede = format!("{lede} {line}");
    }
    let mut v = base(
        p,
        "plan",
        "plan",
        vec![],
        (
            &crate::strings::t(
                if problems.is_empty() {
                    "page.plan.status.ok"
                } else {
                    "page.plan.status.problems"
                },
                &[],
            ),
            if problems.is_empty() { "ok" } else { "wait" },
        ),
        &crate::strings::t("page.plan.title", &[]),
        &lede,
        vec![
            fact(
                &crate::strings::t("page.plan.fact.units", &[]),
                pl.units.len(),
                &crate::strings::t("page.plan.fact.units_sub", &[]),
            ),
            fact(
                &crate::strings::t("page.plan.fact.waves", &[]),
                pl.waves().len(),
                &crate::strings::t("page.plan.fact.waves_sub", &[]),
            ),
            fact(
                &crate::strings::t("page.plan.fact.checkpoints", &[]),
                pl.checkpoints.len(),
                &crate::strings::t("page.plan.fact.checkpoints_sub", &[]),
            ),
            fact(
                &crate::strings::t("page.plan.fact.heavy_limit", &[]),
                heavy_value,
                &crate::strings::t("page.plan.fact.heavy_limit_sub", &[]),
            ),
        ],
    );
    if pl.units.is_empty() && !st.gate_passed("plan", None) {
        let stage = crate::gates::DESIGN_ORDER
            .iter()
            .find(|k| !st.gate_passed(k, None))
            .copied()
            .unwrap_or("idea");
        sections = vec![
            json!({"id": "none-yet", "title": crate::strings::t("page.plan.units.title", &[]), "open": true, "blocks": [],
            "rows": [{"id": "plan-none-yet", "title": crate::strings::t("page.plan.none_yet", &[("stage", stage)]), "needs_you": false, "body": []}]}),
        ];
    }
    v["sections"] = json!(sections);
    Ok(v)
}

/// A unit's row names its grants: number, files and whether it was withdrawn.
fn grants_line(st: &State, unit: &str) -> Option<String> {
    let sc = st.scope.get(unit).filter(|sc| !sc.grants.is_empty())?;
    Some(strings::t(
        "sweep_core.view.grants_line.1",
        &[(
            "v1",
            &(sc.grants
                .iter()
                .map(|g| {
                    strings::t(
                        if g.withdrawn.is_some() {
                            "sweep_core.view.grants_line.2w"
                        } else {
                            "sweep_core.view.grants_line.2"
                        },
                        &[
                            ("n", &g.n.to_string()),
                            (
                                "v3",
                                &(g.files
                                    .iter()
                                    .map(|f| s(f, "path"))
                                    .collect::<Vec<_>>()
                                    .join(", "))
                                .to_string(),
                            ),
                        ],
                    )
                })
                .collect::<Vec<_>>()
                .join("; "))
            .to_string(),
        )],
    ))
}

/// The steps the engine asks of the human in this intent now, the same list the index page and
/// `bf status` read.
fn intent_waits(p: &Project) -> Vec<crate::waits::Entry> {
    crate::waits::intent_entries(p, None).unwrap_or_default()
}

fn run_view(p: &Project, st: &State) -> R<Value> {
    let pl = plan::load(p)?;
    let rc = evidence::load_receipts(p)?;
    let states = run::unit_states(p, &pl, st, &rc);
    let map: HashMap<String, String> = states
        .iter()
        .map(|(a, b, _)| (a.clone(), b.clone()))
        .collect();
    let mut rows = Vec::new();
    for (id, state, why) in &states {
        let u = pl.unit(id).unwrap();
        let mut body = vec![text(&strings::t(
            "sweep_core.view.run_view.1",
            &[
                ("state", &state.to_string()),
                (
                    "v2",
                    &(why
                        .as_ref()
                        .map(|w| strings::t("sweep_core.view.run_view.2", &[("w", &w.to_string())]))
                        .unwrap_or_default())
                    .to_string(),
                ),
            ],
        ))];
        if let Some(us) = st.units.get(id) {
            body.push(text(&strings::t(
                "sweep_core.view.run_view.3",
                &[
                    ("rounds", &us.rounds.to_string()),
                    ("cost", &format!("{:.2}", us.cost)),
                ],
            )));
            for n in &us.notes {
                body.push(text(n));
            }
            body.extend(round_lines(&us.review_rounds));
        }
        let fx = crate::ckfix::fixes_of_unit(st, id);
        if !fx.is_empty() {
            body.push(text(&strings::t(
                "sweep_core.view.run_view.4",
                &[("v1", &fx.join(", ").to_string())],
            )));
        }
        if let Some(l) = grants_line(st, id) {
            body.push(text(&l));
        }
        for a in st
            .accepted
            .iter()
            .filter(|a| a.scope == "unit" && a.subject == *id && a.by == crate::judge::findings::BY)
        {
            body.push(text(&crate::strings::t(
                "judge_findings_flow.view.unit_line",
                &[
                    ("level", &a.level),
                    ("finding", &a.id),
                    ("reason", &a.quote),
                ],
            )));
        }
        for c in pl.unit_checks(id) {
            if let Some(r) = rc.iter().rfind(|r| r.check() == s(c, "id") && r.is_run()) {
                body.push(evidence_row(r));
            }
        }
        let waits_here = matches!(state.as_str(), "blocked" | "parked");
        let mut tags = Vec::new();
        if waits_here {
            // The tag of its kind and its step, from the keys of the lists of what waits (S-9).
            tags.push(
                json!({"text": crate::strings::t("page.waits.kind.unit", &[]), "tone": "wait"}),
            );
            body.push(text(&crate::waits::sentence(
                crate::waits::Kind::Unit,
                state,
                id,
                "",
                &json!({"unit": id, "state": state}),
            )));
        }
        // A unit whose report is being taken carries its tag and no new step (R-34).
        if crate::lock::taking_open(p, id).is_some() {
            tags.push(
                json!({"text": crate::strings::t("page.run.unit.report_taken", &[]), "tone": "info"}),
            );
        }
        rows.push(
            json!({"id": id, "title": s(u, "title"), "needs_you": waits_here, "tags": tags,
            "handled": {"tone": tone_of_state(state), "text": state}, "body": body}),
        );
    }
    // The rows that wait for the human on a unit or a wave: a worker's question, a parked sync and a
    // check marked failed or unreachable, each with its tag and its step, the thing an entry of the lists
    // of what waits leads to (S-9, D-32).
    for e in intent_waits(p).iter().filter(|e| {
        matches!(
            e.kind,
            Kind::WorkerQuestion | Kind::SyncParked | Kind::Check
        )
    }) {
        rows.push(intent::entry_row(st, e));
    }
    // The main branch holds work the intent lacks: one information row that is no step (R-13).
    for m in crate::run::main_ahead(p, st, &pl) {
        rows.push(json!({"id": format!("main-ahead-{}", s(&m, "repo")), "needs_you": false,
            "title": crate::strings::t("page.run.main_ahead", &[("repo", s(&m, "repo")), ("command", s(&m, "command"))]),
            "body": []}));
    }
    let log = events::load_log(p)?;
    let recent: Vec<Value> = log.events.iter().rev().take(15).map(|e| {
        let (short, cut) = crate::amend::shorten_event(e);
        let mut line = crate::amend::event_line(&strip_event(&short), cut);
        // No event row holds more than 2,000 bytes (R-52).
        if line.len() > crate::amend::EVENT_LINE_MAX {
            let mut at = crate::amend::EVENT_LINE_MAX;
            while !line.is_char_boundary(at) {
                at -= 1;
            }
            line.truncate(at);
        }
        json!({"id": format!("E-{}", e["seq"]), "title": format!("{} {}", s(e, "at"), s(e, "kind")), "body": [{"type": "code", "text": line}]})
    }).collect();
    let run = st.active_run();
    let blocks = vec![wave_block(&pl, &map)];
    let landed = map.values().filter(|x| x.as_str() == "landed").count();
    let cost = intent::cost_section(p, st);
    let mut v = base(
        p,
        "run",
        run.map(|r| r.id.as_str()).unwrap_or("no-run"),
        vec![],
        (
            &match run {
                Some(r) => crate::strings::t(
                    if r.test_mode {
                        "page.run.status.test"
                    } else {
                        "page.run.status.real"
                    },
                    &[("run", &r.id)],
                ),
                None => crate::strings::t("page.index.state.run_none", &[]),
            },
            if run.is_some() { "info" } else { "wait" },
        ),
        &crate::strings::t("page.run.title", &[]),
        &crate::strings::t("page.run.lede", &[]),
        vec![
            fact(
                &crate::strings::t("page.run.fact.landed", &[]),
                crate::strings::t(
                    "page.fact.of",
                    &[
                        ("n", &landed.to_string()),
                        ("m", &pl.units.len().to_string()),
                    ],
                ),
                &crate::strings::t("page.run.fact.landed_sub", &[]),
            ),
            fact(
                &crate::strings::t("page.run.fact.events", &[]),
                st.event_count,
                &crate::strings::t("page.run.fact.events_sub", &[]),
            ),
            fact(
                &crate::strings::t("page.run.fact.cost", &[]),
                format!("{:.2}", st.cost),
                &p.policy.budget.unit,
            ),
        ],
    );
    let check_rows = |off: &std::collections::BTreeMap<String, String>| -> Vec<Value> {
        crate::checks::all().iter().map(|c| {
            let why = off.get(c.name);
            let on = c.required && why.is_none();
            json!({"id": c.name, "title": c.name,
                "handled": {"tone": if on { "ok" } else { "open" }, "text": if on { "required" } else { "off" }},
                "body": [text(&strings::t("sweep_core.view.run_view.11", &[("name", &c.family.name().to_string()), ("name_2", &c.stage.name().to_string()), ("name_3", &c.proof.name().to_string()), ("v4", &(why.map(|r| strings::t("sweep_core.view.run_view.5", &[("r", &r.to_string())])).unwrap_or_default()).to_string())]))]})
        }).collect()
    };
    let mut secs = vec![
        json!({"id": "units", "title": crate::strings::t("page.run.units.title", &[]), "hint": crate::strings::t("page.run.units.hint", &[]), "open": true, "blocks": blocks, "rows": rows}),
        cost,
        crate::scope::section(st, &pl, None),
        json!({"id": "checks-default", "title": crate::strings::t("page.run.checks_default.title", &[]), "hint": crate::strings::t("page.run.checks_default.hint", &[]), "open": false, "blocks": [], "rows": check_rows(&st.checks_default)}),
    ];
    if let Some(r) = run {
        secs.push(json!({"id": "checks-run", "title": crate::strings::t("page.run.checks_run.title", &[("run", &r.id)]), "hint": crate::strings::t("page.run.checks_run.hint", &[]), "open": false, "blocks": [], "rows": check_rows(&r.checks_off)}));
    }
    if st.absent.on {
        let list = st
            .absent
            .returning
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let list = if list.is_empty() {
            crate::strings::t("absent_briefs.status.none", &[])
        } else {
            list
        };
        secs.push(json!({"id": "human-absent", "title": crate::strings::t("absent_briefs.view.row_title", &[]),
            "hint": crate::strings::t("absent_briefs.view.hint", &[]), "open": true, "blocks": [],
            "rows": [{"id": "human-absent-flag", "title": crate::strings::t("absent_briefs.view.row_title", &[]), "needs_you": false,
                "body": [text(&crate::strings::t("absent_briefs.view.row_body",
                    &[("since", &st.absent.since), ("session", &st.absent.session), ("sessions", &list)]))]}]}));
    }
    secs.push(judged_section(st));
    secs.push(judged_findings_section(st));
    secs.push(policy_section(p));
    v["policy"] = run::work_policy(p);
    let made = crate::gates::made_by(p)?;
    let amends = crate::gates::amendments_json(st);
    if !amends.is_empty() {
        secs.push(json!({"id": "amendments", "title": crate::strings::t("page.amend.title", &[]), "hint": crate::strings::t("page.amend.hint", &[]), "open": true, "blocks": [],
            "rows": amends.iter().map(|a| json!({"id": a["id"], "title": a["ids"].as_array().map(|x| x.iter().filter_map(|i| i.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
                "handled": {"tone": match a["status"].as_str() { Some("approved") => "ok", Some("withdrawn") => "accepted", _ => "open" },
                    "text": if a["repair"] == true { strings::t("sweep_core.view.run_view.6", &[("v1", &a["status"].as_str().unwrap_or("").to_string())]) } else { a["status"].as_str().unwrap_or("").to_string() }},
                "tags": intent::amend_tags(a["status"].as_str().unwrap_or("")),
                "needs_you": matches!(a["status"].as_str(), Some("open") | Some("narrowed")) && a["repair"] != true,
                "body": amendment_body_with(a, &log.events)})).collect::<Vec<_>>()}));
    }
    // The amendment page: for each amendment that is not withdrawn, the four stages as sections,
    // each with its records or its not affected sentence.
    let pl_now = plan::load(p)?;
    let mut reviews = serde_json::Map::new();
    for a in st.amends.iter().filter(|a| a.status != "withdrawn") {
        let repair = crate::amend::is_repair(a);
        if !repair {
            reviews.insert(
                a.id.clone(),
                crate::checks::review::page_section(p, st, &a.id)?,
            );
        }
        // What its checkpoint operations would leave: a renamed checkpoint shows under its old number,
        // marked as moved, so the human's read mark follows it.
        let edit = if a.ops.is_empty() {
            None
        } else {
            crate::amend::edit_of(p, st, &a.ops).ok()
        };
        if let Some(sec) = intent::answers_section(p, a) {
            secs.push(sec);
        }
        for c in crate::amend::coverage(p, a)? {
            let mut rows: Vec<Value> = if let Some(d) = &c.sentence {
                vec![json!({"id": s(d, "id"), "title": s(d, "title"),
                    "handled": {"tone": "accepted", "text": &strings::t("sweep_core.view.run_view.7", &[])},
                    "body": [text(if s(d, "text").is_empty() { s(d, "chosen") } else { s(d, "text") })]})]
            } else {
                c.records
                    .iter()
                    .map(|r| {
                        let mut row = design_row(r, None);
                        crate::intent_links::decorate_row(p, &mut row, r);
                        row
                    })
                    .collect()
            };
            if c.sentence.is_none() {
                for (row, rec) in rows.iter_mut().zip(c.records.iter()) {
                    if s(rec, "kind") == "unit" {
                        if let Some(b) = row["body"].as_array_mut() {
                            b.extend(unit_files_tests(
                                &pl_now,
                                rec,
                                amendment_makes_new(a, s(rec, "id")),
                            ));
                        }
                    }
                }
            }
            // A record that did not exist before the amendment is drawn as new, with every field in its
            // body (R-43). An id it names with no record yet is one row with the problem tag.
            if c.sentence.is_none() {
                for (row, rec) in rows.iter_mut().zip(c.records.iter()) {
                    if a.changes
                        .iter()
                        .any(|ch| s(ch, "id") == s(rec, "id") && s(ch, "how") == "new")
                    {
                        row["round"] = json!("new");
                        row["round_note"] = json!(crate::strings::t("page.round.new", &[]));
                        if let Some(b) = row["body"].as_array_mut() {
                            b.push(json!({"type": "code", "text": record_toml(rec)}));
                        }
                    }
                }
            }
            for m in intent::missing_rows(p, a) {
                let stage = schema::kind_of_id(s(&m, "id"))
                    .and_then(|k| crate::gates::stage_of_kind(k.name));
                if stage == Some(c.stage) {
                    rows.push(m);
                }
            }
            mark_made(&mut rows, &made);
            if let (true, "plan") = (edit.is_some(), c.stage) {
                if let Some(e) = &edit {
                    let touched = e.touched();
                    rows.retain(|r| !touched.iter().any(|t| *t == r["id"]));
                    for (id, rec, how) in crate::amend::plan_rows(e) {
                        let mut r = design_row(&rec, None);
                        r["id"] = json!(id);
                        r["handled"] = json!({"tone": "accepted", "text": how});
                        rows.push(r);
                    }
                }
            }
            let tail = if c.covered() || repair {
                String::new()
            } else {
                strings::t("sweep_core.view.run_view.8", &[])
            };
            let mark = if repair {
                strings::t("sweep_core.view.run_view.9", &[])
            } else {
                String::new()
            };
            secs.push(json!({"id": format!("{}-{}", a.id, c.stage),
                "title": format!("{}: {}{}{}", a.id, c.stage, mark, tail),
                "hint": &strings::t("sweep_core.view.run_view.10", &[]),
                "open": true, "blocks": [], "rows": rows}));
        }
        // Everything the narrowing recorded as differing from the approved content, kept records
        // included: the list the fingerprint covers, read from the narrowing, not recomputed.
        if !a.changes.is_empty() {
            let rows: Vec<Value> = a
                .changes
                .iter()
                .map(|c| {
                    let mut r = change_row(c);
                    if s(&c["record"], "kind") == "unit"
                        && str_list(&c["record"], "files") != str_list(&c["was"], "files")
                    {
                        if let Some(b) = r["body"].as_array_mut() {
                            b.extend(unit_files_tests(
                                &pl_now,
                                &c["record"],
                                amendment_makes_new(a, s(&c["record"], "id")),
                            ));
                        }
                    }
                    r
                })
                .collect();
            secs.push(json!({"id": format!("{}-changes", a.id),
                "title": format!("{}: {}", a.id, crate::strings::t("page.amend.changes.title", &[])),
                "hint": crate::strings::t("page.amend.changes.hint", &[]),
                "open": true, "blocks": [], "rows": rows}));
        }
    }
    // The records of other intents that link to what an amendment changes, named before the human
    // approves it (R-28, J-10).
    for a in st.amends.iter().filter(|a| a.status != "withdrawn") {
        let mut set: Vec<String> = a.ids.clone();
        set.extend(a.touched.iter().cloned());
        let Some(linking) = crate::intent_links::linked_records(p, &set) else {
            secs.push(json!({"id": format!("{}-linked", a.id),
                "title": crate::strings::t("cli.links.page.title", &[("amend", &a.id)]),
                "hint": crate::strings::t("cli.links.impact.unreadable", &[]),
                "open": true, "blocks": [], "rows": []}));
            continue;
        };
        if linking.is_empty() {
            continue;
        }
        if let Some(sec) = intent::impact_section(a, &linking) {
            secs.push(sec);
        }
    }
    let mut recent = recent;
    recent.push(json!({"id": "events-whole-note", "needs_you": false, "title": crate::strings::t("page.run.events.whole_note", &[]), "body": []}));
    secs.push(json!({"id": "events", "title": crate::strings::t("page.run.events.title", &[]), "hint": crate::strings::t("page.run.events.hint", &[]), "open": false, "blocks": [], "rows": recent}));
    if st.runs.is_empty() {
        // An intent in design with no run: one line each in the units, cost and events sections, and the page
        // names the open gate or the open questions, never a step to start a run (R-46).
        let line = |id: &str| json!({"id": id, "title": crate::strings::t("page.run.none_yet", &[]), "needs_you": false, "body": []});
        let open_gate = st
            .gates
            .iter()
            .find(|g| g.status == "open")
            .map(|g| g.id.clone());
        let open_questions = p
            .list_records(schema::kind_by_name("question"))
            .map(|q| q.iter().filter(|q| q.get("answer").is_none()).count())
            .unwrap_or(0);
        for sec in secs.iter_mut() {
            match sec["id"].as_str() {
                Some("units") => {
                    let mut rows = vec![line("none-yet")];
                    if let Some(g) = &open_gate {
                        rows.push(json!({"id": "none-gate", "needs_you": false, "body": [],
                            "title": crate::strings::t("page.run.none_gate", &[("gate", g)])}));
                    } else if open_questions > 0 {
                        rows.push(json!({"id": "none-questions", "needs_you": false, "body": [],
                            "title": crate::strings::t("page.run.none_questions", &[("count", &open_questions.to_string())])}));
                    }
                    sec["rows"] = json!(rows);
                }
                Some("cost") => sec["rows"] = json!([line("none-yet")]),
                Some("events") => sec["rows"] = json!([line("none-yet")]),
                _ => {}
            }
        }
    }
    if st.amends.iter().any(|a| a.status != "withdrawn") {
        v["answer"] = json!({"how": "chat", "prompt": crate::strings::t("page.amend.answer", &[])});
    }
    v["amendment_reviews"] = Value::Object(reviews);
    v["sections"] = json!(secs);
    Ok(v)
}

/// One value as a line: a string as it is, a list of strings joined, anything else as compact JSON.
fn field_text(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Array(a) if a.iter().all(|i| i.is_string()) => format!(
            "[{}]",
            a.iter()
                .filter_map(|i| i.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        other => other.to_string(),
    }
}

/// Every field that differs between the approved content and the content now, as lines: the field,
/// then the old value, then the new one. A field on one side only shows as added or removed. Walks
/// the records, so it covers every kind and every field.
fn diff_lines(was: &Value, now: &Value) -> Vec<String> {
    let empty = serde_json::Map::new();
    let (w, n) = (
        was.as_object().unwrap_or(&empty),
        now.as_object().unwrap_or(&empty),
    );
    let mut keys: Vec<&String> = w.keys().chain(n.keys()).collect();
    keys.sort();
    keys.dedup();
    let mut out = Vec::new();
    for k in keys {
        match (w.get(k), n.get(k)) {
            (Some(a), Some(b)) if a == b => {}
            (Some(a), Some(b)) => out.push(strings::t(
                "sweep_core.view.diff_lines.1",
                &[
                    ("k", &k.to_string()),
                    ("v2", &field_text(a).to_string()),
                    ("v3", &field_text(b).to_string()),
                ],
            )),
            (None, Some(b)) => out.push(strings::t(
                "sweep_core.view.diff_lines.2",
                &[("k", &k.to_string()), ("v2", &field_text(b).to_string())],
            )),
            (Some(a), None) => out.push(strings::t(
                "sweep_core.view.diff_lines.3",
                &[("k", &k.to_string()), ("v2", &field_text(a).to_string())],
            )),
            (None, None) => {}
        }
    }
    out
}

/// One row of the list a narrowing stored: the record as it was approved and as it is, with every
/// field that differs, marked as changed, new or removed.
fn change_row(c: &Value) -> Value {
    let (rec, was) = (&c["record"], &c["was"]);
    let how = c["how"].as_str().unwrap_or("changed");
    let title = if s(rec, "title").is_empty() {
        s(was, "title")
    } else {
        s(rec, "title")
    };
    let body: Vec<Value> = diff_lines(was, rec).iter().map(|l| text(l)).collect();
    json!({"id": c["id"], "title": title, "body": body,
        "handled": {"tone": if c["kept"] == true { "open" } else { "accepted" }, "text": how}})
}

fn strip_event(e: &Value) -> Value {
    let mut m = e.clone();
    if let Some(o) = m.as_object_mut() {
        for k in ["prev", "h", "text", "snapshot", "impact"] {
            o.remove(k);
        }
    }
    m
}

/// One line per review round: its number, the content it judged, what it covered and its result.
fn round_lines(rounds: &[Value]) -> Vec<Value> {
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
            text(&strings::t(
                "sweep_core.view.round_lines.1",
                &[
                    ("v1", &r["round"].to_string()),
                    ("v2", &&content[..content.len().min(12)].to_string()),
                    ("v3", &r["covered"].as_str().unwrap_or("").to_string()),
                    (
                        "v4",
                        &(if result.is_empty() {
                            String::new()
                        } else {
                            strings::t(
                                "sweep_core.view.round_lines.2",
                                &[("result", &result.to_string())],
                            )
                        })
                        .to_string(),
                    ),
                ],
            ))
        })
        .collect()
}

fn failed_line(x: &Value) -> String {
    let tail = x["tail"]
        .as_str()
        .unwrap_or("")
        .lines()
        .last()
        .unwrap_or("");
    let exit = if x["exit"].is_null() {
        t("page.fix.exit_none", &[])
    } else {
        x["exit"].to_string()
    };
    t(
        "page.fix.failed_line",
        &[
            ("check", x["check"].as_str().unwrap_or("")),
            ("command", x["command"].as_str().unwrap_or("")),
            ("exit", &exit),
            ("tail", tail),
        ],
    )
}

fn finding_line(x: &Value) -> String {
    t(
        "page.fix.finding_line",
        &[
            ("severity", x["severity"].as_str().unwrap_or("")),
            ("title", x["title"].as_str().unwrap_or("")),
            ("at", x["where"].as_str().unwrap_or("")),
        ],
    )
}

/// One line for each review round of a fix: the round named as round N of the same fix, its review called a
/// fix review, the content it judged, what it covered and its result (R-36, R-40).
fn fix_round_lines(rounds: &[Value]) -> Vec<Value> {
    rounds
        .iter()
        .map(|r| {
            let content = r["content"].as_str().unwrap_or("");
            let content = &content[..content.len().min(12)];
            let n = r["round"].as_u64().unwrap_or(0).to_string();
            let name = t("page.fix.round.name", &[("n", &n)]);
            let review = t("page.fix.review.name", &[]);
            if r["accepted"] == true {
                return text(&t(
                    "page.fix.round.accepted",
                    &[("name", &name), ("review", &review), ("content", content)],
                ));
            }
            let result = r["result"].as_str().unwrap_or("");
            let tail = if result.is_empty() {
                String::new()
            } else {
                t("page.fix.round.result", &[("result", result)])
            };
            text(&t(
                "page.fix.round.line",
                &[
                    ("name", &name),
                    ("review", &review),
                    ("content", content),
                    ("covered", r["covered"].as_str().unwrap_or("")),
                    ("result", &tail),
                ],
            ))
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn fix_row(
    id: &str,
    checkpoint: &str,
    source: &str,
    phase: &str,
    note: &str,
    failed: &[Value],
    findings: &[Value],
    files: Option<&[String]>,
    units: &[String],
    by_file: &Value,
    rounds: &[Value],
    decided: &[Value],
) -> Value {
    let mut body = vec![text(&t(
        if source == "check" {
            "page.fix.set_off.check"
        } else {
            "page.fix.set_off.review"
        },
        &[],
    ))];
    for x in failed {
        body.push(text(&t("page.fix.item", &[("line", &failed_line(x))])));
    }
    for x in findings {
        body.push(text(&t(
            "page.fix.item_finding",
            &[("line", &finding_line(x))],
        )));
    }
    body.push(text(&t(
        if note.is_empty() {
            "page.fix.phase"
        } else {
            "page.fix.phase_note"
        },
        &[("phase", phase), ("note", note)],
    )));
    body.push(text(&match files {
        Some(f) if !f.is_empty() => t("page.fix.files.some", &[("files", &f.join(", "))]),
        Some(_) => t("page.fix.files.none", &[]),
        None => t("page.fix.files.later", &[]),
    }));
    if units.is_empty() {
        body.push(text(&t("page.fix.units.none", &[])));
    } else {
        let per: Vec<String> = by_file
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(f, us)| {
                        let us: Vec<&str> = us
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|u| u.as_str())
                            .collect();
                        t(
                            "page.fix.units.file",
                            &[("file", f), ("units", &us.join(", "))],
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        body.push(text(&if per.is_empty() {
            t("page.fix.units.some", &[("units", &units.join(", "))])
        } else {
            t(
                "page.fix.units.by_file",
                &[("units", &units.join(", ")), ("per", &per.join("; "))],
            )
        }));
    }
    if rounds.is_empty() {
        body.push(text(&t("page.fix.rounds.none", &[])));
    }
    body.extend(fix_round_lines(rounds));
    // A fix that had commits when the human decided one of its findings says so (R-57).
    if decided
        .iter()
        .any(|d| d["had_commits"].as_bool() == Some(true))
    {
        body.push(text(&t("page.fix.had_commits", &[])));
    }
    let mut row = json!({"id": id,
        "title": t(
            if source == "check" { "page.fix.row.title_check" } else { "page.fix.row.title_review" },
            &[("k", checkpoint)],
        ),
        "needs_you": matches!(phase, "parked" | "gap"),
        "handled": {"tone": if phase == "done" { "ok" } else { "open" }, "text": phase},
        "body": body});
    // A parked fix carries the tag of its kind and says it waits for the human's release (S-7).
    if matches!(phase, "parked" | "gap") {
        row["tags"] = json!([{"text": t(&Kind::FixParked.page_word_key(), &[]), "tone": "wait"}]);
        let variant = if phase == "gap" { "gap" } else { "" };
        let step = crate::waits::sentence(
            Kind::FixParked,
            variant,
            checkpoint,
            "",
            &json!({"checkpoint": checkpoint}),
        );
        row["body"].as_array_mut().unwrap().push(text(&step));
    }
    row
}

/// A `checkpoint.fix.add` of human findings the log holds: its position, the step it was written at and the
/// ids it added (R-81).
struct HumanAdd {
    seq: u64,
    step: String,
    ids: Vec<String>,
}

fn human_adds(p: &Project, kid: &str) -> Vec<HumanAdd> {
    let Ok(log) = events::load_log(p) else {
        return Vec::new();
    };
    log.events
        .iter()
        .filter(|e| {
            e["kind"].as_str() == Some("checkpoint.fix.add")
                && e["human"].as_bool() == Some(true)
                && s(e, "checkpoint") == kid
        })
        .map(|e| HumanAdd {
            seq: e["seq"].as_u64().unwrap_or(0),
            step: s(e, "step").to_string(),
            ids: events::id_pairs(&e["finding_ids"])
                .iter()
                .map(|(r, i)| format!("r{r}.{i}"))
                .collect(),
        })
        .collect()
}

/// The lines of a fix's row about the human findings it took, those outside its stored design and, while it
/// is parked at its round limit, those it holds for the release (R-81, S-7). Each text is a key.
fn human_lines(row: &mut Value, took: &[&HumanAdd], parked: bool) {
    let Some(body) = row["body"].as_array_mut() else {
        return;
    };
    let mut outside: Vec<String> = Vec::new();
    for a in took {
        let ids = a.ids.join(", ");
        let step = t(&format!("page.fix.step.{}", a.step), &[]);
        body.push(text(&t(
            "page.fix.human_added",
            &[("ids", &ids), ("step", &step)],
        )));
        outside.extend(a.ids.iter().cloned());
    }
    if !outside.is_empty() {
        body.push(text(&t(
            "page.fix.outside_design",
            &[("ids", &outside.join(", "))],
        )));
    }
    if parked {
        let held: Vec<String> = took
            .iter()
            .filter(|a| a.step == "park")
            .flat_map(|a| a.ids.clone())
            .collect();
        if !held.is_empty() {
            body.push(text(&t(
                "page.fix.human_held",
                &[("ids", &held.join(", "))],
            )));
        }
    }
}

/// The fixes of a checkpoint: every finished one in order, then the open one.
fn fix_rows(st: &State, kid: &str, adds: &[HumanAdd]) -> Vec<Value> {
    let mut rows: Vec<Value> = st
        .ck_fixes
        .iter()
        .filter(|d| d.checkpoint == kid)
        .map(|d| {
            let mut row = fix_row(
                &d.id,
                kid,
                &d.source,
                "done",
                &crate::ckfix::done_page(&d.rounds_log, &d.marks),
                &d.origin_failed,
                &d.origin_findings,
                Some(&d.files),
                &d.units,
                &d.by_file,
                &d.rounds_log,
                &d.decided,
            );
            let took: Vec<&HumanAdd> = adds
                .iter()
                .filter(|a| a.seq > d.open_seq && (d.seq == 0 || a.seq < d.seq))
                .collect();
            human_lines(&mut row, &took, false);
            row
        })
        .collect();
    if let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == kid) {
        let n = rows.len() + 1;
        let mut note = String::new();
        if !f.reason.is_empty() {
            note.push_str(&t(
                "page.fix.reason",
                &[("reason", f.reason.trim_end_matches('.'))],
            ));
        }
        if !f.missing.is_empty() {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str(&t(
                "page.fix.missing",
                &[("missing", &f.missing.join("; "))],
            ));
        }
        let mut row = fix_row(
            &format!("{kid}-fix-{n}"),
            kid,
            &f.source,
            &f.phase,
            &note,
            &f.origin_failed,
            &f.origin_findings,
            None,
            &[],
            &Value::Null,
            &f.rounds_log,
            &f.decided,
        );
        let took: Vec<&HumanAdd> = adds
            .iter()
            .filter(|a| a.seq > f.open_seq && a.ids.iter().any(|i| f.outside_design.contains(i)))
            .collect();
        human_lines(&mut row, &took, f.phase == "parked");
        if !f.design.is_null() {
            // The stored design in plain words beside the findings it answers, with its word and, for an
            // `ask`, its reason (R-64); the human findings outside it are the lines above.
            if let Some(body) = row["body"].as_array_mut() {
                body.push(text(&t("fix_design.page.title", &[])));
                for line in crate::ckfix::design::text(f).lines() {
                    body.push(text(line));
                }
            }
            if f.design_step == "ask" {
                row["needs_you"] = json!(true);
            }
        }
        rows.push(row);
    }
    rows
}

use crate::strings::t;

/// One row for each finding of the checkpoint's reviews and audits: its id, its source, its weight and what
/// became of it. The critical, high and medium findings come first (S-7, R-77, R-78).
fn checkpoint_finding_rows(
    st: &State,
    pl: &Plan,
    k: &str,
    rounds: &[crate::ckreview::Round],
    waiting: &[(u32, u32)],
    waits: Option<&str>,
) -> Vec<Value> {
    let mut blocking_rows = Vec::new();
    let mut low_rows = Vec::new();
    for r in rounds.iter().filter(|r| crate::ckreview::reported(r)) {
        for (i, f) in r.findings.iter().enumerate() {
            let fate = crate::ckreview::fate(st, k, r.round, i, f);
            let mut state = fate
                .as_ref()
                .map(|x| x.0.clone())
                .unwrap_or_else(|| "open".to_string());
            let wants_fix = state == "open"
                && crate::ckreview::is_human(&r.source)
                && waiting.contains(&(r.round, i as u32 + 1));
            if wants_fix {
                state = "wants_fix".to_string();
            }
            let reason = fate.as_ref().map(|x| x.1.clone()).unwrap_or_default();
            let source_label = crate::ckconfirm::source_label(pl, &r.source);
            let body_state = match state.as_str() {
                "answered" => t(
                    "page.finding.answered.body",
                    &[
                        ("by", &reason),
                        ("source", &crate::ckconfirm::source_text(&r.source)),
                    ],
                ),
                "fixed" => t("page.finding.fixed.body", &[("by", &reason)]),
                "accepted"
                    if st.ck_settled.iter().rev().any(|x| {
                        x.checkpoint == k
                            && x.round == r.round
                            && x.index as usize == i + 1
                            && x.by == crate::judge::findings::BY
                    }) =>
                {
                    t(
                        "judge_findings_flow.view.fix_body",
                        &[("level", s(f, "severity")), ("reason", &reason)],
                    )
                }
                "accepted" | "declined" => t(
                    &format!("page.finding.{state}.body"),
                    &[("reason", &reason)],
                ),
                _ => String::new(),
            };
            let sev = s(f, "severity");
            let mut body = vec![
                text(&t("page.finding.where", &[("where", s(f, "where"))])),
                text(&t("page.finding.action", &[("action", s(f, "action"))])),
                text(&t(
                    "page.finding.from_round",
                    &[("round", &r.round.to_string())],
                )),
            ];
            if !body_state.is_empty() {
                body.push(text(&body_state));
            }
            let human = crate::ckreview::is_human(&r.source);
            let mut tags = vec![
                json!({"text": t(&format!("page.weight.{sev}"), &[]), "tone": "none"}),
                json!({"text": source_label, "tone": "info"}),
            ];
            let mut quote = Value::Null;
            if human {
                let turn = f["turn"].as_u64().unwrap_or(0).to_string();
                let label = t("page.quote.label", &[("turn", &turn)]);
                body.push(text(&label));
                body.push(text(s(f, "action")));
                quote = json!({"label": label, "text": s(f, "action"), "turn": f["turn"]});
                if f["severity_given"].as_bool() == Some(false) {
                    tags.push(
                        json!({"text": t("page.finding.weight.not_given", &[]), "tone": "none"}),
                    );
                }
            }
            // R-57, D-27: what the fix at work makes of this finding, and what the human decided while a fix
            // was open.
            let fid = format!("r{}.{}", r.round, i + 1);
            // The item of the stored design that answers this finding (D-34, both ways linked).
            if let Some(it) = st
                .ck_fix
                .as_ref()
                .filter(|x| x.checkpoint == k)
                .and_then(|x| x.design["items"].as_array())
                .and_then(|its| its.iter().find(|it| s(it, "id") == fid))
            {
                let what = if it["marked"].as_bool() == Some(true) {
                    t("page.fix.item.plan_change", &[])
                } else {
                    s(it, "what").to_string()
                };
                body.push(text(&t(
                    "page.finding.design_item",
                    &[("id", &fid), ("what", &what)],
                )));
            }
            if let Some(of) = st.ck_fix.as_ref().filter(|x| x.checkpoint == k) {
                if state == "open" {
                    let taken = of.origin_ids.contains(&(r.round, i as u32 + 1))
                        || of.added.iter().any(|a| a.0 == fid);
                    let key = if taken {
                        "ck_fix_rounds.page.open_taken"
                    } else {
                        "ck_fix_rounds.page.open_not_taken"
                    };
                    body.push(text(&t(key, &[])));
                }
            }
            let decided_mid = st
                .ck_fix
                .iter()
                .filter(|x| x.checkpoint == k)
                .flat_map(|x| x.decided.iter())
                .chain(
                    st.ck_fixes
                        .iter()
                        .filter(|x| x.checkpoint == k)
                        .flat_map(|x| x.decided.iter()),
                )
                .find(|d| d["id"] == json!(fid));
            // A finding the human decided while a fix was open left that fix; the changes already made for
            // it stay and are reviewed (R-57).
            if decided_mid.is_some() {
                body.push(text(&t("page.finding.left_fix", &[])));
            }
            let waits_key = if wants_fix { waits } else { None };
            if let Some(w) = waits_key {
                body.push(text(&t(&format!("page.finding.wants_fix.{w}"), &[])));
            }
            let row = json!({
                "quote": quote,
                "waits_for": waits_key,
                "weight_given": !human || f["severity_given"].as_bool() != Some(false),
                "id": format!("r{}.{}", r.round, i + 1),
                "title": s(f, "title"),
                "severity": sev,
                "label": sev,
                "weight_text": t(&format!("page.weight.{sev}"), &[]),
                "handled": {"tone": match state.as_str() { "fixed" => "ok", "accepted" | "declined" => "accepted", _ => "open" },
                            "text": t(&format!("page.finding.state.{state}"), &[])},
                "tags": tags,
                "source": crate::ckconfirm::source_kind(pl, &r.source),
                "source_check": r.source,
                "source_text": source_label,
                "state": state,
                "state_text": t(&format!("page.finding.state.{state}"), &[]),
                "fate": crate::ckreview::fate_text(st, k, r.round, i, f),
                "needs_you": state == "open" && crate::ckreview::blocking(f),
                "body": body,
            });
            if crate::ckreview::blocking(f) {
                blocking_rows.push(row);
            } else {
                low_rows.push(row);
            }
        }
    }
    // The findings of the fixes' reviews, `f<round>.<number>` (R-39, S-7).
    let mut histories: Vec<(String, u64, &[Value], &[Value])> = st
        .ck_fixes
        .iter()
        .filter(|d| d.checkpoint == k)
        .map(|d| {
            (
                d.id.clone(),
                d.open_seq,
                d.history.as_slice(),
                d.rounds_log.as_slice(),
            )
        })
        .collect();
    if let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == k) {
        histories.push((
            format!("{k}-fix-{}", histories.len() + 1),
            f.open_seq,
            f.history.as_slice(),
            f.rounds_log.as_slice(),
        ));
    }
    for (fix_id, fix_open, history, rounds_log) in histories {
        let last_round = rounds_log
            .iter()
            .map(|h| h["round"].as_u64().unwrap_or(0) as u32)
            .max()
            .unwrap_or(0);
        for h in history {
            let round = h["round"].as_u64().unwrap_or(0) as u32;
            if round == 0 {
                continue;
            }
            for (i, f) in h["findings"].as_array().into_iter().flatten().enumerate() {
                let decided = st.accepted.iter().find(|a| {
                    a.scope == "fix"
                        && a.subject == k
                        && a.fix_open == fix_open
                        && a.round == round
                        && a.index as usize == i + 1
                });
                // A finding of an earlier round of its fix that no human decision covers was cleared by a
                // later round of that fix (S-7).
                let cleared = decided.is_none() && round < last_round;
                let state = if decided.is_some() {
                    "accepted"
                } else if cleared {
                    "fixed"
                } else {
                    "open"
                }
                .to_string();
                let sev = s(f, "severity");
                let label = t("page.finding.source.fix_review", &[]);
                let mut body = vec![
                    text(&t("page.finding.where", &[("where", s(f, "where"))])),
                    text(&t("page.finding.action", &[("action", s(f, "action"))])),
                    text(&t(
                        "page.finding.from_round",
                        &[("round", &round.to_string())],
                    )),
                ];
                if let Some(a) = decided {
                    body.push(text(&if a.by == crate::judge::findings::BY {
                        t(
                            "judge_findings_flow.view.fix_body",
                            &[("level", sev), ("reason", &a.quote)],
                        )
                    } else {
                        t(
                            &format!("page.finding.{state}.body"),
                            &[("reason", &a.quote)],
                        )
                    }));
                } else if cleared {
                    body.push(text(&t(
                        "page.finding.fixed.by_later_round",
                        &[("fix", &fix_id), ("round", &last_round.to_string())],
                    )));
                }
                let row = json!({
                    "id": format!("f{round}.{}", i + 1),
                    "fix": fix_id,
                    "title": s(f, "title"),
                    "severity": sev,
                    "label": sev,
                    "weight_text": t(&format!("page.weight.{sev}"), &[]),
                    "handled": {"tone": if decided.is_some() { "accepted" } else if cleared { "ok" } else { "open" },
                                "text": t(&format!("page.finding.state.{state}"), &[])},
                    "tags": [
                        {"text": t(&format!("page.weight.{sev}"), &[]), "tone": "none"},
                        {"text": label, "tone": "info"},
                    ],
                    "source": "fix_review",
                    "source_check": "",
                    "source_text": label,
                    "state": state,
                    "state_text": t(&format!("page.finding.state.{state}"), &[]),
                    "needs_you": false,
                    "body": body,
                });
                if crate::ckreview::blocking(f) {
                    blocking_rows.push(row);
                } else {
                    low_rows.push(row);
                }
            }
        }
    }
    blocking_rows.extend(low_rows);
    blocking_rows
}

/// The findings the human decided when the engine wrote a review's receipt from those decisions: each
/// critical, high and medium finding of the round, accepted or declined, named as the receipt names them.
/// None when the round's receipt is a review's own (R-37, D-35).
fn decided_findings(
    st: &State,
    pl: &Plan,
    rc: &[Receipt],
    k: &str,
    r: &crate::ckreview::Round,
) -> Option<Vec<String>> {
    if !r.source.is_empty() || !crate::ckreview::reported(r) {
        return None;
    }
    let mut named = Vec::new();
    for (i, f) in r.findings.iter().enumerate() {
        if !crate::ckreview::blocking(f) {
            continue;
        }
        let id = format!("r{}.{}", r.round, i + 1);
        let key = match crate::ckreview::fate(st, k, r.round, i, f)
            .map(|x| x.0)
            .as_deref()
        {
            Some("accepted") => "report.review.receipt_decided.accepted",
            Some("declined") => "report.review.receipt_decided.declined",
            _ => return None,
        };
        named.push(t(key, &[("id", &id)]));
    }
    if named.is_empty() {
        return None;
    }
    // The receipt the engine wrote carries exactly this sentence as its reason.
    let says = t(
        "report.review.receipt_decided",
        &[
            ("k", k),
            ("round", &r.round.to_string()),
            ("ids", &named.join(", ")),
        ],
    );
    let wrote = pl
        .checks
        .iter()
        .filter(|c| s(c, "named") == crate::checks::CHECKPOINT_REVIEW)
        .any(|c| {
            rc.iter().any(|x| {
                x.check() == s(c, "id")
                    && x.content() == r.content
                    && s(&x.v, "reason") == says.as_str()
            })
        });
    wrote.then_some(named)
}

/// One row for each review round, an audit round as a row of its own that does not count against the limit.
fn checkpoint_review_rows(
    st: &State,
    pl: &Plan,
    rc: &[Receipt],
    k: &str,
    rounds: &[crate::ckreview::Round],
) -> Vec<Value> {
    rounds
        .iter()
        .filter(|r| !crate::ckreview::is_human(&r.source))
        .map(|r| {
            let audit = crate::ckreview::is_audit(&r.source);
            let mut body = vec![];
            let mut kind_tags: Vec<Value> = Vec::new();
            // A receipt the engine wrote from the human's decisions is no clean review: it says so and lists
            // each finding accepted or declined (R-37, D-35).
            if let Some(ids) = decided_findings(st, pl, rc, k, r) {
                kind_tags.push(
                    json!({"text": t("page.review.receipt.by_decisions", &[]), "tone": "info"}),
                );
                body.push(text(&t(
                    "page.review.receipt.line",
                    &[("ids", &ids.join(", "))],
                )));
            }
            // A recovery review is a row of its own kind: its stored reason first, and the note that it
            // does not count against the limit (D-35). A review the human asked for has its own tag.
            if r.kind == "recovery" {
                kind_tags
                    .push(json!({"text": t("page.review.kind.recovery", &[]), "tone": "info"}));
                body.push(text(&t(
                    "page.review.recovery.reason",
                    &[("reason", &r.reason)],
                )));
                body.push(text(&t("page.review.recovery.not_counted", &[])));
                if r.result.is_some() {
                    let blocking = r.findings.iter().any(crate::ckreview::blocking);
                    body.push(text(&t(
                        if blocking {
                            "page.review.end.parked"
                        } else {
                            "page.review.end.goes_on"
                        },
                        &[],
                    )));
                }
            } else if r.kind == "asked" {
                kind_tags.push(json!({"text": t("page.review.kind.asked", &[]), "tone": "info"}));
                if !r.reason.is_empty() {
                    body.push(text(&r.reason));
                }
            }
            if audit {
                body.push(text(&t("page.review.audit.check", &[("check", &r.source)])));
                body.push(text(&t("page.review.audit.not_counted", &[])));
            }
            if let Some(x) = r.result.as_deref().filter(|x| !x.is_empty()) {
                body.push(text(&t("page.review.round.result", &[("result", x)])));
            }
            let mut row = json!({
                "id": format!("round-{}", r.round),
                "round_number": r.round,
                "title": t("page.review.round.name", &[("round", &r.round.to_string())]),
                "source": crate::ckconfirm::source_kind(pl, &r.source),
                "source_check": r.source,
                "body": body,
            });
            if audit {
                kind_tags.push(json!({"text": t("page.review.kind.audit", &[]), "tone": "info"}));
            }
            if !kind_tags.is_empty() {
                row["tags"] = json!(kind_tags);
            }
            row
        })
        .collect()
}

fn checkpoint_view(p: &Project, st: &State, arg: Option<&str>) -> R<Value> {
    let pl = plan::load(p)?;
    let kid = match arg {
        Some(a) => a.to_string(),
        None => pl
            .checkpoints
            .first()
            .map(|k| s(k, "id").to_string())
            .ok_or_else(|| {
                refuse(
                    &strings::t("sweep_core.view.checkpoint_view.1", &[]),
                    &strings::t("sweep_core.view.checkpoint_view.2", &[]),
                    &[&strings::t("sweep_core.view.checkpoint_view.3", &[])],
                    &strings::t("sweep_core.view.checkpoint_view.4", &[]),
                )
            })?,
    };
    let k = pl.checkpoint(&kid).ok_or_else(|| {
        refuse(
            &strings::t("sweep_core.view.checkpoint_view.1", &[]),
            strings::t(
                "sweep_core.view.checkpoint_view.5",
                &[("kid", &kid.to_string())],
            ),
            &[&strings::t("sweep_core.view.checkpoint_view.6", &[])],
            &strings::t("sweep_core.view.checkpoint_view.7", &[]),
        )
    })?;
    let rc = evidence::load_receipts(p)?;
    let wt = p.work_dir().join(&kid);
    let content = if wt.join(".git").exists() {
        p.content_hash(&wt).ok()
    } else {
        None
    };
    let rows: Vec<Value> = str_list(k, "proves")
        .iter()
        .map(|id| proof_row(p, st, &pl, &rc, &kid, id, content.as_deref()))
        .collect();
    let closed = st.closed.contains_key(&kid);
    let proven = rows.iter().filter(|r| r["handled"]["tone"] == "ok").count();
    let (status_text, status_tone) = intent::checkpoint_status(p, st, &kid, closed);
    let mut v = base(
        p,
        "checkpoint",
        &kid,
        vec![],
        (&status_text, status_tone),
        &t(
            "page.checkpoint.title",
            &[("id", &kid), ("title", s(k, "title"))],
        ),
        &t("page.checkpoint.lede", &[]),
        vec![
            fact(
                &t("page.checkpoint.fact.proven", &[]),
                t(
                    "page.fact.of",
                    &[("n", &proven.to_string()), ("m", &rows.len().to_string())],
                ),
                &t("page.checkpoint.fact.proven_sub", &[]),
            ),
            fact(
                &t("page.checkpoint.fact.units", &[]),
                str_list(k, "after").len(),
                &t("page.checkpoint.fact.units_sub", &[]),
            ),
        ],
    );
    let adds = human_adds(p, &kid);
    let fixes = fix_rows(st, &kid, &adds);
    let mut rows = rows;
    let mut rbody = vec![];
    let review_rounds = crate::ckreview::rounds(p, &kid)?;
    if review_rounds
        .iter()
        .all(|r| crate::ckreview::is_human(&r.source))
    {
        rbody.push(text(&strings::t("sweep_core.view.checkpoint_view.8", &[])));
    }
    for r in review_rounds
        .iter()
        .filter(|r| !crate::ckreview::is_human(&r.source))
    {
        rbody.push(text(&strings::t(
            "sweep_core.view.checkpoint_view.9",
            &[
                ("round", &r.round.to_string()),
                ("v2", &&r.content[..r.content.len().min(12)].to_string()),
                ("covered", &r.covered.to_string()),
                (
                    "v4",
                    &(match r.result.as_deref() {
                        Some(x) if !x.is_empty() => strings::t(
                            "sweep_core.view.checkpoint_view.10",
                            &[("x", &x.to_string())],
                        ),
                        _ => String::new(),
                    })
                    .to_string(),
                ),
            ],
        )));
        for a in &r.areas {
            rbody.push(text(&strings::t(
                "sweep_core.view.checkpoint_view.17",
                &[
                    ("round", &r.round.to_string()),
                    ("v2", &a["area"].as_str().unwrap_or("").to_string()),
                    ("v3", &a["how"].as_str().unwrap_or("").to_string()),
                ],
            )));
        }
        for x in &r.probes {
            rbody.push(text(&strings::t(
                "sweep_core.view.checkpoint_view.11",
                &[
                    ("round", &r.round.to_string()),
                    ("v2", &x["name"].as_str().unwrap_or("").to_string()),
                    ("v3", &x["meant"].as_str().unwrap_or("").to_string()),
                    ("v4", &x["showed"].as_str().unwrap_or("").to_string()),
                ],
            )));
        }
    }
    let flaky: Vec<String> = rc
        .iter()
        .filter(|r| {
            r.v["flag"].as_str() == Some("flaky") && Some(r.content()) == content.as_deref()
        })
        .map(|r| r.check().to_string())
        .collect();
    rbody.push(text(&if flaky.is_empty() {
        strings::t("sweep_core.view.checkpoint_view.12", &[]).to_string()
    } else {
        strings::t(
            "sweep_core.view.checkpoint_view.13",
            &[("v1", &flaky.join(", ").to_string())],
        )
    }));
    rows.push(json!({"id": format!("{kid}-review"), "title": &strings::t("sweep_core.view.checkpoint_view.14", &[]), "needs_you": false, "body": rbody}));
    let unit_rows: Vec<Value> = pl
        .units
        .iter()
        .filter(|u| s(u, "checkpoint") == kid)
        .map(|u| {
            let id = s(u, "id");
            let fx = crate::ckfix::fixes_of_unit(st, id);
            let mut body = vec![text(&if fx.is_empty() {
                strings::t("sweep_core.view.checkpoint_view.15", &[]).to_string()
            } else {
                strings::t(
                    "sweep_core.view.checkpoint_view.16",
                    &[("v1", &fx.join(", ").to_string())],
                )
            })];
            if let Some(l) = grants_line(st, id) {
                body.push(text(&l));
            }
            json!({"id": id, "title": s(u, "title"), "body": body})
        })
        .collect();
    let unit_ids: Vec<String> = pl
        .units
        .iter()
        .filter(|u| s(u, "checkpoint") == kid)
        .map(|u| s(u, "id").to_string())
        .collect();
    let waiting = crate::ckhuman::waiting(st, &kid);
    let waits = crate::ckhuman::waits_for(p, st, &pl, &kid).ok().flatten();
    let mut finding_rows = checkpoint_finding_rows(st, &pl, &kid, &review_rounds, &waiting, waits);
    let mut review_rows = checkpoint_review_rows(st, &pl, &rc, &kid, &review_rounds);
    // The facts of the findings by weight, the numbered reviews against the limit and the recovery
    // reviews beside them as not counted (S-7, D-35).
    let open_by = |w: &str| -> usize {
        finding_rows
            .iter()
            .filter(|r| {
                r["severity"] == w
                    && matches!(
                        r["state"].as_str(),
                        Some("open") | Some("answered") | Some("wants_fix") | Some("in_fix")
                    )
            })
            .count()
    };
    let numbered = crate::ckreview::reviews(st, &kid, &crate::ckreview::rounds(p, &kid)?);
    let recovery = review_rounds
        .iter()
        .filter(|r| r.kind == "recovery")
        .count();
    let (c, h, m, l) = (
        open_by("critical"),
        open_by("high"),
        open_by("medium"),
        open_by("low"),
    );
    {
        let facts = v["page"]["facts"].as_array_mut().unwrap();
        facts.push(fact(
            &t("page.checkpoint.fact.findings", &[]),
            c + h + m + l,
            &t(
                "page.checkpoint.fact.findings_sub",
                &[
                    ("critical", &c.to_string()),
                    ("high", &h.to_string()),
                    ("medium", &m.to_string()),
                    ("low", &l.to_string()),
                ],
            ),
        ));
        facts.push(fact(
            &t("page.checkpoint.fact.reviews", &[]),
            numbered,
            &t(
                "page.checkpoint.fact.reviews_sub",
                &[("limit", &p.policy.limits.checkpoint_reviews.to_string())],
            ),
        ));
        facts.push(fact(
            &t("page.checkpoint.fact.recovery", &[]),
            recovery,
            &t("page.checkpoint.fact.recovery_sub", &[]),
        ));
    }
    // While the engine is not asking, one line says why and the rows carry no lean buttons (R-42).
    let hold = intent::findings_hold(p, st, &pl, &kid);
    if hold.is_none() {
        for r in finding_rows.iter_mut().filter(|r| r["needs_you"] == true) {
            r["picks"] = json!([
                {"key": "accept", "text": t("page.finding.pick.accept", &[])},
                {"key": "decline", "text": t("page.finding.pick.decline", &[])},
                {"key": "fix", "text": t("page.finding.pick.fix", &[])}
            ]);
        }
    }
    let mut sections = vec![];
    // A question a worker put on the checkpoint is one row above the findings, with the question as the
    // worker wrote it and the tag of its kind (S-7, D-32).
    if let Some(h) = st.ck_holds.get(&kid).filter(|h| h.cause == "question") {
        let q = p
            .get_record(&h.detail)
            .ok()
            .flatten()
            .unwrap_or(Value::Null);
        let mut body = Vec::new();
        if !s(&q, "context").is_empty() {
            body.push(text(s(&q, "context")));
        }
        let asked = if s(&q, "title").is_empty() {
            h.detail.as_str()
        } else {
            s(&q, "title")
        };
        sections.push(json!({"id": "question", "title": t("page.checkpoint.question.title", &[]), "open": true, "blocks": [],
            "rows": [{"id": h.detail, "needs_you": true,
                "title": asked,
                "tags": [{"text": t(&Kind::WorkerQuestion.page_word_key(), &[]), "tone": "wait"}],
                "body": body}]}));
    }
    if !finding_rows.is_empty() {
        if let Some((why, ends)) = hold {
            finding_rows.insert(
                0,
                json!({"id": "findings-hold", "needs_you": false, "body": [],
                    "title": t("page.checkpoint.findings.hold", &[("hold", &t(why, &[])), ("ends", &t(ends, &[]))])}),
            );
        }
        sections.push(json!({"id": "findings", "title": t("page.checkpoint.findings.title", &[]), "hint": t("page.checkpoint.findings.hint", &[]), "open": !finding_rows.is_empty(), "blocks": [], "rows": finding_rows}));
    }
    // The human findings that joined while the design was drawn or waited for the yes (R-81).
    let outside: Vec<(String, String)> = st
        .ck_fix
        .as_ref()
        .filter(|f| f.checkpoint == kid)
        .map(|f| {
            adds.iter()
                .filter(|a| a.step == "design")
                .flat_map(|a| a.ids.iter())
                .filter(|id| f.outside_design.contains(id))
                .map(|id| {
                    let title = f
                        .added
                        .iter()
                        .find(|a| &a.0 == id)
                        .map(|a| s(&a.1, "title").to_string())
                        .unwrap_or_default();
                    (id.clone(), title)
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(d) = intent::design_section(st, &kid, &outside) {
        sections.push(d);
    }
    if !fixes.is_empty() || !review_rows.is_empty() {
        sections.push(json!({"id": "fixes", "title": t("page.checkpoint.fixes.title", &[]), "hint": t("page.checkpoint.fixes.hint", &[]), "open": !fixes.is_empty(), "blocks": [], "rows": fixes}));
    }
    if crate::ckreview::parked(p, st, &kid).unwrap_or(false) {
        review_rows.insert(
            0,
            json!({"id": "review-parked", "needs_you": true, "body": [],
                "title": t("page.checkpoint.reviews.further_needs_words", &[]),
                "tags": [{"text": t("page.waits.kind.review_parked", &[]), "tone": "wait"}]}),
        );
    }
    if review_rows.is_empty() {
        review_rows.push(json!({"id": "reviews-none", "needs_you": false, "title": t("page.checkpoint.reviews.none", &[]), "body": []}));
    }
    sections.push(json!({"id": "reviews", "title": t("page.checkpoint.reviews.title", &[]), "hint": t("page.checkpoint.reviews.hint", &[]), "open": true, "blocks": [], "rows": review_rows}));
    sections.extend([
        json!({"id": "proofs", "title": t("page.checkpoint.proofs.title", &[]), "hint": t("page.checkpoint.proofs.hint", &[]), "open": true, "blocks": [], "rows": rows}),
        fix_grants_section(st, &kid),
        accepted_section(&st.accepted.iter().filter(|a| (a.scope == "fix" && a.subject == kid) || (a.scope == "unit" && unit_ids.contains(&a.subject))).collect::<Vec<_>>()),
        crate::scope::section(st, &pl, Some(&unit_ids)),
        json!({"id": "units", "title": t("page.checkpoint.units.title", &[]), "hint": t("page.checkpoint.units.hint", &[]), "open": false, "blocks": [], "rows": unit_rows}),
    ]);
    v["sections"] = json!(sections);
    v["answer"] = json!({"how": "chat", "prompt": t("page.checkpoint.answer", &[])});
    Ok(v)
}

fn when(at: &str) -> String {
    at.get(..16).unwrap_or(at).replace('T', " ")
}

fn page_row(id: &str, title: &str, href: &str, meta: &str, note: &str) -> Value {
    json!({"id": id, "title": title, "href": href, "meta": meta, "body": [text(note)]})
}

pub fn build(p: &Project, kind: &str, arg: Option<&str>) -> R<Value> {
    let st = events::replay(p)?;
    let built = match kind {
        "index" => intent::index_page(p, &st),
        "gate" => gate_view(p, &st, arg),
        "questions" => questions_view(p, arg),
        "ledger" => ledger_view(p),
        "plan" => plan_view(p, &st),
        "run" => run_view(p, &st),
        "checkpoint" => checkpoint_view(p, &st, arg),
        "coverage" => coverage_view(p),
        _ => Err(refuse(
            strings::t("sweep_core.view.build.1", &[("kind", &kind.to_string())]),
            &strings::t("sweep_core.view.build.2", &[]),
            &[&strings::t("sweep_core.view.build.3", &[])],
            &strings::t("sweep_core.view.build.4", &[]),
        )),
    };
    let mut v = built?;
    // Every page of an intent carries its space and its intent in the heading (S-2).
    intent::decorate(p, &st, kind, &mut v);
    Ok(v)
}

/// JSON safe to put inside an HTML script element.
pub fn script_safe(json: &str) -> String {
    json.replace("</", "<\\/")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
        .replace("<!--", "<\\!--")
}

pub const MARKER: &str = "/*BF_DATA*/";

pub fn render(data: &Value, template: &Path) -> R<String> {
    let t = fs::read_to_string(template).map_err(|e| {
        refuse(
            &strings::t("sweep_core.view.render.1", &[]),
            strings::t("sweep_core.view.render.2", &[("e", &e.to_string())]),
            &[&strings::t("sweep_core.view.render.3", &[])],
            &strings::t("sweep_core.view.render.4", &[]),
        )
    })?;
    if !t.contains(MARKER) {
        return Err(refuse(
            &strings::t("sweep_core.view.render.1", &[]),
            strings::t(
                "sweep_core.view.render.5",
                &[("marker", &MARKER.to_string())],
            ),
            &[&strings::t(
                "sweep_core.view.render.6",
                &[("marker", &MARKER.to_string())],
            )],
            &strings::t("sweep_core.view.render.4", &[]),
        ));
    }
    let json = script_safe(&serde_json::to_string(data)?);
    let at = t.find(MARKER).unwrap();
    let (head, tail) = (&t[..at], &t[at + MARKER.len()..]);
    // A literal placeholder right after the marker (`null`, `{}`, `[]`, `undefined`) is replaced too,
    // so `const D = /*BF_DATA*/ null;` and `const D = /*BF_DATA*/;` both work.
    let trimmed = tail.trim_start();
    let mut rest = tail;
    for ph in ["null", "undefined", "{}", "[]"] {
        if let Some(after) = trimmed.strip_prefix(ph) {
            if !after.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
                rest = after;
                break;
            }
        }
    }
    let html = format!("{head}{json}{rest}");
    // The page title: a `/*BF_TITLE*/` marker, or the template's default title, takes the page's own.
    let title = data["page"]["title"].as_str().unwrap_or("");
    let esc = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let html = html.replacen("/*BF_TITLE*/", &esc, 1);
    Ok(if title.is_empty() {
        html
    } else {
        html.replacen(
            "<title>Black Factory</title>",
            &strings::t("sweep_core.view.render.7", &[("esc", &esc.to_string())]),
            1,
        )
    })
}

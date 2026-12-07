//! The gate page: the records of a gate with their rows and the sections of its stage.

use super::intent;
use super::shared::*;
use crate::events::{Gate, State};
use crate::evidence;
use crate::gates::GATE_KINDS;
use crate::ledger;
use crate::refusal::{refuse, R};
use crate::run;
use crate::schema;
use crate::store::{s, str_list, Project};
use crate::strings;
use crate::util;
use serde_json::{json, Value};

pub mod architecture;
pub mod plan;
pub mod ui;

pub(crate) fn plural(kind: &str) -> String {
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

/// Whether a row carries a problem, read from its `problems` only.
fn has_problem(row: &Value) -> bool {
    row["problems"].as_array().is_some_and(|a| !a.is_empty())
}

/// Puts the rows with a problem first in each section and keeps record order otherwise (R-7).
pub fn order_problems_first(sections: &mut [Value]) {
    for sec in sections.iter_mut() {
        if let Some(rows) = sec["rows"].as_array_mut() {
            rows.sort_by_key(|r| !has_problem(r));
        }
    }
}

pub(crate) fn record_toml(rec: &Value) -> String {
    toml::to_string_pretty(&crate::store::strip_nulls(rec.clone())).unwrap_or_default()
}

/// Page for a gate. `arg` is a gate ID, a gate kind, or None for the latest gate.
pub(crate) fn build(p: &Project, st: &State, arg: Option<&str>) -> R<Value> {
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
                    strings::t("sweep_core.view.gate_view.1", &[]),
                    strings::t("sweep_core.view.gate_view.2", &[]),
                    &[&strings::t("sweep_core.view.gate_view.3", &[])],
                    strings::t("sweep_core.view.gate_view.4", &[]),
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
    let pl = crate::plan::load(p)?;
    let made = crate::gates::made_by(p)?;
    let mut records: Vec<Value> = Vec::new();
    let mut sections = Vec::new();
    let (mut changed, mut new, mut removed) = (0, 0, 0);
    let kinds: Vec<&str> = match kind.as_str() {
        "idea" => vec!["idea"],
        "requirements" => vec!["requirement"],
        "ui" => vec!["screen", "journey", "decision"],
        "architecture" => vec![
            "component",
            "decision",
            "target",
            "threat",
            "markets",
            "legal",
        ],
        "plan" => vec!["unit", "handoff", "checkpoint", "check", "plan_settings"],
        _ => vec![],
    };
    let cur_snapshot = if gate.is_some() {
        snapshot.clone()
    } else {
        crate::gates::snapshot(p, &kind, refr.as_deref()).unwrap_or(Value::Null)
    };
    // The change list of each record (R-8): the rounds so far, and the records as they stand for a draft page.
    let revs = super::shared::gate_revisions_with(
        st,
        &kind,
        refr.as_deref(),
        gate.map(|_| round),
        if gate.is_some() {
            None
        } else {
            Some(&cur_snapshot)
        },
    );
    for k in &kinds {
        let recs = if kind == "ui" && *k == "decision" {
            crate::uiux::driver_decisions(p)?
        } else {
            p.list_records(schema::kind_by_name(k))?
        };
        if kind == "ui" && *k == "decision" && recs.is_empty() {
            continue;
        }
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
        super::shared::attach_changes(&mut rows, &revs);
        let (title, hint) = if kind == "ui" && *k == "decision" {
            (
                crate::strings::t("uiux.drivers.section.title", &[]),
                crate::strings::t("uiux.drivers.section.hint", &[]),
            )
        } else if *k == "plan_settings" {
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
                strings::t("sweep_core.view.gate_view.15", &[]),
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
    // Each stage's own extra sections, from the stage's file, for its own stage only.
    if kind.as_str() == "architecture" {
        architecture::place(p, &mut sections)?
    }
    // R-31: the findings the human accepted at the plan gate, and their problems on the records they name.
    if kind == "plan" {
        let open = plan::open_findings(p)?;
        plan::apply_problems(&mut sections, &open);
        if let Some(b) = plan::block(&open) {
            v["open_findings"] = b;
        }
    }
    if kind == "architecture" {
        architecture::enrich(p, &mut sections, &mut v)?;
    }
    if kind == "ui" {
        ui::place(p, st, &mut sections, &mut v)?;
    }
    order_problems_first(&mut sections);
    sections.push(policy_section(p));
    v["policy"] = run::work_policy(p);
    v["page"]["round"] = json!({"n": round, "prev": if prev.is_some() { json!(round - 1) } else { Value::Null }, "changed": changed, "new": new, "removed": removed});
    // Each revision of the document, so the page can list them and give each change its revision's colour.
    v["page"]["revisions"] = json!(super::shared::revision_list(
        st,
        &kind,
        refr.as_deref(),
        round
    ));
    v["sections"] = json!(sections);
    v["records"] = json!(records);
    v["answer"] = json!({"how": "chat", "prompt": crate::strings::t("page.gate.answer", &[("intent", p.intent())])});
    Ok(v)
}

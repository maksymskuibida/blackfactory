//! The plan page.

use super::shared::*;
use crate::events::State;
use crate::evidence;
use crate::plan::{self, Plan};
use crate::refusal::R;
use crate::store::{s, Project};
use serde_json::{json, Value};

/// The heavy limit and the checks marked heavy, as the section of the plan page (R-63).
pub(crate) fn heavy_section(pl: &Plan) -> Value {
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

pub(crate) fn build(p: &Project, st: &State) -> R<Value> {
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

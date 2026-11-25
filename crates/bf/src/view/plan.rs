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
        rows.push(json!({"id": id, "title": crate::strings::t(key, &[("id", id)]), "body": []}));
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
        unit_rows.push(row);
    }
    let mut sections = vec![
        json!({"id": "units", "title": "Units", "hint": "In waves; units in one wave share no files", "open": true, "blocks": [wave_block(&pl, &states)], "rows": unit_rows}),
    ];
    sections.push(json!({"id": "handoffs", "title": "Handoffs", "hint": "What passes between units", "open": false, "blocks": [],
        "rows": pl.handoffs.iter().map(|h| plan_row(p, h, &pl)).collect::<Vec<_>>()}));
    sections.push(json!({"id": "checkpoints", "title": "Checkpoints", "hint": "What each one proves", "open": false, "blocks": [],
        "rows": pl.checkpoints.iter().map(|h| plan_row(p, h, &pl)).collect::<Vec<_>>()}));
    sections.push(heavy_section(&pl));
    sections.push(crate::wavecheck::plan_section(&pl, st));
    sections.push(crate::wavecheck::unit_checks_section(p, &pl, st));
    if !pl.problems.is_empty() {
        sections.insert(0, json!({"id": "problems", "title": "Plan problems", "hint": "`bf plan check` refuses until these are fixed", "open": true, "blocks": [],
            "rows": pl.problems.iter().enumerate().map(|(i, x)| json!({"id": format!("P-{}", i + 1), "title": x, "needs_you": false, "label": "high", "body": []})).collect::<Vec<_>>()}));
    }
    let mut v = base(
        p,
        "plan",
        "plan",
        vec!["All pages".into(), p.config.project.clone(), "Plan".into()],
        (
            if pl.problems.is_empty() {
                "Plan ok"
            } else {
                "Plan has problems"
            },
            if pl.problems.is_empty() { "ok" } else { "wait" },
        ),
        "Delivery plan",
        "Units, handoffs and checkpoints, grouped in waves.",
        vec![
            fact("Units", pl.units.len(), "in the plan"),
            fact("Waves", pl.waves().len(), "in order"),
            fact("Checkpoints", pl.checkpoints.len(), "to close"),
        ],
    );
    v["sections"] = json!(sections);
    Ok(v)
}

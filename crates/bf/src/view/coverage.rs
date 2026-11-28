//! The coverage page.

use super::shared::*;
use crate::evidence;
use crate::refusal::R;
use crate::store::Project;
use serde_json::{json, Value};

pub(crate) fn build(p: &Project) -> R<Value> {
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
            "All pages".into(),
            p.config.project.clone(),
            "Coverage".into(),
        ],
        (
            &format!("{proven} of {} proven", rows.len()),
            if proven == rows.len() && !rows.is_empty() {
                "ok"
            } else {
                "info"
            },
        ),
        "Coverage",
        "Which designed parts are proven, planned or missing a link.",
        vec![
            fact("Proven", proven, "with a passing receipt"),
            fact("Total", rows.len(), "designed parts"),
        ],
    );
    v["sections"] = json!([{"id": "coverage", "title": "Coverage", "hint": "One row per designed part", "open": true,
        "blocks": [coverage_block(&rows), {"type": "meter", "label": "Proven", "value": proven, "max": rows.len(), "unit": "parts"}], "rows": []}]);
    // Checks judged by an agent: the outcome, what was looked at, and the file kept with it.
    let judged: Vec<Value> = evidence::load_receipts(p)?
        .iter()
        .filter_map(|r| {
            judgment_text(r).map(|t| json!({"id": r.id(), "title": r.check(), "needs_you": false, "body": [text(&t)]}))
        })
        .collect();
    if !judged.is_empty() {
        v["sections"].as_array_mut().unwrap().push(json!({"id": "judged", "title": "Judged by an agent", "hint": "Outcome, what was looked at, the file", "open": true, "blocks": [], "rows": judged}));
    }
    Ok(v)
}

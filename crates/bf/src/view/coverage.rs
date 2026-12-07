//! The coverage page.

use super::shared::*;
use crate::evidence;
use crate::refusal::R;
use crate::store::Project;
use crate::strings;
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
            strings::t("sweep_core.view.coverage_view.1", &[]),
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

//! The ledger page.

use super::shared::*;
use crate::refusal::R;
use crate::store::Project;
use serde_json::{json, Value};

pub(crate) fn build(p: &Project) -> R<Value> {
    let (_, rows) = ledger_rows_view(p, true)?;
    let gaps = rows.iter().filter(|r| !r.missing.is_empty()).count();
    let out_rows: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.id, "title": r.title, "needs_you": false,
                "handled": {"tone": if r.missing.is_empty() { "ok" } else { "open" }, "text": if r.missing.is_empty() { "Linked".to_string() } else { format!("Missing {}", r.missing.join(", ")) }},
                "body": [
                    {"type": "table", "head": ["Link", "IDs"], "rows": [
                        ["Units", r.units.join(", ")], ["Checkpoints", r.checkpoints.join(", ")],
                        ["Checks", r.checks.join(", ")], ["Receipts", r.evidence.join(", ")]]}
                ],
            })
        })
        .collect();
    let mut v = base(
        p,
        "ledger",
        "ledger",
        vec![
            "All pages".into(),
            p.config.project.clone(),
            "Ledger".into(),
        ],
        (
            if gaps == 0 {
                "Ledger closed"
            } else {
                "Ledger open · gaps remain"
            },
            if gaps == 0 { "ok" } else { "wait" },
        ),
        "Traceability ledger",
        "Every designed part needs a unit, a check and evidence.",
        vec![
            fact("Parts", rows.len(), "designed"),
            fact("Gaps", gaps, "unlinked"),
        ],
    );
    v["sections"] = json!([{"id": "parts", "title": "Designed parts", "hint": "Each with its links", "open": true, "blocks": [], "rows": out_rows}]);
    Ok(v)
}

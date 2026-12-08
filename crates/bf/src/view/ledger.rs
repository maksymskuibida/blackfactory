//! The ledger page.

use super::shared::*;
use crate::refusal::R;
use crate::store::Project;
use crate::strings;
use serde_json::{json, Value};

pub(crate) fn build(p: &Project) -> R<Value> {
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
            strings::t("sweep_core.view.ledger_view.1", &[]),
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

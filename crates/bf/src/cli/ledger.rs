//! `bf ledger check|impact`.

use super::{out, pretty, project, Args};
use crate::refusal::R;
use crate::{enforce, ledger, plan};
use serde_json::{json, Value};

pub(crate) fn cmd_ledger(args: &Args) -> R<()> {
    let p = project(args)?;
    let t = crate::strings::t;
    match args.pos_at(1, &super::what("ledger_sub"))? {
        "check" => {
            let pl = plan::load(&p)?;
            let plan_only = args.has("plan");
            let rows = ledger::check(&p, &pl, plan_only)?;
            let gaps: Vec<&ledger::Row> = rows.iter().filter(|r| !r.missing.is_empty()).collect();
            if args.has("json") && !gaps.is_empty() {
                println!(
                    "{}",
                    super::data_pretty(
                        args,
                        &json!({"ok": false, "gaps": gaps.iter().map(|g| json!({"id": g.id, "title": g.title, "missing": g.missing})).collect::<Vec<_>>()})
                    )
                );
                std::process::exit(2);
            }
            ledger::refuse_if_gaps(&rows, plan_only)?;
            let off = if plan_only {
                json!([])
            } else {
                enforce::refuse_if_unproven(&p, &pl)?
            };
            let links = crate::intent_links::follow_all(&p)?;
            crate::intent_links::keep(&p, &links)?;
            let unproven: Vec<Value> = rows
                .iter()
                .filter(|r| !r.off.is_empty())
                .map(|r| json!({"id": r.id, "checks": r.off, "run": r.off_runs.join(", ")}))
                .collect();
            out(
                args,
                &json!({"ok": true, "parts": rows.len(), "checks_off": off, "unproven_off": unproven,
                    "links": links.iter().map(|l| l.json()).collect::<Vec<_>>()}),
                || {
                    let o: Vec<Value> = off.as_array().cloned().unwrap_or_default();
                    let mut text = t("cli.ledger.closed", &[("parts", &rows.len().to_string())]);
                    if !o.is_empty() {
                        text.push('\n');
                        text.push_str(&t(
                            "cli.ledger.checks_off",
                            &[("checks", &enforce::off_text(&o))],
                        ));
                    }
                    if !unproven.is_empty() {
                        text.push('\n');
                        text.push_str(&t(
                            "cli.ledger.not_demanded",
                            &[("checks", &enforce::unproven_text(&unproven))],
                        ));
                    }
                    for l in &links {
                        text.push('\n');
                        text.push_str(&l.note());
                    }
                    text
                },
            );
        }
        "impact" => {
            if args.pos.len() < 3 {
                return Err(crate::refusal::from_key("cli.ledger.no_ids", &[]));
            }
            let pl = plan::load(&p)?;
            let v = ledger::impact(&p, &pl, &args.pos[2..])?;
            out(args, &v, || pretty(&v));
        }
        _ => return Err(crate::refusal::from_key("cli.ledger.usage", &[])),
    }
    Ok(())
}

//! The checkpoint page.

use super::shared::*;
use crate::events::{self, State};
use crate::evidence;
use crate::plan;
use crate::refusal::{refuse, R};
use crate::store::{s, str_list, Project};
use serde_json::{json, Value};

/// A section of the accepted findings, each with its level and the human's words (H-25, F-213).
pub(crate) fn accepted_section(items: &[&events::Accepted]) -> Value {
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
            json!({"id": format!("{}-{}", a.subject, finding), "title": crate::strings::t("pages.k2.accepted.row", &[("finding", &finding), ("level", level)]),
                "body": [text(&crate::strings::t("pages.k2.accepted.words", &[("quote", &a.quote)]))]})
        })
        .collect();
    json!({"id": "accepted", "title": crate::strings::t("pages.k2.accepted.title", &[]),
        "hint": crate::strings::t("pages.k2.accepted.hint", &[]), "open": !rows.is_empty(), "blocks": [], "rows": rows})
}

/// The grants of the open fix of a checkpoint, each with the reasons given (H-25).
pub(crate) fn fix_grants_section(st: &State, kid: &str) -> Value {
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

pub(crate) fn failed_line(x: &Value) -> String {
    let tail = x["tail"]
        .as_str()
        .unwrap_or("")
        .lines()
        .last()
        .unwrap_or("");
    format!(
        "failed check {} (`{}`), exit {}, output ends: {}",
        x["check"].as_str().unwrap_or(""),
        x["command"].as_str().unwrap_or(""),
        if x["exit"].is_null() {
            "none".to_string()
        } else {
            x["exit"].to_string()
        },
        tail
    )
}

pub(crate) fn finding_line(x: &Value) -> String {
    format!(
        "[{}] {} at {}",
        x["severity"].as_str().unwrap_or(""),
        x["title"].as_str().unwrap_or(""),
        x["where"].as_str().unwrap_or("")
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fix_row(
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
) -> Value {
    let mut body = vec![text(&format!(
        "Set off by: {}.",
        if source == "check" {
            "a failed checkpoint check"
        } else {
            "findings of the checkpoint review"
        }
    ))];
    for x in failed {
        body.push(text(&format!("- {}", failed_line(x))));
    }
    for x in findings {
        body.push(text(&format!("- finding {}", finding_line(x))));
    }
    body.push(text(&format!(
        "Phase: {phase}.{}",
        if note.is_empty() {
            String::new()
        } else {
            format!(" {note}")
        }
    )));
    body.push(text(&match files {
        Some(f) if !f.is_empty() => format!("Files changed: {}.", f.join(", ")),
        Some(_) => "Files changed: none.".to_string(),
        None => "Files changed: recorded when the fix finishes.".to_string(),
    }));
    if units.is_empty() {
        body.push(text("Units: none attributed yet."));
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
                        format!("{f} -> {}", us.join(", "))
                    })
                    .collect()
            })
            .unwrap_or_default();
        body.push(text(&format!(
            "Units: {}.{}",
            units.join(", "),
            if per.is_empty() {
                String::new()
            } else {
                format!(" By file: {}.", per.join("; "))
            }
        )));
    }
    if rounds.is_empty() {
        body.push(text("Review rounds: none yet."));
    }
    body.extend(round_lines(rounds));
    json!({"id": id, "title": format!("Fix of {checkpoint} ({})", if source == "check" { "check failed" } else { "review findings" }),
        "needs_you": matches!(phase, "parked" | "gap"),
        "handled": {"tone": if phase == "done" { "ok" } else { "open" }, "text": phase},
        "body": body})
}

/// The fixes of a checkpoint: every finished one in order, then the open one.
pub(crate) fn fix_rows(st: &State, kid: &str) -> Vec<Value> {
    let mut rows: Vec<Value> = st
        .ck_fixes
        .iter()
        .filter(|d| d.checkpoint == kid)
        .map(|d| {
            fix_row(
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
            )
        })
        .collect();
    if let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == kid) {
        let n = rows.len() + 1;
        let mut note = String::new();
        if !f.reason.is_empty() {
            note.push_str(&format!("Reason: {}.", f.reason.trim_end_matches('.')));
        }
        if !f.missing.is_empty() {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str(&format!("Missing: {}.", f.missing.join("; ")));
        }
        rows.push(fix_row(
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
        ));
    }
    rows
}

pub(crate) fn build(p: &Project, st: &State, arg: Option<&str>) -> R<Value> {
    let pl = plan::load(p)?;
    let kid = match arg {
        Some(a) => a.to_string(),
        None => pl
            .checkpoints
            .first()
            .map(|k| s(k, "id").to_string())
            .ok_or_else(|| {
                refuse(
                    "build a checkpoint page",
                    "the plan has no checkpoint",
                    &["Add a checkpoint record."],
                    "`bf view checkpoint K-1 --json` prints the page data.",
                )
            })?,
    };
    let k = pl.checkpoint(&kid).ok_or_else(|| {
        refuse(
            "build a checkpoint page",
            format!("no checkpoint {kid}"),
            &["Use an ID from `bf record list --kind checkpoint`."],
            "The page data prints.",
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
        .map(|id| proof_row(p, &pl, &rc, id, content.as_deref()))
        .collect();
    let closed = st.closed.contains_key(&kid);
    let proven = rows.iter().filter(|r| r["handled"]["tone"] == "ok").count();
    let mut v = base(
        p,
        "checkpoint",
        &kid,
        vec![
            "All pages".into(),
            p.config.project.clone(),
            "Checkpoints".into(),
            kid.clone(),
        ],
        (
            if closed { "Closed" } else { "Open" },
            if closed { "ok" } else { "wait" },
        ),
        &format!("Checkpoint {kid}: {}", s(k, "title")),
        "Each ID this checkpoint names needs a receipt at the content it ships.",
        vec![
            fact("Proven", format!("{proven} of {}", rows.len()), "IDs"),
            fact("Units", str_list(k, "after").len(), "before it"),
        ],
    );
    let fixes = fix_rows(st, &kid);
    let mut rows = rows;
    let mut rbody = vec![];
    let review_rounds = crate::ckreview::rounds(p, &kid)?;
    if review_rounds.is_empty() {
        rbody.push(text("Review rounds: none yet."));
    }
    for r in &review_rounds {
        rbody.push(text(&format!(
            "Review round {} judged content {}; covered: {}.{}",
            r.round,
            &r.content[..r.content.len().min(12)],
            r.covered,
            match r.result.as_deref() {
                Some(x) if !x.is_empty() => format!(" Result: {x}."),
                _ => String::new(),
            }
        )));
        for a in &r.areas {
            rbody.push(text(&format!(
                "Round {} probed: {} ({}).",
                r.round,
                a["area"].as_str().unwrap_or(""),
                a["how"].as_str().unwrap_or("")
            )));
        }
        for x in &r.probes {
            rbody.push(text(&format!(
                "Round {} probe {}: meant to show {}; showed {}.",
                r.round,
                x["name"].as_str().unwrap_or(""),
                x["meant"].as_str().unwrap_or(""),
                x["showed"].as_str().unwrap_or("")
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
        "Flaky: none flagged.".to_string()
    } else {
        format!(
            "Flaky: {} passed on a repeat and was judged acceptable flakiness.",
            flaky.join(", ")
        )
    }));
    rows.push(json!({"id": format!("{kid}-review"), "title": "Checkpoint review", "needs_you": false, "body": rbody}));
    let unit_rows: Vec<Value> = pl
        .units
        .iter()
        .filter(|u| s(u, "checkpoint") == kid)
        .map(|u| {
            let id = s(u, "id");
            let fx = crate::ckfix::fixes_of_unit(st, id);
            let mut body = vec![text(&if fx.is_empty() {
                "Fixes attributed: none.".to_string()
            } else {
                format!("Fixes attributed: {}.", fx.join(", "))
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
    v["sections"] = json!([
        {"id": "proofs", "title": "Proofs", "hint": "One row per ID", "open": true, "blocks": [], "rows": rows},
        {"id": "fixes", "title": "Fixes", "hint": "What set each fix off, its files, units and review rounds", "open": !fixes.is_empty(), "blocks": [], "rows": fixes},
        fix_grants_section(st, &kid),
        accepted_section(&st.accepted.iter().filter(|a| (a.scope == "fix" && a.subject == kid) || (a.scope == "unit" && unit_ids.contains(&a.subject))).collect::<Vec<_>>()),
        crate::scope::section(st, &pl, Some(&unit_ids)),
        {"id": "units", "title": "Units", "hint": "The fixes attributed to each unit", "open": false, "blocks": [], "rows": unit_rows},
    ]);
    v["answer"] = json!({"how": "chat", "prompt": "Close with `bf checkpoint close` once every row is proven."});
    Ok(v)
}

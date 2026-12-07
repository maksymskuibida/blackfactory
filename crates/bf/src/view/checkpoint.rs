//! The checkpoint page.

use super::shared::*;
use crate::events::{self, State};
use crate::evidence;
use crate::plan::{self, Plan};
use crate::refusal::{refuse, R};
use crate::store::{s, str_list, Project};
use crate::strings::t;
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
pub(crate) fn judged_findings_section(st: &State) -> Value {
    let rows: Vec<Value> = st
        .judged_findings
        .unseen
        .iter()
        .map(|u| {
            json!({"id": format!("judged-{}-{}", u.subject, u.finding),
                "title": crate::strings::t(match u.verdict.as_str() { "fix" => "judge_findings_flow.view.row_fix", "release" => "judge_findings_flow.view.row_release", _ => "judge_findings_flow.view.row" },
                    &[("subject", &u.subject), ("finding", &u.finding), ("level", &u.level)]),
                "needs_you": true,
                "body": [text(&crate::strings::t("judge_findings_flow.view.reason", &[("reason", &u.reason)]))]})
        })
        .collect();
    json!({"id": "judged-findings", "title": crate::strings::t("judge_findings_flow.view.title", &[]),
        "hint": crate::strings::t("judge_findings_flow.view.hint", &[]), "open": !rows.is_empty(), "blocks": [], "rows": rows})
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

/// A `checkpoint.fix.add` of human findings the log holds: its position, the step it was written at and the
/// ids it added (R-81).
pub(crate) struct HumanAdd {
    seq: u64,
    step: String,
    ids: Vec<String>,
}

pub(crate) fn human_adds(p: &Project, kid: &str) -> Vec<HumanAdd> {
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
pub(crate) fn fix_rows(st: &State, kid: &str, adds: &[HumanAdd]) -> Vec<Value> {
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
            note.push_str(&format!("Reason: {}.", f.reason.trim_end_matches('.')));
        }
        if !f.missing.is_empty() {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str(&format!("Missing: {}.", f.missing.join("; ")));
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
        );
        let took: Vec<&HumanAdd> = adds
            .iter()
            .filter(|a| a.seq > f.open_seq && a.ids.iter().any(|i| f.outside_design.contains(i)))
            .collect();
        human_lines(&mut row, &took, f.phase == "parked");
        rows.push(row);
    }
    rows
}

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
    // The findings of the fixes' reviews, `<K>-FF-<round>.<number>` (R-39, S-7).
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
        // The round shown is the checkpoint's count of fix review rounds, as in the ids.
        let last_shown = rounds_log
            .iter()
            .filter_map(|h| h["ck_round"].as_u64())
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
                        &[("round", &h["ck_round"].as_u64().unwrap_or(0).to_string())],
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
                        &[("fix", &fix_id), ("round", &last_shown.to_string())],
                    )));
                }
                let row = json!({
                    "id": crate::ckfix::finding_id(k, h, i + 1),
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

/// One row for each review round, an audit round as a row of its own that does not count against the limit.
fn checkpoint_review_rows(pl: &Plan, rounds: &[crate::ckreview::Round]) -> Vec<Value> {
    rounds
        .iter()
        .filter(|r| !crate::ckreview::is_human(&r.source))
        .map(|r| {
            let audit = crate::ckreview::is_audit(&r.source);
            let mut body = vec![];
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
                row["tags"] = json!([{"text": t("page.review.kind.audit", &[]), "tone": "info"}]);
            }
            row
        })
        .collect()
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
    let adds = human_adds(p, &kid);
    let fixes = fix_rows(st, &kid, &adds);
    let mut rows = rows;
    let mut rbody = vec![];
    let review_rounds = crate::ckreview::rounds(p, &kid)?;
    if review_rounds
        .iter()
        .all(|r| crate::ckreview::is_human(&r.source))
    {
        rbody.push(text("Review rounds: none yet."));
    }
    for r in review_rounds
        .iter()
        .filter(|r| !crate::ckreview::is_human(&r.source))
    {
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
    let waiting = crate::ckhuman::waiting(st, &kid);
    let waits = crate::ckhuman::waits_for(p, st, &pl, &kid).ok().flatten();
    let finding_rows = checkpoint_finding_rows(st, &pl, &kid, &review_rounds, &waiting, waits);
    let review_rows = checkpoint_review_rows(&pl, &review_rounds);
    let mut sections = vec![];
    if !finding_rows.is_empty() {
        sections.push(json!({"id": "findings", "title": t("page.checkpoint.findings.title", &[]), "hint": t("page.checkpoint.findings.hint", &[]), "open": !finding_rows.is_empty(), "blocks": [], "rows": finding_rows}));
    }
    sections.push(json!({"id": "fixes", "title": "Fixes", "hint": "What set each fix off, its files, units and review rounds", "open": !fixes.is_empty(), "blocks": [], "rows": fixes}));
    if !review_rows.is_empty() {
        sections.push(json!({"id": "reviews", "title": t("page.checkpoint.reviews.title", &[]), "hint": t("page.checkpoint.reviews.hint", &[]), "open": !review_rows.is_empty(), "blocks": [], "rows": review_rows}));
    }
    sections.extend([
        json!({"id": "proofs", "title": "Proofs", "hint": "One row per ID", "open": true, "blocks": [], "rows": rows}),
        fix_grants_section(st, &kid),
        accepted_section(&st.accepted.iter().filter(|a| (a.scope == "fix" && a.subject == kid) || (a.scope == "unit" && unit_ids.contains(&a.subject))).collect::<Vec<_>>()),
        crate::scope::section(st, &pl, Some(&unit_ids)),
        json!({"id": "units", "title": "Units", "hint": "The fixes attributed to each unit", "open": false, "blocks": [], "rows": unit_rows}),
    ]);
    v["sections"] = json!(sections);
    v["answer"] = json!({"how": "chat", "prompt": "Close with `bf checkpoint close` once every row is proven."});
    Ok(v)
}

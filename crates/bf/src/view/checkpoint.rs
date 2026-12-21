//! The checkpoint page.

use super::intent;
use super::shared::*;
use crate::events::{self, State};
use crate::evidence::{self, Receipt};
use crate::plan::{self, Plan};
use crate::refusal::{refuse, R};
use crate::store::{s, str_list, Project};
use crate::strings;
use crate::strings::t;
use crate::waits::Kind;
use serde_json::{json, Value};

/// What the human gave with each accept of a unit's finding or of a fix's finding: the reason the accept
/// event holds, by the log position of that event, which `events::Accepted::seq` is. An accept made before
/// the reason was asked for, and a judge's accept, are not here or have no reason to split (R-109).
pub(crate) type Whys = std::collections::HashMap<u64, String>;

/// Read the log once for the reasons of the human's accepts.
pub(crate) fn accept_whys(p: &Project) -> Whys {
    let Ok(log) = events::load_log(p) else {
        return Whys::new();
    };
    log.events
        .iter()
        .filter(|e| {
            matches!(
                e["kind"].as_str(),
                Some("checkpoint.fix.finding.settle" | "unit.finding.accept")
            ) && s(e, "by").is_empty()
        })
        .filter_map(|e| {
            let reason = s(e, "reason").trim();
            (!reason.is_empty()).then(|| (e["seq"].as_u64().unwrap_or(0), reason.to_string()))
        })
        .collect()
}

/// The lines for the reason and the follow-up of the human's accept at a log position, as text rows.
fn why_rows(whys: &Whys, seq: u64) -> Vec<Value> {
    whys.get(&seq)
        .map(|stored| crate::unitaccept::why::lines_of_stored(stored))
        .unwrap_or_default()
        .iter()
        .map(|l| text(l))
        .collect()
}

/// A section of the accepted findings, each with its level, the human's words and what they gave with them
/// (H-25, F-213, R-109).
pub(crate) fn accepted_section(items: &[&events::Accepted], whys: &Whys) -> Value {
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
            let mut body = vec![text(&crate::strings::t("pages.k2.accepted.words", &[("quote", &a.quote)]))];
            body.extend(why_rows(whys, a.seq));
            json!({"id": format!("{}-{}", a.subject, finding), "title": crate::strings::t("pages.k2.accepted.row", &[("finding", &finding), ("level", level)]),
                "body": body})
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
    let exit = if x["exit"].is_null() {
        t("page.fix.exit_none", &[])
    } else {
        x["exit"].to_string()
    };
    t(
        "page.fix.failed_line",
        &[
            ("check", x["check"].as_str().unwrap_or("")),
            ("command", x["command"].as_str().unwrap_or("")),
            ("exit", &exit),
            ("tail", tail),
        ],
    )
}

pub(crate) fn finding_line(x: &Value) -> String {
    t(
        "page.fix.finding_line",
        &[
            ("severity", x["severity"].as_str().unwrap_or("")),
            ("title", x["title"].as_str().unwrap_or("")),
            ("at", x["where"].as_str().unwrap_or("")),
        ],
    )
}

/// One line for each review round of a fix: the round named as round N of the same fix, its review called a
/// fix review, the content it judged, what it covered and its result (R-36, R-40).
fn fix_round_lines(rounds: &[Value]) -> Vec<Value> {
    rounds
        .iter()
        .map(|r| {
            let content = r["content"].as_str().unwrap_or("");
            let content = &content[..content.len().min(12)];
            let n = r["round"].as_u64().unwrap_or(0).to_string();
            let name = t("page.fix.round.name", &[("n", &n)]);
            let review = t("page.fix.review.name", &[]);
            if r["accepted"] == true {
                return text(&t(
                    "page.fix.round.accepted",
                    &[("name", &name), ("review", &review), ("content", content)],
                ));
            }
            let result = r["result"].as_str().unwrap_or("");
            let tail = if result.is_empty() {
                String::new()
            } else {
                t("page.fix.round.result", &[("result", result)])
            };
            text(&t(
                "page.fix.round.line",
                &[
                    ("name", &name),
                    ("review", &review),
                    ("content", content),
                    ("covered", r["covered"].as_str().unwrap_or("")),
                    ("result", &tail),
                ],
            ))
        })
        .collect()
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
    decided: &[Value],
) -> Value {
    let mut body = vec![text(&t(
        if source == "check" {
            "page.fix.set_off.check"
        } else {
            "page.fix.set_off.review"
        },
        &[],
    ))];
    for x in failed {
        body.push(text(&t("page.fix.item", &[("line", &failed_line(x))])));
    }
    for x in findings {
        body.push(text(&t(
            "page.fix.item_finding",
            &[("line", &finding_line(x))],
        )));
    }
    body.push(text(&t(
        if note.is_empty() {
            "page.fix.phase"
        } else {
            "page.fix.phase_note"
        },
        &[("phase", phase), ("note", note)],
    )));
    body.push(text(&match files {
        Some(f) if !f.is_empty() => t("page.fix.files.some", &[("files", &f.join(", "))]),
        Some(_) => t("page.fix.files.none", &[]),
        None => t("page.fix.files.later", &[]),
    }));
    if units.is_empty() {
        body.push(text(&t("page.fix.units.none", &[])));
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
                        t(
                            "page.fix.units.file",
                            &[("file", f), ("units", &us.join(", "))],
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        body.push(text(&if per.is_empty() {
            t("page.fix.units.some", &[("units", &units.join(", "))])
        } else {
            t(
                "page.fix.units.by_file",
                &[("units", &units.join(", ")), ("per", &per.join("; "))],
            )
        }));
    }
    if rounds.is_empty() {
        body.push(text(&t("page.fix.rounds.none", &[])));
    }
    body.extend(fix_round_lines(rounds));
    // A fix that had commits when the human decided one of its findings says so (R-57).
    if decided
        .iter()
        .any(|d| d["had_commits"].as_bool() == Some(true))
    {
        body.push(text(&t("page.fix.had_commits", &[])));
    }
    let mut row = json!({"id": id,
        "title": t(
            if source == "check" { "page.fix.row.title_check" } else { "page.fix.row.title_review" },
            &[("k", checkpoint)],
        ),
        "needs_you": matches!(phase, "parked" | "gap"),
        "handled": {"tone": if phase == "done" { "ok" } else { "open" }, "text": phase},
        "body": body});
    // A parked fix carries the tag of its kind and says it waits for the human's release (S-7).
    if matches!(phase, "parked" | "gap") {
        row["tags"] = json!([{"text": t(&Kind::FixParked.page_word_key(), &[]), "tone": "wait"}]);
        let variant = if phase == "gap" { "gap" } else { "" };
        let step = crate::waits::sentence(
            Kind::FixParked,
            variant,
            checkpoint,
            "",
            &json!({"checkpoint": checkpoint}),
        );
        row["body"].as_array_mut().unwrap().push(text(&step));
    }
    row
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
                &d.decided,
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
            note.push_str(&t(
                "page.fix.reason",
                &[("reason", f.reason.trim_end_matches('.'))],
            ));
        }
        if !f.missing.is_empty() {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str(&t(
                "page.fix.missing",
                &[("missing", &f.missing.join("; "))],
            ));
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
            &f.decided,
        );
        let took: Vec<&HumanAdd> = adds
            .iter()
            .filter(|a| a.seq > f.open_seq && a.ids.iter().any(|i| f.outside_design.contains(i)))
            .collect();
        human_lines(&mut row, &took, f.phase == "parked");
        if !f.design.is_null() {
            // The stored design in plain words beside the findings it answers, with its word and, for an
            // `ask`, its reason (R-64); the human findings outside it are the lines above.
            if let Some(body) = row["body"].as_array_mut() {
                body.push(text(&t("fix_design.page.title", &[])));
                for line in crate::ckfix::design::text(f).lines() {
                    body.push(text(line));
                }
            }
            if f.design_step == "ask" {
                row["needs_you"] = json!(true);
            }
        }
        rows.push(row);
    }
    rows
}

/// The findings the human decided when the engine wrote a review's receipt from those decisions: each
/// critical, high and medium finding of the round, accepted or declined, named as the receipt names them.
/// None when the round's receipt is a review's own (R-37, D-35).
fn decided_findings(
    st: &State,
    pl: &Plan,
    rc: &[Receipt],
    k: &str,
    r: &crate::ckreview::Round,
) -> Option<Vec<String>> {
    if !r.source.is_empty() || !crate::ckreview::reported(r) {
        return None;
    }
    let mut named = Vec::new();
    for (i, f) in r.findings.iter().enumerate() {
        if !crate::ckreview::blocking(f) {
            continue;
        }
        let id = format!("r{}.{}", r.round, i + 1);
        let key = match crate::ckreview::fate(st, k, r.round, i, f)
            .map(|x| x.0)
            .as_deref()
        {
            Some("accepted") => "report.review.receipt_decided.accepted",
            Some("declined") => "report.review.receipt_decided.declined",
            _ => return None,
        };
        named.push(t(key, &[("id", &id)]));
    }
    if named.is_empty() {
        return None;
    }
    // The receipt the engine wrote carries exactly this sentence as its reason.
    let says = t(
        "report.review.receipt_decided",
        &[
            ("k", k),
            ("round", &r.round.to_string()),
            ("ids", &named.join(", ")),
        ],
    );
    let wrote = pl
        .checks
        .iter()
        .filter(|c| s(c, "named") == crate::checks::CHECKPOINT_REVIEW)
        .any(|c| {
            rc.iter().any(|x| {
                x.check() == s(c, "id")
                    && x.content() == r.content
                    && s(&x.v, "reason") == says.as_str()
            })
        });
    wrote.then_some(named)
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
    whys: &Whys,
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
                "accepted" | "declined" | "resolved" => t(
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
                let worded = f["worded"].as_bool() == Some(true);
                let label = t(
                    if worded {
                        "page.quote.label_worded"
                    } else {
                        "page.quote.label"
                    },
                    &[("turn", &turn)],
                );
                let said = if worded {
                    s(f, "quote")
                } else {
                    s(f, "action")
                };
                body.push(text(&label));
                body.push(text(said));
                quote = json!({"label": label, "text": said, "turn": f["turn"], "worded": worded});
                if worded {
                    tags.push(json!({"text": t("page.finding.worded", &[]), "tone": "none"}));
                }
                if f["edited"].as_bool() == Some(true) {
                    tags.push(json!({"text": t("page.finding.edited", &[]), "tone": "none"}));
                }
                if f["severity_given"].as_bool() == Some(false) {
                    tags.push(
                        json!({"text": t("page.finding.weight.not_given", &[]), "tone": "none"}),
                    );
                }
            }
            // R-57, D-27: what the fix at work makes of this finding, and what the human decided while a fix
            // was open.
            let fid = format!("r{}.{}", r.round, i + 1);
            // The item of the stored design that answers this finding (D-34, both ways linked).
            if let Some(it) = st
                .ck_fix
                .as_ref()
                .filter(|x| x.checkpoint == k)
                .and_then(|x| x.design["items"].as_array())
                .and_then(|its| its.iter().find(|it| s(it, "id") == fid))
            {
                let what = if it["marked"].as_bool() == Some(true) {
                    t("page.fix.item.plan_change", &[])
                } else {
                    s(it, "what").to_string()
                };
                body.push(text(&t(
                    "page.finding.design_item",
                    &[("id", &fid), ("what", &what)],
                )));
            }
            if let Some(of) = st.ck_fix.as_ref().filter(|x| x.checkpoint == k) {
                if state == "open" {
                    let taken = of.origin_ids.contains(&(r.round, i as u32 + 1))
                        || of.added.iter().any(|a| a.0 == fid);
                    let key = if taken {
                        "ck_fix_rounds.page.open_taken"
                    } else {
                        "ck_fix_rounds.page.open_not_taken"
                    };
                    body.push(text(&t(key, &[])));
                }
            }
            let decided_mid = st
                .ck_fix
                .iter()
                .filter(|x| x.checkpoint == k)
                .flat_map(|x| x.decided.iter())
                .chain(
                    st.ck_fixes
                        .iter()
                        .filter(|x| x.checkpoint == k)
                        .flat_map(|x| x.decided.iter()),
                )
                .find(|d| d["id"] == json!(fid));
            // A finding the human decided while a fix was open left that fix; the changes already made for
            // it stay and are reviewed (R-57).
            if decided_mid.is_some() {
                body.push(text(&t("page.finding.left_fix", &[])));
            }
            let waits_key = if wants_fix { waits } else { None };
            if let Some(w) = waits_key {
                body.push(text(&t(&format!("page.finding.wants_fix.{w}"), &[])));
            }
            let row = json!({
                "quote": quote,
                "worded": human && f["worded"].as_bool() == Some(true),
                "edited": human && f["edited"].as_bool() == Some(true),
                "waits_for": waits_key,
                "weight_given": !human || f["severity_given"].as_bool() != Some(false),
                "id": format!("r{}.{}", r.round, i + 1),
                "title": s(f, "title"),
                "severity": sev,
                "label": sev,
                "weight_text": t(&format!("page.weight.{sev}"), &[]),
                "handled": {"tone": match state.as_str() { "fixed" => "ok", "accepted" | "declined" | "resolved" => "accepted", _ => "open" },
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
                    let human_why = if a.by.is_empty() {
                        why_rows(whys, a.seq)
                    } else {
                        Vec::new()
                    };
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
                    body.extend(human_why);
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
fn checkpoint_review_rows(
    st: &State,
    pl: &Plan,
    rc: &[Receipt],
    k: &str,
    rounds: &[crate::ckreview::Round],
) -> Vec<Value> {
    rounds
        .iter()
        .filter(|r| !crate::ckreview::is_human(&r.source))
        .map(|r| {
            let audit = crate::ckreview::is_audit(&r.source);
            let mut body = vec![];
            let mut kind_tags: Vec<Value> = Vec::new();
            // A receipt the engine wrote from the human's decisions is no clean review: it says so and lists
            // each finding accepted or declined (R-37, D-35).
            if let Some(ids) = decided_findings(st, pl, rc, k, r) {
                kind_tags.push(
                    json!({"text": t("page.review.receipt.by_decisions", &[]), "tone": "info"}),
                );
                body.push(text(&t(
                    "page.review.receipt.line",
                    &[("ids", &ids.join(", "))],
                )));
            }
            // A recovery review is a row of its own kind: its stored reason first, and the note that it
            // does not count against the limit (D-35). A review the human asked for has its own tag.
            if r.kind == "recovery" {
                kind_tags
                    .push(json!({"text": t("page.review.kind.recovery", &[]), "tone": "info"}));
                body.push(text(&t(
                    "page.review.recovery.reason",
                    &[("reason", &r.reason)],
                )));
                body.push(text(&t("page.review.recovery.not_counted", &[])));
                if r.result.is_some() {
                    let blocking = r.findings.iter().any(crate::ckreview::blocking);
                    body.push(text(&t(
                        if blocking {
                            "page.review.end.parked"
                        } else {
                            "page.review.end.goes_on"
                        },
                        &[],
                    )));
                }
            } else if r.kind == "asked" {
                kind_tags.push(json!({"text": t("page.review.kind.asked", &[]), "tone": "info"}));
                if !r.reason.is_empty() {
                    body.push(text(&r.reason));
                }
            }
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
                kind_tags.push(json!({"text": t("page.review.kind.audit", &[]), "tone": "info"}));
            }
            if !kind_tags.is_empty() {
                row["tags"] = json!(kind_tags);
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
                    strings::t("sweep_core.view.checkpoint_view.1", &[]),
                    strings::t("sweep_core.view.checkpoint_view.2", &[]),
                    &[&strings::t("sweep_core.view.checkpoint_view.3", &[])],
                    strings::t("sweep_core.view.checkpoint_view.4", &[]),
                )
            })?,
    };
    let k = pl.checkpoint(&kid).ok_or_else(|| {
        refuse(
            strings::t("sweep_core.view.checkpoint_view.1", &[]),
            strings::t(
                "sweep_core.view.checkpoint_view.5",
                &[("kid", &kid.to_string())],
            ),
            &[&strings::t("sweep_core.view.checkpoint_view.6", &[])],
            strings::t("sweep_core.view.checkpoint_view.7", &[]),
        )
    })?;
    let rc = evidence::load_receipts(p)?;
    let wt = p.copy_dir(&kid);
    let content = if wt.join(".git").exists() {
        p.content_hash(&wt).ok()
    } else {
        None
    };
    let rows: Vec<Value> = str_list(k, "proves")
        .iter()
        .map(|id| proof_row(p, st, &pl, &rc, &kid, id, content.as_deref()))
        .collect();
    let closed = st.closed.contains_key(&kid);
    let (status_text, status_tone) = intent::checkpoint_status(p, st, &kid, closed);
    let proven = rows.iter().filter(|r| r["handled"]["tone"] == "ok").count();
    let mut v = base(
        p,
        "checkpoint",
        &kid,
        vec![],
        (&status_text, status_tone),
        &t(
            "page.checkpoint.title",
            &[("id", &kid), ("title", s(k, "title"))],
        ),
        &t("page.checkpoint.lede", &[]),
        vec![
            fact(
                &t("page.checkpoint.fact.proven", &[]),
                t(
                    "page.fact.of",
                    &[("n", &proven.to_string()), ("m", &rows.len().to_string())],
                ),
                &t("page.checkpoint.fact.proven_sub", &[]),
            ),
            fact(
                &t("page.checkpoint.fact.units", &[]),
                str_list(k, "after").len(),
                &t("page.checkpoint.fact.units_sub", &[]),
            ),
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
        rbody.push(text(&strings::t("sweep_core.view.checkpoint_view.8", &[])));
    }
    for r in review_rounds
        .iter()
        .filter(|r| !crate::ckreview::is_human(&r.source))
    {
        rbody.push(text(&strings::t(
            "sweep_core.view.checkpoint_view.9",
            &[
                ("round", &r.round.to_string()),
                ("v2", &r.content[..r.content.len().min(12)]),
                ("covered", &r.covered.to_string()),
                (
                    "v4",
                    &(match r.result.as_deref() {
                        Some(x) if !x.is_empty() => {
                            strings::t("sweep_core.view.checkpoint_view.10", &[("x", x)])
                        }
                        _ => String::new(),
                    })
                    .to_string(),
                ),
            ],
        )));
        for a in &r.areas {
            rbody.push(text(&strings::t(
                "sweep_core.view.checkpoint_view.17",
                &[
                    ("round", &r.round.to_string()),
                    ("v2", a["area"].as_str().unwrap_or("")),
                    ("v3", a["how"].as_str().unwrap_or("")),
                ],
            )));
        }
        for x in &r.probes {
            rbody.push(text(&strings::t(
                "sweep_core.view.checkpoint_view.11",
                &[
                    ("round", &r.round.to_string()),
                    ("v2", x["name"].as_str().unwrap_or("")),
                    ("v3", x["meant"].as_str().unwrap_or("")),
                    ("v4", x["showed"].as_str().unwrap_or("")),
                ],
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
        strings::t("sweep_core.view.checkpoint_view.12", &[]).to_string()
    } else {
        strings::t(
            "sweep_core.view.checkpoint_view.13",
            &[("v1", &flaky.join(", ").to_string())],
        )
    }));
    // The human's requests that checks of this checkpoint run again, with their words.
    let reruns = crate::rerun::of_checkpoint(p, st, &pl, &rc, &kid);
    for r in &reruns {
        let state = t(
            &format!(
                "rerun.page.state.{}",
                r["state"].as_str().unwrap_or("waiting")
            ),
            &[],
        );
        let checks: Vec<&str> = r["checks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c.as_str())
            .collect();
        rbody.push(json!({"type": "note", "label": t("rerun.page.note", &[]),
            "text": t("rerun.page.line", &[("checks", &checks.join(", ")), ("quote", r["quote"].as_str().unwrap_or("")), ("state", &state)])}));
    }
    let mut review_row = json!({"id": format!("{kid}-review"), "title": &strings::t("sweep_core.view.checkpoint_view.14", &[]), "needs_you": false, "body": rbody});
    if reruns.iter().any(|r| r["state"] == "waiting") {
        review_row["tags"] = json!([{"text": t("rerun.page.note", &[]), "tone": "wait"}]);
    }
    rows.push(review_row);
    let unit_rows: Vec<Value> = pl
        .units
        .iter()
        .filter(|u| s(u, "checkpoint") == kid)
        .map(|u| {
            let id = s(u, "id");
            let fx = crate::ckfix::fixes_of_unit(st, id);
            let mut body = vec![text(&if fx.is_empty() {
                strings::t("sweep_core.view.checkpoint_view.15", &[]).to_string()
            } else {
                strings::t(
                    "sweep_core.view.checkpoint_view.16",
                    &[("v1", &fx.join(", ").to_string())],
                )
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
    let whys = accept_whys(p);
    let mut finding_rows =
        checkpoint_finding_rows(st, &pl, &kid, &review_rounds, &waiting, waits, &whys);
    let mut review_rows = checkpoint_review_rows(st, &pl, &rc, &kid, &review_rounds);
    // The facts of the findings by weight, the numbered reviews against the limit and the recovery
    // reviews beside them as not counted (S-7, D-35).
    let open_by = |w: &str| -> usize {
        finding_rows
            .iter()
            .filter(|r| {
                r["severity"] == w
                    && matches!(
                        r["state"].as_str(),
                        Some("open") | Some("answered") | Some("wants_fix") | Some("in_fix")
                    )
            })
            .count()
    };
    let numbered = crate::ckreview::reviews(st, &kid, &crate::ckreview::rounds(p, &kid)?);
    let recovery = review_rounds
        .iter()
        .filter(|r| r.kind == "recovery")
        .count();
    let (c, h, m, l) = (
        open_by("critical"),
        open_by("high"),
        open_by("medium"),
        open_by("low"),
    );
    {
        let facts = v["page"]["facts"].as_array_mut().unwrap();
        facts.push(fact(
            &t("page.checkpoint.fact.findings", &[]),
            c + h + m + l,
            &t(
                "page.checkpoint.fact.findings_sub",
                &[
                    ("critical", &c.to_string()),
                    ("high", &h.to_string()),
                    ("medium", &m.to_string()),
                    ("low", &l.to_string()),
                ],
            ),
        ));
        facts.push(fact(
            &t("page.checkpoint.fact.reviews", &[]),
            numbered,
            &t(
                "page.checkpoint.fact.reviews_sub",
                &[("limit", &p.policy.limits.checkpoint_reviews.to_string())],
            ),
        ));
        facts.push(fact(
            &t("page.checkpoint.fact.recovery", &[]),
            recovery,
            &t("page.checkpoint.fact.recovery_sub", &[]),
        ));
    }
    // While the engine is not asking, one line says why and the rows carry no lean buttons (R-42).
    let hold = intent::findings_hold(p, st, &pl, &kid);
    if hold.is_none() {
        for r in finding_rows.iter_mut().filter(|r| r["needs_you"] == true) {
            r["picks"] = json!([
                {"key": "accept", "text": t("page.finding.pick.accept", &[])},
                {"key": "decline", "text": t("page.finding.pick.decline", &[])},
                {"key": "fix", "text": t("page.finding.pick.fix", &[])}
            ]);
        }
    }
    let mut sections = vec![];
    // A question a worker put on the checkpoint is one row above the findings, with the question as the
    // worker wrote it and the tag of its kind (S-7, D-32).
    if let Some(h) = st.ck_holds.get(&kid).filter(|h| h.cause == "question") {
        let q = p
            .get_record(&h.detail)
            .ok()
            .flatten()
            .unwrap_or(Value::Null);
        let mut body = Vec::new();
        if !s(&q, "context").is_empty() {
            body.push(text(s(&q, "context")));
        }
        let asked = if s(&q, "title").is_empty() {
            h.detail.as_str()
        } else {
            s(&q, "title")
        };
        sections.push(json!({"id": "question", "title": t("page.checkpoint.question.title", &[]), "open": true, "blocks": [],
            "rows": [{"id": h.detail, "needs_you": true,
                "title": asked,
                "tags": [{"text": t(&Kind::WorkerQuestion.page_word_key(), &[]), "tone": "wait"}],
                "body": body}]}));
    }
    if !finding_rows.is_empty() {
        if let Some((why, ends)) = hold {
            finding_rows.insert(
                0,
                json!({"id": "findings-hold", "needs_you": false, "body": [],
                    "title": t("page.checkpoint.findings.hold", &[("hold", &t(why, &[])), ("ends", &t(ends, &[]))])}),
            );
        }
        sections.push(json!({"id": "findings", "title": t("page.checkpoint.findings.title", &[]), "hint": t("page.checkpoint.findings.hint", &[]), "open": !finding_rows.is_empty(), "blocks": [], "rows": finding_rows}));
    }
    // The human findings that joined while the design was drawn or waited for the yes (R-81).
    let outside: Vec<(String, String)> = st
        .ck_fix
        .as_ref()
        .filter(|f| f.checkpoint == kid)
        .map(|f| {
            adds.iter()
                .filter(|a| a.step == "design")
                .flat_map(|a| a.ids.iter())
                .filter(|id| f.outside_design.contains(id))
                .map(|id| {
                    let title = f
                        .added
                        .iter()
                        .find(|a| &a.0 == id)
                        .map(|a| s(&a.1, "title").to_string())
                        .unwrap_or_default();
                    (id.clone(), title)
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(d) = intent::design_section(st, &kid, &outside) {
        sections.push(d);
    }
    if !fixes.is_empty() || !review_rows.is_empty() {
        sections.push(json!({"id": "fixes", "title": t("page.checkpoint.fixes.title", &[]), "hint": t("page.checkpoint.fixes.hint", &[]), "open": !fixes.is_empty(), "blocks": [], "rows": fixes}));
    }
    if crate::ckreview::parked(p, st, &kid).unwrap_or(false) {
        review_rows.insert(
            0,
            json!({"id": "review-parked", "needs_you": true, "body": [],
                "title": t("page.checkpoint.reviews.further_needs_words", &[]),
                "tags": [{"text": t("page.waits.kind.review_parked", &[]), "tone": "wait"}]}),
        );
    }
    if review_rows.is_empty() {
        review_rows.push(json!({"id": "reviews-none", "needs_you": false, "title": t("page.checkpoint.reviews.none", &[]), "body": []}));
    }
    sections.push(json!({"id": "reviews", "title": t("page.checkpoint.reviews.title", &[]), "hint": t("page.checkpoint.reviews.hint", &[]), "open": true, "blocks": [], "rows": review_rows}));
    sections.extend([
        json!({"id": "proofs", "title": t("page.checkpoint.proofs.title", &[]), "hint": t("page.checkpoint.proofs.hint", &[]), "open": true, "blocks": [], "rows": rows}),
        fix_grants_section(st, &kid),
        accepted_section(&st.accepted.iter().filter(|a| (a.scope == "fix" && a.subject == kid) || (a.scope == "unit" && unit_ids.contains(&a.subject))).collect::<Vec<_>>(), &whys),
        crate::scope::section(st, &pl, Some(&unit_ids)),
        json!({"id": "units", "title": t("page.checkpoint.units.title", &[]), "hint": t("page.checkpoint.units.hint", &[]), "open": false, "blocks": [], "rows": unit_rows}),
    ]);
    v["sections"] = json!(sections);
    v["answer"] = json!({"how": "chat", "prompt": t("page.checkpoint.answer", &[])});
    Ok(v)
}

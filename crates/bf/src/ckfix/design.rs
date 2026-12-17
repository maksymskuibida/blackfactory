//! The design of a checkpoint fix (R-64, D-22, D-30, TH-14). After a review files a critical, high or medium
//! finding, a designer on the strong tier designs the fix as a whole and says itself whether the fix waits
//! for the human's yes. The engine reads only the word and the items marked for a change of the plan.

use super::{changed, has_commits, live, within};
use crate::decisions::{Decide, Kind};
use crate::events::{self, decision_turn_ok, CkFixOpen, State};
use crate::plan;
use crate::refusal::{from_key, R};
use crate::run;
use crate::store::{s, Project};
use crate::strings;
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::HashMap;

/// The role that designs a fix.
pub const ROLE: &str = "fix-designer";

/// The records that the marked items of the stored fix designs name (H-27): a plan repair that names one
/// is never judged, its judge token is refused.
pub fn marked_records(st: &State) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for d in &st.ck_designs {
        for r in d["marked"].as_array().into_iter().flatten() {
            if let Some(r) = r.as_str() {
                if !out.iter().any(|o| o == r) {
                    out.push(r.to_string());
                }
            }
        }
    }
    out
}

/// Whether a fix opened for these findings gets a design: one of them is critical, high or medium.
pub(crate) fn needs_design(findings: &[Value]) -> bool {
    findings
        .iter()
        .any(|x| matches!(s(x, "severity"), "critical" | "high" | "medium"))
}

fn records_of(item: &Value) -> Vec<String> {
    match &item["record"] {
        Value::String(x) if !x.trim().is_empty() => vec![x.trim().to_string()],
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.as_str())
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect(),
        _ => vec![],
    }
}

fn is_marked(item: &Value) -> bool {
    item["marked"].as_bool() == Some(true)
}

/// The records the marked items of `items` name.
pub fn marked_of(items: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for it in items.iter().filter(|i| is_marked(i)) {
        for r in records_of(it) {
            if !out.contains(&r) {
                out.push(r);
            }
        }
    }
    out
}

fn items_of(v: &Value) -> Vec<Value> {
    v.as_array()
        .cloned()
        .or_else(|| v.get("items").and_then(|x| x.as_array().cloned()))
        .unwrap_or_default()
}

/// The word and the shape of a design as the replay and the report both judge them: `None` when valid.
fn word_fault(word: &str, why: &str, items: &[Value]) -> Option<&'static str> {
    if word != "go" && word != "ask" {
        return Some("word");
    }
    if word == "ask" && why.trim().is_empty() {
        return Some("why");
    }
    if word == "go" && items.iter().any(is_marked) {
        return Some("marked_go");
    }
    None
}

/// The replay of the three design events: the design itself, the human's yes and the words that turn it down.
pub fn replay(
    st: &mut State,
    turn_ix: &HashMap<u64, usize>,
    kind: &str,
    ev: &Value,
    seq: u64,
) -> Result<(), String> {
    let k = s(ev, "checkpoint").to_string();
    let sq = seq.to_string();
    let ig = |key: &str| t(key, &[("seq", &sq), ("k", &k)]);
    let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == k) else {
        return Err(ig("fix_design.ignored.nofix"));
    };
    match kind {
        "checkpoint.fix.design" => {
            if f.design_step != "work" {
                return Err(ig("fix_design.ignored.step"));
            }
            let items = items_of(&ev["items"]);
            if word_fault(s(ev, "word"), s(ev, "why"), &items).is_some() {
                return Err(ig("fix_design.ignored.word"));
            }
            let marked = marked_of(&items);
            let design = json!({"word": s(ev, "word"), "why": s(ev, "why"), "items": items,
                "marked": marked, "seq": seq});
            if let Some(o) = st.ck_fix.as_mut() {
                o.design_step = if s(ev, "word") == "ask" { "ask" } else { "" }.into();
                o.design = design;
                // A design that answers turned-down words goes to the builder before any review (R-64).
                if o.phase == "review" {
                    o.phase = "fix".into();
                }
                o.designs += 1;
                o.design_seq = seq;
            }
            st.ck_designs.push(
                json!({"checkpoint": k, "word": s(ev, "word"), "marked": marked, "seq": seq}),
            );
            Ok(())
        }
        _ => {
            let approve = kind == "checkpoint.fix.design.approve";
            let step_ok = if approve {
                f.design_step == "ask"
            } else {
                !f.design.is_null()
                    && f.design_step != "work"
                    && matches!(f.phase.as_str(), "fix" | "review" | "scope")
            };
            if !step_ok {
                return Err(ig("fix_design.ignored.step"));
            }
            let tseq = ev["turn"].as_u64().unwrap_or(0);
            if !decision_turn_ok(
                kind,
                st,
                turn_ix,
                tseq,
                f.design_seq,
                seq,
                s(ev, "quote"),
                if approve {
                    Decide::Approve
                } else {
                    Decide::Reject
                },
            ) {
                return Err(ig("fix_design.ignored.turn"));
            }
            st.turns[turn_ix[&tseq]].used = true;
            let quote = s(ev, "quote").to_string();
            if let Some(o) = st.ck_fix.as_mut() {
                if approve {
                    o.design_step.clear();
                } else {
                    o.design_step = "work".into();
                    o.design_seq = seq;
                    o.design_words.push((seq, quote));
                }
            }
            Ok(())
        }
    }
}

/// Whether every item of the stored design is marked for a change of the plan.
pub(crate) fn all_marked(f: &CkFixOpen) -> bool {
    let items = items_of(&f.design["items"]);
    !items.is_empty() && items.iter().all(is_marked)
}

/// The design in plain words, as the page, the directive and the briefs show it.
pub fn text(f: &CkFixOpen) -> String {
    if f.design.is_null() {
        return t("fix_design.text.none", &[]);
    }
    let mut out = t("fix_design.text.head", &[("word", s(&f.design, "word"))]);
    if !s(&f.design, "why").is_empty() {
        out.push('\n');
        out.push_str(&t("fix_design.text.why", &[("why", s(&f.design, "why"))]));
    }
    out.push('\n');
    for it in items_of(&f.design["items"]) {
        let line = if is_marked(&it) {
            t(
                "fix_design.text.item_marked",
                &[
                    ("id", s(&it, "id")),
                    ("record", &records_of(&it).join(", ")),
                ],
            )
        } else {
            let files: Vec<&str> = it["where"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str())
                .collect();
            t(
                "fix_design.text.item",
                &[
                    ("id", s(&it, "id")),
                    ("what", s(&it, "what")),
                    ("files", &files.join(", ")),
                ],
            )
        };
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// The section of the builder's and the reviewer's brief that carries the stored design (R-64).
pub fn brief_section(f: &CkFixOpen, role: &str) -> String {
    if f.design.is_null() {
        return String::new();
    }
    let intro = if role == "builder" {
        "fix_design.brief.intro.builder"
    } else {
        "fix_design.brief.intro.reviewer"
    };
    format!(
        "## {}\n\n{}\n\n{}\n{}\n\n",
        t("fix_design.brief.title", &[]),
        t(intro, &[]),
        text(f),
        t("fix_design.brief.yes", &[])
    )
}

/// The directive of a fix at a step of its design: the designer's while it works, the human's while an `ask`
/// waits.
pub fn directive(p: &Project, st: &State, f: &CkFixOpen) -> Value {
    let k = f.checkpoint.as_str();
    let abort = format!("bf checkpoint fix {k} --abort");
    if f.design_step == "ask" {
        let why = s(&f.design, "why");
        return crate::waits::directive(
            crate::waits::Kind::FixDesign,
            "",
            k,
            &t("fix_design.ask.yes", &[("k", k)]),
            json!({"action": "decide-fix-design", "checkpoint": k, "word": "ask",
                   "reason": why, "design": text(f),
                   "note": t("fix_design.ask.note", &[("k", k), ("reason", why)]),
                   "yes_command": t("fix_design.ask.yes", &[("k", k)]),
                   "redo_command": t("fix_design.ask.redo", &[("k", k)]),
                   "abort_command": abort}),
        );
    }
    let wc = p.work_dir().join(k).to_string_lossy().to_string();
    let mut note = t("fix_design.directive.note", &[("k", k)]);
    if !f.design_words.is_empty() {
        note.push(' ');
        note.push_str(&t("fix_design.directive.round_note", &[]));
    }
    json!({"role": ROLE, "action": "design-checkpoint-fix", "checkpoint": k,
           "tier": p.policy.tiers.fix_designer, "effort": p.policy.efforts.fix_designer,
           "working_copy": wc,
           "brief": p.briefs_dir().join(format!("{k}-{ROLE}.md")).to_string_lossy().to_string(),
           "limits": {"max_rounds": p.policy.limits.max_rounds, "idle_minutes": p.policy.limits.idle_minutes,
                      "budget_left": if p.policy.budget.cap > 0.0 { json!(p.policy.budget.cap - st.cost) } else { Value::Null }},
           "findings": f.findings, "note": note,
           "report": t("fix_design.directive.report", &[("k", k)]),
           "commands": [format!("bf brief {k} --role {ROLE}")], "abort_command": abort})
}

/// The brief of the fix designer for the open fix of `f`: the review's findings and the failed checks with
/// their output, the work already done, and the words that turned an earlier design down (D-22).
pub fn brief(p: &Project, f: &CkFixOpen) -> R<std::path::PathBuf> {
    let k = f.checkpoint.as_str();
    let pl = plan::load(p)?;
    let mut report = format!("{}\n\n", t("fix_design.designer.report_title", &[]));
    let mut ids: Vec<String> = f
        .origin_ids
        .iter()
        .map(|(r, i)| format!("r{r}.{i}"))
        .collect();
    if ids.len() != f.origin_findings.len() {
        ids.clear();
    }
    // The review rounds the findings came from: their areas and probes go into the brief (R-64, D-22).
    let mut rounds: Vec<u32> = f.origin_ids.iter().map(|(r, _)| *r).collect();
    rounds.sort_unstable();
    rounds.dedup();
    if let Ok(rs) = crate::ckreview::rounds(p, k) {
        if rounds.is_empty() {
            if let Some(r) = rs
                .iter()
                .rev()
                .find(|r| r.source.is_empty() && crate::ckreview::reported(r))
            {
                rounds.push(r.round);
            }
        }
        for n in &rounds {
            let Some(r) = rs.iter().find(|r| r.round == *n && r.source.is_empty()) else {
                continue;
            };
            if r.areas.is_empty() {
                continue;
            }
            report.push_str(&format!(
                "{}\n",
                t(
                    "fix_design.designer.areas_title",
                    &[("round", &n.to_string())]
                )
            ));
            for a in &r.areas {
                report.push_str(&format!(
                    "{}\n",
                    t(
                        "fix_design.designer.area",
                        &[("area", s(a, "area")), ("how", s(a, "how"))]
                    )
                ));
            }
            report.push('\n');
        }
    }
    let mut outside: Vec<String> = Vec::new();
    for (n, x) in f.findings.iter().enumerate() {
        // A finding that a human filed and that joined while the design ran has its own id and is no part of
        // the design (R-81).
        let added_id = f
            .added
            .iter()
            .find(|a| a.1 == *x && f.outside_design.contains(&a.0))
            .map(|a| a.0.clone());
        if let Some(id) = added_id {
            outside.push(t(
                "fix_design.designer.outside",
                &[
                    ("id", &id),
                    ("severity", s(x, "severity")),
                    ("title", s(x, "title")),
                    ("action", s(x, "action")),
                ],
            ));
            continue;
        }
        // The id is found by the finding itself: a decided finding left the list, so the place is no guide.
        let id = f
            .origin_findings
            .iter()
            .position(|o| o == x)
            .and_then(|at| ids.get(at).cloned())
            .or_else(|| ids.get(n).filter(|_| f.decided.is_empty()).cloned())
            .or_else(|| f.added.iter().find(|a| a.1 == *x).map(|a| a.0.clone()))
            .unwrap_or_else(|| {
                t(
                    "fix_design.designer.finding_label",
                    &[("n", &(n + 1).to_string())],
                )
            });
        report.push_str(&format!(
            "{}\n",
            t(
                "fix_design.designer.finding",
                &[
                    ("id", &id),
                    ("severity", s(x, "severity")),
                    ("title", s(x, "title")),
                    ("where", s(x, "where")),
                    ("action", s(x, "action")),
                ]
            )
        ));
        if !s(x, "probe").is_empty() {
            report.push_str(&format!(
                "{}\n",
                t(
                    "fix_design.designer.probe",
                    &[("probe", s(x, "probe")), ("file", s(x, "probe_file"))]
                )
            ));
        }
    }
    report.push('\n');
    if !f.decided.is_empty() {
        report.push_str(&format!(
            "{}\n",
            t("fix_design.designer.decided_title", &[])
        ));
        let log = super::decided_log(p, f);
        for d in &f.decided {
            report.push_str(&format!(
                "{}\n",
                t(
                    "fix_design.designer.decided",
                    &[
                        ("id", s(d, "id")),
                        ("fate", s(d, "fate")),
                        ("title", s(&d["finding"], "title")),
                    ]
                )
            ));
            report.push_str(&crate::unitaccept::why::block_of_stored(
                &super::decided_reason(&log, d),
            ));
        }
        report.push('\n');
    }
    if !outside.is_empty() {
        report.push_str(&format!(
            "{}\n",
            t("fix_design.designer.outside_title", &[])
        ));
        for l in &outside {
            report.push_str(l);
            report.push('\n');
        }
        report.push('\n');
    }
    for x in &f.failed {
        report.push_str(&format!(
            "{}\n\n",
            strings::t_raw(
                "fix_design.designer.failed",
                &[
                    ("id", s(x, "check")),
                    ("command", s(x, "command")),
                    ("exit", &x["exit"].to_string()),
                    ("tail", s(x, "tail")),
                ]
            )
        ));
    }
    if !f.design_words.is_empty() {
        report.push_str(&format!(
            "## {}\n\n",
            t("fix_design.designer.words_title", &[])
        ));
        for (_, q) in &f.design_words {
            report.push_str(&format!(
                "{}\n",
                t("fix_design.designer.words", &[("quote", q)])
            ));
        }
        report.push('\n');
    }
    if has_commits(p, f) {
        report.push_str(&format!(
            "## {}\n\n{}\n",
            t("fix_design.designer.commits_title", &[]),
            t("fix_design.designer.commits", &[])
        ));
        for (file, _) in changed(p, &pl, f).unwrap_or_default() {
            report.push_str(&format!(
                "{}\n",
                t("fix_design.designer.file", &[("file", &file)])
            ));
        }
        report.push('\n');
    }
    report.push_str(&t("fix_design.designer.items", &[]));
    report.push('\n');
    crate::roles::design::fix_designer_brief(p, k, &report, &[])
}

fn fail(stem: &str, values: &[(&str, &str)]) -> crate::refusal::Fail {
    from_key(stem, values)
}

/// `bf report <K> --result built --role fix-designer --word go|ask [--why ...] --findings -`: the design of
/// the open fix (R-64). The word is the designer's own; the engine checks that it is one of the two, that an
/// `ask` has its reason, that a design marking an item for a change of the plan asks, that each finding and
/// failed check is named, and that no unmarked item names a file outside the units' lists.
#[allow(clippy::too_many_arguments)]
pub fn report(
    p: &Project,
    k: &str,
    result: &str,
    word: Option<&str>,
    why: &str,
    items: Option<&Value>,
    note: &str,
    cost: f64,
    token: Option<&str>,
) -> R<Value> {
    let _lock = crate::lock::engine(
        p,
        &strings::t("sweep_core.ckfix_design.report.1", &[("k", k)]),
    )?;
    // A report with no cost passed is recorded as unknown, never as 0.0 (T-10, R-66).
    let cost_v = if cost < 0.0 { Value::Null } else { json!(cost) };
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let Some(f) = st.ck_fix.clone().filter(|f| f.checkpoint == k) else {
        return Err(fail("fix_design.not_working", &[("k", k)]));
    };
    if f.design_step != "work" {
        return Err(fail("fix_design.not_working", &[("k", k)]));
    }
    if !["built", "blocked"].contains(&result) {
        return Err(fail(
            "fix_design.result",
            &[("k", k), ("given", &format!("`{result}`"))],
        ));
    }
    if p.policy.roles.tokens {
        let key = run::check_token(p, k, ROLE, token)?;
        if result == "blocked" {
            run::spend_token(p, &key)?;
            events::append(
                p,
                "unit.role-report",
                json!({"unit": k, "result": "blocked", "role": ROLE, "note": note, "cost": cost_v}),
            )?;
            return Ok(json!({"checkpoint": k, "phase": "fix", "result": "blocked"}));
        }
    } else if result == "blocked" {
        events::append(
            p,
            "unit.role-report",
            json!({"unit": k, "result": "blocked", "role": ROLE, "note": note, "cost": cost_v}),
        )?;
        return Ok(json!({"checkpoint": k, "phase": "fix", "result": "blocked"}));
    }
    let given = word.unwrap_or("").trim().to_string();
    if given != "go" && given != "ask" {
        let shown = if given.is_empty() {
            t("fix_design.word.none", &[])
        } else {
            format!("`{given}`")
        };
        return Err(fail("fix_design.word", &[("k", k), ("given", &shown)]));
    }
    if given == "ask" && why.trim().is_empty() {
        return Err(fail("fix_design.why", &[("k", k)]));
    }
    let list = items.map(items_of).unwrap_or_default();
    let marked_ids: Vec<String> = list
        .iter()
        .filter(|i| is_marked(i))
        .map(|i| s(i, "id").to_string())
        .collect();
    if given == "go" && !marked_ids.is_empty() {
        return Err(fail(
            "fix_design.marked_go",
            &[("k", k), ("ids", &marked_ids.join(", "))],
        ));
    }
    // Every finding and every failed check the fix was opened for is named.
    let mut expected: Vec<String> = Vec::new();
    if f.origin_ids.len() == f.origin_findings.len() {
        // A finding the human decided while the fix was open left the fix: it needs no item (R-57, D-27).
        expected.extend(
            f.origin_ids
                .iter()
                .map(|(r, i)| format!("r{r}.{i}"))
                .filter(|id| !f.decided.iter().any(|d| d["id"] == json!(id))),
        );
    }
    for x in &f.origin_failed {
        let c = s(x, "check");
        if !c.is_empty() {
            expected.push(c.to_string());
        }
    }
    if !f.design_words.is_empty() && has_commits(p, &f) {
        expected.push("commits".to_string());
    }
    for id in &expected {
        let named = list.iter().any(|i| s(i, "id") == id);
        if !named {
            let stem = if id == "commits" {
                "fix_design.kept"
            } else {
                "fix_design.items"
            };
            return Err(fail(stem, &[("k", k), ("id", id)]));
        }
    }
    let pl = plan::load(p)?;
    let lv = live(p, &pl, &st, &f);
    for it in &list {
        let id = s(it, "id");
        let bad = |why: &str| {
            fail(
                "fix_design.item_bad",
                &[("k", k), ("id", id), ("why", &t(why, &[]))],
            )
        };
        if id.is_empty() {
            return Err(bad("fix_design.item_bad.no_id"));
        }
        if is_marked(it) {
            if records_of(it).is_empty() {
                return Err(bad("fix_design.item_bad.no_record"));
            }
            continue;
        }
        if s(it, "what").trim().is_empty() {
            return Err(bad("fix_design.item_bad.no_what"));
        }
        let files: Vec<&str> = it["where"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str())
            .collect();
        if files.is_empty() {
            return Err(bad("fix_design.item_bad.no_where"));
        }
        for file in files {
            let safe = !file.starts_with('/') && !file.split('/').any(|x| x == "..");
            if !safe || !within(&lv, file, 'A') {
                return Err(fail(
                    "fix_design.outside",
                    &[("k", k), ("id", id), ("file", file)],
                ));
            }
        }
    }
    if p.policy.roles.tokens {
        run::spend_token(p, &format!("{k}:{ROLE}"))?;
    }
    let marked = marked_of(&list);
    events::append_many(
        p,
        vec![
            (
                "unit.role-report".to_string(),
                json!({"unit": k, "result": "built", "role": ROLE, "note": note, "cost": cost_v}),
            ),
            (
                "checkpoint.fix.design".to_string(),
                json!({"checkpoint": k, "word": given, "why": why.trim(), "items": list,
                       "marked": marked, "cost": cost_v}),
            ),
        ],
    )?;
    super::write_overlay(p)?;
    p.write_guard()?;
    Ok(json!({"checkpoint": k, "phase": "fix", "design": given,
              "message": t("fix_design.done.line", &[("k", k), ("word", &given)])}))
}

/// `bf checkpoint fix <K> --design-yes|--design-redo --quote "..."`: the human's words on the design (D-30).
/// A yes approves the design only. Words that turn it down or change it send it back to the fix designer.
pub fn decide(p: &Project, k: &str, quote: &str, yes: bool) -> R<Value> {
    let _lock = crate::lock::engine(
        p,
        &strings::t("sweep_core.ckfix_design.decide.1", &[("k", k)]),
    )?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let no = |key: &str| {
        fail(
            "fix_design.decide",
            &[("k", k), ("why", &t(key, &[("k", k)]))],
        )
    };
    let Some(f) = st.ck_fix.clone().filter(|f| f.checkpoint == k) else {
        return Err(no("fix_design.decide.why.nofix"));
    };
    if f.design.is_null() {
        return Err(no("fix_design.decide.why.nodesign"));
    }
    if yes {
        if f.design_step != "ask" {
            return Err(no("fix_design.decide.why.noask"));
        }
    } else if f.design_step == "work" || !matches!(f.phase.as_str(), "fix" | "review" | "scope") {
        return Err(no("fix_design.decide.why.phase"));
    }
    let (turn, _) = crate::decisions::decide_turn(
        p,
        &st,
        f.design_seq,
        if yes { Decide::Approve } else { Decide::Reject },
        Kind::Fix,
        quote,
    )?;
    let data = json!({"checkpoint": k, "turn": turn, "quote": quote.trim()});
    let mut items = vec![(
        if yes {
            "checkpoint.fix.design.approve"
        } else {
            "checkpoint.fix.design.redo"
        }
        .to_string(),
        data,
    )];
    // A human finding that joined outside the design still needs the builder: the yes approves the design only.
    let closes = yes && all_marked(&f) && f.outside_design.is_empty();
    if closes {
        let pl = plan::load(p)?;
        let (kind, mut d) = super::empty_done(p, &pl, &f)?;
        d["design_marked"] = json!(true);
        items.push((kind, d));
    }
    events::append_many(p, items)?;
    super::write_overlay(p)?;
    p.write_guard()?;
    let line = if closes {
        t("fix_design.closed.line", &[("k", k)])
    } else if yes {
        t("fix_design.yes.line", &[("k", k)])
    } else {
        t("fix_design.redo.line", &[("k", k)])
    };
    Ok(json!({"checkpoint": k, "message": line, "closed": closes, "approved": yes}))
}

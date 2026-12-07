//! The run page, with the amendment sections it shows.

use super::shared::*;
use crate::events::{self, State};
use crate::evidence;
use crate::plan::{self, Plan};
use crate::refusal::R;
use crate::run;
use crate::store::{s, str_list, Project};
use serde_json::{json, Value};
use std::collections::HashMap;

/// The repairs the judge approved, and each `ask` and failed judge with its reasons, withdrawn ones
/// included, until the human marks it seen (F-213, H-25).
pub(crate) fn judged_section(st: &State) -> Value {
    let mut rows: Vec<Value> = Vec::new();
    for a in st.amends.iter().filter(|a| !a.seen) {
        let verdict = a
            .verdict
            .as_ref()
            .and_then(|v| v["verdict"].as_str())
            .unwrap_or("");
        let approved = a.judged && st.judged_unseen.contains(&a.id);
        let asked = verdict == "ask";
        if !(approved || asked || a.failed.is_some()) {
            continue;
        }
        let state = if a.status == "withdrawn" {
            crate::strings::t("pages.k2.judged.withdrawn", &[])
        } else {
            crate::strings::t("pages.k2.judged.open", &[("status", &a.status)])
        };
        let reasons = match a.verdict.as_ref().map(|v| &v["reasons"]) {
            Some(Value::String(x)) => x.clone(),
            Some(Value::Array(x)) => x
                .iter()
                .filter_map(|y| y.as_str())
                .collect::<Vec<_>>()
                .join("; "),
            _ => String::new(),
        };
        let title = if let Some(f) = &a.failed {
            crate::strings::t(
                "pages.k2.judged.failed",
                &[("id", &a.id), ("reason", s(f, "reason")), ("state", &state)],
            )
        } else if asked {
            crate::strings::t("pages.k2.judged.ask", &[("id", &a.id), ("state", &state)])
        } else {
            crate::strings::t(
                "pages.k2.judged.approved",
                &[("id", &a.id), ("state", &state)],
            )
        };
        let mut body = Vec::new();
        if !reasons.is_empty() {
            body.push(text(&crate::strings::t(
                "pages.k2.judged.reasons",
                &[("reasons", &reasons)],
            )));
        }
        let title = if st.judged_absent.contains(&a.id) {
            format!(
                "{title} ({})",
                crate::strings::t("absent_briefs.view.judged_mark", &[])
            )
        } else {
            title
        };
        rows.push(json!({"id": a.id, "title": title, "needs_you": true, "body": body}));
    }
    json!({"id": "judged-repairs", "title": crate::strings::t("pages.k2.judged.title", &[]),
        "hint": crate::strings::t("pages.k2.judged.hint", &[]), "open": !rows.is_empty(), "blocks": [], "rows": rows})
}

/// A unit's files and tests, shown beside each other on the amendment page (R-62).
pub(crate) fn unit_files_tests(pl: &Plan, u: &Value, becomes_new: bool) -> Vec<Value> {
    vec![
        text(&crate::strings::t(
            "pages.k2.unit.files",
            &[("files", &str_list(u, "files").join(", "))],
        )),
        text(&unit_tests_line_for(pl, u, becomes_new)),
    ]
}

/// Whether the amendment's narrowing adds this unit or changes its `files`, `text` or `delivers`, the
/// rule by which an approval makes a unit new (R-62).
pub(crate) fn amendment_makes_new(a: &crate::events::Amend, id: &str) -> bool {
    a.changes.iter().any(|c| {
        let rec = &c["record"];
        s(rec, "kind") == "unit"
            && s(rec, "id") == id
            && match c["how"].as_str() {
                Some("new") => true,
                Some("changed") => ["files", "text", "delivers"]
                    .iter()
                    .any(|f| rec.get(*f) != c["was"].get(*f)),
                _ => false,
            }
    })
}

pub(crate) fn build(p: &Project, st: &State) -> R<Value> {
    let pl = plan::load(p)?;
    let rc = evidence::load_receipts(p)?;
    let states = run::unit_states(p, &pl, st, &rc);
    let map: HashMap<String, String> = states
        .iter()
        .map(|(a, b, _)| (a.clone(), b.clone()))
        .collect();
    let mut rows = Vec::new();
    for (id, state, why) in &states {
        let u = pl.unit(id).unwrap();
        let mut body = vec![text(&format!(
            "State: {state}.{}",
            why.as_ref()
                .map(|w| format!(" Waiting: {w}."))
                .unwrap_or_default()
        ))];
        if let Some(us) = st.units.get(id) {
            body.push(text(&format!(
                "Review rounds: {}. Spent: {:.2}.",
                us.rounds, us.cost
            )));
            for n in &us.notes {
                body.push(text(n));
            }
            body.extend(round_lines(&us.review_rounds));
        }
        let fx = crate::ckfix::fixes_of_unit(st, id);
        if !fx.is_empty() {
            body.push(text(&format!(
                "Checkpoint fixes attributed: {}.",
                fx.join(", ")
            )));
        }
        if let Some(l) = grants_line(st, id) {
            body.push(text(&l));
        }
        for a in st
            .accepted
            .iter()
            .filter(|a| a.scope == "unit" && a.subject == *id && a.by == crate::judge::findings::BY)
        {
            body.push(text(&crate::strings::t(
                "judge_findings_flow.view.unit_line",
                &[
                    ("level", &a.level),
                    ("finding", &a.id),
                    ("reason", &a.quote),
                ],
            )));
        }
        for c in pl.unit_checks(id) {
            if let Some(r) = rc.iter().rfind(|r| r.check() == s(c, "id") && r.is_run()) {
                body.push(evidence_row(r));
            }
        }
        rows.push(json!({"id": id, "title": s(u, "title"), "needs_you": matches!(state.as_str(), "blocked" | "parked"),
            "handled": {"tone": tone_of_state(state), "text": state}, "body": body}));
    }
    let log = events::load_log(p)?;
    let recent: Vec<Value> = log.events.iter().rev().take(15).map(|e| {
        let (short, cut) = crate::amend::shorten_event(e);
        let line = crate::amend::event_line(&strip_event(&short), cut);
        json!({"id": format!("E-{}", e["seq"]), "title": format!("{} {}", s(e, "at"), s(e, "kind")), "body": [{"type": "code", "text": line}]})
    }).collect();
    let run = st.active_run();
    let mut blocks = vec![wave_block(&pl, &map)];
    if p.policy.budget.cap > 0.0 {
        blocks.push(json!({"type": "meter", "label": "Budget", "value": st.cost, "max": p.policy.budget.cap, "unit": p.policy.budget.unit}));
    }
    let landed = map.values().filter(|x| x.as_str() == "landed").count();
    let mut v = base(
        p,
        "run",
        run.map(|r| r.id.as_str()).unwrap_or("no-run"),
        vec!["All pages".into(), p.config.project.clone(), "Run".into()],
        (
            &match run {
                Some(r) => format!(
                    "{} · {}{}",
                    r.id,
                    if r.test_mode { "test run" } else { "real run" },
                    ""
                ),
                None => "No active run".into(),
            },
            if run.is_some() { "info" } else { "wait" },
        ),
        "Run",
        "Where each unit is, and what happened last.",
        vec![
            fact("Landed", format!("{landed} of {}", pl.units.len()), "units"),
            fact("Events", st.event_count, "in the log"),
            fact("Spent", format!("{:.2}", st.cost), &p.policy.budget.unit),
        ],
    );
    let check_rows = |off: &std::collections::BTreeMap<String, String>| -> Vec<Value> {
        crate::checks::all().iter().map(|c| {
            let why = off.get(c.name);
            let on = c.required && why.is_none();
            json!({"id": c.name, "title": c.name,
                "handled": {"tone": if on { "ok" } else { "open" }, "text": if on { "required" } else { "off" }},
                "body": [text(&format!("Family: {}. Stage: {}. Proof: {}.{}", c.family.name(), c.stage.name(), c.proof.name(),
                    why.map(|r| format!(" Switched off: {r}")).unwrap_or_default()))]})
        }).collect()
    };
    let mut secs = vec![
        json!({"id": "units", "title": "Units", "hint": "State of each", "open": true, "blocks": blocks, "rows": rows}),
        crate::scope::section(st, &pl, None),
        json!({"id": "checks-default", "title": "Checks: project default", "hint": "Each switched-off check shows its reason", "open": false, "blocks": [], "rows": check_rows(&st.checks_default)}),
    ];
    if let Some(r) = run {
        secs.push(json!({"id": "checks-run", "title": format!("Checks: {}", r.id), "hint": "The choice in force for this run", "open": false, "blocks": [], "rows": check_rows(&r.checks_off)}));
    }
    if st.absent.on {
        let list = st
            .absent
            .returning
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let list = if list.is_empty() {
            crate::strings::t("absent_briefs.status.none", &[])
        } else {
            list
        };
        secs.push(json!({"id": "human-absent", "title": crate::strings::t("absent_briefs.view.row_title", &[]),
            "hint": crate::strings::t("absent_briefs.view.hint", &[]), "open": true, "blocks": [],
            "rows": [{"id": "human-absent-flag", "title": crate::strings::t("absent_briefs.view.row_title", &[]), "needs_you": false,
                "body": [text(&crate::strings::t("absent_briefs.view.row_body",
                    &[("since", &st.absent.since), ("session", &st.absent.session), ("sessions", &list)]))]}]}));
    }
    secs.push(judged_section(st));
    secs.push(super::checkpoint::judged_findings_section(st));
    secs.push(policy_section(p));
    v["policy"] = run::work_policy(p);
    let made = crate::gates::made_by(p)?;
    let amends = crate::gates::amendments_json(st);
    if !amends.is_empty() {
        secs.push(json!({"id": "amendments", "title": "Amendments", "hint": "Open, approved or withdrawn", "open": true, "blocks": [],
            "rows": amends.iter().map(|a| json!({"id": a["id"], "title": match a["title"].as_str().filter(|t| !t.is_empty()) { Some(t) => t.to_string(), None => a["ids"].as_array().map(|x| x.iter().filter_map(|i| i.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default() },
                "handled": {"tone": match a["status"].as_str() { Some("approved") => "ok", Some("withdrawn") => "accepted", _ => "open" },
                    "text": if a["repair"] == true { format!("{}, plan repair", a["status"].as_str().unwrap_or("")) } else { a["status"].as_str().unwrap_or("").to_string() }},
                "body": if a["withdrawn_why"].as_str().unwrap_or("").is_empty() { vec![] } else { vec![text(a["withdrawn_why"].as_str().unwrap_or(""))] }})).collect::<Vec<_>>()}));
    }
    // The amendment page: for each amendment that is not withdrawn, the four stages as sections,
    // each with its records or its not affected sentence.
    let pl_now = plan::load(p)?;
    let mut reviews = serde_json::Map::new();
    for a in st.amends.iter().filter(|a| a.status != "withdrawn") {
        let repair = crate::amend::is_repair(a);
        if !repair {
            reviews.insert(
                a.id.clone(),
                crate::checks::review::page_section(p, st, &a.id)?,
            );
        }
        // What its checkpoint operations would leave: a renamed checkpoint shows under its old number,
        // marked as moved, so the human's read mark follows it.
        let edit = if a.ops.is_empty() {
            None
        } else {
            crate::amend::edit_of(p, st, &a.ops).ok()
        };
        for c in crate::amend::coverage(p, a)? {
            let mut rows: Vec<Value> = if let Some(d) = &c.sentence {
                vec![json!({"id": s(d, "id"), "title": s(d, "title"),
                    "handled": {"tone": "accepted", "text": "not affected"},
                    "body": [text(if s(d, "text").is_empty() { s(d, "chosen") } else { s(d, "text") })]})]
            } else {
                c.records.iter().map(|r| design_row(r, None)).collect()
            };
            if c.sentence.is_none() {
                for (row, rec) in rows.iter_mut().zip(c.records.iter()) {
                    if s(rec, "kind") == "unit" {
                        if let Some(b) = row["body"].as_array_mut() {
                            b.extend(unit_files_tests(
                                &pl_now,
                                rec,
                                amendment_makes_new(a, s(rec, "id")),
                            ));
                        }
                    }
                }
            }
            mark_made(&mut rows, &made);
            {
                let live = crate::gates::snapshot(p, c.stage, None).unwrap_or(Value::Null);
                let revs = super::shared::gate_revisions_with(st, c.stage, None, None, Some(&live));
                super::shared::attach_changes(&mut rows, &revs);
            }
            if let (true, "plan") = (edit.is_some(), c.stage) {
                if let Some(e) = &edit {
                    let touched = e.touched();
                    rows.retain(|r| !touched.iter().any(|t| *t == r["id"]));
                    for (id, rec, how) in crate::amend::plan_rows(e) {
                        let mut r = design_row(&rec, None);
                        r["id"] = json!(id);
                        r["handled"] = json!({"tone": "accepted", "text": how});
                        rows.push(r);
                    }
                }
            }
            let tail = if c.covered() || repair {
                ""
            } else {
                " (neither records nor a not affected sentence yet)"
            };
            let mark = if repair { " (plan repair)" } else { "" };
            secs.push(json!({"id": format!("{}-{}", a.id, c.stage),
                "title": format!("{}: {}{}{}", a.id, c.stage, mark, tail),
                "hint": "Its records, or the sentence that says it is not affected",
                "open": true, "blocks": [], "rows": rows}));
        }
        // Everything the narrowing recorded as differing from the approved content, kept records
        // included: the list the fingerprint covers, read from the narrowing, not recomputed.
        if !a.changes.is_empty() {
            let rows: Vec<Value> = a
                .changes
                .iter()
                .map(|c| {
                    let mut r = change_row(c);
                    if s(&c["record"], "kind") == "unit"
                        && str_list(&c["record"], "files") != str_list(&c["was"], "files")
                    {
                        if let Some(b) = r["body"].as_array_mut() {
                            b.extend(unit_files_tests(
                                &pl_now,
                                &c["record"],
                                amendment_makes_new(a, s(&c["record"], "id")),
                            ));
                        }
                    }
                    r
                })
                .collect();
            secs.push(json!({"id": format!("{}-changes", a.id),
                "title": format!("{}: everything that differs from the approved content", a.id),
                "hint": "What the narrowing recorded; approval binds exactly this",
                "open": true, "blocks": [], "rows": rows}));
        }
    }
    secs.push(json!({"id": "events", "title": "Recent events", "hint": "Newest first", "open": false, "blocks": [], "rows": recent}));
    v["amendment_reviews"] = Value::Object(reviews);
    v["sections"] = json!(secs);
    Ok(v)
}

/// One value as a line: a string as it is, a list of strings joined, anything else as compact JSON.
pub(crate) fn field_text(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Array(a) if a.iter().all(|i| i.is_string()) => format!(
            "[{}]",
            a.iter()
                .filter_map(|i| i.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        other => other.to_string(),
    }
}

/// Every field that differs between the approved content and the content now, as lines: the field,
/// then the old value, then the new one. A field on one side only shows as added or removed. Walks
/// the records, so it covers every kind and every field.
pub(crate) fn diff_lines(was: &Value, now: &Value) -> Vec<String> {
    let empty = serde_json::Map::new();
    let (w, n) = (
        was.as_object().unwrap_or(&empty),
        now.as_object().unwrap_or(&empty),
    );
    let mut keys: Vec<&String> = w.keys().chain(n.keys()).collect();
    keys.sort();
    keys.dedup();
    let mut out = Vec::new();
    for k in keys {
        match (w.get(k), n.get(k)) {
            (Some(a), Some(b)) if a == b => {}
            (Some(a), Some(b)) => {
                out.push(format!("{k}: was {}, now {}", field_text(a), field_text(b)))
            }
            (None, Some(b)) => out.push(format!("{k}: added {}", field_text(b))),
            (Some(a), None) => out.push(format!("{k}: removed {}", field_text(a))),
            (None, None) => {}
        }
    }
    out
}

/// One row of the list a narrowing stored: the record as it was approved and as it is, with every
/// field that differs, marked as changed, new or removed.
pub(crate) fn change_row(c: &Value) -> Value {
    let (rec, was) = (&c["record"], &c["was"]);
    let how = c["how"].as_str().unwrap_or("changed");
    let title = if s(rec, "title").is_empty() {
        s(was, "title")
    } else {
        s(rec, "title")
    };
    let body: Vec<Value> = diff_lines(was, rec).iter().map(|l| text(l)).collect();
    json!({"id": c["id"], "title": title, "body": body,
        "handled": {"tone": if c["kept"] == true { "open" } else { "accepted" }, "text": how}})
}

pub(crate) fn strip_event(e: &Value) -> Value {
    let mut m = e.clone();
    if let Some(o) = m.as_object_mut() {
        for k in ["prev", "h", "text", "snapshot", "impact"] {
            o.remove(k);
        }
    }
    m
}

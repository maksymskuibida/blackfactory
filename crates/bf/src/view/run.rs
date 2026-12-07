//! The run page, with the amendment sections it shows.

use super::gate::record_toml;
use super::intent;
use super::shared::*;
use crate::events::{self, State};
use crate::evidence;
use crate::plan::{self, Plan};
use crate::refusal::R;
use crate::run;
use crate::schema;
use crate::store::{s, str_list, Project};
use crate::strings;
use crate::waits::Kind;
use serde_json::{json, Value};
use std::collections::HashMap;

/// The steps the engine asks of the human in this intent now, the same list the index page and
/// `bf status` read.
fn intent_waits(p: &Project) -> Vec<crate::waits::Entry> {
    crate::waits::intent_entries(p, None).unwrap_or_default()
}

/// The body of an amendment's row: why it was withdrawn, and the findings it answers (R-38).
fn amendment_body(a: &Value) -> Vec<Value> {
    let mut body = Vec::new();
    if let Some(why) = a["withdrawn_why"].as_str().filter(|w| !w.is_empty()) {
        body.push(text(why));
    }
    let answers: Vec<&str> = a["answers"]
        .as_array()
        .map(|x| x.iter().filter_map(|i| i.as_str()).collect())
        .unwrap_or_default();
    if !answers.is_empty() {
        body.push(text(&crate::strings::t(
            "findings_message.page.answers",
            &[("ids", &answers.join(", "))],
        )));
    }
    body
}

/// The same, with what a withdrawn amendment put back and had created (R-44).
fn amendment_body_with(a: &Value, events: &[Value]) -> Vec<Value> {
    let mut b = amendment_body(a);
    if a["status"] == "withdrawn" {
        b.extend(intent::withdrawn_lines(
            events,
            a["id"].as_str().unwrap_or(""),
        ));
    }
    b
}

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
        let mut body = vec![text(&strings::t(
            "sweep_core.view.run_view.1",
            &[
                ("state", &state.to_string()),
                (
                    "v2",
                    &(why
                        .as_ref()
                        .map(|w| strings::t("sweep_core.view.run_view.2", &[("w", &w.to_string())]))
                        .unwrap_or_default())
                    .to_string(),
                ),
            ],
        ))];
        if let Some(us) = st.units.get(id) {
            body.push(text(&strings::t(
                "sweep_core.view.run_view.3",
                &[
                    ("rounds", &us.rounds.to_string()),
                    ("cost", &format!("{:.2}", us.cost)),
                ],
            )));
            for n in &us.notes {
                body.push(text(n));
            }
            body.extend(round_lines(&us.review_rounds));
        }
        let fx = crate::ckfix::fixes_of_unit(st, id);
        if !fx.is_empty() {
            body.push(text(&strings::t(
                "sweep_core.view.run_view.4",
                &[("v1", &fx.join(", ").to_string())],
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
        let waits_here = matches!(state.as_str(), "blocked" | "parked");
        let mut tags = Vec::new();
        if waits_here {
            // The tag of its kind and its step, from the keys of the lists of what waits (S-9).
            tags.push(
                json!({"text": crate::strings::t("page.waits.kind.unit", &[]), "tone": "wait"}),
            );
            body.push(text(&crate::waits::sentence(
                crate::waits::Kind::Unit,
                state,
                id,
                "",
                &json!({"unit": id, "state": state}),
            )));
        }
        // A unit whose report is being taken carries its tag and no new step (R-34).
        if crate::lock::taking_open(p, id).is_some() {
            tags.push(
                json!({"text": crate::strings::t("page.run.unit.report_taken", &[]), "tone": "info"}),
            );
        }
        rows.push(
            json!({"id": id, "title": s(u, "title"), "needs_you": waits_here, "tags": tags,
            "handled": {"tone": tone_of_state(state), "text": state}, "body": body}),
        );
    }
    // The rows that wait for the human on a unit or a wave: a worker's question, a parked sync and a
    // check marked failed or unreachable, each with its tag and its step, the thing an entry of the lists
    // of what waits leads to (S-9, D-32).
    for e in intent_waits(p).iter().filter(|e| {
        matches!(
            e.kind,
            Kind::WorkerQuestion | Kind::SyncParked | Kind::Check
        )
    }) {
        rows.push(intent::entry_row(st, e));
    }
    // The main branch holds work the intent lacks: one information row that is no step (R-13).
    for m in crate::run::main_ahead(p, st, &pl) {
        rows.push(json!({"id": format!("main-ahead-{}", s(&m, "repo")), "needs_you": false,
            "title": crate::strings::t("page.run.main_ahead", &[("repo", s(&m, "repo")), ("command", s(&m, "command"))]),
            "body": []}));
    }
    let log = events::load_log(p)?;
    let recent: Vec<Value> = log.events.iter().rev().take(15).map(|e| {
        let (short, cut) = crate::amend::shorten_event(e);
        let mut line = crate::amend::event_line(&strip_event(&short), cut);
        // No event row holds more than 2,000 bytes (R-52).
        if line.len() > crate::amend::EVENT_LINE_MAX {
            let mut at = crate::amend::EVENT_LINE_MAX;
            while !line.is_char_boundary(at) {
                at -= 1;
            }
            line.truncate(at);
        }
        json!({"id": format!("E-{}", e["seq"]), "title": format!("{} {}", s(e, "at"), s(e, "kind")), "body": [{"type": "code", "text": line}]})
    }).collect();
    let run = st.active_run();
    let blocks = vec![wave_block(&pl, &map)];
    let cost = intent::cost_section(p, st);
    let landed = map.values().filter(|x| x.as_str() == "landed").count();
    let mut v = base(
        p,
        "run",
        run.map(|r| r.id.as_str()).unwrap_or("no-run"),
        vec![],
        (
            &match run {
                Some(r) => crate::strings::t(
                    if r.test_mode {
                        "page.run.status.test"
                    } else {
                        "page.run.status.real"
                    },
                    &[("run", &r.id)],
                ),
                None => crate::strings::t("page.index.state.run_none", &[]),
            },
            if run.is_some() { "info" } else { "wait" },
        ),
        &crate::strings::t("page.run.title", &[]),
        &crate::strings::t("page.run.lede", &[]),
        vec![
            fact(
                &crate::strings::t("page.run.fact.landed", &[]),
                crate::strings::t(
                    "page.fact.of",
                    &[
                        ("n", &landed.to_string()),
                        ("m", &pl.units.len().to_string()),
                    ],
                ),
                &crate::strings::t("page.run.fact.landed_sub", &[]),
            ),
            fact(
                &crate::strings::t("page.run.fact.events", &[]),
                st.event_count,
                &crate::strings::t("page.run.fact.events_sub", &[]),
            ),
            fact(
                &crate::strings::t("page.run.fact.cost", &[]),
                format!("{:.2}", st.cost),
                &p.policy.budget.unit,
            ),
        ],
    );
    let check_rows = |off: &std::collections::BTreeMap<String, String>| -> Vec<Value> {
        crate::checks::all().iter().map(|c| {
            let why = off.get(c.name);
            let on = c.required && why.is_none();
            json!({"id": c.name, "title": c.name,
                "handled": {"tone": if on { "ok" } else { "open" }, "text": if on { "required" } else { "off" }},
                "body": [text(&strings::t("sweep_core.view.run_view.11", &[("name", c.family.name()), ("name_2", c.stage.name()), ("name_3", c.proof.name()), ("v4", &(why.map(|r| strings::t("sweep_core.view.run_view.5", &[("r", &r.to_string())])).unwrap_or_default()).to_string())]))]})
        }).collect()
    };
    let mut secs = vec![
        json!({"id": "units", "title": crate::strings::t("page.run.units.title", &[]), "hint": crate::strings::t("page.run.units.hint", &[]), "open": true, "blocks": blocks, "rows": rows}),
        cost,
        crate::scope::section(st, &pl, None),
        json!({"id": "checks-default", "title": crate::strings::t("page.run.checks_default.title", &[]), "hint": crate::strings::t("page.run.checks_default.hint", &[]), "open": false, "blocks": [], "rows": check_rows(&st.checks_default)}),
    ];
    if let Some(r) = run {
        secs.push(json!({"id": "checks-run", "title": crate::strings::t("page.run.checks_run.title", &[("run", &r.id)]), "hint": crate::strings::t("page.run.checks_run.hint", &[]), "open": false, "blocks": [], "rows": check_rows(&r.checks_off)}));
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
        secs.push(json!({"id": "amendments", "title": crate::strings::t("page.amend.title", &[]), "hint": crate::strings::t("page.amend.hint", &[]), "open": true, "blocks": [],
            "rows": amends.iter().map(|a| json!({"id": a["id"], "title": match a["title"].as_str().filter(|t| !t.is_empty()) { Some(t) => t.to_string(), None => a["ids"].as_array().map(|x| x.iter().filter_map(|i| i.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default() },
                "handled": {"tone": match a["status"].as_str() { Some("approved") => "ok", Some("withdrawn") => "accepted", _ => "open" },
                    "text": if a["repair"] == true { strings::t("sweep_core.view.run_view.6", &[("v1", a["status"].as_str().unwrap_or(""))]) } else { a["status"].as_str().unwrap_or("").to_string() }},
                "tags": intent::amend_tags(a["status"].as_str().unwrap_or("")),
                "needs_you": matches!(a["status"].as_str(), Some("open") | Some("narrowed")) && a["repair"] != true,
                "body": amendment_body_with(a, &log.events)})).collect::<Vec<_>>()}));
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
        if let Some(sec) = intent::answers_section(p, a) {
            secs.push(sec);
        }
        for c in crate::amend::coverage(p, a)? {
            let mut rows: Vec<Value> = if let Some(d) = &c.sentence {
                vec![json!({"id": s(d, "id"), "title": s(d, "title"),
                    "handled": {"tone": "accepted", "text": &strings::t("sweep_core.view.run_view.7", &[])},
                    "body": [text(if s(d, "text").is_empty() { s(d, "chosen") } else { s(d, "text") })]})]
            } else {
                c.records
                    .iter()
                    .map(|r| {
                        let mut row = design_row(r, None);
                        crate::intent_links::decorate_row(p, &mut row, r);
                        row
                    })
                    .collect()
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
            // A record that did not exist before the amendment is drawn as new, with every field in its
            // body (R-43). An id it names with no record yet is one row with the problem tag.
            if c.sentence.is_none() {
                for (row, rec) in rows.iter_mut().zip(c.records.iter()) {
                    if a.changes
                        .iter()
                        .any(|ch| s(ch, "id") == s(rec, "id") && s(ch, "how") == "new")
                    {
                        row["round"] = json!("new");
                        row["round_note"] = json!(crate::strings::t("page.round.new", &[]));
                        if let Some(b) = row["body"].as_array_mut() {
                            b.push(json!({"type": "code", "text": record_toml(rec)}));
                        }
                    }
                }
            }
            for m in intent::missing_rows(p, a) {
                let stage = schema::kind_of_id(s(&m, "id"))
                    .and_then(|k| crate::gates::stage_of_kind(k.name));
                if stage == Some(c.stage) {
                    rows.push(m);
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
                String::new()
            } else {
                strings::t("sweep_core.view.run_view.8", &[])
            };
            let mark = if repair {
                strings::t("sweep_core.view.run_view.9", &[])
            } else {
                String::new()
            };

            secs.push(json!({"id": format!("{}-{}", a.id, c.stage),
                "title": format!("{}: {}{}{}", a.id, c.stage, mark, tail),
                "hint": &strings::t("sweep_core.view.run_view.10", &[]),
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
                "title": format!("{}: {}", a.id, crate::strings::t("page.amend.changes.title", &[])),
                "hint": crate::strings::t("page.amend.changes.hint", &[]),
                "open": true, "blocks": [], "rows": rows}));
        }
    }
    // The records of other intents that link to what an amendment changes, named before the human
    // approves it (R-28, J-10).
    for a in st.amends.iter().filter(|a| a.status != "withdrawn") {
        let mut set: Vec<String> = a.ids.clone();
        set.extend(a.touched.iter().cloned());
        let Some(linking) = crate::intent_links::linked_records(p, &set) else {
            secs.push(json!({"id": format!("{}-linked", a.id),
                "title": crate::strings::t("cli.links.page.title", &[("amend", &a.id)]),
                "hint": crate::strings::t("cli.links.impact.unreadable", &[]),
                "open": true, "blocks": [], "rows": []}));
            continue;
        };
        if linking.is_empty() {
            continue;
        }
        if let Some(sec) = intent::impact_section(a, &linking) {
            secs.push(sec);
        }
    }
    let mut recent = recent;
    recent.push(json!({"id": "events-whole-note", "needs_you": false, "title": crate::strings::t("page.run.events.whole_note", &[]), "body": []}));
    secs.push(json!({"id": "events", "title": crate::strings::t("page.run.events.title", &[]), "hint": crate::strings::t("page.run.events.hint", &[]), "open": false, "blocks": [], "rows": recent}));
    if st.runs.is_empty() {
        // An intent in design with no run: one line each in the units, cost and events sections, and the page
        // names the open gate or the open questions, never a step to start a run (R-46).
        let line = |id: &str| json!({"id": id, "title": crate::strings::t("page.run.none_yet", &[]), "needs_you": false, "body": []});
        let open_gate = st
            .gates
            .iter()
            .find(|g| g.status == "open")
            .map(|g| g.id.clone());
        let open_questions = p
            .list_records(schema::kind_by_name("question"))
            .map(|q| q.iter().filter(|q| q.get("answer").is_none()).count())
            .unwrap_or(0);
        for sec in secs.iter_mut() {
            match sec["id"].as_str() {
                Some("units") => {
                    let mut rows = vec![line("none-yet")];
                    if let Some(g) = &open_gate {
                        rows.push(json!({"id": "none-gate", "needs_you": false, "body": [],
                            "title": crate::strings::t("page.run.none_gate", &[("gate", g)])}));
                    } else if open_questions > 0 {
                        rows.push(json!({"id": "none-questions", "needs_you": false, "body": [],
                            "title": crate::strings::t("page.run.none_questions", &[("count", &open_questions.to_string())])}));
                    }
                    sec["rows"] = json!(rows);
                }
                Some("cost") => sec["rows"] = json!([line("none-yet")]),
                Some("events") => sec["rows"] = json!([line("none-yet")]),
                _ => {}
            }
        }
    }
    if st.amends.iter().any(|a| a.status != "withdrawn") {
        v["answer"] = json!({"how": "chat", "prompt": crate::strings::t("page.amend.answer", &[])});
    }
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
            (Some(a), Some(b)) => out.push(strings::t(
                "sweep_core.view.diff_lines.1",
                &[
                    ("k", &k.to_string()),
                    ("v2", &field_text(a).to_string()),
                    ("v3", &field_text(b).to_string()),
                ],
            )),
            (None, Some(b)) => out.push(strings::t(
                "sweep_core.view.diff_lines.2",
                &[("k", &k.to_string()), ("v2", &field_text(b).to_string())],
            )),
            (Some(a), None) => out.push(strings::t(
                "sweep_core.view.diff_lines.3",
                &[("k", &k.to_string()), ("v2", &field_text(a).to_string())],
            )),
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

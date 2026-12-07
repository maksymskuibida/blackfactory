//! The data of an intent's pages that the pages of the intent share and the index page of the intent:
//! the heading every page carries (the crumbs and the context strip with the space and the intent), the
//! index with its rows of what waits, its stages' questions and the human's decisions, and the lists a gate
//! page shows under a record (S-2, S-6, D-32, D-62).

use super::index::{page_row, when, Source};
use super::shared::{base, fact, state_map, text, CATALOGUE};
use crate::events::{self, State};
use crate::evidence;
use crate::intents::{self, Registry};
use crate::plan;
use crate::refusal::R;
use crate::schema;
use crate::store::{s, str_list, Project};
use crate::strings::t;
use crate::util;
use crate::waits::{self, Entry, Kind};
use serde_json::{json, Value};
use std::path::PathBuf;

/// The file a page is at: the address it was published at, or the file name the pages follow.
pub fn page_file(st: &State, name: &str) -> String {
    st.pages
        .get(name)
        .map(|(u, _)| u.clone())
        .unwrap_or_else(|| format!("{name}.html"))
}

/// What the registry says about the intent in hand: whether it is archived.
fn is_archived(p: &Project) -> bool {
    Registry::load(p)
        .ok()
        .and_then(|r| r.intent(p.space(), p.intent()).map(|i| i.archived))
        .unwrap_or(false)
}

/// The context strip: the space, the intent and the intent's state (S-2).
fn strip(p: &Project, st: &State) -> Vec<Value> {
    let archived = is_archived(p);
    let derived = intents::derive_from(p, st).ok();
    let (word, merged) = match &derived {
        Some(d) => (d.state.word(), d.merged),
        None => ("design", false),
    };
    let mut out = vec![
        json!({"label": t("page.context.space", &[]), "value": p.space()}),
        json!({"label": t("page.context.intent", &[]), "value": p.intent()}),
    ];
    let (state_key, tone) = if archived {
        ("page.intent.state.archived".to_string(), "info")
    } else {
        (
            format!("page.intent.state.{word}"),
            if word == "complete" { "ok" } else { "info" },
        )
    };
    out.push(
        json!({"label": t("page.context.state", &[]), "value": t(&state_key, &[]), "tone": tone}),
    );
    if merged {
        out.push(json!({"label": t("page.context.merged", &[]), "value": t("page.intent.merged", &[]), "tone": "ok"}));
    }
    out
}

/// Put the heading every page of an intent carries on the page data: the same two names as `space` and
/// `intent` (R-14), the crumbs with a link to each level (D-32) and the context strip.
pub fn decorate(p: &Project, st: &State, kind: &str, v: &mut Value) {
    v["space"] = json!(p.space());
    v["intent"] = json!(p.intent());
    let id = v["id"].as_str().unwrap_or("").to_string();
    let mut crumbs = vec![
        t("page.crumb.workspace", &[]),
        p.space().to_string(),
        p.intent().to_string(),
    ];
    let mut hrefs = vec![
        page_file(st, "workspace"),
        page_file(st, &format!("space-{}", p.space())),
        if kind == "index" {
            String::new()
        } else {
            page_file(st, "index")
        },
    ];
    let own = |name: &str| (t(&format!("page.crumb.{name}"), &[]), page_file(st, name));
    let last: Option<(String, String)> = match kind {
        // The questions page keeps the name of its stage as the last crumb.
        "questions" => {
            let old = v["page"]["crumbs"]
                .as_array()
                .and_then(|c| c.last())
                .and_then(|c| c.as_str())
                .map(String::from);
            Some(match old {
                Some(c) => (c, String::new()),
                None => own(kind),
            })
        }
        "run" | "plan" | "ledger" | "coverage" => {
            let (c, h) = own(kind);
            Some((c, h))
        }
        "gate" => Some((t("page.crumb.gate", &[("gate", &id)]), String::new())),
        "checkpoint" => Some((
            t("page.crumb.checkpoint", &[("id", &id)]),
            page_file(st, &format!("checkpoint-{id}")),
        )),
        _ => None,
    };
    if let Some((c, _)) = last {
        crumbs.push(c);
        hrefs.push(String::new());
    }
    v["page"]["crumbs"] = json!(crumbs);
    v["page"]["crumb_hrefs"] = json!(hrefs
        .iter()
        .map(|h| if h.is_empty() { Value::Null } else { json!(h) })
        .collect::<Vec<_>>());
    v["page"]["context_label"] = json!(t("page.context.label", &[]));
    v["page"]["context"] = json!(strip(p, st));
}

/// The page a step of the human leads to when the entry holds no published address.
fn fallback_link(st: &State, e: &Entry) -> String {
    page_file(st, &fallback_name(e))
}

/// The name of the page a step leads to when the entry holds no published address.
pub(super) fn fallback_name(e: &Entry) -> String {
    match e.kind {
        Kind::Gate => format!("gate-{}", e.thing),
        Kind::Questions => match e.fields["stage"].as_str() {
            Some(sg) => format!("questions-{sg}"),
            None => "questions".to_string(),
        },
        Kind::WorkerQuestion => format!("questions-{}", e.thing),
        Kind::PlanQuestions => "plan".to_string(),
        Kind::FixParked | Kind::ReviewParked | Kind::Findings | Kind::FixDesign => {
            format!("checkpoint-{}", e.thing)
        }
        Kind::Policy | Kind::BudgetCap => format!("space-{}", e.space),
        _ => "run".to_string(),
    }
}

/// One row of the list of what waits: the title, the tag and the link of the entry, from the keys the
/// workspace page uses (S-1, S-2).
pub fn entry_row(st: &State, e: &Entry) -> Value {
    let href = if e.link.is_empty() {
        fallback_link(st, e)
    } else {
        e.link.clone()
    };
    json!({
        "id": format!("{}:{}", e.kind.name(), e.thing),
        "title": e.sentence(),
        "href": href,
        "meta": when(&e.since),
        "needs_you": true,
        "tags": [{"text": t(&e.kind.page_word_key(), &[]), "tone": "wait"}],
        "body": [],
    })
}

fn workspace_events(p: &Project) -> Vec<Value> {
    std::fs::read_to_string(p.workspace_log_path())
        .map(|x| {
            x.lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// The decisions of the intent, newest first, as the audit view lists them (D-41); no decision of another
/// intent is among them (R-8).
fn decisions(p: &Project) -> Vec<Value> {
    use crate::decisions::audit::{rows, Scope};
    let scope = Scope::Intent {
        space: p.space().to_string(),
        intent: p.intent().to_string(),
    };
    let log = events::load_log(p).map(|l| l.events).unwrap_or_default();
    let mut list = rows(&log, &scope);
    list.extend(rows(&workspace_events(p), &scope).into_iter().filter(|r| {
        r["kind"] == "session.switched"
            || r["kind"].as_str().is_some_and(|k| k.starts_with("intent."))
    }));
    list.sort_by(|a, b| b["day"].as_str().cmp(&a["day"].as_str()));
    if p.layout.is_flat() {
        let day = log
            .first()
            .and_then(|e| e["at"].as_str())
            .map(|a| a.chars().take(10).collect::<String>())
            .unwrap_or_default();
        list.push(json!({"kind": "intent.created", "day": day, "ids": [], "quote": "", "message": "", "no_message": true}));
    }
    list
}

pub(super) fn decision_row(i: usize, r: &Value) -> Value {
    let kind = r["kind"].as_str().unwrap_or("");
    let label = {
        let l = t(&format!("page.audit.kind.{kind}"), &[]);
        if l.is_empty() {
            t("page.audit.kind.other", &[("kind", kind)])
        } else {
            l
        }
    };
    let day = r["day"].as_str().unwrap_or("");
    let mut body = Vec::new();
    if r["no_message"] == true {
        body.push(text(&t("page.audit.no_message", &[])));
    } else {
        let ids: Vec<&str> = r["ids"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default();
        if !ids.is_empty() {
            body.push(text(&t("page.audit.ids", &[("ids", &ids.join(", "))])));
        }
        body.push(text(&t(
            "page.audit.quote",
            &[("quote", r["quote"].as_str().unwrap_or(""))],
        )));
        body.push(
            json!({"type": "note", "label": t("page.audit.message.label", &[]),
            "text": r["message"].as_str().unwrap_or("")}),
        );
    }
    json!({"id": format!("decision-{}", r["seq"].as_u64().unwrap_or(i as u64 + 1)),
        "title": label, "meta": day, "href": "index.html", "body": body,
        "tags": [{"text": t("page.audit.day", &[("day", day)]), "tone": "none"}]})
}

/// The stages that have questions, in the order of the stages, with their counts (R-29, D-36).
fn question_rows(p: &Project, st: &State, waiting_out: &mut usize) -> R<Vec<Value>> {
    let all_q = p.list_records(schema::kind_by_name("question"))?;
    let open_q = all_q.iter().filter(|q| q.get("answer").is_none()).count();
    let mut stages: Vec<String> = crate::gates::DESIGN_ORDER
        .iter()
        .map(|x| x.to_string())
        .collect();
    for q in &all_q {
        let sg = s(q, "stage");
        if !sg.is_empty() && !stages.iter().any(|x| x == sg) {
            stages.push(sg.to_string());
        }
    }
    let counts = |sg: &str| -> (usize, usize) {
        let mine: Vec<&Value> = all_q.iter().filter(|q| s(q, "stage") == sg).collect();
        let open = mine.iter().filter(|q| q.get("answer").is_none()).count();
        (open, mine.len() - open)
    };
    let tag = |open: usize| {
        let k = if open > 0 { "open" } else { "answered" };
        json!({"text": t(&format!("page.questions.tag.{k}"), &[]), "tone": if open > 0 { "wait" } else { "ok" }})
    };
    let old_only = st.pages.contains_key("questions")
        && !crate::gates::DESIGN_ORDER
            .iter()
            .any(|sg| st.pages.contains_key(&format!("questions-{sg}")));
    let mut rows = Vec::new();
    if old_only {
        if !all_q.is_empty() {
            let mut r = page_row(
                "questions",
                &t("cli.design.index.row.old", &[]),
                "questions.html",
                &t(
                    "cli.design.index.row.old_counts",
                    &[
                        ("open", &open_q.to_string()),
                        ("total", &all_q.len().to_string()),
                    ],
                ),
                "",
            );
            r["tags"] = json!([tag(open_q)]);
            r["handled"] = json!({"tone": if open_q > 0 { "open" } else { "ok" }, "text": tag(open_q)["text"]});
            rows.push(r);
        }
    } else {
        for sg in &stages {
            let (open, answered) = counts(sg);
            if open + answered == 0 {
                continue;
            }
            let mut r = page_row(
                &format!("questions-{sg}"),
                &t("cli.design.index.row.title", &[("stage", sg)]),
                &format!("questions-{sg}.html"),
                &t(
                    "cli.design.index.row.counts",
                    &[
                        ("open", &open.to_string()),
                        ("answered", &answered.to_string()),
                    ],
                ),
                "",
            );
            r["tags"] = json!([tag(open)]);
            r["handled"] =
                json!({"tone": if open > 0 { "open" } else { "ok" }, "text": tag(open)["text"]});
            rows.push(r);
        }
    }
    *waiting_out = open_q;
    Ok(rows)
}

/// The index page of an intent (S-2): what waits, the other intents that wait, the questions, the state of
/// the intent, the gates so far and the human's decisions.
pub fn index_page(p: &Project, st: &State, sources: &[Source]) -> R<Value> {
    let pl = plan::load(p)?;
    let rc = evidence::load_receipts(p)?;
    let states = state_map(p, &pl, st, &rc);
    let landed = states.values().filter(|x| x.as_str() == "landed").count();
    let archived = is_archived(p);
    let entries = waits::intent_entries(p, None).unwrap_or_default();
    let mut waiting: Vec<Value> = entries.iter().map(|e| entry_row(st, e)).collect();
    let mut open_q = 0usize;
    let questions = question_rows(p, st, &mut open_q)?;
    let now = util::now();
    let run = st.active_run();
    let mut state_rows = vec![
        page_row(
            "run",
            &match run {
                Some(r) => t(
                    "page.index.state.run",
                    &[
                        ("run", &r.id),
                        ("landed", &landed.to_string()),
                        ("total", &pl.units.len().to_string()),
                    ],
                ),
                None => t("page.index.state.run_none", &[]),
            },
            "run.html",
            &when(&st.last_at),
            &t("page.index.state.run_note", &[]),
        ),
        page_row(
            "plan",
            &t(
                "page.index.state.plan",
                &[
                    ("units", &pl.units.len().to_string()),
                    ("waves", &pl.waves().len().to_string()),
                ],
            ),
            "plan.html",
            &when(&st.last_at),
            &t(
                if pl.problems.is_empty() {
                    "page.index.state.plan_ok"
                } else {
                    "page.index.state.plan_problems"
                },
                &[],
            ),
        ),
        page_row(
            "ledger",
            &t("page.index.state.ledger", &[]),
            "ledger.html",
            &when(&st.last_at),
            &t("page.index.state.ledger_note", &[]),
        ),
        page_row(
            "coverage",
            &t("page.index.state.coverage", &[]),
            "coverage.html",
            &when(&st.last_at),
            &t("page.index.state.coverage_note", &[]),
        ),
    ];
    if let Some(q) = st.skipped_words("ui") {
        state_rows.push(page_row(
            "ui-skipped",
            &t("page.index.state.ui_skipped", &[("quote", q)]),
            "run.html",
            &when(&st.last_at),
            &t("page.index.state.ui_skipped_note", &[]),
        ));
    }
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        state_rows.push(page_row(
            kid,
            &t(
                "page.index.state.checkpoint",
                &[("id", kid), ("title", s(k, "title"))],
            ),
            &format!("checkpoint-{kid}.html"),
            &when(&st.last_at),
            &t(
                if st.closed.contains_key(kid) {
                    "page.index.state.checkpoint_closed"
                } else {
                    "page.index.state.checkpoint_open"
                },
                &[],
            ),
        ));
    }
    // Every catalogue page with a row source adds its rows, in the order of the catalogue.
    let mut catalogue_rows = 0usize;
    for page in CATALOGUE {
        for (_, rows) in sources.iter().filter(|(n, _)| *n == page.name) {
            let more = rows(p, st)?;
            catalogue_rows += more.len();
            state_rows.extend(more);
        }
    }
    let history: Vec<Value> = st
        .gates
        .iter()
        .rev()
        .filter(|g| g.status != "open")
        .map(|g| {
            let mut r = page_row(
                &g.id,
                &t(
                    "page.index.gates.row",
                    &[
                        ("kind", &g.kind.replace('-', " ")),
                        ("round", &g.round.to_string()),
                    ],
                ),
                &format!("gate-{}.html", g.id),
                &when(&g.open_at),
                &format!(
                    "{}{}",
                    g.status,
                    if g.simulated {
                        format!(", {}", t("page.index.gates.simulated", &[]))
                    } else {
                        String::new()
                    }
                ),
            );
            r["handled"] = json!({"tone": if g.status == "approved" { "ok" } else { "accepted" }, "text": g.status});
            r
        })
        .collect();
    let decided = decisions(p);
    let empty = st.gates.is_empty()
        && questions.is_empty()
        && run.is_none()
        && catalogue_rows == 0
        && !archived;
    if entries.is_empty() && empty {
        waiting.push(json!({"id": "first-step", "needs_you": false, "href": "index.html", "title": t("page.index.waiting.first_step", &[]), "body": []}));
    }
    let n_pages = if empty {
        0
    } else {
        state_rows.len() + history.len() + questions.len()
    };
    let n_wait = entries.len();
    let (status_text, tone) = if archived {
        (t("page.index.status.archived", &[]), "info")
    } else if n_wait > 0 {
        (
            t("page.index.status.waits", &[("count", &n_wait.to_string())]),
            "wait",
        )
    } else {
        (t("page.index.status.clear", &[]), "ok")
    };
    let mut v = base(
        p,
        "index",
        "index",
        vec![],
        (&status_text, tone),
        &t("page.index.title", &[]),
        &t("page.index.lede", &[]),
        vec![
            fact(&t("page.index.fact.pages", &[]), n_pages, ""),
            fact(&t("page.index.fact.need_you", &[]), n_wait, ""),
            fact(
                &t("page.index.fact.units_landed", &[]),
                t(
                    "page.fact.of",
                    &[
                        ("n", &landed.to_string()),
                        ("m", &pl.units.len().to_string()),
                    ],
                ),
                "",
            ),
        ],
    );
    let mut sections = Vec::new();
    // An archived intent: one line under the header says that it takes no work and how to unarchive it.
    if archived {
        sections.push(json!({"id": "archived", "title": t("page.index.status.archived", &[]), "open": true,
            "rows": [{"id": "archived-note", "needs_you": false, "title": t("page.index.archived.note", &[]), "body": []}]}));
    }
    sections.push(
        json!({"id": "open", "title": t("page.index.waiting.title", &[]),
        "hint": t("page.index.waiting.hint", &[]), "open": true, "rows": waiting}),
    );
    let others = waits::others_waiting(p);
    if others > 0 {
        let mut r = page_row(
            "elsewhere",
            &t(
                "page.index.elsewhere.row",
                &[("count", &others.to_string())],
            ),
            &page_file(st, "workspace"),
            "",
            &t("page.index.elsewhere.link", &[]),
        );
        r["needs_you"] = json!(false);
        sections.push(json!({"id": "elsewhere", "title": t("page.index.elsewhere.title", &[]), "open": true, "rows": [r]}));
    }
    if !empty {
        if !questions.is_empty() {
            sections.push(
                json!({"id": "questions", "title": t("page.index.questions.title", &[]),
                "hint": t("page.index.questions.hint", &[]), "open": true, "rows": questions}),
            );
        }
        sections.push(json!({"id": "state", "title": t("page.index.state.title", &[]), "open": true, "rows": state_rows}));
        if !history.is_empty() {
            sections.push(
                json!({"id": "gates", "title": t("page.index.gates.title", &[]),
                "hint": t("page.index.gates.hint", &[]), "open": false, "rows": history}),
            );
        }
    }
    sections.push(
        json!({"id": "decisions", "title": t("page.index.decisions.title", &[]),
        "hint": t("page.index.decisions.hint", &[]), "open": false,
        "rows": decided.iter().enumerate().map(|(i, r)| decision_row(i, r)).collect::<Vec<_>>()}),
    );
    v["sections"] = json!(sections);
    v["answer"] = json!({"how": "chat", "prompt": t("page.index.answer", &[])});
    let _ = now;
    Ok(v)
}

// ---- the lists a gate page shows under a record (S-6) ----

/// The folder of the knowledge documents of the space.
fn knowledge_dir(p: &Project) -> PathBuf {
    p.layout.space_git().join("knowledge")
}

/// The file names under `knowledge/` that the text of a record names.
fn named_documents(rec: &Value) -> Vec<String> {
    let mut texts: Vec<String> = Vec::new();
    if let Some(o) = rec.as_object() {
        for (k, v) in o {
            if matches!(k.as_str(), "id" | "kind" | "links") {
                continue;
            }
            match v {
                Value::String(x) => texts.push(x.clone()),
                Value::Array(a) => {
                    texts.extend(a.iter().filter_map(|x| x.as_str().map(String::from)))
                }
                _ => {}
            }
        }
    }
    let mut out: Vec<String> = Vec::new();
    for tx in texts {
        let mut rest = tx.as_str();
        while let Some(at) = rest.find("knowledge/") {
            let after = &rest[at + "knowledge/".len()..];
            let name: String = after
                .chars()
                .take_while(|c| {
                    !c.is_whitespace() && !matches!(c, '"' | '\'' | ',' | ';' | ')' | '(' | '`')
                })
                .collect();
            let used = name.len();
            let name = name.trim_end_matches('.').to_string();
            if !name.is_empty() && name.contains('.') && !out.contains(&name) {
                out.push(name);
            }
            rest = &after[used.min(after.len())..];
        }
    }
    out
}

/// A document is read when it is a plain text or Markdown file (R-21).
fn is_read_kind(name: &str) -> bool {
    let low = name.to_lowercase();
    [".md", ".markdown", ".txt"]
        .iter()
        .any(|e| low.ends_with(e))
}

/// The list of the knowledge documents a record rests on, or none (R-21). The second value says whether a
/// named file is missing from the folder, which makes the row part of the filter of what needs the human.
pub fn rests_on(p: &Project, rec: &Value) -> Option<(Vec<Value>, bool)> {
    let names = named_documents(rec);
    if names.is_empty() {
        return None;
    }
    let dir = knowledge_dir(p);
    let mut items = Vec::new();
    let mut missing = false;
    for n in &names {
        let present = dir.join(n).is_file();
        let tag = if !present {
            missing = true;
            "page.gate.document.missing"
        } else if is_read_kind(n) {
            "page.gate.document.read"
        } else {
            "page.gate.document.not_read"
        };
        items.push(format!("{n} ({})", t(tag, &[])));
    }
    Some((
        vec![
            text(&t("page.gate.rests_on.label", &[])),
            json!({"type": "list", "items": items}),
        ],
        missing,
    ))
}

/// The list of the records of other intents a record links to, each with its intent as a chip, its id and its
/// title, the tags for a changed or an archived target, and the linked record's fields folded under the line
/// (R-28).
pub fn linked_list(p: &Project, row: &mut Value, rec: &Value) {
    if crate::intent_links::links_of(rec).is_empty() {
        return;
    }
    let (rows, _) = crate::intent_links::follow_inner(p, std::slice::from_ref(rec));
    if rows.is_empty() {
        return;
    }
    let mut items = Vec::new();
    let mut blocks = vec![text(&t("page.gate.linked.label", &[]))];
    // The chip of each link leads to the gate page of the other intent when that page is recorded, and
    // stays plain text otherwise (R-28). The label of the chips is the same words as the list's.
    row["refs_label"] = json!(t("page.gate.linked.label", &[]));
    for r in &rows {
        if let Some(href) = gate_href(p, &r.target.intent, &r.target.id) {
            if let Some(chip) = row["refs"]
                .as_array_mut()
                .and_then(|a| a.iter_mut().find(|e| e["label"] == r.link.as_str()))
            {
                chip["target"] = json!(href);
            }
        }
    }
    for r in &rows {
        let mut line = t(
            "page.gate.linked.line",
            &[
                ("intent", &r.target.intent),
                ("id", &r.target.id),
                ("title", &r.target.title),
            ],
        );
        if r.changed() {
            line.push_str(&format!(" ({})", t("page.gate.linked.changed", &[])));
        }
        if r.target.archived {
            line.push_str(&format!(" ({})", t("page.gate.linked.archived", &[])));
        }
        items.push(line);
    }
    blocks.push(json!({"type": "list", "items": items}));
    for r in &rows {
        if let Ok(q) = p.clone().with_intent(p.space(), &r.target.intent) {
            if let Ok(target) = q.require_record(&r.target.id) {
                blocks.push(
                    json!({"type": "note", "label": t("page.gate.linked.fields", &[]),
                    "text": crate::store::strip_nulls(target.clone()).to_string()}),
                );
            }
        }
    }
    if let Some(b) = row["body"].as_array_mut() {
        b.extend(blocks);
    }
}

/// The address of the gate page of another intent that holds the record `id`: the page it was published at,
/// or its file in that intent's pages folder. None when that intent has no gate for the record's stage.
fn gate_href(p: &Project, intent: &str, id: &str) -> Option<String> {
    let q = p.clone().with_intent(p.space(), intent).ok()?;
    let stage = schema::kind_of_id(id).and_then(|k| crate::gates::stage_of_kind(k.name))?;
    let st = events::replay(&q).ok()?;
    let gate = st.gates.iter().rev().find(|g| g.kind == stage)?;
    let name = format!("gate-{}", gate.id);
    Some(match st.pages.get(&name) {
        Some((url, _)) => url.clone(),
        None => q
            .pages_dir()
            .join(format!("{name}.html"))
            .to_string_lossy()
            .to_string(),
    })
}

// ---- the cost of the run page (S-9) ----

#[derive(Default)]
struct CostRow {
    cost: f64,
    unknown: i64,
    lower: Vec<(u64, u64)>,
}

/// The recorded cost of the intent by unit and by role, read from the log alone (R-66).
fn cost_rows(
    p: &Project,
) -> (
    std::collections::BTreeMap<String, CostRow>,
    std::collections::BTreeMap<String, CostRow>,
) {
    let mut units: std::collections::BTreeMap<String, CostRow> = Default::default();
    let mut roles: std::collections::BTreeMap<String, CostRow> = Default::default();
    let Ok(log) = events::load_log(p) else {
        return (units, roles);
    };
    for e in &log.events {
        let kind = e["kind"].as_str().unwrap_or("");
        let u = e["unit"].as_str().unwrap_or("").to_string();
        let r = e["role"].as_str().unwrap_or("").to_string();
        let mut apply = |c: f64, unk: i64, lower: Option<(u64, u64)>| {
            for row in [
                units.entry(u.clone()).or_default(),
                roles.entry(r.clone()).or_default(),
            ] {
                row.cost += c;
                row.unknown += unk;
                if let Some(l) = lower {
                    row.lower.push(l);
                }
            }
        };
        match kind {
            "unit.report" | "unit.role-report" => match e["cost"].as_f64() {
                Some(c) => apply(c, 0, None),
                None => apply(0.0, 1, None),
            },
            "cost.recorded" => {
                if e["lower"] == true {
                    apply(
                        0.0,
                        0,
                        Some((
                            e["reading"].as_u64().unwrap_or(0),
                            e["kept"].as_u64().unwrap_or(0),
                        )),
                    );
                } else {
                    let unk = i64::from(e["counts_unknown"] == true)
                        - i64::from(e["was_unknown"] == true);
                    apply(
                        e["delta"].as_f64().unwrap_or(0.0) - e["hand"].as_f64().unwrap_or(0.0),
                        unk,
                        None,
                    );
                }
            }
            _ => {}
        }
    }
    units.remove("");
    roles.remove("");
    (units, roles)
}

fn money(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
    }
}

fn cost_cell(r: &CostRow) -> String {
    let unknown = t("page.cost.unknown", &[]);
    if r.unknown > 0 && r.cost == 0.0 {
        unknown
    } else if r.unknown > 0 {
        t(
            "cli.cost.partial",
            &[("cost", &money(r.cost)), ("unknown", &unknown)],
        )
    } else {
        money(r.cost)
    }
}

/// The spend and the unknown costs of the whole space, as the holds of the space count them.
fn space_totals(p: &Project, st: &State) -> (f64, u64) {
    let space = p.space().to_string();
    let (mut spend, mut unknown) = (0.0, 0u64);
    if let Ok(reg) = Registry::load(p) {
        for (sp, name) in reg.intents.keys() {
            if *sp != space {
                continue;
            }
            let (c, un) = if name == p.intent() {
                (st.cost, st.unknown_costs)
            } else {
                crate::summary::totals(p, sp, name).unwrap_or((0.0, 0))
            };
            spend += c;
            unknown += un;
        }
    } else {
        spend = st.cost;
        unknown = st.unknown_costs;
    }
    let (wc, wu) = crate::cost::workspace_totals(p, &space);
    (spend + wc, unknown + wu)
}

/// The section of the cost: the recorded cost of the intent, a table by unit and by role with an unknown
/// cost as unknown, a lower second reading in plain text, the meter of the space against its cap and the
/// line of a hold (R-66, R-17, D-58, TH-12).
pub fn cost_section(p: &Project, st: &State) -> Value {
    let b = &p.policy.budget;
    let (units, roles) = cost_rows(p);
    let mut rows = vec![json!({"id": "cost-total", "needs_you": false,
        "title": t("page.run.cost.total", &[("spend", &money(st.cost)), ("unit", &b.unit)]), "body": []})];
    let table = |name: &str, head: &str, m: &std::collections::BTreeMap<String, CostRow>| {
        json!({"id": format!("cost-{name}"), "title": t(&format!("page.run.cost.by_{name}"), &[]),
            "body": [{"type": "table", "head": [t(head, &[]), t("page.run.cost.head_cost", &[])],
                "rows": m.iter().map(|(k, r)| vec![k.clone(), cost_cell(r)]).collect::<Vec<_>>()}]})
    };
    rows.push(table("unit", "page.run.cost.head_unit", &units));
    rows.push(table("role", "page.run.cost.head_role", &roles));
    let unknown: i64 = roles.values().map(|r| r.unknown.max(0)).sum();
    if unknown > 0 {
        rows.push(json!({"id": "cost-unknown", "title": t("page.run.cost.unknown_count", &[("count", &unknown.to_string())]), "body": []}));
    }
    for (id, r) in units.iter().filter(|(_, r)| !r.lower.is_empty()) {
        let lines: Vec<Value> = r
            .lower
            .iter()
            .map(|(reading, kept)| {
                text(&t(
                    "page.run.cost.lower_reading.line",
                    &[
                        ("reading", &reading.to_string()),
                        ("kept", &kept.to_string()),
                    ],
                ))
            })
            .collect();
        rows.push(
            json!({"id": format!("cost-lower-{id}"), "title": id, "body": lines,
            "tags": [{"text": t("page.run.cost.lower_reading", &[]), "tone": "info"}]}),
        );
    }
    let (spend, sp_unknown) = space_totals(p, st);
    let mut blocks = Vec::new();
    let space_ref =
        json!({"label": p.space(), "target": page_file(st, &format!("space-{}", p.space()))});
    if b.cap > 0.0 {
        blocks.push(
            json!({"type": "meter", "label": t("page.run.cost.meter", &[("space", p.space())]),
            "value": spend, "max": b.cap, "unit": b.unit}),
        );
    } else {
        rows.push(json!({"id": "cost-no-cap", "title": t("page.space.budget.no_cap", &[]), "refs": [space_ref], "body": []}));
    }
    if let Some(stop) = waits::cap_rule(b.cap, b.unknown_limit as u64, &b.unit, spend, sp_unknown) {
        let key = if stop.variant == "unknown" {
            "page.run.cost.held_unknown"
        } else {
            "page.run.cost.stopped"
        };
        rows.push(json!({"id": "cost-held", "needs_you": true,
            "title": t(key, &[("spend", &money(stop.spend)), ("cap", &money(stop.cap)), ("unit", &stop.unit),
                ("unknown", &stop.unknown.to_string()), ("limit", &stop.limit.to_string())]),
            "tags": [{"text": t("page.waits.kind.budget_cap", &[]), "tone": "wait"}], "body": []}));
    }
    json!({"id": "cost", "title": t("page.run.cost.title", &[]), "hint": t("page.run.cost.hint", &[]),
        "open": true, "blocks": blocks, "rows": rows})
}

// ---- the amendment's part of the run page (S-8) ----

/// The ids of the records a withdrawn amendment put back and the ones it had created, from its event.
pub fn withdrawn_ids(events: &[Value], amend: &str) -> (Vec<String>, Vec<String>) {
    let Some(e) = events
        .iter()
        .rev()
        .find(|e| e["kind"] == "amend.withdraw" && e["amend"] == amend)
    else {
        return (vec![], vec![]);
    };
    let ids = |v: &Value| -> Vec<String> {
        match v {
            Value::Object(o) => o.keys().cloned().collect(),
            Value::Array(a) => a
                .iter()
                .filter_map(|x| {
                    x.as_str()
                        .map(String::from)
                        .or_else(|| x["id"].as_str().map(String::from))
                })
                .collect(),
            _ => vec![],
        }
    };
    (ids(&e["put_back"]), ids(&e["taken_away"]))
}

/// The section of the open findings an amendment answers: id, weight, checkpoint and title (R-38).
pub fn answers_section(p: &Project, a: &crate::events::Amend) -> Option<Value> {
    if a.answers.is_empty() {
        return None;
    }
    let mut rows = Vec::new();
    // The rows are part of the filter of what needs the human only while the amendment waits for the human.
    let waits = matches!(a.status.as_str(), "open" | "narrowed") && !crate::amend::is_repair(a);
    for id in &a.answers {
        let (k, rest) = id.split_once('/').unwrap_or(("", id));
        let pair = rest
            .strip_prefix('r')
            .and_then(|x| x.split_once('.'))
            .and_then(|(r, n)| Some((r.parse::<u32>().ok()?, n.parse::<usize>().ok()?)));
        let finding = pair.and_then(|(r, n)| {
            crate::ckreview::rounds(p, k)
                .ok()?
                .into_iter()
                .find(|x| x.round == r)
                .and_then(|x| x.findings.get(n.checked_sub(1)?).cloned())
        });
        let weight = finding
            .as_ref()
            .map(|f| s(f, "severity").to_string())
            .unwrap_or_default();
        let title = finding
            .as_ref()
            .map(|f| s(f, "title").to_string())
            .unwrap_or_default();
        let mut row = json!({"id": id, "title": title, "needs_you": waits,
            "body": [text(&t("page.amend.answers.row", &[("id", id), ("weight", &t(&format!("page.weight.{weight}"), &[])), ("checkpoint", k)]))]});
        if ["critical", "high", "medium", "low"].contains(&weight.as_str()) {
            row["label"] = json!(weight);
        }
        rows.push(row);
    }
    Some(
        json!({"id": format!("{}-answers", a.id), "title": t("page.amend.answers.title", &[]),
        "hint": t("page.amend.answers.hint", &[]), "open": true, "blocks": [], "rows": rows}),
    )
}

/// The ids an amendment names that have no record yet, each one row with the problem tag.
pub fn missing_rows(p: &Project, a: &crate::events::Amend) -> Vec<Value> {
    a.ids
        .iter()
        .filter(|id| p.require_record(id).is_err())
        .map(|id| {
            json!({"id": id, "title": id, "needs_you": true,
                "tags": [{"text": t("page.amend.record.missing", &[]), "tone": "wait"}],
                "body": [text(&t("page.amend.record.missing.body", &[("id", id)]))]})
        })
        .collect()
}

/// The section of the records of other intents that link to a record the amendment changes or drops.
pub fn impact_section(
    a: &crate::events::Amend,
    linking: &[crate::intent_links::Linking],
) -> Option<Value> {
    let how_of = |id: &str| -> Option<String> {
        a.changes
            .iter()
            .find(|c| s(c, "id") == id)
            .map(|c| s(c, "how").to_string())
    };
    let mut rows = Vec::new();
    for l in linking {
        let how = how_of(&l.leans_on).unwrap_or_else(|| "changed".to_string());
        let tag = if how == "removed" {
            "page.amend.impact.dropped"
        } else {
            "page.amend.impact.changed"
        };
        rows.push(json!({"id": format!("{}:{}", l.intent, l.id),
            "title": t("page.amend.impact.row", &[("id", &l.id), ("title", &l.title), ("target", &l.leans_on)]),
            "tags": [{"text": t(tag, &[]), "tone": "wait"}],
            "refs": [{"label": l.intent, "tip": ""}], "refs_label": t("page.amend.impact.title", &[]),
            "body": []}));
    }
    if rows.is_empty() {
        return None;
    }
    rows.push(json!({"id": format!("{}-impact-note", a.id), "title": t("page.amend.impact.note", &[]), "body": []}));
    Some(
        json!({"id": format!("{}-linked", a.id), "title": t("page.amend.impact.title", &[]),
        "open": true, "blocks": [], "rows": rows}),
    )
}

/// The tag of an amendment's row: approved in the tone for done, withdrawn as information.
pub fn amend_tags(status: &str) -> Vec<Value> {
    match status {
        "approved" => vec![json!({"text": t("page.amend.tag.approved", &[]), "tone": "ok"})],
        "withdrawn" => vec![json!({"text": t("page.amend.tag.withdrawn", &[]), "tone": "info"})],
        _ => vec![json!({"text": t("page.waits.kind.amendment", &[]), "tone": "wait"})],
    }
}

/// What a withdrawn amendment's row adds: its reason, the records put back to the content last approved and
/// the records it had created, which are no longer in force (R-44).
pub fn withdrawn_lines(events: &[Value], id: &str) -> Vec<Value> {
    let (back, created) = withdrawn_ids(events, id);
    let mut out = Vec::new();
    if !back.is_empty() {
        out.push(text(&t(
            "page.amend.withdrawn.put_back",
            &[("ids", &back.join(", "))],
        )));
    }
    if !created.is_empty() {
        out.push(text(&t(
            "page.amend.withdrawn.created",
            &[("ids", &created.join(", "))],
        )));
    }
    out
}

// ---- the checkpoint page (S-7, D-34, D-35) ----

/// The hold that keeps the findings from the human's decision, as two keys (the hold and what ends it), or
/// none while the engine asks (R-42).
pub fn findings_hold(
    p: &Project,
    st: &State,
    pl: &crate::plan::Plan,
    kid: &str,
) -> Option<(&'static str, &'static str)> {
    if let Ok(hs) = waits::holds(p) {
        if hs.iter().any(|h| {
            h.space == p.space()
                && h.kind == Kind::BudgetCap
                && h.intents.iter().any(|(n, _)| n == p.intent())
        }) {
            return Some((
                "page.checkpoint.findings.hold_budget",
                "page.checkpoint.findings.hold_budget_ends",
            ));
        }
    }
    let unlanded = pl
        .units
        .iter()
        .filter(|u| s(u, "checkpoint") == kid)
        .any(|u| st.units.get(s(u, "id")).map(|x| x.state.as_str()) != Some("landed"));
    if unlanded {
        return Some((
            "page.checkpoint.findings.hold_units",
            "page.checkpoint.findings.hold_units_ends",
        ));
    }
    None
}

/// The status pill of the checkpoint (S-7).
pub fn checkpoint_status(
    p: &Project,
    st: &State,
    kid: &str,
    closed: bool,
) -> (String, &'static str) {
    if closed {
        return (t("page.checkpoint.status.closed", &[]), "ok");
    }
    if let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == kid) {
        return match f.design_step.as_str() {
            "work" => (t("page.checkpoint.status.designing", &[]), "wait"),
            "ask" => (t("page.checkpoint.status.design_waits", &[]), "wait"),
            _ => (t("page.checkpoint.status.fix", &[]), "info"),
        };
    }
    if crate::ckreview::parked(p, st, kid).unwrap_or(false) {
        return (t("page.checkpoint.status.parked", &[]), "wait");
    }
    (t("page.checkpoint.status.open", &[]), "wait")
}

/// The section of the design of the fix, beside the findings it answers (D-34): the designing line, the
/// newest design with its word as a tag, the reason of an ask first, a table with one line for each item,
/// the line on the builder and the lean buttons of an ask. A design the human turned down is folded under it.
///
/// What waits is decided from the fix's design step and not from the stored word: only a design in the step
/// `ask` waits for the human's yes, has lean buttons and holds the builder. After the yes the step is clear
/// and the builder works; after a turn-down the step is `work` again and the old design is folded with the
/// human's words under the designing line. `outside` is each human finding that joined while the design was
/// drawn or waited for the yes, as its id and title (R-81).
pub fn design_section(st: &State, kid: &str, outside: &[(String, String)]) -> Option<Value> {
    let f = st.ck_fix.as_ref().filter(|f| f.checkpoint == kid)?;
    let mut rows = Vec::new();
    let designing = f.design_step == "work";
    if designing {
        rows.push(json!({"id": "design-designing", "needs_you": false, "title": t("page.checkpoint.design.designing", &[]), "body": []}));
    }
    if f.design.is_object() {
        let d = &f.design;
        let word_ask = s(d, "word") == "ask";
        // Waiting is the step of the fix, not the word: an approved or turned-down ask waits no more.
        let ask = f.design_step == "ask";
        let mut body = Vec::new();
        if word_ask && !designing {
            body.push(json!({"type": "note", "label": t("page.fix.reason.label", &[]), "text": s(d, "why")}));
        }
        let items = d["items"].as_array().cloned().unwrap_or_default();
        let mut has_plan_change = false;
        let table: Vec<Vec<String>> = items
            .iter()
            .map(|it| {
                let id = s(it, "id").to_string();
                if it["marked"].as_bool() == Some(true) {
                    has_plan_change = true;
                    let rec = match &it["record"] {
                        Value::String(x) => x.clone(),
                        Value::Array(a) => a
                            .iter()
                            .filter_map(|x| x.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                        _ => String::new(),
                    };
                    vec![id, format!("{} {rec}", t("page.fix.item.plan_change", &[]))]
                } else {
                    let wh = str_list(it, "where").join(", ");
                    vec![id, format!("{} ({wh})", s(it, "what"))]
                }
            })
            .collect();
        body.push(json!({"type": "table", "head": [t("page.fix.table.item", &[]), t("page.fix.table.change", &[])], "rows": table}));
        if has_plan_change {
            body.push(text(&t("page.fix.item.plan_change.note", &[])));
        }
        // No builder line for a design the human turned down: the designer works on a new one.
        if !designing {
            body.push(text(&t(
                if ask {
                    "page.fix.builder.held"
                } else {
                    "page.fix.builder.started"
                },
                &[],
            )));
            if !word_ask {
                body.push(text(&t("page.fix.go_note", &[])));
            }
        }
        for (_, words) in &f.design_words {
            body.push(json!({"type": "was", "label": t("page.fix.design.turned_down", &[("words", words)]), "text": words}));
        }
        let word_key = if word_ask {
            "page.fix.word.ask"
        } else {
            "page.fix.word.go"
        };
        let title_key = if designing {
            "page.fix.design.row_turned_down"
        } else {
            "page.fix.design.row"
        };
        let mut row = json!({"id": format!("design-{}", f.designs), "title": t(title_key, &[("n", &f.designs.to_string())]),
            "needs_you": ask,
            "tags": [{"text": t(word_key, &[]), "tone": if ask { "wait" } else { "info" }}],
            "body": body});
        if ask {
            row["picks"] = json!([
                {"key": "yes", "text": t("page.fix.pick.yes", &[])},
                {"key": "change", "text": t("page.fix.pick.change", &[])}
            ]);
        }
        rows.push(row);
    }
    // A human finding that joined while the design was drawn or waited for the yes stands beside the design,
    // outside it (R-81).
    for (id, title) in outside {
        rows.push(json!({"id": format!("design-outside-{id}"), "needs_you": false,
            "title": format!("{id} {title}").trim().to_string(),
            "tags": [{"text": t("page.fix.outside_design", &[("ids", id)]), "tone": "info"}], "body": []}));
    }
    if rows.is_empty() {
        return None;
    }
    Some(
        json!({"id": "design", "title": t("page.checkpoint.design.title", &[]),
        "hint": t("page.checkpoint.design.hint", &[]), "open": true, "blocks": [], "rows": rows}),
    )
}

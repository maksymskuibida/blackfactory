//! The index page: the list of pages.

use super::shared::*;
use crate::events::State;
use crate::evidence;
use crate::plan;
use crate::refusal::R;
use crate::schema;
use crate::store::{s, Project};
use crate::util;
use serde_json::{json, Value};

pub(crate) fn when(at: &str) -> String {
    at.get(..16).unwrap_or(at).replace('T', " ")
}

pub(crate) fn page_row(id: &str, title: &str, href: &str, meta: &str, note: &str) -> Value {
    json!({"id": id, "title": title, "href": href, "meta": meta, "body": [text(note)]})
}

/// The list of pages. File names follow one convention: `gate-<gate id>.html`, `questions-<stage>.html` (one for each stage that has questions; `questions.html`
/// only for a page recorded under the old name),
/// `plan.html`, `run.html`, `ledger.html`, `coverage.html` and `checkpoint-<K>.html`.
/// A catalogue page name and the function that gives the rows it adds to the index.
pub(crate) type Source = (&'static str, fn(&Project, &State) -> R<Vec<Value>>);

pub(crate) fn build(p: &Project, st: &State, sources: &[Source]) -> R<Value> {
    use crate::strings::t;
    let pl = plan::load(p)?;
    let rc = evidence::load_receipts(p)?;
    let states = state_map(p, &pl, st, &rc);
    let landed = states.values().filter(|x| x.as_str() == "landed").count();
    let now = util::now();
    let mut waiting = Vec::new();
    for g in st.gates.iter().filter(|g| g.status == "open") {
        let mut r = page_row(
            &g.id,
            &format!("Approve the {}", g.kind.replace('-', " ")),
            &format!("gate-{}.html", g.id),
            &when(&g.open_at),
            &format!("{} gate \u{b7} answer in chat", g.kind),
        );
        r["handled"] = json!({"tone": "open", "text": format!("Round {}", g.round)});
        r["needs_you"] = json!(true);
        waiting.push(r);
    }
    let all_q = p.list_records(schema::kind_by_name("question"))?;
    let open_q = all_q.iter().filter(|q| q.get("answer").is_none()).count();
    // One row for each stage that has questions, in the order of the stages (R-29, D-36). A project
    // whose only questions page is under the old name has one row for it, without a stage.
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
    // A unit's page `questions-U-n` is no stage page: only the design stages' pages count.
    let old_only = st.pages.contains_key("questions")
        && !crate::gates::DESIGN_ORDER
            .iter()
            .any(|sg| st.pages.contains_key(&format!("questions-{sg}")));
    let mut question_rows = Vec::new();
    if old_only {
        let open = open_q;
        if !all_q.is_empty() {
            let mut r = page_row(
                "questions",
                &t("cli.design.index.row.old", &[]),
                "questions.html",
                &t(
                    "cli.design.index.row.old_counts",
                    &[
                        ("open", &open.to_string()),
                        ("total", &all_q.len().to_string()),
                    ],
                ),
                "",
            );
            let tag = if open > 0 { "open" } else { "answered" };
            r["handled"] = json!({"tone": if open > 0 { "open" } else { "ok" }, "text": t(&format!("cli.design.index.tag.{tag}"), &[])});
            if open > 0 {
                let mut w = r.clone();
                w["title"] = json!(t(
                    "cli.design.index.waiting.old",
                    &[("open", &open.to_string())]
                ));
                w["needs_you"] = json!(true);
                waiting.push(w);
            }
            question_rows.push(r);
        }
    } else {
        for sg in &stages {
            let (open, answered) = counts(sg);
            if open + answered == 0 {
                continue;
            }
            let href = format!("questions-{sg}.html");
            let mut r = page_row(
                &format!("questions-{sg}"),
                &t("cli.design.index.row.title", &[("stage", sg)]),
                &href,
                &t(
                    "cli.design.index.row.counts",
                    &[
                        ("open", &open.to_string()),
                        ("answered", &answered.to_string()),
                    ],
                ),
                "",
            );
            let tag = if open > 0 { "open" } else { "answered" };
            r["handled"] = json!({"tone": if open > 0 { "open" } else { "ok" }, "text": t(&format!("cli.design.index.tag.{tag}"), &[])});
            if open > 0 {
                let mut w = page_row(
                    &format!("questions-{sg}"),
                    &t(
                        "cli.design.index.waiting.title",
                        &[("open", &open.to_string()), ("stage", sg)],
                    ),
                    &href,
                    "",
                    &t("cli.design.index.waiting.note", &[]),
                );
                w["needs_you"] = json!(true);
                waiting.push(w);
            }
            question_rows.push(r);
        }
    }
    for (id, state) in states
        .iter()
        .filter(|(_, s_)| matches!(s_.as_str(), "parked" | "blocked"))
    {
        let mut r = page_row(
            id,
            &format!("{id} is {state}: the human decides"),
            "run.html",
            &when(&now),
            "See the run page",
        );
        r["needs_you"] = json!(true);
        waiting.push(r);
    }
    let run = st.active_run();
    let mut state_rows = vec![
        page_row(
            "run",
            &match run {
                Some(r) => format!("{}: {landed} of {} units landed", r.id, pl.units.len()),
                None => "No active run".into(),
            },
            "run.html",
            &when(&st.last_at),
            "Where each unit is",
        ),
        page_row(
            "plan",
            &format!(
                "Delivery plan: {} units in {} waves",
                pl.units.len(),
                pl.waves().len()
            ),
            "plan.html",
            &when(&st.last_at),
            if pl.problems.is_empty() {
                "Plan ok"
            } else {
                "The plan has problems"
            },
        ),
        page_row(
            "ledger",
            "Every designed part and what is linked to it",
            "ledger.html",
            &when(&st.last_at),
            "Units, checks and receipts per part",
        ),
        page_row(
            "coverage",
            "Coverage of the designed parts",
            "coverage.html",
            &when(&st.last_at),
            "Proven, planned or missing a link",
        ),
    ];
    if let Some(q) = st.skipped_words("ui") {
        state_rows.push(page_row(
            "ui-skipped",
            &format!("The ui gate was skipped: \"{q}\""),
            "run.html",
            &when(&st.last_at),
            "No interface in this product, by the human's word",
        ));
    }
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        state_rows.push(page_row(
            kid,
            &format!("Checkpoint {kid}: {}", s(k, "title")),
            &format!("checkpoint-{kid}.html"),
            &when(&st.last_at),
            if st.closed.contains_key(kid) {
                "Closed"
            } else {
                "Open"
            },
        ));
    }
    // Every catalogue page with a row source adds its rows, in the order of the catalogue.
    for page in CATALOGUE {
        for (_, rows) in sources.iter().filter(|(n, _)| *n == page.name) {
            state_rows.extend(rows(p, st)?);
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
                &format!("The {} gate, round {}", g.kind.replace('-', " "), g.round),
                &format!("gate-{}.html", g.id),
                &when(&g.open_at),
                &format!("{}{}", g.status, if g.simulated { " (simulated, in a test run)" } else { "" }),
            );
            r["handled"] = json!({"tone": if g.status == "approved" { "ok" } else { "accepted" }, "text": g.status});
            r
        })
        .collect();
    let n_pages = waiting.len() + state_rows.len() + history.len() + question_rows.len();
    let mut v = base(
        p,
        "index",
        "index",
        vec!["All pages".into(), p.config.project.clone()],
        (
            &if waiting.is_empty() {
                "Nothing waits for you".to_string()
            } else {
                format!("{} page(s) need you", waiting.len())
            },
            if waiting.is_empty() { "ok" } else { "wait" },
        ),
        "All pages",
        "Every page the factory has built for this project.",
        vec![
            fact("Pages", n_pages, ""),
            fact("Need you", waiting.len(), ""),
            fact(
                "Units landed",
                format!("{landed} of {}", pl.units.len()),
                "",
            ),
        ],
    );
    let mut sections = Vec::new();
    if !waiting.is_empty() {
        sections.push(json!({"id": "open", "title": "Waiting for you", "hint": "Open these first", "open": true, "rows": waiting}));
    }
    if !question_rows.is_empty() {
        sections.push(json!({"id": "questions", "title": t("cli.design.index.section.title", &[]), "hint": t("cli.design.index.section.hint", &[]), "open": true, "rows": question_rows}));
    }
    sections.push(json!({"id": "state", "title": "Project state", "hint": "Live views", "open": true, "rows": state_rows}));
    if !history.is_empty() {
        sections.push(json!({"id": "gates", "title": "Gates so far", "hint": "Newest first", "open": false, "rows": history}));
    }
    v["sections"] = json!(sections);
    Ok(v)
}

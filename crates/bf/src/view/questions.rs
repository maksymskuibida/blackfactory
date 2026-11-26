//! The questions page.

use super::shared::*;
use crate::refusal::{self, R};
use crate::schema;
use crate::store::{s, Project};
use serde_json::{json, Value};

/// The design stages a questions page is built for, in their order.
pub(crate) fn is_stage(name: &str) -> bool {
    crate::gates::DESIGN_ORDER.contains(&name)
}

/// The page of the questions of one stage or one unit. Neither named is refused, with the words of
/// `view_questions.toml`.
/// A time is shown only where the engine recorded the answer's (R-53): the page data holds no time of
/// its own, not even a build time.
pub(crate) fn build(p: &Project, arg: Option<&str>) -> R<Value> {
    use crate::strings::t;
    let Some(arg) = arg else {
        return Err(refusal::from_key("view.questions.missing_choice", &[]));
    };
    let arg = Some(arg);
    let qs = p.list_records(schema::kind_by_name("question"))?;
    let stage = arg.filter(|a| is_stage(a));
    let unit = arg.filter(|a| !is_stage(a));
    let mut out = Vec::new();
    for q in qs.iter().filter(|q| {
        arg.map(|a| s(q, "stage") == a || s(q, "unit") == a)
            .unwrap_or(true)
    }) {
        let opts: Vec<Value> = q
            .get("options")
            .and_then(|o| o.as_array())
            .cloned()
            .unwrap_or_default();
        // An answer with an Other choice carries the human's text in `other`; an answer to a choice
        // question always has the field (empty when there is none).
        let mut answer = q.get("answer").cloned().unwrap_or(Value::Null);
        if let Value::Object(o) = &mut answer {
            if s(q, "answer_kind") != "text" {
                o.entry("other").or_insert_with(|| json!(""));
            }
        }
        let mut item = json!({
            "id": s(q, "id"), "title": s(q, "title"), "context": s(q, "context"), "kind": s(q, "answer_kind"),
            "options": opts, "answer": answer,
        });
        if s(q, "answer_kind") != "text" {
            item["other"] = json!(crate::store::question_takes_other(q));
        }
        // The time the engine recorded for the answer, and no other.
        if q.get("answer").is_some() && !s(q, "answered_at").is_empty() {
            item["answered_at"] = json!(s(q, "answered_at"));
        }
        out.push(item);
    }
    let open = out.iter().filter(|q| q["answer"].is_null()).count();
    let intent = p.config.project.clone();
    let mut crumbs = vec![
        t("cli.design.questions.crumb.all", &[]),
        p.config.project.clone(),
        t("cli.design.questions.crumb.questions", &[]),
    ];
    if let Some(st) = stage {
        crumbs.push(st.to_string());
    }
    let status = if out.is_empty() {
        (t("cli.design.questions.none", &[]), "ok")
    } else if open > 0 {
        (t("cli.design.questions.status.open", &[]), "wait")
    } else {
        (t("cli.design.questions.status.answered", &[]), "ok")
    };
    let (title, lede) = match stage {
        Some(st) => (
            t(
                "cli.design.questions.title",
                &[("stage", st), ("intent", &intent)],
            ),
            t("cli.design.questions.lede", &[]),
        ),
        None => (
            t(
                "view.questions.unit_title",
                &[("unit", arg.unwrap_or("")), ("intent", &intent)],
            ),
            t("view.questions.unit_lede", &[]),
        ),
    };
    let id = format!("questions-{}", arg.unwrap_or("all"));
    let mut v = base(
        p,
        "questions",
        &id,
        crumbs,
        (&status.0, status.1),
        &title,
        &lede,
        vec![
            fact(
                &t("cli.design.questions.fact.open", &[]),
                open,
                &t("cli.design.questions.fact.open_sub", &[]),
            ),
            fact(
                &t("cli.design.questions.fact.answered", &[]),
                out.len() - open,
                &t("cli.design.questions.fact.answered_sub", &[]),
            ),
        ],
    );
    if let Some(o) = v.as_object_mut() {
        o.remove("built_at");
    }
    if let Some(u) = unit {
        v["unit"] = json!(u);
        v["back"] =
            json!({"text": t("cli.design.questions.other_stages", &[]), "href": "index.html"});
    }
    if stage.is_some() {
        v["intent"] = json!(intent);
        v["stage"] = json!(stage);
        v["back"] =
            json!({"text": t("cli.design.questions.other_stages", &[]), "href": "index.html"});
    }
    v["questions"] = json!(out);
    v["answer"] = json!({"how": "form", "prompt": t("cli.design.questions.answer_prompt", &[])});
    Ok(v)
}

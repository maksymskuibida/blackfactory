//! Page data in the view contract (version 1) and the template renderer.
//!
//! `build` is the dispatch: it calls the one page kind module the kind names. The shared module holds what
//! more than one kind uses.

pub mod amendment;
pub mod checkpoint;
pub mod coverage;
pub mod gate;
pub mod index;
pub mod intent;
pub mod ledger;
pub mod map;
pub mod plan;
pub mod questions;
pub mod run;
pub mod shared;
pub mod trim;
pub mod workspace;

use crate::events;
use crate::refusal::{refuse, R};
use crate::store::Project;
use crate::strings;
use serde_json::Value;
use std::fs;
use std::path::Path;

pub use shared::{evidence_row, unit_tests_line};

pub const KINDS: &[&str] = &[
    "index",
    "gate",
    "questions",
    "ledger",
    "plan",
    "run",
    "checkpoint",
    "coverage",
    "amendment",
    "map",
];

/// The row source of each catalogue page that adds rows to the index, written once here so no later unit
/// edits the index (D-57). A page the index builds itself has no entry.
const INDEX_SOURCES: &[index::Source] = &[
    ("amendment-<A-n>", amendment::index_rows),
    ("map", map::index_rows),
];

pub fn build(p: &Project, kind: &str, arg: Option<&str>) -> R<Value> {
    let st = events::replay(p)?;
    let built = match kind {
        "index" => intent::index_page(p, &st, INDEX_SOURCES),
        "gate" => gate::build(p, &st, arg),
        "questions" => questions::build(p, arg),
        "ledger" => ledger::build(p),
        "plan" => plan::build(p, &st),
        "run" => run::build(p, &st),
        "checkpoint" => checkpoint::build(p, &st, arg),
        "coverage" => coverage::build(p),
        "amendment" => amendment::build(p, &st, arg),
        "map" => map::build(p, &st),
        _ => Err(refuse(
            strings::t("sweep_core.view.build.1", &[("kind", kind)]),
            strings::t("sweep_core.view.build.2", &[]),
            &[&strings::t("sweep_core.view.build.3", &[])],
            strings::t("sweep_core.view.build.4", &[]),
        )),
    };
    let mut v = built?;
    // Every page of an intent carries its space and its intent in the heading (S-2).
    intent::decorate(p, &st, kind, &mut v);
    Ok(v)
}

/// JSON safe to put inside an HTML script element.
pub fn script_safe(json: &str) -> String {
    json.replace("</", "<\\/")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
        .replace("<!--", "<\\u0021--")
}

pub const MARKER: &str = "/*BF_DATA*/";

/// The page: the template with only the parts the page's kind uses, and the data put in.
pub fn render(data: &Value, template: &Path) -> R<String> {
    let t = read_template(template)?;
    splice(data, &trim::trim(&t, data)?)
}

/// The page with every part of the template, the way it was drawn before pages were cut down. For tests that compare the two.
#[doc(hidden)]
pub fn render_whole(data: &Value, template: &Path) -> R<String> {
    let t = read_template(template)?;
    splice(data, &trim::whole(&t)?)
}

fn read_template(template: &Path) -> R<String> {
    fs::read_to_string(template).map_err(|e| {
        refuse(
            strings::t("sweep_core.view.render.1", &[]),
            strings::t("sweep_core.view.render.2", &[("e", &e.to_string())]),
            &[&strings::t("sweep_core.view.render.3", &[])],
            strings::t("sweep_core.view.render.4", &[]),
        )
    })
}

fn splice(data: &Value, t: &str) -> R<String> {
    if !t.contains(MARKER) {
        return Err(refuse(
            strings::t("sweep_core.view.render.1", &[]),
            strings::t("sweep_core.view.render.5", &[("marker", MARKER)]),
            &[&strings::t(
                "sweep_core.view.render.6",
                &[("marker", MARKER)],
            )],
            strings::t("sweep_core.view.render.4", &[]),
        ));
    }
    let json = script_safe(&serde_json::to_string(data)?);
    let at = t.find(MARKER).unwrap();
    let (head, tail) = (&t[..at], &t[at + MARKER.len()..]);
    // A literal placeholder right after the marker (`null`, `{}`, `[]`, `undefined`) is replaced too,
    // so `const D = /*BF_DATA*/ null;` and `const D = /*BF_DATA*/;` both work.
    let trimmed = tail.trim_start();
    let mut rest = tail;
    for ph in ["null", "undefined", "{}", "[]"] {
        if let Some(after) = trimmed.strip_prefix(ph) {
            if !after.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
                rest = after;
                break;
            }
        }
    }
    // The page title: a `/*BF_TITLE*/` marker, or the template's default title, takes the page's own.
    // The marker is replaced in the template's own text before the page data goes in, so record text never matches it.
    let title = data["page"]["title"].as_str().unwrap_or("");
    let esc = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let head_t = head.replacen("/*BF_TITLE*/", &esc, 1);
    let rest_t = if head_t.len() == head.len() && !head.contains("/*BF_TITLE*/") {
        rest.replacen("/*BF_TITLE*/", &esc, 1)
    } else {
        rest.to_string()
    };
    let html = format!("{head_t}{json}{rest_t}");
    Ok(if title.is_empty() {
        html
    } else {
        let titled = strings::t("sweep_core.view.render.7", &[("esc", &esc.to_string())]);
        if html.contains("<title>Black Factory</title>") {
            html.replacen("<title>Black Factory</title>", &titled, 1)
        } else {
            html.replacen("<title></title>", &titled, 1)
        }
    })
}

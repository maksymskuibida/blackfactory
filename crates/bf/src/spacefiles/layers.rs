//! The reading of a space's layers, templates and documents into briefs (C-13, R-21, R-22, R-23, D-21,
//! D-22, D-23, T-11). Every text comes from the accepted text kept by its hash and never from the
//! disk. The table of roles and layers below is the one data structure the brief writer, `bf roles
//! show` and the tests all read.

use super::{accepted, accepted_text, layer_text, rules, Accepted, LAYERS};
use crate::store::Project;
use crate::strings::t;
use std::collections::BTreeMap;

/// The layers every role reads.
pub const COMMON: [&str; 3] = ["organisation", "team", "project"];

/// The design stages whose layers a whole-change designer or an amendment reads.
const AMEND_STAGES: &[&str] = &["requirements", "ui", "architecture", "plan"];
const DESIGN_STAGES: &[&str] = &["idea", "requirements", "ui", "architecture", "plan"];
const BUILD: &[&str] = &["build"];

/// The kinds of record a template may exist for, besides the idea file (D-23).
pub const TEMPLATE_KINDS: [&str; 13] = [
    "idea",
    "requirement",
    "journey",
    "screen",
    "component",
    "decision",
    "target",
    "threat",
    "unit",
    "handoff",
    "checkpoint",
    "check",
    "markets",
];

const ALL_KINDS: &[&str] = &TEMPLATE_KINDS;

/// One row of the table: what a role's brief carries from a space.
pub struct Row {
    /// The role's key: its name, or `name:stage` where the work of the role depends on the stage.
    pub key: &'static str,
    /// The stage layers the role reads, after the organisation, team and project layers.
    pub stages: &'static [&'static str],
    /// The kinds of record whose template the brief names.
    pub templates: &'static [&'static str],
    /// Whether the brief lists the documents of the space (the designers and the design reviewers).
    pub documents: bool,
    /// Whether the role files findings, so its rule section opens with the fixed sentence of D-64.
    pub judges: bool,
}

const fn row(
    key: &'static str,
    stages: &'static [&'static str],
    templates: &'static [&'static str],
    documents: bool,
    judges: bool,
) -> Row {
    Row {
        key,
        stages,
        templates,
        documents,
        judges,
    }
}

/// The table of roles and layers (D-21, D-22). A role not in it reads the organisation, team and
/// project layers only.
pub const TABLE: &[Row] = &[
    // The stage designers and the design reviewers (idea, requirements, architecture, plan).
    row("designer:idea", &["idea"], &["idea"], true, false),
    row(
        "designer:requirements",
        &["requirements"],
        &["requirement", "journey"],
        true,
        false,
    ),
    row("designer:ui", &["ui"], &["screen", "journey"], true, false),
    row(
        "designer:architecture",
        &["architecture"],
        &["component", "decision", "target"],
        true,
        false,
    ),
    row(
        "designer:plan",
        &["plan"],
        &["unit", "handoff", "checkpoint", "check"],
        true,
        false,
    ),
    // The general designer of the design stage and of an amendment.
    row("designer:design", DESIGN_STAGES, ALL_KINDS, true, false),
    row("designer:amendment", AMEND_STAGES, ALL_KINDS, true, false),
    row("designer", DESIGN_STAGES, ALL_KINDS, true, false),
    row("design-reviewer:idea", &["idea"], &["idea"], true, true),
    row(
        "design-reviewer:requirements",
        &["requirements"],
        &["requirement", "journey"],
        true,
        true,
    ),
    row(
        "design-reviewer:architecture",
        &["architecture"],
        &["component", "decision", "target", "threat"],
        true,
        true,
    ),
    row(
        "design-reviewer:legal",
        &["architecture"],
        &["markets"],
        true,
        true,
    ),
    row(
        "design-reviewer:plan",
        &["plan"],
        &["unit", "handoff", "checkpoint", "check"],
        true,
        true,
    ),
    row(
        "design-reviewer:amendment",
        AMEND_STAGES,
        ALL_KINDS,
        true,
        true,
    ),
    row(
        "design-reviewer:agreement",
        AMEND_STAGES,
        ALL_KINDS,
        true,
        true,
    ),
    row("design-reviewer", DESIGN_STAGES, ALL_KINDS, true, true),
    row(
        "uiux-designer",
        &["ui"],
        &["screen", "journey"],
        true,
        false,
    ),
    row(
        "uiux-verifier:design",
        &["ui"],
        &["screen", "journey"],
        true,
        true,
    ),
    row(
        "security-expert",
        &["architecture"],
        &["threat"],
        true,
        false,
    ),
    row("lawyer", &["architecture"], &["markets"], true, false),
    // The roles of the build: one layer for all of them.
    row("builder", BUILD, &[], false, false),
    row("reviewer", BUILD, &[], false, true),
    row("verifier", BUILD, &[], false, true),
    row("uiux-verifier", BUILD, &[], false, true),
    row("security-auditor", BUILD, &[], false, true),
    row("legal-auditor", BUILD, &[], false, true),
    row("fix-designer", BUILD, &[], false, false),
    row("resolver", BUILD, &[], false, false),
    // The agent that proposes rules reads every layer; the writer of code knowledge no stage layer.
    row("rule-proposer", &LAYERS_AFTER_COMMON, &[], false, false),
    row("knowledge-writer", &[], &[], false, false),
];

const LAYERS_AFTER_COMMON: [&str; 6] = [
    "idea",
    "requirements",
    "ui",
    "architecture",
    "plan",
    "build",
];

/// The key of a role at work on a subject: a design-stage subject (`design`, an amendment) changes the
/// key of the roles whose layers depend on it.
pub fn key_for(subject: &str, role: &str) -> String {
    let design = subject == crate::roles::DESIGN;
    let amend = crate::roles::is_amendment(subject);
    match role {
        "designer" if design => "designer:design".into(),
        "designer" if amend => "designer:amendment".into(),
        "design-reviewer" if amend => "design-reviewer:amendment".into(),
        "uiux-verifier" if design || amend => "uiux-verifier:design".into(),
        r => r.to_string(),
    }
}

fn find(key: &str) -> Option<&'static Row> {
    TABLE.iter().find(|r| r.key == key).or_else(|| {
        let bare = key.split(':').next().unwrap_or(key);
        TABLE.iter().find(|r| r.key == bare)
    })
}

/// The design stages an amendment covers, from the records of its set (R-22, D-21): a stage with a
/// record in the set counts, the threats and the legal records belong to the architecture stage.
pub fn amend_scope(p: &Project, a: &crate::events::Amend) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for c in crate::amend::coverage(p, a).unwrap_or_default() {
        if c.records.is_empty() {
            continue;
        }
        let st = match c.stage {
            "threats" | "legal" => "architecture",
            s => s,
        };
        if let Some(known) = AMEND_STAGES.iter().copied().find(|x| *x == st) {
            if !out.contains(&known) {
                out.push(known);
            }
        }
    }
    out
}

/// Whether the key is one whose layers and templates follow the stages an amendment covers.
fn follows_amendment(key: &str) -> bool {
    matches!(
        key,
        "designer:amendment" | "design-reviewer:amendment" | "design-reviewer:agreement"
    )
}

/// The layers a role's brief carries, in the fixed order of a brief.
pub fn layers_for(key: &str) -> Vec<&'static str> {
    layers_in(key, None)
}

/// The same, where `scope` names the stages an amendment covers for a role that follows them.
pub fn layers_in(key: &str, scope: Option<&[&str]>) -> Vec<&'static str> {
    let stages: &[&str] = match scope {
        Some(sc) if follows_amendment(key) => sc,
        _ => find(key).map(|r| r.stages).unwrap_or(&[]),
    };
    LAYERS
        .iter()
        .copied()
        .filter(|l| COMMON.contains(l) || stages.contains(l))
        .collect()
}

/// What the rule section of a brief holds: its text, its size and the layers that had text.
#[derive(Debug, Default, Clone)]
pub struct Rules {
    pub text: String,
    pub bytes: usize,
    pub layers: Vec<String>,
}

/// The rule section of a role's brief, from the accepted text of the layers (T-11). Empty when all
/// the role's layers are empty.
pub fn rules_section(p: &Project, key: &str) -> Rules {
    rules_section_in(p, key, None)
}

fn rules_section_in(p: &Project, key: &str, scope: Option<&[&str]>) -> Rules {
    let space = p.space();
    let mut parts: Vec<(&str, String)> = Vec::new();
    for l in layers_in(key, scope) {
        let text = layer_text(p, space, l);
        if !text.trim().is_empty() {
            parts.push((l, text));
        }
    }
    if parts.is_empty() {
        return Rules::default();
    }
    let bytes: usize = parts.iter().map(|(_, x)| x.len()).sum();
    let names: Vec<&str> = parts.iter().map(|(l, _)| *l).collect();
    let mut md = format!("## {}\n\n", t("spacefiles.layers.title", &[]));
    if find(key).is_some_and(|r| r.judges) {
        md.push_str(&rules::judges_sentence());
        md.push_str("\n\n");
    }
    md.push_str(&t("spacefiles.layers.guidance", &[]));
    md.push_str("\n\n");
    if let Some(note) = rules::size_note(p, bytes, &names) {
        md.push_str(&note);
        md.push_str("\n\n");
    }
    for (l, text) in &parts {
        md.push_str(&format!(
            "### {}\n\n{}\n",
            t(&format!("spacefiles.layers.heading.{l}"), &[]),
            text.trim_end_matches('\n')
        ));
        md.push('\n');
    }
    Rules {
        text: md,
        bytes,
        layers: names.iter().map(|s| s.to_string()).collect(),
    }
}

/// The kind of a template file, from its place `templates/<kind>.md`; `None` for any other place.
pub fn template_kind(rel: &str) -> Option<&str> {
    let name = rel.strip_prefix("templates/")?;
    if name.contains('/') {
        return None;
    }
    name.strip_suffix(".md")
}

/// The templates a role's brief names, from the accepted text of the space.
fn templates_section(p: &Project, key: &str, scope: Option<&[&str]>) -> String {
    let Some(r) = find(key) else {
        return String::new();
    };
    let mut md = String::new();
    for kind in r.templates {
        if let (Some(sc), true) = (scope, follows_amendment(key)) {
            let st = crate::gates::stage_of_kind(kind);
            if !st.is_some_and(|s| sc.contains(&s)) {
                continue;
            }
        }
        let rel = format!("templates/{kind}.md");
        let Some(bytes) = accepted_text(p, p.space(), &rel) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.trim().is_empty() {
            continue;
        }
        md.push_str(&format!(
            "### {}\n\n{}\n\n",
            t(
                "spacefiles.templates.item",
                &[("kind", kind), ("path", &rel)]
            ),
            text.trim_end_matches('\n')
        ));
    }
    if md.is_empty() {
        return md;
    }
    format!(
        "## {}\n\n{}\n\n{md}",
        t("spacefiles.templates.title", &[]),
        t("spacefiles.templates.intro", &[])
    )
}

/// One document of a space and whether it is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doc {
    pub path: String,
    pub size: u64,
    /// `None` when the file is read; else the key of the reason it is not.
    pub not_read: Option<&'static str>,
}

/// Whether a document is read: plain text and Markdown only (R-21). The one list every view uses.
pub(crate) fn is_text_name(rel: &str) -> bool {
    let low = rel.to_ascii_lowercase();
    [".md", ".markdown", ".txt"]
        .iter()
        .any(|e| low.ends_with(e))
}

/// The documents of a space: each file of the folder with its size, and whether it is read. A file of
/// another kind is never opened (R-21); a plain text or Markdown file is read from its accepted text.
pub fn documents(p: &Project, space: &str) -> Vec<Doc> {
    let acc: BTreeMap<String, Accepted> = accepted(p, space).unwrap_or_default();
    acc.iter()
        .filter(|(k, _)| k.starts_with("documents/"))
        .map(|(k, a)| {
            let not_read = if !is_text_name(k) {
                Some("spacefiles.documents.reason.kind")
            } else {
                match accepted_text(p, space, k) {
                    Some(b) if std::str::from_utf8(&b).is_ok() && !b.contains(&0) => None,
                    _ => Some("spacefiles.documents.reason.text"),
                }
            };
            Doc {
                path: k.clone(),
                size: a.size,
                not_read,
            }
        })
        .collect()
}

/// The line of a document, as the brief and `bf space show` print it.
pub fn doc_line(d: &Doc) -> String {
    let size = d.size.to_string();
    match d.not_read {
        None => t(
            "spacefiles.documents.read",
            &[("path", &d.path), ("size", &size)],
        ),
        Some(reason) => t(
            "spacefiles.documents.not_read",
            &[
                ("path", &d.path),
                ("size", &size),
                ("reason", &t(reason, &[])),
            ],
        ),
    }
}

fn collect_strings(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(x) => out.push(x.clone()),
        serde_json::Value::Array(a) => a.iter().for_each(|x| collect_strings(x, out)),
        serde_json::Value::Object(o) => o.values().for_each(|x| collect_strings(x, out)),
        _ => {}
    }
}

/// The documents of the space a record's text names, each with whether it is missing from the folder
/// (R-21). A file is named by its path (`documents/<file>`) or by its file name alone; a path under
/// `documents/` that is not in the folder is named as missing.
pub fn named_documents(p: &Project, space: &str, rec: &serde_json::Value) -> Vec<(String, bool)> {
    let docs = documents(p, space);
    let mut strings = Vec::new();
    collect_strings(rec, &mut strings);
    let mut out: Vec<(String, bool)> = Vec::new();
    for s in &strings {
        for tok in s.split(|c: char| !(c.is_ascii_alphanumeric() || "._/-".contains(c))) {
            let tok = tok.trim_end_matches('.');
            if tok.is_empty() {
                continue;
            }
            let hit = docs.iter().find(|d| {
                d.path == tok || d.path.strip_prefix("documents/").is_some_and(|n| n == tok)
            });
            let entry = match hit {
                Some(d) => (d.path.clone(), false),
                None if tok.starts_with("documents/") && tok.len() > "documents/".len() => {
                    (tok.to_string(), true)
                }
                None => continue,
            };
            if !out.contains(&entry) {
                out.push(entry);
            }
        }
    }
    out
}

/// The lines a gate view puts under a record that names documents of the space.
pub fn named_document_lines(p: &Project, space: &str, rec: &serde_json::Value) -> Vec<String> {
    named_documents(p, space, rec)
        .into_iter()
        .map(|(path, missing)| {
            let key = if missing {
                "spacefiles.documents.named_missing"
            } else {
                "spacefiles.documents.named"
            };
            t(key, &[("path", &path)])
        })
        .collect()
}

fn documents_section(p: &Project, key: &str) -> String {
    if !find(key).is_some_and(|r| r.documents) {
        return String::new();
    }
    let docs = documents(p, p.space());
    if docs.is_empty() {
        return String::new();
    }
    let mut md = format!(
        "## {}\n\n{}\n\n",
        t("spacefiles.documents.title", &[]),
        t("spacefiles.documents.intro", &[])
    );
    for d in &docs {
        md.push_str(&doc_line(d));
        md.push('\n');
    }
    md.push('\n');
    md
}

/// The sections a brief of the role carries from the space's files, as Markdown to put into the brief
/// (H-17): the rule layers, then the templates and the documents. Called from `run/brief.rs`,
/// `roles.rs` and `roles/design.rs`. The key is the role's name or `name:stage`; see `key_for`.
pub fn brief_sections(p: &Project, role: &str) -> String {
    brief_sections_in(p, role, None)
}

/// The sections of a brief of an amendment's role: the layers and templates are those of the stages
/// the amendment covers (R-22, D-21).
pub fn brief_sections_amend(p: &Project, role: &str, a: &crate::events::Amend) -> String {
    let scope = amend_scope(p, a);
    brief_sections_in(p, role, Some(&scope))
}

fn brief_sections_in(p: &Project, role: &str, scope: Option<&[&str]>) -> String {
    let mut md = rules_section_in(p, role, scope).text;
    md.push_str(&templates_section(p, role, scope));
    md.push_str(&documents_section(p, role));
    md
}

/// The size and the layers a brief of the role carries, for the event of the brief (R-22, T-11).
pub fn brief_facts(p: &Project, role: &str) -> serde_json::Value {
    let r = rules_section(p, role);
    serde_json::json!({"rules_bytes": r.bytes, "rules_layers": r.layers})
}

/// The same for a brief of an amendment's role: the layers are those of the stages the amendment covers,
/// as `brief_sections_amend` reads them.
pub fn brief_facts_amend(p: &Project, role: &str, a: &crate::events::Amend) -> serde_json::Value {
    let scope = amend_scope(p, a);
    let r = rules_section_in(p, role, Some(&scope));
    serde_json::json!({"rules_bytes": r.bytes, "rules_layers": r.layers})
}

/// The facts of the brief of `role` on `subject`: an amendment's scope applies where the key follows it.
pub fn brief_facts_of(p: &Project, subject: &str, role: &str) -> serde_json::Value {
    let key = key_for(subject, role);
    if follows_amendment(&key) {
        if let Ok(st) = crate::events::replay(p) {
            if let Some(a) = st.amends.iter().find(|a| a.id == subject) {
                return brief_facts_amend(p, &key, a);
            }
        }
    }
    brief_facts(p, &key)
}

/// Record the event of a brief written outside `run/brief.rs`: its size and layers (R-22, T-11). The
/// event is `brief.written`, as in `run/brief.rs`; its role is never `reviewer`, so the reviewer-brief
/// check of `run/brief.rs` never reads it.
pub fn record_brief_rules(
    p: &Project,
    subject: &str,
    role: &str,
    file: &str,
    facts: serde_json::Value,
) -> crate::refusal::R<()> {
    let mut data = serde_json::json!({"subject": subject, "role": role, "brief": file});
    if let (Some(d), Some(f)) = (data.as_object_mut(), facts.as_object()) {
        d.extend(f.clone());
    }
    crate::events::append(p, "brief.written", data)?;
    Ok(())
}

/// The lines `bf roles show` and `bf space show` print for a role: its layers in order.
pub fn layers_line(key: &str) -> String {
    layers_for(key)
        .iter()
        .map(|l| t(&format!("spacefiles.layers.heading.{l}"), &[]))
        .collect::<Vec<_>>()
        .join(", ")
}

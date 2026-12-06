//! The design-review part of the roles (C-24): what the design reviewer reads for each kind of review
//! and how its brief is written. The role itself is in the table of `roles.rs`.
//!
//! This file also holds the tokens and briefs of the agents that work on an amendment (R-98, R-99): the
//! design reviewer of one kind, the stage agents, and the general designer's split of an amendment
//! into stages. `cli/review.rs` calls it.

use crate::checks::{kind_records, ReviewKind};
use crate::events::{self, Amend};
use crate::refusal::{refuse, Fail, R};
use crate::run;
use crate::schema;
use crate::store::{s, str_list, Project};
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The role file of the design reviewer: its rules per kind are read from it, so the brief and the
/// file never differ.
const ROLE_FILE: &str = include_str!("../../../../harness/claude/agents/design-reviewer.md");

/// The stages an amendment can be split into, in the order they are filled.
pub const STAGES: [&str; 6] = [
    "requirements",
    "ui",
    "architecture",
    "threats",
    "legal",
    "plan",
];

/// The roles that draft a stage, and the one reviewer that is a stage agent of the UI/UX stage.
fn stage_roles(stage: &str) -> &'static [&'static str] {
    match stage {
        "requirements" | "architecture" | "plan" => &["designer"],
        "ui" => &["uiux-designer", "uiux-verifier"],
        "legal" => &["lawyer"],
        "threats" => &["security-expert"],
        _ => &[],
    }
}

/// Whether the role judges a stage instead of drafting it.
fn is_reviewing_role(role: &str) -> bool {
    role == "uiux-verifier"
}

fn what_to_draft(stage: &str) -> String {
    match stage {
        "requirements" => strings::t("sweep_core.roles_design.what_to_draft.1", &[]),
        "ui" => strings::t("sweep_core.roles_design.what_to_draft.2", &[]),
        "architecture" => strings::t("sweep_core.roles_design.what_to_draft.3", &[]),
        "threats" => strings::t("sweep_core.roles_design.what_to_draft.4", &[]),
        "legal" => strings::t("sweep_core.roles_design.what_to_draft.5", &[]),
        "plan" => strings::t("sweep_core.roles_design.what_to_draft.6", &[]),
        _ => String::new(),
    }
}

fn bad_amend(what: &str, because: String, step: &str) -> Fail {
    refuse(
        what.to_string(),
        because,
        &[step],
        &strings::t("sweep_core.roles_design.bad_amend.1", &[]),
    )
}

/// The amendment `id`, when it is open (not approved, not withdrawn) and not a plan repair.
fn open_amend(p: &Project, id: &str) -> R<Amend> {
    let st = events::require_chain(p)?;
    let what = strings::t(
        "sweep_core.roles_design.open_amend.1",
        &[("id", &id.to_string())],
    );
    let Some(a) = st.amends.iter().find(|a| a.id == id) else {
        return Err(bad_amend(
            &what,
            strings::t("sweep_core.roles_design.open_amend.2", &[]).into(),
            &strings::t("sweep_core.roles_design.open_amend.3", &[]),
        ));
    };
    if !matches!(a.status.as_str(), "open" | "narrowed") {
        return Err(bad_amend(
            &what,
            strings::t(
                "sweep_core.roles_design.open_amend.4",
                &[("id", &id.to_string()), ("status", &a.status.to_string())],
            ),
            &strings::t("sweep_core.roles_design.open_amend.5", &[]),
        ));
    }
    if crate::amend::is_repair(a) {
        return Err(bad_amend(
            &what,
            strings::t(
                "sweep_core.roles_design.open_amend.6",
                &[("id", &id.to_string())],
            ),
            &strings::t("sweep_core.roles_design.open_amend.7", &[]),
        ));
    }
    Ok(a.clone())
}

fn subject_id(subject: &str) -> R<()> {
    match schema::parse_id(subject) {
        Some(("A", _)) => Ok(()),
        _ => Err(bad_amend(
            &strings::t(
                "sweep_core.roles_design.subject_id.1",
                &[("subject", &subject.to_string())],
            ),
            strings::t("sweep_core.roles_design.subject_id.2", &[]).into(),
            &strings::t("sweep_core.roles_design.subject_id.3", &[]),
        )),
    }
}

/// The kind a design reviewer judges: a kind of a design gate, or of an amendment when `amend`.
fn review_kind(kind: &str, amend: bool) -> R<&'static str> {
    let r = super::get("design-reviewer").expect("the design reviewer is in the table");
    let found = if amend {
        r.amendment_kinds
            .iter()
            .copied()
            .chain(["agreement"])
            .find(|k| *k == kind)
    } else {
        r.kinds.iter().copied().find(|k| *k == kind)
    };
    found.ok_or_else(|| {
        let list: Vec<&str> = if amend {
            r.amendment_kinds
                .iter()
                .copied()
                .chain(["agreement"])
                .collect()
        } else {
            r.kinds.to_vec()
        };
        bad_amend(
            &strings::t(
                "sweep_core.roles_design.review_kind.1",
                &[("kind", &kind.to_string())],
            ),
            strings::t(
                "sweep_core.roles_design.review_kind.2",
                &[
                    ("v1", &list.join(", ").to_string()),
                    (
                        "v2",
                        &(if amend {
                            strings::t("sweep_core.roles_design.review_kind.3", &[])
                        } else {
                            strings::t("sweep_core.roles_design.review_kind.4", &[])
                        })
                        .to_string(),
                    ),
                ],
            ),
            &(if amend {
                strings::t("sweep_core.roles_design.review_kind.5", &[])
            } else {
                strings::t("sweep_core.roles_design.review_kind.6", &[])
            }),
        )
    })
}

fn key_of_kind(subject: &str, kind: &str) -> String {
    format!("{subject}:design-reviewer:{kind}")
}

/// `bf review token <kind> [--subject A-n]`: the token of the design reviewer of one kind.
pub fn issue_kind_token(p: &Project, kind: &str, subject: Option<&str>) -> R<Value> {
    let subj = match subject {
        Some(a) => {
            subject_id(a)?;
            open_amend(p, a)?;
            a
        }
        None => super::DESIGN,
    };
    let kind = review_kind(kind, subject.is_some())?;
    let token = run::issue_token(p, &key_of_kind(subj, kind))?;
    Ok(json!({"subject": subj, "role": "design-reviewer", "kind": kind, "token": token}))
}

/// The splits the log holds: amendment -> stage -> IDs.
fn splits(p: &Project, amend: &str) -> R<BTreeMap<String, Vec<String>>> {
    let log = events::load_log(p)?;
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for ev in &log.events {
        if ev["kind"] == "amend.split" && ev["amendment"] == amend {
            if let Some(o) = ev["stages"].as_object() {
                for (st, ids) in o {
                    out.insert(st.clone(), str_list(&json!({"x": ids}), "x"));
                }
            }
        }
    }
    Ok(out)
}

/// Whether the split of `amend` gave `id` to `stage`: what a stage agent may put (U-70's acceptance of
/// design records calls it). False when there is no split, the stage was not named or the ID is not its.
pub fn stage_may_put(p: &Project, amend: &str, stage: &str, id: &str) -> bool {
    splits(p, amend)
        .map(|m| {
            m.get(stage)
                .map(|ids| ids.iter().any(|i| i == id))
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// `bf review token --subject A-n --stage <stage> --role <role>`: the token of a stage agent.
pub fn issue_stage_token(p: &Project, amend: &str, stage: &str, role: &str) -> R<Value> {
    subject_id(amend)?;
    if !STAGES.contains(&stage) {
        return Err(bad_amend(
            &strings::t(
                "sweep_core.roles_design.issue_stage_token.1",
                &[("stage", &stage.to_string())],
            ),
            strings::t(
                "sweep_core.roles_design.issue_stage_token.2",
                &[("v1", &STAGES.join(", ").to_string())],
            ),
            &strings::t("sweep_core.roles_design.issue_stage_token.3", &[]),
        ));
    }
    if !stage_roles(stage).contains(&role) {
        return Err(bad_amend(
            &strings::t(
                "sweep_core.roles_design.issue_stage_token.4",
                &[("role", &role.to_string()), ("stage", &stage.to_string())],
            ),
            strings::t(
                "sweep_core.roles_design.issue_stage_token.5",
                &[
                    ("stage", &stage.to_string()),
                    (
                        "v2",
                        &stage_roles(stage)
                            .join(&strings::t("sweep_core.joiner.or", &[]))
                            .to_string(),
                    ),
                ],
            ),
            &strings::t("sweep_core.roles_design.issue_stage_token.6", &[]),
        ));
    }
    open_amend(p, amend)?;
    if !is_reviewing_role(role) {
        let split = splits(p, amend)?;
        if !split.contains_key(stage) {
            return Err(bad_amend(
                &strings::t(
                    "sweep_core.roles_design.issue_stage_token.7",
                    &[
                        ("role", &role.to_string()),
                        ("stage", &stage.to_string()),
                        ("amend", &amend.to_string()),
                    ],
                ),
                if split.is_empty() {
                    strings::t("sweep_core.roles_design.issue_stage_token.8", &[]).to_string()
                } else {
                    strings::t(
                        "sweep_core.roles_design.issue_stage_token.9",
                        &[("amend", &amend.to_string()), ("stage", &stage.to_string())],
                    )
                },
                &strings::t("sweep_core.roles_design.issue_stage_token.10", &[]),
            ));
        }
        let log = events::load_log(p)?;
        if log.events.iter().any(|e| {
            e["kind"] == "review.stage-token" && e["amend"] == amend && e["stage"] == stage
        }) {
            return Err(bad_amend(
                &strings::t(
                    "sweep_core.roles_design.issue_stage_token.11",
                    &[("stage", &stage.to_string()), ("amend", &amend.to_string())],
                ),
                strings::t("sweep_core.roles_design.issue_stage_token.12", &[]).into(),
                &strings::t("sweep_core.roles_design.issue_stage_token.13", &[]),
            ));
        }
        events::append(
            p,
            "review.stage-token",
            json!({"amend": amend, "stage": stage, "role": role}),
        )?;
        p.write_guard()?;
    }
    let token = run::issue_token(p, &format!("{amend}:{role}:{stage}"))?;
    Ok(json!({"subject": amend, "role": role, "stage": stage, "token": token}))
}

/// `bf review split <A-n> --stage <stage>=<ID,ID>... --token <t>`: the general designer's split.
pub fn split(p: &Project, amend: &str, stages: &[String], token: Option<&str>) -> R<Value> {
    subject_id(amend)?;
    let a = open_amend(p, amend)?;
    if !run::holds_token(p, &format!("{amend}:designer"), token) {
        return Err(bad_amend(
            &strings::t(
                "sweep_core.roles_design.split.1",
                &[("amend", &amend.to_string())],
            ),
            strings::t("sweep_core.roles_design.split.2", &[]).into(),
            &strings::t("sweep_core.roles_design.split.3", &[]),
        ));
    }
    if stages.is_empty() {
        return Err(bad_amend(
            &strings::t(
                "sweep_core.roles_design.split.1",
                &[("amend", &amend.to_string())],
            ),
            strings::t("sweep_core.roles_design.split.4", &[]).into(),
            &strings::t("sweep_core.roles_design.split.5", &[]),
        ));
    }
    let have = splits(p, amend)?;
    let mut new: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut given: Vec<String> = have.values().flatten().cloned().collect();
    for spec in stages {
        let what = strings::t(
            "sweep_core.roles_design.split.6",
            &[("amend", &amend.to_string()), ("spec", &spec.to_string())],
        );
        let Some((stage, ids)) = spec.split_once('=') else {
            return Err(bad_amend(
                &what,
                strings::t("sweep_core.roles_design.split.7", &[]).into(),
                &strings::t("sweep_core.roles_design.split.8", &[]),
            ));
        };
        if !STAGES.contains(&stage) {
            return Err(bad_amend(
                &what,
                strings::t(
                    "sweep_core.roles_design.split.9",
                    &[
                        ("stage", &stage.to_string()),
                        ("v2", &STAGES.join(", ").to_string()),
                    ],
                ),
                &strings::t("sweep_core.roles_design.split.10", &[]),
            ));
        }
        if have.contains_key(stage) || new.contains_key(stage) {
            return Err(bad_amend(
                &what,
                strings::t(
                    "sweep_core.roles_design.split.11",
                    &[("stage", &stage.to_string())],
                ),
                &strings::t("sweep_core.roles_design.split.12", &[]),
            ));
        }
        let ids: Vec<String> = ids
            .split(',')
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect();
        if ids.is_empty() {
            return Err(bad_amend(
                &what,
                strings::t("sweep_core.roles_design.split.13", &[]).into(),
                &strings::t("sweep_core.roles_design.split.14", &[]),
            ));
        }
        for id in &ids {
            if !a.ids.contains(id) {
                return Err(bad_amend(
                    &what,
                    strings::t(
                        "sweep_core.roles_design.split.15",
                        &[
                            ("id", &id.to_string()),
                            ("amend", &amend.to_string()),
                            ("v3", &a.ids.join(", ").to_string()),
                        ],
                    ),
                    &strings::t("sweep_core.roles_design.split.16", &[]),
                ));
            }
            if given.contains(id) {
                return Err(bad_amend(
                    &what,
                    strings::t(
                        "sweep_core.roles_design.split.17",
                        &[("id", &id.to_string())],
                    ),
                    &strings::t("sweep_core.roles_design.split.18", &[]),
                ));
            }
            given.push(id.clone());
        }
        new.insert(stage.to_string(), ids);
    }
    events::append(p, "amend.split", json!({"amendment": amend, "stages": new}))?;
    p.write_guard()?;
    Ok(json!({"amend": amend, "split": new}))
}

// ---- briefs ----

fn pretty_record(content: &str) -> String {
    match serde_json::from_str::<Value>(content) {
        Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_else(|_| content.to_string()),
        Err(_) => content.to_string(),
    }
}

/// The rules of one kind, as the role file lists them.
fn kind_rule(kind: &str) -> String {
    let head = format!("- **{kind}**");
    let mut out = String::new();
    let mut on = false;
    for line in ROLE_FILE.lines() {
        if line.starts_with(&head) {
            on = true;
        } else if on
            && (line.starts_with("- **") || line.starts_with('#') || line.trim().is_empty())
        {
            break;
        }
        if on {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// The section of the role file about asking for a stage review.
fn asking_rule() -> String {
    let mut out = String::new();
    let mut on = false;
    for line in ROLE_FILE.lines() {
        if line.starts_with("## Asking for a stage review") {
            on = true;
            continue;
        }
        if on && line.starts_with("## ") {
            break;
        }
        if on {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.trim().to_string()
}

fn limits_and_tier(p: &Project) -> String {
    strings::t(
        "sweep_core.roles_design.limits_and_tier.1",
        &[
            ("designer", &p.policy.tiers.designer.to_string()),
            ("designer_2", &p.policy.efforts.designer.to_string()),
            ("max_rounds", &p.policy.limits.max_rounds.to_string()),
            ("idle_minutes", &p.policy.limits.idle_minutes.to_string()),
        ],
    )
}

/// The record as committed before the amendment, if it was; the text of the file now.
fn before_after(p: &Project, id: &str) -> (Option<String>, Option<String>) {
    let path = p.records_dir().join(format!("{id}.toml"));
    let rel = p.layout.root_relative(&path);
    let now = std::fs::read_to_string(&path).ok();
    let before = crate::gitx::run(&p.root, &["show", &format!("HEAD:{rel}")], &[])
        .ok()
        .filter(|o| o.ok)
        .map(|o| o.stdout);
    (before, now)
}

fn stages_of_kind(kind: &str) -> &'static [&'static str] {
    match kind {
        "idea" => &["idea"],
        "requirements" => &["requirements"],
        "architecture" => &["architecture"],
        "legal" => &["architecture", "legal"],
        "plan" => &["plan"],
        _ => &["requirements", "ui", "architecture", "legal", "plan"],
    }
}

fn is_open_finding(f: &Value) -> bool {
    matches!(f["outcome"].as_str(), None | Some("open"))
}

/// `bf review brief <kind> [--subject A-n]`: the brief of the design reviewer of one kind.
pub fn brief_kind(p: &Project, kind: &str, subject: Option<&str>) -> R<PathBuf> {
    let amend = match subject {
        Some(a) => {
            subject_id(a)?;
            Some(open_amend(p, a)?)
        }
        None => None,
    };
    let kind = review_kind(kind, amend.is_some())?;
    let subj = subject.unwrap_or(super::DESIGN);
    let rk = ReviewKind::parse(kind).unwrap_or(ReviewKind::Amendment);
    let set: Option<Vec<String>> = amend.as_ref().map(|a| {
        let mut v = a.ids.clone();
        v.extend(a.touched.iter().cloned());
        v.sort();
        v.dedup();
        v
    });
    let recs = kind_records(p, rk, set.as_deref())?;
    let names: Vec<&str> = recs.iter().map(|(n, _)| n.as_str()).collect();
    let r = super::get("design-reviewer").expect("the design reviewer is in the table");
    let mut md = strings::t(
        "sweep_core.roles_design.brief_kind.1",
        &[("subj", &subj.to_string()), ("kind", &kind.to_string())],
    );
    md.push_str(&strings::t(
        "sweep_core.roles_design.brief_kind.2",
        &[
            ("summary_text", &r.summary_text().to_string()),
            ("kind", &kind.to_string()),
        ],
    ));
    md.push_str(&strings::t("sweep_core.roles_design.brief_kind.3", &[]));
    if recs.is_empty() {
        md.push_str(&strings::t("sweep_core.roles_design.brief_kind.4", &[]));
    }
    for (name, content) in &recs {
        md.push_str(&format!(
            "### {name}\n\n```\n{}\n```\n\n",
            pretty_record(content)
        ));
    }
    if let (Some(a), Some(set)) = (&amend, &set) {
        md.push_str(&strings::t(
            "sweep_core.roles_design.brief_kind.5",
            &[
                ("id", &a.id.to_string()),
                ("v2", &set.join(", ").to_string()),
            ],
        ));
        md.push_str(&strings::t("sweep_core.roles_design.brief_kind.6", &[]));
        for id in set {
            let (before, now) = before_after(p, id);
            match (&before, &now) {
                (Some(b), Some(n)) if b == n => md.push_str(&strings::t(
                    "sweep_core.roles_design.brief_kind.7",
                    &[("id", &id.to_string())],
                )),
                (b, n) => {
                    md.push_str(&strings::t_raw(
                        "sweep_core.roles_design.brief_kind.before_after",
                        &[
                            ("id", &id.to_string()),
                            (
                                "before",
                                b.as_deref()
                                    .unwrap_or(&strings::t(
                                        "sweep_core.roles_design.brief_kind.8",
                                        &[],
                                    ))
                                    .trim_end(),
                            ),
                            (
                                "after",
                                n.as_deref()
                                    .unwrap_or(&strings::t(
                                        "sweep_core.roles_design.brief_kind.9",
                                        &[],
                                    ))
                                    .trim_end(),
                            ),
                        ],
                    ));
                }
            }
        }
        md.push_str(&strings::t("sweep_core.roles_design.brief_kind.10", &[]));
        let mut any = false;
        for (name, content) in &recs {
            if let Ok(v) = serde_json::from_str::<Value>(content) {
                if v["kind"] == "decision" && v.get("stage").is_some() {
                    md.push_str(&strings::t(
                        "sweep_core.roles_design.brief_kind.24",
                        &[
                            ("name", &name.to_string()),
                            ("v2", &s(&v, "stage").to_string()),
                            ("v3", &s(&v, "title").to_string()),
                        ],
                    ));
                    any = true;
                }
            }
        }
        if !any {
            md.push_str(&strings::t("sweep_core.brief.none_line", &[]));
        }
        md.push_str(&strings::t("sweep_core.roles_design.brief_kind.11", &[]));
        let mut lines = 0;
        if let Some(o) = a.impact.as_object() {
            for (k, v) in o {
                let ids = str_list(&json!({"x": v}), "x");
                if !ids.is_empty() {
                    md.push_str(&format!("- {k}: {}\n", ids.join(", ")));
                    lines += 1;
                }
            }
        }
        if lines == 0 {
            md.push_str(&strings::t("sweep_core.brief.none_line", &[]));
        }
        md.push_str(&strings::t("sweep_core.roles_design.brief_kind.12", &[]));
        let sp = splits(p, &a.id)?;
        if sp.is_empty() {
            md.push_str(&strings::t("sweep_core.roles_design.brief_kind.13", &[]));
        }
        for (st, ids) in &sp {
            md.push_str(&format!("- {st}: {}\n", ids.join(", ")));
        }
        md.push('\n');
    }
    // The records they link to that the review does not judge.
    md.push_str(&strings::t("sweep_core.roles_design.brief_kind.14", &[]));
    let mut linked: Vec<String> = Vec::new();
    for (_, content) in &recs {
        if let Ok(v) = serde_json::from_str::<Value>(content) {
            for l in str_list(&v, "links") {
                if !names.contains(&l.as_str()) && !linked.contains(&l) {
                    linked.push(l);
                }
            }
        }
    }
    linked.sort();
    let mut any = false;
    for id in &linked {
        if crate::intent_links::parse(id).is_some() {
            // A record of another intent of the space, read and never written.
            if let Some(block) = crate::intent_links::brief_block(p, id) {
                any = true;
                md.push_str(&block);
            }
        } else if let Some(rec) = p.get_record(id)? {
            any = true;
            md.push_str(&format!(
                "### {id}\n\n```\n{}\n```\n\n",
                serde_json::to_string_pretty(&rec).unwrap_or_default()
            ));
        }
    }
    if !any {
        md.push_str(&strings::t("sweep_core.brief.none_dot_blank", &[]));
    }
    md.push_str(&strings::t("sweep_core.roles_design.brief_kind.15", &[]));
    let stages = stages_of_kind(kind);
    let mut any = false;
    for q in p.list_records(schema::kind_by_name("question"))? {
        if stages.contains(&s(&q, "stage")) {
            any = true;
            let ans = if q.get("answer").is_some() {
                crate::store::answer_text(&q)
            } else {
                strings::t("sweep_core.roles_design.brief_kind.16", &[]).to_string()
            };
            md.push_str(&format!("- {} {}: {}\n", s(&q, "id"), s(&q, "title"), ans));
        }
    }
    if !any {
        md.push_str(&strings::t("sweep_core.brief.none_dot", &[]));
    }
    // The open and the earlier findings of the kind.
    let mine = |f: &Value| -> bool {
        match subject {
            Some(a) => {
                s(f, "amendment") == a
                    && (matches!(kind, "amendment" | "agreement")
                        || s(f, "asks") == kind
                        || s(f, "gate") == kind)
            }
            None => s(f, "gate") == kind,
        }
    };
    let findings: Vec<Value> = p
        .list_records(schema::kind_by_name("finding"))?
        .into_iter()
        .filter(mine)
        .collect();
    for (title, open) in [
        (
            &strings::t("sweep_core.roles_design.brief_kind.17", &[]),
            true,
        ),
        (
            &strings::t("sweep_core.roles_design.brief_kind.18", &[]),
            false,
        ),
    ] {
        md.push_str(&format!("\n## {title}\n\n"));
        let mut any = false;
        for f in findings.iter().filter(|f| is_open_finding(f) == open) {
            any = true;
            md.push_str(&format!(
                "- {} [{}] {} ({})\n",
                s(f, "id"),
                s(f, "severity"),
                s(f, "title"),
                if s(f, "outcome").is_empty() {
                    "open"
                } else {
                    s(f, "outcome")
                }
            ));
        }
        if !any {
            md.push_str(&strings::t("sweep_core.brief.none_dot", &[]));
        }
    }
    md.push_str(&strings::t("sweep_core.roles_design.brief_kind.19", &[]));
    for x in r.writes_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&strings::t("sweep_core.brief.run_head", &[]));
    for x in r.runs_list() {
        md.push_str(&format!("- `{x}`\n"));
    }
    md.push_str(&strings::t("sweep_core.roles_design.brief_kind.20", &[]));
    md.push_str(&kind_rule(kind));
    if subject.is_some() {
        if kind == "amendment" {
            md.push_str(&strings::t(
                "sweep_core.roles_design.brief_kind.21",
                &[("asking_rule", &asking_rule().to_string())],
            ));
        } else {
            md.push_str(&strings::t("sweep_core.roles_design.brief_kind.22", &[]));
        }
    }
    md.push_str(&design_only_section(true));
    md.push('\n');
    let rkey = format!("design-reviewer:{kind}");
    let facts = match &amend {
        Some(a) => {
            md.push_str(&crate::spacefiles::layers::brief_sections_amend(
                p, &rkey, a,
            ));
            crate::spacefiles::layers::brief_facts_amend(p, &rkey, a)
        }
        None => {
            md.push_str(&crate::spacefiles::brief_sections(p, &rkey));
            crate::spacefiles::layers::brief_facts(p, &rkey)
        }
    };
    md.push_str(&crate::knowledge::brief_section(p, "design-reviewer"));
    md.push_str(&limits_and_tier(p));
    md.push_str(&strings::t("sweep_core.roles_design.brief_kind.23", &[]));
    let path = p
        .briefs_dir()
        .join(format!("{subj}-design-reviewer-{kind}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    crate::spacefiles::layers::record_brief_rules(
        p,
        subj,
        "design-reviewer",
        &format!("{subj}-design-reviewer-{kind}.md"),
        facts,
    )?;
    Ok(path)
}

/// `bf review brief <stage> --subject A-n --role <role>`: the brief of a stage agent.
pub fn brief_stage(p: &Project, stage: &str, amend: &str, role: Option<&str>) -> R<PathBuf> {
    subject_id(amend)?;
    let a = open_amend(p, amend)?;
    let role = match role.or_else(|| stage_roles(stage).first().copied()) {
        Some(r) if stage_roles(stage).contains(&r) => r,
        _ => {
            return Err(bad_amend(
                &strings::t(
                    "sweep_core.roles_design.brief_stage.1",
                    &[("stage", &stage.to_string())],
                ),
                strings::t(
                    "sweep_core.roles_design.brief_stage.2",
                    &[("v1", &STAGES.join(", ").to_string())],
                ),
                &strings::t("sweep_core.roles_design.brief_stage.3", &[]),
            ))
        }
    };
    let r = super::get(role).expect("a stage role is in the table");
    let split = splits(p, amend)?;
    let ids: Vec<String> = if is_reviewing_role(role) {
        vec![]
    } else {
        match split.get(stage) {
            Some(ids) => ids.clone(),
            None => {
                return Err(bad_amend(
                    &strings::t(
                        "sweep_core.roles_design.brief_stage.4",
                        &[
                            ("role", &role.to_string()),
                            ("stage", &stage.to_string()),
                            ("amend", &amend.to_string()),
                        ],
                    ),
                    strings::t("sweep_core.roles_design.brief_stage.5", &[]).into(),
                    &strings::t("sweep_core.roles_design.brief_stage.6", &[]),
                ))
            }
        }
    };
    let mut md = strings::t(
        "sweep_core.roles_design.brief_stage.7",
        &[
            ("amend", &amend.to_string()),
            ("role", &role.to_string()),
            ("stage", &stage.to_string()),
        ],
    );
    md.push_str(&strings::t(
        "sweep_core.roles_design.brief_stage.8",
        &[
            ("summary_text", &r.summary_text().to_string()),
            ("stage", &stage.to_string()),
            ("amend", &amend.to_string()),
        ],
    ));
    md.push_str(&strings::t(
        "sweep_core.roles_design.brief_stage.9",
        &[("v1", &what_to_draft(stage).to_string())],
    ));
    md.push_str(&strings::t("sweep_core.roles_design.brief_stage.10", &[]));
    if ids.is_empty() {
        md.push_str(&strings::t("sweep_core.roles_design.brief_stage.11", &[]));
    }
    for id in &ids {
        md.push_str(&format!("- {id}\n"));
    }
    md.push_str(&strings::t(
        "sweep_core.roles_design.brief_stage.12",
        &[("v1", &a.ids.join(", ").to_string())],
    ));
    for id in ids.iter().chain(if ids.is_empty() {
        a.ids.iter()
    } else {
        [].iter()
    }) {
        match p.get_record(id)? {
            Some(rec) => md.push_str(&format!(
                "### {id}\n\n```\n{}\n```\n\n",
                serde_json::to_string_pretty(&rec).unwrap_or_default()
            )),
            None => md.push_str(&strings::t(
                "sweep_core.roles_design.brief_stage.13",
                &[("id", &id.to_string())],
            )),
        }
    }
    // The approved records of other intents that these records link to.
    let mut mine: Vec<Value> = Vec::new();
    for id in ids.iter().chain(a.ids.iter()) {
        if let Some(rec) = p.get_record(id)? {
            mine.push(rec);
        }
    }
    md.push_str(&crate::intent_links::brief_section(p, &mine));
    md.push_str(&strings::t("sweep_core.roles_design.brief_stage.14", &[]));
    for x in r.reads_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&strings::t("sweep_core.brief.write_head", &[]));
    if r.writes_list().is_empty() || is_reviewing_role(role) {
        md.push_str(&strings::t("sweep_core.brief.nothing_line", &[]));
    } else {
        for x in r.writes_list() {
            md.push_str(&format!("- {x}\n"));
        }
    }
    md.push_str(&strings::t("sweep_core.brief.run_head", &[]));
    for x in r.runs_list() {
        md.push_str(&format!("- `{x}`\n"));
    }
    md.push_str(&design_only_section(is_reviewing_role(role)));
    md.push('\n');
    let key = match role {
        "designer" => format!("designer:{stage}"),
        "uiux-verifier" => "uiux-verifier:design".to_string(),
        r => r.to_string(),
    };
    md.push_str(&crate::spacefiles::brief_sections(p, &key));
    let facts = crate::spacefiles::layers::brief_facts(p, &key);
    md.push_str(&crate::knowledge::brief_section(p, role));
    md.push_str(&limits_and_tier(p));
    md.push_str(&strings::t("sweep_core.roles_design.brief_stage.15", &[]));
    let path = p.briefs_dir().join(format!("{amend}-{role}-{stage}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    crate::spacefiles::layers::record_brief_rules(
        p,
        amend,
        role,
        &format!("{amend}-{role}-{stage}.md"),
        facts,
    )?;
    Ok(path)
}

/// The brief's section that tells a designer or a design reviewer to design and judge only (D-111).
pub fn design_only_section(reviewer: bool) -> String {
    let key = if reviewer {
        "guard_design.brief.reviewer"
    } else {
        "guard_design.brief.designer"
    };
    format!(
        "\n## {}\n\n{}\n",
        crate::strings::t("guard_design.brief.title", &[]),
        crate::strings::t(key, &[]).trim()
    )
}

/// Whether `name` is a stage of a split that no kind of design review carries (`ui`, `threats`).
pub fn stage_only(name: &str) -> bool {
    STAGES.contains(&name) && review_kind(name, true).is_err()
}

/// The brief of the designer of a checkpoint fix (H-10, R-64): the checkpoint, where its code is, the
/// review's report, the findings filed, the records the checkpoint proves and the rule layers it is
/// given. It names no note of code knowledge: the fix is designed from the findings and the code.
pub fn fix_designer_brief(
    p: &Project,
    checkpoint: &str,
    report: &str,
    layers: &[(String, String)],
) -> R<PathBuf> {
    use crate::strings::t;
    let role = "fix-designer";
    let r = crate::roles::get(role).expect("the fix designer is a role");
    let pl = crate::plan::load(p)?;
    let Some(kr) = pl.checkpoint(checkpoint) else {
        return Err(crate::refusal::refuse_owned(
            t(
                "briefs_roles.fixdesigner.no_checkpoint.what",
                &[("k", checkpoint)],
            ),
            t("briefs_roles.fixdesigner.no_checkpoint.because", &[]),
            vec![t("briefs_roles.fixdesigner.no_checkpoint.step", &[])],
            t("briefs_roles.fixdesigner.no_checkpoint.worked", &[]),
        ));
    };
    let mut md = format!(
        "{}\n\n",
        t(
            "briefs_roles.fixdesigner.title",
            &[("k", checkpoint), ("role", role)]
        )
    );
    md.push_str(&format!(
        "{}\n\n{}\n\n",
        t(
            "briefs_roles.fixdesigner.checkpoint",
            &[("title", s(kr, "title"))]
        ),
        r.summary_text(),
    ));
    // Where the checkpoint's code is: its branch, its working copy and the base its diff is read against.
    let base = crate::run::previous_checkpoint(&pl, checkpoint)
        .map(|c| p.checkpoint_branch(&c))
        .or_else(|| p.repos.first().map(|r| r.branch.clone()))
        .unwrap_or_default();
    md.push_str(&format!(
        "## {}\n\n{}\n\n",
        t("briefs_roles.fixdesigner.code_title", &[]),
        t(
            "briefs_roles.fixdesigner.code",
            &[
                ("branch", &p.checkpoint_branch(checkpoint)),
                ("wc", &p.work_dir().join(checkpoint).display().to_string()),
                ("base", &base),
            ]
        )
    ));
    md.push_str(&format!(
        "## {}\n\n",
        t("briefs_roles.fixdesigner.proves", &[])
    ));
    for id in str_list(kr, "proves") {
        if let Some(rec) = p.get_record(&id)? {
            md.push_str(&format!("- {} {}\n", id, s(&rec, "title")));
            // The acceptance of each record the checkpoint proves (R-64, D-22).
            for a in str_list(&rec, "acceptance") {
                md.push_str(&format!(
                    "{}\n",
                    t("briefs_roles.fixdesigner.acceptance", &[("line", &a)])
                ));
            }
        }
    }
    md.push_str(&format!(
        "\n## {}\n\n",
        t("briefs_roles.fixdesigner.report", &[])
    ));
    if report.trim().is_empty() {
        md.push_str(&format!(
            "{}\n\n",
            t("briefs_roles.fixdesigner.report_none", &[])
        ));
    } else {
        md.push_str(&format!("{}\n\n", report.trim()));
    }
    md.push_str(&run::findings_filed_md(p, &str_list(kr, "after"))?);
    let set = crate::ckfix::file_set_of(p, &pl, checkpoint, None);
    let mut content = set.allowed;
    content.extend(set.test_dirs);
    md.push_str(&run::later_checks_md(&pl, checkpoint, &content));
    if !layers.is_empty() {
        md.push_str(&format!(
            "## {}\n\n",
            t("briefs_roles.fixdesigner.layers", &[])
        ));
        for (name, text) in layers {
            md.push_str(&format!("### {name}\n\n{}\n\n", text.trim()));
        }
    }
    md.push_str(&crate::spacefiles::brief_sections(p, role));
    md.push_str(&format!(
        "## {}\n\n{}\n",
        t("briefs_roles.fixdesigner.may", &[]),
        t("briefs_roles.fixdesigner.read", &[])
    ));
    for x in r.reads_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&format!(
        "\n{}\n{}\n\n{}\n",
        t("briefs_roles.fixdesigner.write", &[]),
        t("briefs_roles.fixdesigner.nothing", &[]),
        t("briefs_roles.fixdesigner.run", &[])
    ));
    for x in r.runs_list() {
        md.push_str(&format!("- `{x}`\n"));
    }
    md.push_str(&format!(
        "\n## {}\n\n{}\n",
        t("briefs_roles.fixdesigner.limits", &[]),
        t(
            "briefs_roles.fixdesigner.limits_body",
            &[
                ("rounds", &p.policy.limits.max_rounds.to_string()),
                ("minutes", &p.policy.limits.idle_minutes.to_string()),
            ]
        )
    ));
    md.push_str(&format!(
        "\n## {}\n\n{}\n",
        t("briefs_roles.fixdesigner.rules_title", &[]),
        t("briefs_roles.fixdesigner.rules", &[("k", checkpoint)])
    ));
    let path = p.briefs_dir().join(format!("{checkpoint}-{role}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    run::stamp_place(p, &path)?;
    Ok(path)
}

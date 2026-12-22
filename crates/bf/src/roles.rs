//! `bf roles`: the five new roles. This file belongs to this command group alone; the command line
//! calls its entry point.
//!
//! The roles are the UI/UX verifier, the security expert, the security auditor, the lawyer and the
//! legal auditor. Each has a name, a stage, what it may read, write and run (handoff H-5, which the
//! stage wiring reads), a brief the engine writes, and a one-use token like the existing roles.

use crate::plan;
use crate::refusal::{refuse, Fail, R};
use crate::run;
use crate::store::{s, str_list, Project};
use crate::strings;
use crate::util;
use serde_json::{json, Value};

pub mod design;
pub mod kinds;

/// One new role and its limits.
pub struct Role {
    pub name: &'static str,
    /// Whether the role's brief names the note of code knowledge: the designers and the design
    /// reviewers do; a builder, a reviewer, a verifier and the roles of a checkpoint fix do not.
    pub note: bool,
    /// The stage it works at: `design` or `built`.
    pub stage: &'static str,
    pub summary: &'static str,
    pub reads: &'static [&'static str],
    pub writes: &'static [&'static str],
    pub runs: &'static [&'static str],
    /// A blind role judges the built result against the contract and does not read the source.
    pub blind: bool,
    /// The policy tier it runs at: `builder`, `reviewer` or `verifier`.
    pub tier: &'static str,
    /// The check family whose checks this role's token may settle: `uiux`, `security` or `legal`.
    pub family: &'static str,
    /// A built-stage role that also works at the design stage (the UI/UX verifier judges the screens
    /// before the plan exists).
    pub also_design: bool,
    /// The kinds of review this role judges at the gates; empty for a role that judges none.
    pub kinds: &'static [&'static str],
    /// The kinds of review this role judges inside an amendment.
    pub amendment_kinds: &'static [&'static str],
}

/// One skill of a kind's batch and the tasks it serves; no task means every task of the kind (D-200).
#[derive(Debug)]
pub struct Skill {
    pub name: &'static str,
    pub tasks: &'static [&'static str],
}

/// One kind of work of the table in `roles/kinds.rs` (C-27): the role it sits under, its batch of
/// skills, its review guide, its tier, its tools and what it reads, writes and runs.
#[derive(Debug)]
pub struct Kind {
    pub name: &'static str,
    /// The role of D-182 the kind sits under: `implementer`, `reviewer`, `verifier` or `judge`.
    pub role: &'static str,
    /// The skills of the kind, `bf-commands` first.
    pub batch: &'static [Skill],
    /// The review guide of a reviewer or auditor kind: one of the batch's skills.
    pub guide: Option<&'static str>,
    /// The kinds of review a design reviewer judges at the gates, and inside an amendment.
    pub review_kinds: &'static [&'static str],
    pub amendment_review_kinds: &'static [&'static str],
    /// The policy's kind of work the tier is read under.
    pub tier: &'static str,
    /// The tools of the kind, the base's tools of its agent file or fewer.
    pub tools: &'static [&'static str],
    /// Whether the kind's brief carries the code knowledge note (R-101).
    pub note: bool,
    /// A blind kind judges the built result and does not read the source.
    pub blind: bool,
    pub reads: &'static [&'static str],
    pub writes: &'static [&'static str],
    pub runs: &'static [&'static str],
}

/// The subject of a design-stage brief, token and report: the stage itself, since no unit exists yet.
pub const DESIGN: &str = "design";

impl Role {
    /// What the role is, in a sentence: the table's text, or the strings' text for a role that keeps it there.
    pub fn summary_text(&self) -> String {
        if self.summary.is_empty() {
            crate::strings::t(
                &format!("roles.summary.{}", self.name.replace('-', "_")),
                &[],
            )
        } else {
            Self::text_of(self.summary)
        }
    }

    /// The text of a table entry: a key of the sweep's strings gives its text, any other entry is
    /// itself (a command line of a role's list).
    pub(crate) fn text_of(entry: &str) -> String {
        if entry.starts_with("sweep_core.") {
            strings::t(entry, &[])
        } else {
            entry.to_string()
        }
    }

    /// A list of the role: the table's items, then the items the strings add under
    /// `roles.<list>.<name>` (one per line). The text this unit adds lives in the strings.
    fn list(&self, which: &str, table: &'static [&'static str]) -> Vec<String> {
        let mut v: Vec<String> = table.iter().map(|x| Self::text_of(x)).collect();
        let key = format!("roles.{which}.{}", self.name.replace('-', "_"));
        v.extend(
            crate::strings::t(&key, &[])
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string),
        );
        v
    }

    pub fn reads_list(&self) -> Vec<String> {
        self.list("reads", self.reads)
    }

    pub fn writes_list(&self) -> Vec<String> {
        self.list("writes", self.writes)
    }

    pub fn runs_list(&self) -> Vec<String> {
        self.list("runs", self.runs)
    }

    /// Whether the role works at the design stage.
    pub fn at_design(&self) -> bool {
        self.stage == "design" || self.also_design
    }
}

pub const ROLES: &[Role] = &[
    Role {
        name: "uiux-verifier",
        note: false,
        kinds: &[],
        amendment_kinds: &[],
        stage: "built",
        summary: "sweep_core.roles.at_design.1",
        reads: &[
            "sweep_core.roles.at_design.2",
            "sweep_core.roles.at_design.3",
            "sweep_core.roles.at_design.4",
        ],
        writes: &[],
        runs: &[
            "bf evidence run|verify|fail|unreachable|attach",
            "bf report",
            "bf ask",
            "bf record get|list",
            "bf status",
        ],
        blind: true,
        tier: "verifier",
        family: "uiux",
        also_design: true,
    },
    Role {
        name: "security-expert",
        note: true,
        kinds: &[],
        amendment_kinds: &[],
        stage: "design",
        summary: "sweep_core.roles.at_design.5",
        reads: &[
            "sweep_core.roles.at_design.2",
            "sweep_core.roles.at_design.6",
            "sweep_core.roles.at_design.7",
        ],
        writes: &["sweep_core.roles.at_design.8"],
        runs: &[
            "bf record put threat",
            "bf report",
            "bf ask",
            "bf record get|list",
            "bf status",
        ],
        blind: false,
        tier: "reviewer",
        family: "security",
        also_design: false,
    },
    Role {
        name: "security-auditor",
        note: false,
        kinds: &[],
        amendment_kinds: &[],
        stage: "built",
        summary: "sweep_core.roles.at_design.9",
        reads: &[
            "sweep_core.roles.at_design.2",
            "sweep_core.roles.at_design.10",
            "sweep_core.roles.at_design.11",
            "sweep_core.roles.at_design.12",
        ],
        writes: &["sweep_core.roles.at_design.13"],
        runs: &[
            "bf evidence verify",
            "bf record put finding",
            "bf report",
            "bf ask",
            "bf record get|list",
            "bf status",
        ],
        blind: false,
        tier: "reviewer",
        family: "security",
        also_design: false,
    },
    Role {
        name: "lawyer",
        note: true,
        kinds: &[],
        amendment_kinds: &[],
        stage: "design",
        summary: "sweep_core.roles.at_design.14",
        reads: &[
            "sweep_core.roles.at_design.2",
            "sweep_core.roles.at_design.6",
            "sweep_core.roles.at_design.15",
            "sweep_core.roles.at_design.16",
        ],
        writes: &[
            "sweep_core.roles.at_design.17",
            "sweep_core.roles.at_design.18",
        ],
        runs: &[
            "bf record put legal",
            "bf record put markets",
            "bf report",
            "bf ask",
            "bf record get|list",
            "bf status",
        ],
        blind: false,
        tier: "reviewer",
        family: "legal",
        also_design: false,
    },
    Role {
        name: "legal-auditor",
        note: false,
        kinds: &[],
        amendment_kinds: &[],
        stage: "built",
        summary: "sweep_core.roles.at_design.19",
        reads: &[
            "sweep_core.roles.at_design.2",
            "sweep_core.roles.at_design.6",
            "sweep_core.roles.at_design.15",
            "sweep_core.roles.at_design.11",
            "sweep_core.roles.at_design.16",
        ],
        writes: &["sweep_core.roles.at_design.20"],
        runs: &[
            "bf evidence verify",
            "bf record put legal",
            "bf report",
            "bf ask",
            "bf record get|list",
            "bf status",
        ],
        blind: false,
        tier: "reviewer",
        family: "legal",
        also_design: false,
    },
    Role {
        name: "design-reviewer",
        note: true,
        kinds: &["idea", "requirements", "architecture", "plan"],
        amendment_kinds: &["amendment", "requirements", "architecture", "legal", "plan"],
        stage: "design",
        summary: "sweep_core.roles.at_design.21",
        reads: &[
            "sweep_core.roles.at_design.2",
            "sweep_core.roles.at_design.22",
            "sweep_core.roles.at_design.23",
            "sweep_core.roles.at_design.24",
        ],
        writes: &["sweep_core.roles.at_design.13"],
        runs: &[
            "bf record put finding",
            "bf report",
            "bf ask",
            "bf record get|list",
            "bf status",
        ],
        blind: false,
        tier: "reviewer",
        family: "review",
        also_design: false,
    },
    Role {
        name: "uiux-designer",
        note: true,
        kinds: &[],
        amendment_kinds: &[],
        stage: "design",
        summary: "sweep_core.roles.at_design.25",
        reads: &[
            "sweep_core.roles.at_design.2",
            "sweep_core.roles.at_design.6",
            "sweep_core.roles.at_design.26",
        ],
        writes: &[
            "sweep_core.roles.at_design.27",
            "sweep_core.roles.at_design.28",
        ],
        runs: &[
            "bf record put screen",
            "bf record put journey",
            "bf report",
            "bf ask",
            "bf record get|list",
            "bf status",
        ],
        blind: false,
        tier: "builder",
        family: "uiux",
        also_design: false,
    },
    Role {
        name: "designer",
        note: true,
        kinds: &[],
        amendment_kinds: &[],
        stage: "design",
        summary: "sweep_core.roles.at_design.29",
        reads: &[
            "sweep_core.roles.at_design.2",
            "sweep_core.roles.at_design.6",
        ],
        writes: &["sweep_core.roles.at_design.30"],
        runs: &[
            "bf record put",
            "bf record apply",
            "bf report",
            "bf ask",
            "bf record get|list",
            "bf status",
        ],
        blind: false,
        tier: "builder",
        family: "",
        also_design: false,
    },
    // The three roles below keep their summary in the strings (`roles.summary.<name>`).
    Role {
        name: "fix-designer",
        note: false,
        kinds: &[],
        amendment_kinds: &[],
        stage: "built",
        summary: "",
        reads: &[],
        writes: &[],
        runs: &[],
        blind: false,
        tier: "builder",
        family: "",
        also_design: false,
    },
    Role {
        name: "knowledge-writer",
        note: false,
        kinds: &[],
        amendment_kinds: &[],
        stage: "design",
        summary: "",
        reads: &[],
        writes: &[],
        runs: &[],
        blind: false,
        tier: "builder",
        family: "",
        also_design: false,
    },
    Role {
        name: "rule-proposer",
        note: false,
        kinds: &[],
        amendment_kinds: &[],
        stage: "design",
        summary: "",
        reads: &[],
        writes: &[],
        runs: &[],
        blind: false,
        tier: "builder",
        family: "",
        also_design: false,
    },
];

/// The role named `name`, if it is one of the eight.
pub fn get(name: &str) -> Option<&'static Role> {
    ROLES.iter().find(|r| r.name == name)
}

/// The roles that write records of `kind` (`threat` or `legal`), by name.
pub fn writers_of(kind: &str) -> Vec<&'static str> {
    let needle = strings::t("sweep_core.roles.writers_of.1", &[("kind", kind)]);
    ROLES
        .iter()
        .filter(|r| r.writes_list().iter().any(|w| w.contains(&needle)))
        .map(|r| r.name)
        .collect()
}

/// The built-stage roles that file findings (the auditors), by name.
pub fn finding_auditors() -> Vec<&'static str> {
    ROLES
        .iter()
        .filter(|r| {
            r.stage == "built"
                && r.writes_list()
                    .iter()
                    .any(|w| w.contains("`bf record put finding`"))
        })
        .map(|r| r.name)
        .collect()
}

/// Whether `name` is one of the roles. A key's role may carry a suffix after a colon (the kind of a
/// design review, the stage of a stage agent): the role is the part before it.
pub fn is_new_role(name: &str) -> bool {
    get(name.split(':').next().unwrap_or(name)).is_some()
}

fn describe(r: &Role) -> Value {
    json!({
        "name": r.name, "stage": r.stage, "also_design": r.also_design, "family": r.family, "summary": r.summary_text(), "note": r.note, "blind": r.blind, "tier": r.tier,
        "kinds": r.kinds, "amendment_kinds": r.amendment_kinds,
        "reads": r.reads_list(), "writes": r.writes_list(), "runs": r.runs_list(),
        "may_write_code": false,
        "layers": layer_names(r.name),
        "design_layers": if r.also_design { layer_names(&format!("{}:design", r.name)) } else { Vec::new() },
        "layers_line": layers_text(r.name),
        "guidance": crate::strings::t("spacefiles.roles.guidance", &[]),
    })
}

/// The plain text of `bf roles show`: the role, what it does, the layers of its brief and the guidance
/// sentence (R-22).
pub fn show_text(v: &Value) -> String {
    let mut lines: Vec<String> = Vec::new();
    for k in ["name", "summary", "layers_line", "guidance"] {
        if let Some(x) = v[k].as_str().filter(|x| !x.is_empty()) {
            lines.push(x.to_string());
        }
    }
    lines.join("\n")
}

/// The layer names a role's brief carries, in order. A role of the design stage with stages of its own
/// shows the layers of its whole work.
fn layer_names(name: &str) -> Vec<&'static str> {
    crate::spacefiles::layers::layers_for(&layer_key(name))
}

fn layer_key(name: &str) -> String {
    match name {
        "designer" => "designer:design".into(),
        n => n.to_string(),
    }
}

fn layers_text(name: &str) -> String {
    crate::strings::t(
        "spacefiles.roles.layers",
        &[(
            "layers",
            &crate::spacefiles::layers::layers_line(&layer_key(name)),
        )],
    )
}

/// What `bf roles show` says of the three roles of a unit that are not in the table of the new roles.
fn describe_unit_role(name: &str) -> Value {
    json!({
        "name": name,
        "layers": layer_names(name),
        "layers_line": layers_text(name),
        "guidance": crate::strings::t("spacefiles.roles.guidance", &[]),
    })
}

/// A role works only on a subject at its stage: the design stage (`design`, before any plan exists)
/// for a design-stage role, a unit or a checkpoint of the plan for a built-stage role.
pub fn check_subject(p: &Project, subject: &str, role: &str) -> R<&'static Role> {
    let Some(r) = get(role) else {
        return Err(unknown(role));
    };
    if is_amendment(subject) {
        // An amendment's general designer: the token key is `<A-n>:designer`.
        if role != "designer" {
            return Err(refuse(
                strings::t(
                    "sweep_core.roles.check_subject.1",
                    &[("role", role), ("subject", subject)],
                ),
                strings::t(
                    "sweep_core.roles.check_subject.2",
                    &[("role", role), ("subject", subject)],
                ),
                &[&strings::t("sweep_core.roles.check_subject.3", &[])],
                strings::t("sweep_core.roles.check_subject.4", &[]),
            ));
        }
        open_non_repair_amendment(p, subject)?;
        return Ok(r);
    }
    if subject == DESIGN {
        if !r.at_design() {
            return Err(refuse(
                strings::t("sweep_core.roles.check_subject.5", &[("role", role)]),
                strings::t(
                    "sweep_core.roles.check_subject.6",
                    &[("role", role), ("stage", r.stage)],
                ),
                &[&strings::t("sweep_core.roles.check_subject.7", &[])],
                strings::t("sweep_core.roles.check_subject.4", &[]),
            ));
        }
        return Ok(r);
    }
    let pl = plan::load(p)?;
    let known = pl.unit(subject).is_some() || pl.checkpoints.iter().any(|k| s(k, "id") == subject);
    if !known {
        return Err(refuse(
            strings::t(
                "sweep_core.roles.check_subject.1",
                &[("role", role), ("subject", subject)],
            ),
            strings::t("sweep_core.roles.check_subject.8", &[]),
            &[&strings::t("sweep_core.roles.check_subject.9", &[])],
            strings::t("sweep_core.roles.check_subject.4", &[]),
        ));
    }
    if r.stage != "built" {
        return Err(refuse(
            strings::t(
                "sweep_core.roles.check_subject.1",
                &[("role", role), ("subject", subject)],
            ),
            strings::t("sweep_core.roles.check_subject.10", &[("role", role)]),
            &[&strings::t("sweep_core.roles.check_subject.11", &[])],
            strings::t("sweep_core.roles.check_subject.4", &[]),
        ));
    }
    Ok(r)
}

/// Whether `subject` names an amendment (`A-n`).
pub fn is_amendment(subject: &str) -> bool {
    crate::schema::parse_id(subject).map(|(k, _)| k) == Some("A")
}

/// The open amendment `id` when it is not a plan repair; a repair needs no designer.
pub(crate) fn open_non_repair_amendment(p: &Project, id: &str) -> R<crate::events::Amend> {
    let st = crate::events::require_chain(p)?;
    let what = strings::t(
        "sweep_core.roles.open_non_repair_amendment.6",
        &[("id", id)],
    );
    let Some(a) = st.amends.iter().find(|a| a.id == id) else {
        return Err(refuse(
            what,
            strings::t("sweep_core.roles.open_non_repair_amendment.1", &[]),
            &[&strings::t(
                "sweep_core.roles.open_non_repair_amendment.2",
                &[],
            )],
            strings::t("sweep_core.roles.open_non_repair_amendment.3", &[]),
        ));
    };
    if !matches!(a.status.as_str(), "open" | "narrowed") {
        return Err(refuse(
            what,
            strings::t(
                "sweep_core.roles.open_non_repair_amendment.4",
                &[("id", id), ("status", &a.status.to_string())],
            ),
            &[&strings::t(
                "sweep_core.roles.open_non_repair_amendment.5",
                &[],
            )],
            strings::t("sweep_core.roles.open_non_repair_amendment.3", &[]),
        ));
    }
    if crate::amend::is_repair(a) {
        return Err(crate::refusal::refuse_owned(
            what,
            crate::strings::t("roles.repair_no_designer.because", &[("id", id)]),
            vec![crate::strings::t("roles.repair_no_designer.do_this", &[])],
            crate::strings::t("roles.repair_no_designer.worked_when", &[]),
        ));
    }
    Ok(a.clone())
}

/// The kind of work the policy names for a designer's subject: a design stage or an amendment.
fn work_kind(subject: &str) -> &'static str {
    if is_amendment(subject) {
        "amender"
    } else {
        "designer"
    }
}

/// The brief's section on the model: the tier, the effort and any model the policy names for the
/// work, and what the designer reports.
fn designer_section(p: &Project, subject: &str) -> String {
    let kind = work_kind(subject);
    let e = run::work_entry(p, kind);
    let mut md = strings::t(
        "sweep_core.roles.designer_section.1",
        &[
            ("kind", kind),
            ("v2", e["tier"].as_str().unwrap_or("")),
            ("v3", e["effort"].as_str().unwrap_or("")),
        ],
    );
    if let Some(m) = e["model"].as_object() {
        let list: Vec<String> = m
            .iter()
            .map(|(h, v)| format!("{h}: {}", v.as_str().unwrap_or("")))
            .collect();
        md.push_str(&strings::t(
            "sweep_core.roles.designer_section.2",
            &[("v1", &list.join(", ").to_string())],
        ));
    }
    md.push_str(&strings::t("sweep_core.roles.designer_section.3", &[]));
    md
}

/// The brief of an amendment for its designer: the IDs of its set and what each is now.
fn amend_brief(p: &Project, amend: &str, r: &Role) -> R<std::path::PathBuf> {
    let a = open_non_repair_amendment(p, amend)?;
    let role = r.name;
    let mut md = strings::t(
        "sweep_core.roles.amend_brief.1",
        &[("amend", amend), ("role", role)],
    );
    md.push_str(&strings::t(
        "sweep_core.roles.amend_brief.2",
        &[
            ("summary_text", &r.summary_text().to_string()),
            ("amend", amend),
            ("v3", &a.ids.join(", ").to_string()),
        ],
    ));
    for id in &a.ids {
        match p.get_record(id)? {
            Some(rec) => md.push_str(&format!("- {id}: {}\n", s(&rec, "title"))),
            None => md.push_str(&strings::t(
                "sweep_core.roles.amend_brief.3",
                &[("id", &id.to_string())],
            )),
        }
    }
    let set: Vec<Value> = a
        .ids
        .iter()
        .filter_map(|id| p.get_record(id).ok().flatten())
        .collect();
    md.push('\n');
    md.push_str(&crate::intent_links::brief_section(p, &set));
    md.push_str(&strings::t("sweep_core.roles.amend_brief.4", &[]));
    for x in r.reads_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&strings::t("sweep_core.brief.write_head", &[]));
    for x in r.writes_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&strings::t("sweep_core.brief.run_head", &[]));
    for x in r.runs_list() {
        md.push_str(&format!("- `{x}`\n"));
    }
    md.push_str(&strings::t("sweep_core.roles.amend_brief.5", &[]));
    md.push_str(&designer_section(p, amend));
    md.push_str(&design::design_only_section(false));
    md.push('\n');
    md.push_str(&crate::spacefiles::layers::brief_sections_amend(
        p,
        &crate::spacefiles::layers::key_for(amend, role),
        &a,
    ));
    md.push_str(&crate::knowledge::brief_section(p, role));
    md.push_str(&strings::t(
        "sweep_core.roles.amend_brief.6",
        &[
            ("max_rounds", &p.policy.limits.max_rounds.to_string()),
            ("idle_minutes", &p.policy.limits.idle_minutes.to_string()),
        ],
    ));
    md.push_str(&strings::t(
        "sweep_core.roles.amend_brief.7",
        &[("amend", amend), ("role", role)],
    ));
    let path = p.briefs_dir().join(format!("{amend}-{role}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    Ok(path)
}

/// The brief of the design stage for a design-stage role: no unit exists, so it lists the design records.
fn design_brief(p: &Project, r: &Role) -> R<std::path::PathBuf> {
    let role = r.name;
    let mut md = strings::t(
        "sweep_core.roles.design_brief.1",
        &[("design", DESIGN), ("role", role)],
    );
    if role == crate::knowledge::ROLE {
        // The writer of a note reads no design record: its brief is the repository, the copy and the limits.
        md.push_str(&format!(
            "## {}\n\n{}\n\n",
            crate::strings::t("knowledge.writer.role_heading", &[]),
            crate::strings::t(
                "knowledge.writer.role_text",
                &[("summary", &r.summary_text())]
            )
        ));
        md.push_str(&crate::spacefiles::brief_sections(
            p,
            &crate::spacefiles::layers::key_for(DESIGN, role),
        ));
        md.push_str(&crate::knowledge::writer_brief(p, role));
        let path = p.briefs_dir().join(format!("{DESIGN}-{role}.md"));
        util::atomic_write(&path, md.as_bytes())?;
        return Ok(path);
    }
    md.push_str(&strings::t(
        "sweep_core.roles.design_brief.2",
        &[("summary_text", &r.summary_text().to_string())],
    ));
    for kind in [
        "requirement",
        "screen",
        "journey",
        "component",
        "decision",
        "target",
        "threat",
        "markets",
    ] {
        for rec in p.list_records(crate::schema::kind_by_name(kind))? {
            md.push_str(&format!(
                "- {} {}: {}\n",
                kind,
                s(&rec, "id"),
                s(&rec, "title")
            ));
        }
    }
    md.push('\n');
    md.push_str(&crate::intent_links::brief_section(
        p,
        &p.list_records(None)?,
    ));
    md.push_str(&strings::t("sweep_core.roles.design_brief.3", &[]));
    for x in r.reads_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&strings::t("sweep_core.brief.write_head", &[]));
    if r.writes_list().is_empty() {
        md.push_str(&strings::t("sweep_core.brief.nothing_line", &[]));
    }
    for x in r.writes_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&strings::t("sweep_core.brief.run_head", &[]));
    for x in r.runs_list() {
        md.push_str(&format!("- `{x}`\n"));
    }
    if role == "designer" {
        md.push_str(&designer_section(p, DESIGN));
        md.push_str(&design::design_only_section(false));
    }
    md.push('\n');
    md.push_str(&crate::spacefiles::brief_sections(
        p,
        &crate::spacefiles::layers::key_for(DESIGN, role),
    ));
    md.push_str(&crate::knowledge::brief_section(p, role));
    md.push_str(&strings::t(
        "sweep_core.roles.design_brief.4",
        &[
            ("max_rounds", &p.policy.limits.max_rounds.to_string()),
            ("idle_minutes", &p.policy.limits.idle_minutes.to_string()),
        ],
    ));
    md.push_str(&strings::t(
        "sweep_core.roles.design_brief.5",
        &[("design", DESIGN), ("role", role)],
    ));
    let path = p.briefs_dir().join(format!("{DESIGN}-{role}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    Ok(path)
}

/// The brief of one unit for one of the new roles, written to the briefs folder as `<unit>-<role>.md`.
pub fn brief(p: &Project, unit: &str, role: &str) -> R<std::path::PathBuf> {
    let r = check_subject(p, unit, role)?;
    // The proposer of rules reads the findings of its round and the rules of its space, nothing else.
    if role == crate::rules::ROLE && unit == DESIGN {
        return crate::rules::write_brief(p, r);
    }
    if unit == DESIGN {
        return design_brief(p, r);
    }
    if is_amendment(unit) {
        return amend_brief(p, unit, r);
    }
    if role == "fix-designer" {
        // The open fix's own findings, failed checks and work done are the report; the layers of the
        // rules come with the space files, and none is given until then.
        if let Some(f) = crate::events::replay(p)?
            .ck_fix
            .filter(|f| f.checkpoint == unit)
        {
            return crate::ckfix::design::brief(p, &f);
        }
        return design::fix_designer_brief(p, unit, "", &[]);
    }
    let pl = plan::load(p)?;
    // A checkpoint is briefed like a unit: what it proves stands where a unit's deliveries stand.
    let (u, what, ids, label) = match pl.unit(unit) {
        Some(u) => (u, "unit", str_list(u, "delivers"), "Unit"),
        None => match pl.checkpoint(unit) {
            Some(k) => (k, "checkpoint", str_list(k, "proves"), "Checkpoint"),
            None => {
                return Err(refuse(
                    strings::t("sweep_core.roles.brief.1", &[("unit", unit)]),
                    strings::t("sweep_core.roles.brief.2", &[]),
                    &[&strings::t("sweep_core.roles.brief.3", &[])],
                    strings::t("sweep_core.roles.brief.4", &[]),
                ));
            }
        },
    };
    let wc = p.copy_dir(unit);
    let mut md = strings::t(
        "sweep_core.roles.brief.5",
        &[
            ("unit", unit),
            ("role", role),
            ("label", label),
            ("v4", s(u, "title")),
        ],
    );
    if !s(u, "text").is_empty() {
        md.push_str(&format!("{}\n\n", s(u, "text")));
    }
    md.push_str(&strings::t(
        "sweep_core.roles.brief.6",
        &[
            ("summary_text", &r.summary_text().to_string()),
            ("stage", r.stage),
        ],
    ));
    if what == "checkpoint" {
        md.push_str(&strings::t("sweep_core.roles.brief.7", &[]));
    } else {
        md.push_str(&strings::t("sweep_core.roles.brief.8", &[]));
    }
    for id in ids {
        if let Some(rec) = p.get_record(&id)? {
            md.push_str(&format!("### {} {}\n\n", id, s(&rec, "title")));
            if !s(&rec, "text").is_empty() {
                md.push_str(&format!("{}\n\n", s(&rec, "text")));
            }
            for a in str_list(&rec, "acceptance") {
                md.push_str(&strings::t(
                    "sweep_core.roles.brief.9",
                    &[("a", &a.to_string())],
                ));
            }
        }
    }
    if what == "unit" && role == crate::run::expert::ROLE {
        let asks = crate::run::expert::open_asks(p, unit)?;
        if !asks.is_empty() && crate::events::replay(p)?.unit_state(unit) == "review" {
            md.push_str(&format!(
                "\n## {}\n\n",
                crate::strings::t("run.expert.brief_heading", &[])
            ));
            for a in &asks {
                md.push_str(&format!(
                    "{}\n\n",
                    crate::strings::t(
                        "run.expert.brief_item",
                        &[("id", s(a, "id")), ("title", s(a, "title"))]
                    )
                ));
                if !s(a, "text").is_empty() {
                    md.push_str(&format!("{}\n\n", s(a, "text")));
                }
                if !s(a, "where").is_empty() {
                    md.push_str(&format!(
                        "{}\n\n",
                        crate::strings::t("run.expert.brief_where", &[("where", s(a, "where"))])
                    ));
                }
            }
        }
    }
    if r.tier == "reviewer" {
        // A reviewer sees the findings already filed (R-40).
        let units = if what == "checkpoint" {
            str_list(u, "after")
        } else {
            vec![unit.to_string()]
        };
        md.push('\n');
        md.push_str(&run::findings_filed_md(p, &units)?);
    }
    md.push_str(&strings::t("sweep_core.roles.brief.10", &[]));
    for x in r.reads_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&strings::t("sweep_core.brief.write_head", &[]));
    if r.writes_list().is_empty() {
        md.push_str(&strings::t("sweep_core.brief.nothing_line", &[]));
    }
    for x in r.writes_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&strings::t("sweep_core.brief.run_head", &[]));
    for x in r.runs_list() {
        md.push_str(&format!("- `{x}`\n"));
    }
    md.push_str(&strings::t("sweep_core.roles.brief.11", &[]));
    if r.blind {
        md.push_str(&strings::t("sweep_core.roles.brief.12", &[]));
    } else {
        md.push_str(&strings::t(
            "sweep_core.roles.brief.13",
            &[("display", &wc.display().to_string())],
        ));
    }
    md.push_str(&crate::spacefiles::brief_sections(p, role));
    md.push_str(&strings::t(
        "sweep_core.roles.brief.14",
        &[
            ("max_rounds", &p.policy.limits.max_rounds.to_string()),
            ("idle_minutes", &p.policy.limits.idle_minutes.to_string()),
        ],
    ));
    md.push_str(&strings::t("sweep_core.roles.brief.15", &[("role", role)]));
    if r.stage == "built" && !r.writes_list().is_empty() {
        md.push_str(&strings::t("sweep_core.roles.brief.16", &[]));
    }
    if role == "uiux-verifier" && r.stage == "built" {
        md.push_str(&crate::uiux::drivers_brief(p, &crate::events::replay(p)?)?);
    }
    let path = p.briefs_dir().join(format!("{unit}-{role}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    Ok(path)
}

/// Entry point of `bf roles <sub> ...`: `list`, `show <role>`, `token <unit> <role>`.
pub fn run_in(p: &Project, sub: &str, rest: &[String]) -> R<Value> {
    run_with(p, sub, rest, None)
}

/// The same, with the human's words (`--quote`), which `lift` records.
pub fn run_with(p: &Project, sub: &str, rest: &[String], quote: Option<&str>) -> R<Value> {
    match sub {
        "lift" => {
            let subject = rest.first().map(|x| x.as_str()).unwrap_or("");
            crate::gates::designer_lift(p, subject, quote.unwrap_or(""))
        }
        "list" => Ok(json!({
            "roles": ROLES.iter().map(describe).collect::<Vec<_>>(),
            "kinds": kinds::KINDS.iter().map(kinds::describe).collect::<Vec<_>>(),
        })),
        "show" => {
            let name = rest.first().map(|x| x.as_str()).unwrap_or("");
            match get(name) {
                Some(r) => Ok(describe(r)),
                None if ["builder", "reviewer", "verifier"].contains(&name) => {
                    Ok(describe_unit_role(name))
                }
                None => Err(unknown(name)),
            }
        }
        "token" => {
            let unit = rest.first().map(|x| x.as_str()).unwrap_or("");
            let role = rest.get(1).map(|x| x.as_str()).unwrap_or("");
            // The repair judge (R-69) is not one of the new roles: its token is one for an amendment's
            // narrowing, issued only under the limits of `judge::token`.
            if role == crate::judge::release::ROLE {
                return crate::judge::release::token(p, unit);
            }
            if role == crate::judge::ROLE {
                if crate::judge::findings::is_findings_subject(unit) {
                    return crate::judge::findings::token(p, unit);
                }
                return crate::judge::token(p, unit);
            }
            check_subject(p, unit, role)?;
            let token = run::issue_token(p, &format!("{unit}:{role}"))?;
            Ok(json!({"unit": unit, "role": role, "token": token}))
        }
        _ => Err(refuse(
            strings::t("sweep_core.roles.run_with.1", &[("sub", sub)]),
            strings::t("sweep_core.roles.run_with.2", &[]),
            &[&strings::t("sweep_core.roles.run_with.3", &[])],
            strings::t("sweep_core.roles.run_with.4", &[]),
        )),
    }
}

pub(crate) fn unknown(name: &str) -> Fail {
    refuse(
        strings::t("sweep_core.roles.unknown.1", &[("name", name)]),
        strings::t("sweep_core.roles.unknown.2", &[]),
        &[&strings::t("sweep_core.roles.unknown.3", &[])],
        strings::t("sweep_core.roles.unknown.4", &[]),
    )
}

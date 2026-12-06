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
use crate::util;
use serde_json::{json, Value};

pub mod design;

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
            self.summary.to_string()
        }
    }

    /// A list of the role: the table's items, then the items the strings add under
    /// `roles.<list>.<name>` (one per line). The text this unit adds lives in the strings.
    fn list(&self, which: &str, table: &'static [&'static str]) -> Vec<String> {
        let mut v: Vec<String> = table.iter().map(|x| x.to_string()).collect();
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
        summary: "Judges the screens and the built interface against the contract, blind.",
        reads: &["the brief", "the contract", "the built result and its screens"],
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
        summary: "Drafts the threats at the design stage: what is protected, the attack, the mitigation.",
        reads: &["the brief", "the design records", "the architecture"],
        writes: &["threat records (`bf record put threat`)"],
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
        summary: "Files findings on the built result against the threat model, the diff and the scan output.",
        reads: &["the brief", "the threat records", "the diff", "the scan output"],
        writes: &["findings (`bf record put finding`)"],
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
        summary: "Reads the design against the markets the product serves and files what the law needs.",
        reads: &[
            "the brief",
            "the design records",
            "the markets statement",
            "sources fetched on demand",
        ],
        writes: &[
            "legal records (`bf record put legal`)",
            "the markets record (`bf record put markets`)",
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
        summary: "Audits the built result against the markets statement and files legal findings.",
        reads: &[
            "the brief",
            "the design records",
            "the markets statement",
            "the diff",
            "sources fetched on demand",
        ],
        writes: &["legal findings (`bf record put legal`)"],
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
        summary: "Judges the records of a design stage or of an amendment cold, from the records alone, and files findings.",
        reads: &[
            "the brief",
            "the records of the stage it judges",
            "the approved records of earlier stages they link to",
            "the stage's questions with the human's answers",
        ],
        writes: &["findings (`bf record put finding`)"],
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
        summary: "Writes the screens and journeys its brief names.",
        reads: &["the brief", "the design records", "the approved records they link to"],
        writes: &[
            "screens (`bf record put screen`)",
            "journeys (`bf record put journey`)",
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
        summary: "Writes the records of the design stage or of the amendment its brief names.",
        reads: &["the brief", "the design records"],
        writes: &["the records of the design stage or amendment its brief names (`bf record put`)"],
        runs: &[
            "bf record put",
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
    let needle = format!("`bf record put {kind}`");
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
                format!("use the role `{role}` on {subject}"),
                format!("an amendment is drafted by its designer; `{role}` works on it only as a stage agent, with `bf review token --subject {subject} --stage <stage> --role {role}`"),
                &["Use `designer`, or issue a stage token."],
                "The command prints its result.",
            ));
        }
        open_non_repair_amendment(p, subject)?;
        return Ok(r);
    }
    if subject == DESIGN {
        if !r.at_design() {
            return Err(refuse(
                format!("use the role `{role}` at the design stage"),
                format!(
                    "`{role}` works at the {} stage, on a unit or a checkpoint",
                    r.stage
                ),
                &["Use a design-stage role here: `security-expert`, `lawyer` or `uiux-verifier`."],
                "The command prints its result.",
            ));
        }
        return Ok(r);
    }
    let pl = plan::load(p)?;
    let known = pl.unit(subject).is_some() || pl.checkpoints.iter().any(|k| s(k, "id") == subject);
    if !known {
        return Err(refuse(
            format!("use the role `{role}` on {subject}"),
            "no such unit or checkpoint, and it is not the design stage",
            &["Use a unit or checkpoint ID from `bf status`, or `design` for a design-stage role."],
            "The command prints its result.",
        ));
    }
    if r.stage != "built" {
        return Err(refuse(
            format!("use the role `{role}` on {subject}"),
            format!("`{role}` works at the design stage, not on a unit or a checkpoint"),
            &["Use `design` as the subject: `bf roles token design <role>`, `bf brief design --role <role>`."],
            "The command prints its result.",
        ));
    }
    Ok(r)
}

/// Whether `subject` names an amendment (`A-n`).
pub fn is_amendment(subject: &str) -> bool {
    crate::schema::parse_id(subject).map(|(k, _)| k) == Some("A")
}

/// The open amendment `id` when it is not a plan repair; a repair needs no designer.
fn open_non_repair_amendment(p: &Project, id: &str) -> R<crate::events::Amend> {
    let st = crate::events::require_chain(p)?;
    let what = format!("use a designer on {id}");
    let Some(a) = st.amends.iter().find(|a| a.id == id) else {
        return Err(refuse(
            what,
            "there is no such amendment",
            &["Use the ID of the open amendment from `bf status`."],
            "The command prints its result.",
        ));
    };
    if !matches!(a.status.as_str(), "open" | "narrowed") {
        return Err(refuse(
            what,
            format!(
                "{id} is {}, and a designer works on an open amendment",
                a.status
            ),
            &["Open one with `bf amend open <ID>...`."],
            "The command prints its result.",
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
    let mut md = format!(
        "\n## Model\n\nThis is work of the kind `{kind}`: tier {}, effort {}",
        e["tier"].as_str().unwrap_or(""),
        e["effort"].as_str().unwrap_or("")
    );
    if let Some(m) = e["model"].as_object() {
        let list: Vec<String> = m
            .iter()
            .map(|(h, v)| format!("{h}: {}", v.as_str().unwrap_or("")))
            .collect();
        md.push_str(&format!(", model named outright: {}", list.join(", ")));
    }
    md.push_str(".\n\nPut every record with `--token <token> --model <the model you run on>`. The model is your own report; the engine keeps it with each record you make and shows the human that the designer agent made it.\n");
    md
}

/// The brief of an amendment for its designer: the IDs of its set and what each is now.
fn amend_brief(p: &Project, amend: &str, r: &Role) -> R<std::path::PathBuf> {
    let a = open_non_repair_amendment(p, amend)?;
    let role = r.name;
    let mut md = format!("# Brief: {amend} as {role}\n\n");
    md.push_str(&format!(
        "## Your role\n\n{} Amendment: {amend}. Its set: {}.\n\n## The records of the set\n\n",
        r.summary_text(),
        a.ids.join(", ")
    ));
    for id in &a.ids {
        match p.get_record(id)? {
            Some(rec) => md.push_str(&format!("- {id}: {}\n", s(&rec, "title"))),
            None => md.push_str(&format!("- {id}: no record yet\n")),
        }
    }
    let set: Vec<Value> = a
        .ids
        .iter()
        .filter_map(|id| p.get_record(id).ok().flatten())
        .collect();
    md.push('\n');
    md.push_str(&crate::intent_links::brief_section(p, &set));
    md.push_str("\n## You may\n\nRead:\n");
    for x in r.reads_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str("\nWrite:\n");
    for x in r.writes_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str("\nRun:\n");
    for x in r.runs_list() {
        md.push_str(&format!("- `{x}`\n"));
    }
    md.push_str("- `bf review split` with your own token, to hand stages of the amendment to stage agents\n");
    md.push_str(&designer_section(p, amend));
    md.push_str(&design::design_only_section(false));
    md.push('\n');
    md.push_str(&crate::spacefiles::layers::brief_sections_amend(
        p,
        &crate::spacefiles::layers::key_for(amend, role),
        &a,
    ));
    md.push_str(&crate::knowledge::brief_section(p, role));
    md.push_str(&format!(
        "\n## Limits\n\n- Review rounds: up to {}.\n- Idle limit: {} minutes.\n",
        p.policy.limits.max_rounds, p.policy.limits.idle_minutes
    ));
    md.push_str(&format!(
        "\n## Rules\n\n- Report with `bf report {amend} --result built|blocked --role {role} --token <token>`; the report spends your token.\n- Never edit anything under the factory or engine folders.\n- Never run the human's commands (gates, the human's turns), `git push` or `git merge`.\n- If you cannot go on without the human's decision, ask: `bf ask --title \"<the question>\"`.\n- A check counts only when `bf evidence run` ran it.\n"
    ));
    let path = p.briefs_dir().join(format!("{amend}-{role}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    Ok(path)
}

/// The brief of the design stage for a design-stage role: no unit exists, so it lists the design records.
fn design_brief(p: &Project, r: &Role) -> R<std::path::PathBuf> {
    let role = r.name;
    let mut md = format!("# Brief: {DESIGN} as {role}\n\n");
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
    md.push_str(&format!(
        "## Your role\n\n{} Stage: design. No plan exists yet.\n\n## The design records\n\n",
        r.summary_text()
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
    md.push_str("\n## You may\n\nRead:\n");
    for x in r.reads_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str("\nWrite:\n");
    if r.writes_list().is_empty() {
        md.push_str("- nothing\n");
    }
    for x in r.writes_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str("\nRun:\n");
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
    md.push_str(&format!(
        "\n## Limits\n\n- Review rounds: up to {}.\n- Idle limit: {} minutes.\n",
        p.policy.limits.max_rounds, p.policy.limits.idle_minutes
    ));
    md.push_str(&format!(
        "\n## Rules\n\n- Report with `bf report {DESIGN} --result built|blocked --role {role} --token <token>`; the report spends your token and works outside a run.\n- Your token ends when a run starts or stops.\n- Never edit anything under the factory or engine folders.\n- Never run `bf gate`, `bf human-turn`, `git push` or `git merge`.\n- If you cannot go on without the human's decision, ask: `bf ask --title \"<the question>\"`.\n- A check counts only when `bf evidence run` ran it.\n"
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
                    format!("brief {unit}"),
                    "no such unit or checkpoint",
                    &["Use a unit or checkpoint ID from `bf status`."],
                    "The command prints a path.",
                ));
            }
        },
    };
    let wc = p.work_dir().join(unit);
    let mut md = format!(
        "# Brief: {unit} as {role}\n\n{label}: {}\n\n",
        s(u, "title")
    );
    if !s(u, "text").is_empty() {
        md.push_str(&format!("{}\n\n", s(u, "text")));
    }
    md.push_str(&format!(
        "## Your role\n\n{} Stage: {}.\n\n",
        r.summary_text(),
        r.stage
    ));
    if what == "checkpoint" {
        md.push_str("## What this checkpoint proves\n\n");
    } else {
        md.push_str("## What this unit delivers\n\n");
    }
    for id in ids {
        if let Some(rec) = p.get_record(&id)? {
            md.push_str(&format!("### {} {}\n\n", id, s(&rec, "title")));
            if !s(&rec, "text").is_empty() {
                md.push_str(&format!("{}\n\n", s(&rec, "text")));
            }
            for a in str_list(&rec, "acceptance") {
                md.push_str(&format!("- Acceptance: {a}\n"));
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
    md.push_str("\n## You may\n\nRead:\n");
    for x in r.reads_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str("\nWrite:\n");
    if r.writes_list().is_empty() {
        md.push_str("- nothing\n");
    }
    for x in r.writes_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str("\nRun:\n");
    for x in r.runs_list() {
        md.push_str(&format!("- `{x}`\n"));
    }
    md.push_str("\n## Where you work\n\n");
    if r.blind {
        md.push_str("You are a blind verifier: judge the built result against the contract above. Do not read the source.\n\n");
    } else {
        md.push_str(&format!(
            "Working copy: `{}`\n\nYou write no code and no file in it.\n\n",
            wc.display()
        ));
    }
    md.push_str(&crate::spacefiles::brief_sections(p, role));
    md.push_str(&format!(
        "## Limits\n\n- Review rounds: up to {}.\n- Idle limit: {} minutes.\n",
        p.policy.limits.max_rounds, p.policy.limits.idle_minutes
    ));
    md.push_str(&format!(
        "\n## Rules\n\n- Report with `bf report <unit> --result built|blocked --role {role} --token <token>`; the report spends your token and does not move the unit.\n- Never edit anything under the factory or engine folders.\n- Never run `bf gate`, `bf human-turn`, `git push` or `git merge`.\n- If you cannot go on without the human's decision, ask: `bf ask --title \"<the question>\"`.\n- A check counts only when `bf evidence run` ran it.\n"
    ));
    if r.stage == "built" && !r.writes_list().is_empty() {
        md.push_str("- Put each record from the working copy with `--token <token>`; a finding names the `unit` it is about, a unit that has started.\n");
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
        "list" => Ok(json!({"roles": ROLES.iter().map(describe).collect::<Vec<_>>()})),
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
            format!("run `bf roles {sub}`"),
            "unknown subcommand",
            &["Use `bf roles list`, `bf roles show <role>`, `bf roles token <unit> <role>` or `bf roles lift <stage|A-n> --quote \"<their words>\"`."],
            "The command prints its result.",
        )),
    }
}

fn unknown(name: &str) -> Fail {
    refuse(
        format!("use the role `{name}`"),
        "that is not one of the new roles",
        &["Run `bf roles list` for the names."],
        "The command prints the role.",
    )
}

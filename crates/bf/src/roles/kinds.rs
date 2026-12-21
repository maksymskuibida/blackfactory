//! The kind table (C-27): one row for each of the 17 kinds of work, with its role, its batch of
//! skills, its review guide, its tier, its tools, its note rule and what it reads, writes and runs.
//!
//! Today's role names stay the kinds' names and the keys of tokens and briefs (D-182). The table
//! reads no file and calls no code of the skills, the guides or the commands it names: a row names
//! them as strings (D-197). `of_key` gives the kind and the brief file of a token key, and
//! `new_harness` tells whether the project's installed harness is the new one.

use super::{Kind, Role, Skill};
use crate::plan;
use crate::store::Project;
use serde_json::{json, Value};

/// The kinds of review a design reviewer judges at the gates.
pub const REVIEW_KINDS: &[&str] = &["idea", "requirements", "architecture", "plan"];

/// The kinds of review a design reviewer judges inside an amendment, the agreement review with them.
pub const AMENDMENT_REVIEW_KINDS: &[&str] = &[
    "amendment",
    "requirements",
    "architecture",
    "legal",
    "plan",
    "agreement",
];

/// The file only the new harness installs.
const NEW_HARNESS_FILE: &str = ".claude/agents/implementer.md";

/// The shared skill every kind loads first.
const SHARED: &str = "bf-commands";

/// The tasks of a designer: the design stages and the amendment.
const IDEA: &[&str] = &["idea"];
const REQUIREMENTS: &[&str] = &["requirements"];
const ARCHITECTURE: &[&str] = &["architecture"];
const PLAN: &[&str] = &["plan"];
const AMENDMENT: &[&str] = &["amendment"];
const EVERY_TASK: &[&str] = &[];

/// A skill of a batch with the tasks it serves.
const fn skill(skill: &'static str, tasks: &'static [&'static str]) -> Skill {
    let name = skill;
    Skill { name, tasks }
}

const SHARED_SKILL: Skill = skill(SHARED, EVERY_TASK);

// The tools of the agent files at the base: a kind has these or fewer (D-198, R-84).
const CODE_TOOLS: &[&str] = &["Read", "Write", "Edit", "MultiEdit", "Glob", "Grep", "Bash"];
const DRAFT_TOOLS: &[&str] = &["Read", "Write", "Edit", "Glob", "Grep", "Bash"];
const WRITER_TOOLS: &[&str] = &["Read", "Write", "Glob", "Grep", "Bash"];
const READ_TOOLS: &[&str] = &["Read", "Glob", "Grep", "Bash"];
const WEB_READ_TOOLS: &[&str] = &["Read", "Glob", "Grep", "Bash", "WebSearch", "WebFetch"];
const WEB_DRAFT_TOOLS: &[&str] = &[
    "Read",
    "Write",
    "Edit",
    "Glob",
    "Grep",
    "Bash",
    "WebSearch",
    "WebFetch",
];

// The commands a kind may run.
const JUDGE_RUNS: &[&str] = &[
    "bf amend judge",
    "bf checkpoint finding|release --judge",
    "bf unit accept|release --judge",
    "bf record get|list",
    "bf plan check",
    "bf status",
];

/// The kinds of work, in the order of the unit roles, the design roles, the reviewing roles and the
/// judges. A tier is the policy's kind of work (`tiers` of the space policy): the four kinds with a
/// kind of work of their own read it, the others read the tier their role file's row names.
pub const KINDS: &[Kind] = &[
    Kind {
        name: "builder",
        role: "implementer",
        batch: &[SHARED_SKILL, skill("build-unit", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "builder",
        tools: CODE_TOOLS,
        note: true,
        blind: false,
        reads: &[],
        writes: &[],
        runs: &[
            "bf evidence run|verify|fail|unreachable|attach",
            "bf report",
            "bf ask",
            "bf unit owns",
            "bf record put finding",
            "bf record get|list",
            "bf status",
        ],
    },
    Kind {
        name: "reviewer",
        role: "reviewer",
        batch: &[SHARED_SKILL, skill("review-unit", EVERY_TASK)],
        guide: Some("review-unit"),
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "reviewer",
        tools: READ_TOOLS,
        note: true,
        blind: false,
        reads: &[],
        writes: &[],
        runs: &[
            "bf evidence verify|run",
            "bf report",
            "bf ask",
            "bf record put finding",
            "bf record get|list",
            "bf status",
        ],
    },
    Kind {
        name: "verifier",
        role: "verifier",
        batch: &[SHARED_SKILL, skill("verify-checks", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "verifier",
        tools: READ_TOOLS,
        note: false,
        blind: true,
        reads: &[],
        writes: &[],
        runs: &[
            "bf evidence run|verify|fail|unreachable|attach",
            "bf brief",
            "bf report",
            "bf ask",
            "bf record get|list",
            "bf status",
        ],
    },
    Kind {
        name: "designer",
        role: "implementer",
        batch: &[
            SHARED_SKILL,
            skill("design-idea", IDEA),
            skill("design-requirements", REQUIREMENTS),
            skill("design-architecture", ARCHITECTURE),
            skill("design-plan", PLAN),
            skill("design-amendment", AMENDMENT),
            skill("design-consistency", EVERY_TASK),
        ],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "designer",
        tools: DRAFT_TOOLS,
        note: true,
        blind: false,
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
    },
    Kind {
        name: "uiux-designer",
        role: "implementer",
        batch: &[SHARED_SKILL, skill("design-uiux", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "builder",
        tools: DRAFT_TOOLS,
        note: true,
        blind: false,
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
    },
    Kind {
        name: "fix-designer",
        role: "implementer",
        batch: &[SHARED_SKILL, skill("fix-design", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "fix_designer",
        tools: DRAFT_TOOLS,
        note: false,
        blind: false,
        // The strings of `roles.reads.fix_designer` and its two sisters hold the lists.
        reads: &[],
        writes: &[],
        runs: &[],
    },
    Kind {
        name: "knowledge-writer",
        role: "implementer",
        batch: &[SHARED_SKILL, skill("code-knowledge", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "knowledge_writer",
        tools: WRITER_TOOLS,
        note: false,
        blind: false,
        reads: &[],
        writes: &[],
        runs: &[],
    },
    Kind {
        name: "security-expert",
        role: "implementer",
        batch: &[SHARED_SKILL, skill("threat-model", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "reviewer",
        tools: DRAFT_TOOLS,
        note: true,
        blind: false,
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
    },
    Kind {
        name: "lawyer",
        role: "implementer",
        batch: &[SHARED_SKILL, skill("legal-design", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "reviewer",
        tools: WEB_DRAFT_TOOLS,
        note: true,
        blind: false,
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
    },
    Kind {
        name: "rule-proposer",
        role: "implementer",
        batch: &[SHARED_SKILL, skill("rule-proposal", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "rule_proposer",
        tools: WRITER_TOOLS,
        note: false,
        blind: false,
        reads: &[],
        writes: &[],
        runs: &[],
    },
    Kind {
        name: "design-reviewer",
        role: "reviewer",
        batch: &[
            SHARED_SKILL,
            skill("review-design", EVERY_TASK),
            skill("design-consistency", EVERY_TASK),
        ],
        guide: Some("review-design"),
        review_kinds: REVIEW_KINDS,
        amendment_review_kinds: AMENDMENT_REVIEW_KINDS,
        tier: "reviewer",
        tools: READ_TOOLS,
        note: true,
        blind: false,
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
    },
    Kind {
        name: "security-auditor",
        role: "reviewer",
        batch: &[SHARED_SKILL, skill("audit-security", EVERY_TASK)],
        guide: Some("audit-security"),
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "reviewer",
        tools: READ_TOOLS,
        note: true,
        blind: false,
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
    },
    Kind {
        name: "legal-auditor",
        role: "reviewer",
        batch: &[SHARED_SKILL, skill("audit-legal", EVERY_TASK)],
        guide: Some("audit-legal"),
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "reviewer",
        tools: WEB_READ_TOOLS,
        note: true,
        blind: false,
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
    },
    Kind {
        name: "uiux-verifier",
        role: "verifier",
        batch: &[SHARED_SKILL, skill("verify-uiux", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "verifier",
        tools: READ_TOOLS,
        note: false,
        blind: true,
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
    },
    Kind {
        name: "repair-judge",
        role: "judge",
        batch: &[SHARED_SKILL, skill("judge-verdict", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "reviewer",
        tools: READ_TOOLS,
        note: false,
        blind: false,
        reads: &[],
        writes: &[],
        runs: JUDGE_RUNS,
    },
    Kind {
        name: "findings-judge",
        role: "judge",
        batch: &[SHARED_SKILL, skill("judge-verdict", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "reviewer",
        tools: READ_TOOLS,
        note: false,
        blind: false,
        reads: &[],
        writes: &[],
        runs: JUDGE_RUNS,
    },
    Kind {
        name: "release-judge",
        role: "judge",
        batch: &[SHARED_SKILL, skill("judge-verdict", EVERY_TASK)],
        guide: None,
        review_kinds: &[],
        amendment_review_kinds: &[],
        tier: "reviewer",
        tools: READ_TOOLS,
        note: false,
        blind: false,
        reads: &[],
        writes: &[],
        runs: JUDGE_RUNS,
    },
];

/// The kind called `kind`, if it is one of the 17.
pub fn get(kind: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.name == kind)
}

impl Kind {
    /// The skills the brief of a piece of work at `task` lists: those that serve every task and those
    /// of the task at hand, in the order of the batch (D-200).
    pub fn skills_for(&self, task: &str) -> Vec<&'static str> {
        self.batch
            .iter()
            .filter(|s| s.tasks.is_empty() || s.tasks.contains(&task))
            .map(|s| s.name)
            .collect()
    }

    /// A list of the kind: the table's items, then the lines the strings add under `roles.<list>.<kind>`
    /// (the lists of the roles that keep them there) and `kinds.<list>.<kind>`, one per line.
    fn list(&self, which: &str, table: &'static [&'static str]) -> Vec<String> {
        let mut v: Vec<String> = table.iter().map(|x| Role::text_of(x)).collect();
        let id = self.name.replace('-', "_");
        for key in [format!("roles.{which}.{id}"), format!("kinds.{which}.{id}")] {
            v.extend(
                crate::strings::t(&key, &[])
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_string),
            );
        }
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
}

/// What `bf roles list --json` shows of one kind: its role, batch, guide, tier and permissions.
pub fn describe(k: &Kind) -> Value {
    let batch: Vec<Value> = k
        .batch
        .iter()
        .map(|s| json!({"skill": s.name, "tasks": s.tasks}))
        .collect();
    json!({
        "name": k.name, "role": k.role, "batch": batch, "guide": k.guide, "tier": k.tier,
        "kinds": k.review_kinds, "amendment_kinds": k.amendment_review_kinds,
        "tools": k.tools, "note": k.note, "blind": k.blind,
        "reads": k.reads_list(), "writes": k.writes_list(), "runs": k.runs_list(),
    })
}

/// Whether the project's installed harness is the new one: `.claude/agents/implementer.md`, a file
/// only the new harness installs, stands in the project (H-31). A project with the old harness keeps
/// the base's behaviour (D-201, TH-26).
pub fn new_harness(p: &Project) -> bool {
    p.root.join(NEW_HARNESS_FILE).exists()
}

/// The kind a token key gives and the file of its brief (H-32).
#[derive(Debug, Clone)]
pub struct KeyKind {
    pub kind: &'static Kind,
    /// The file the brief of the key is written to in the briefs folder; none for a judge.
    pub brief: Option<String>,
}

/// The brief file of a key: the key with each colon turned into a dash, with `.md` added.
fn brief_of(key: &str) -> String {
    format!("{}.md", key.replace(':', "-"))
}

/// A kind of the 14 whose word is the role word of a key; the judges have a word of their own.
fn kind_of_word(word: &str) -> Option<&'static Kind> {
    get(word).filter(|k| k.role != "judge")
}

/// A number that follows a judge's key: the sequence of its turn.
fn is_seq(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit())
}

/// The kind and the brief file of a token key, for every key shape the engine issues, and none for a
/// key of another shape (C-27):
///
/// - `<subject>:<role>`, the kind being the role word; `<A>:judge` is the repair judge's, which has no
///   brief, and the knowledge writer's brief is `design-knowledge-writer.md`;
/// - `<K>:audit:<check>`, whose kind is the role the plan gives the check (`ckaudit::role_of`);
/// - `<subject>:design-reviewer:<review kind>` and `<A>:uiux-verifier:ui`;
/// - `<A>:<role>:<stage>`, a stage designer of an amendment split;
/// - `<subject>:judge:<n>` and `<subject>:judge-release:<n>`, the findings and release judges.
pub fn of_key(p: &Project, key: &str) -> Option<KeyKind> {
    let parts: Vec<&str> = key.split(':').collect();
    if parts
        .iter()
        .any(|x| x.is_empty() || x.contains(char::is_whitespace))
    {
        return None;
    }
    let with_brief = |kind: &'static Kind, brief: String| {
        Some(KeyKind {
            kind,
            brief: Some(brief),
        })
    };
    match parts.as_slice() {
        [_, "judge"] => Some(KeyKind {
            kind: get("repair-judge")?,
            brief: None,
        }),
        [_, "knowledge-writer"] => with_brief(
            get("knowledge-writer")?,
            format!("{}-knowledge-writer.md", super::DESIGN),
        ),
        [_, word] => with_brief(kind_of_word(word)?, brief_of(key)),
        [_, "audit", check] => {
            let pl = plan::load(p).ok()?;
            let role = crate::ckaudit::role_of(&pl, check);
            with_brief(kind_of_word(role)?, brief_of(key))
        }
        [_, "judge", seq] if is_seq(seq) => Some(KeyKind {
            kind: get("findings-judge")?,
            brief: None,
        }),
        [_, "judge-release", seq] if is_seq(seq) => Some(KeyKind {
            kind: get("release-judge")?,
            brief: None,
        }),
        [subject, "design-reviewer", review] => {
            let at_gate = *subject == super::DESIGN && REVIEW_KINDS.contains(review);
            let in_amendment =
                super::is_amendment(subject) && AMENDMENT_REVIEW_KINDS.contains(review);
            if !(at_gate || in_amendment) {
                return None;
            }
            with_brief(get("design-reviewer")?, brief_of(key))
        }
        [subject, role, stage] => {
            let stage_role = super::is_amendment(subject)
                && super::design::STAGES.contains(stage)
                && super::design::stage_roles(stage).contains(role);
            if !stage_role {
                return None;
            }
            with_brief(kind_of_word(role)?, brief_of(key))
        }
        _ => None,
    }
}

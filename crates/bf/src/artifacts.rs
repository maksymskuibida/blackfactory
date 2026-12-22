//! The artifact table (C-31, D-202): one row for each kind of artifact a role hands to the engine with
//! its token, the command forms that take it, the kinds of work that write it (C-27) and its required
//! parts, or no part and the reason. `require` is the one check every intake point calls after its own
//! checks and before it writes, and it refuses an artifact that misses a part with the four-part refusal.
//!
//! The parts bind only in a project whose installed harness is the new one (`kinds::new_harness`): with
//! the old harness every intake keeps today's checks (D-201, TH-26). The table reads no file of the
//! commands or the skills; the scan of the command forms and the comparison with the skills' results
//! are tests of their own (C-43), so the core uses no command file (D-197).

use crate::refusal::{from_key, R};
use crate::roles::kinds;
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;

/// What a check asks of a part.
#[derive(Clone, Copy, Debug)]
pub enum Check {
    /// A text that is not blank, or a list with an entry, or a table with a field.
    Filled,
    /// A list, which may be empty.
    Present,
    /// A list that holds a link to a record whose ID begins with the prefix and a dash.
    Link(&'static str),
    /// A Markdown text with a section headed `## <heading>` and a line under it. The heading is
    /// matched at its start and without regard to case.
    Heading(&'static str),
    /// A list of at least one entry, each holding at least one of the keys, filled.
    Each(&'static [&'static str]),
}

/// One required part: its name, the fields or sections it is read from (any one of them counts), the
/// check, and, for a part that binds only for some values, the field and the words it binds for.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub name: &'static str,
    pub reads: &'static [&'static str],
    pub check: Check,
    pub when: Option<(&'static str, &'static [&'static str])>,
}

/// One kind of artifact: its name, the command forms that take it, the kinds of work that write it and
/// its required parts. A row with no part has its reason under `artifacts.reason.<key>` in the strings.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub name: &'static str,
    pub forms: &'static [&'static str],
    pub writers: &'static [&'static str],
    pub parts: &'static [Part],
}

const fn part(name: &'static str, reads: &'static [&'static str], check: Check) -> Part {
    Part {
        name,
        reads,
        check,
        when: None,
    }
}

const fn part_when(
    name: &'static str,
    reads: &'static [&'static str],
    check: Check,
    field: &'static str,
    words: &'static [&'static str],
) -> Part {
    Part {
        name,
        reads,
        check,
        when: Some((field, words)),
    }
}

const fn row(
    name: &'static str,
    forms: &'static [&'static str],
    writers: &'static [&'static str],
    parts: &'static [Part],
) -> Row {
    Row {
        name,
        forms,
        writers,
        parts,
    }
}

// The names of the rows that are not a record kind; the intake points call `require` with these.
pub const REPORT: &str = "report";
pub const EVIDENCE_ATTACH: &str = "evidence:attach";
pub const EVIDENCE_JUDGE: &str = "evidence:judge";
pub const VERDICT_FINDINGS: &str = "verdict:findings";
pub const VERDICT_RELEASE: &str = "verdict:release";
pub const VERDICT_AMEND: &str = "verdict:amend";
pub const KNOWLEDGE_NOTE: &str = "knowledge:note";
pub const RULE_PROPOSAL: &str = "rule:proposal";
pub const REVIEW_SPLIT: &str = "review:split";
pub const CHECKPOINT_SCOPE: &str = "checkpoint:scope";
pub const UNIT_RESTORE: &str = "unit:restore";
pub const CLAIM: &str = "claim";
pub const SPACE_SHOW: &str = "space:show";
pub const SPACE_EDIT: &str = "space:edit";

/// The prefix of the row of a record kind.
const RECORD_PREFIX: &str = "record:";

/// The name of the row of a record kind put with a token.
pub fn record(kind: &str) -> String {
    format!("{RECORD_PREFIX}{kind}")
}

const RECORD_PUT: &[&str] = &["bf record put"];
const DESIGNER: &[&str] = &["designer"];
const FIXERS: &[&str] = &["designer", "fix-designer"];
const FINDERS: &[&str] = &[
    "reviewer",
    "verifier",
    "uiux-verifier",
    "design-reviewer",
    "security-auditor",
    "legal-auditor",
];
const REPORTERS: &[&str] = &[
    "builder",
    "reviewer",
    "verifier",
    "designer",
    "uiux-designer",
    "fix-designer",
    "knowledge-writer",
    "security-expert",
    "lawyer",
    "rule-proposer",
    "design-reviewer",
    "security-auditor",
    "legal-auditor",
    "uiux-verifier",
];

/// The table: every kind of artifact the engine takes in with a token.
pub static ROWS: &[Row] = &[
    // The records of the design stages and of the plan (D-202: their parts come from the stage methods).
    row(
        "record:idea",
        RECORD_PUT,
        DESIGNER,
        &[
            part("problem", &["text"], Check::Heading("Problem")),
            part("user", &["text"], Check::Heading("Who it is for")),
            part("measures", &["text"], Check::Heading("Success measures")),
            part("left_out", &["text"], Check::Heading("Left out")),
            part("risks", &["text"], Check::Heading("Risks")),
        ],
    ),
    row(
        "record:requirement",
        RECORD_PUT,
        DESIGNER,
        &[
            part("acceptance", &["acceptance"], Check::Filled),
            part("decision_link", &["links"], Check::Link("D")),
        ],
    ),
    row(
        "record:component",
        RECORD_PUT,
        DESIGNER,
        &[
            part("depends_on", &["depends_on"], Check::Present),
            part("layer", &["layer"], Check::Filled),
        ],
    ),
    row(
        "record:screen",
        RECORD_PUT,
        &["uiux-designer"],
        &[part("states", &["states"], Check::Filled)],
    ),
    row(
        "record:journey",
        RECORD_PUT,
        &["designer", "uiux-designer"],
        &[part("steps", &["steps"], Check::Filled)],
    ),
    row(
        "record:target",
        RECORD_PUT,
        DESIGNER,
        &[part("measure", &["measure"], Check::Filled)],
    ),
    row(
        "record:threat",
        RECORD_PUT,
        &["security-expert"],
        &[
            part("protects", &["protects"], Check::Filled),
            part("attack", &["attack"], Check::Filled),
            part("mitigation", &["mitigation"], Check::Filled),
        ],
    ),
    row(
        "record:decision",
        RECORD_PUT,
        FIXERS,
        &[part("chosen", &["chosen"], Check::Filled)],
    ),
    row(
        "record:unit",
        RECORD_PUT,
        DESIGNER,
        &[
            part("files", &["files"], Check::Filled),
            part("checkpoint", &["checkpoint"], Check::Filled),
            part("depends_on", &["depends_on"], Check::Present),
            part("tests", &["tests", "full_suite"], Check::Filled),
        ],
    ),
    row(
        "record:handoff",
        RECORD_PUT,
        DESIGNER,
        &[part("contract", &["contract"], Check::Filled)],
    ),
    row(
        "record:checkpoint",
        RECORD_PUT,
        DESIGNER,
        &[part("proves", &["proves"], Check::Filled)],
    ),
    row(
        "record:check",
        RECORD_PUT,
        DESIGNER,
        &[
            part("how", &["how"], Check::Filled),
            part("proves", &["proves"], Check::Filled),
        ],
    ),
    row("record:plan_settings", RECORD_PUT, DESIGNER, &[]),
    row(
        "record:finding",
        RECORD_PUT,
        FINDERS,
        &[
            part("severity", &["severity"], Check::Filled),
            part("where", &["where", "pin"], Check::Filled),
            part("action", &["action"], Check::Filled),
        ],
    ),
    row(
        "record:markets",
        RECORD_PUT,
        &["designer", "lawyer"],
        &[part("markets", &["markets"], Check::Filled)],
    ),
    row(
        "record:legal",
        RECORD_PUT,
        &["lawyer", "legal-auditor"],
        &[
            part("severity", &["severity"], Check::Filled),
            part("where", &["where"], Check::Filled),
            part("action", &["action"], Check::Filled),
        ],
    ),
    row("record:question", RECORD_PUT, DESIGNER, &[]),
    // `bf record apply` changes many records with one file; each resulting record is judged as a put judges it.
    row("changes:apply", &["bf record apply"], DESIGNER, &[]),
    // The reports of every role: a blocked report says what holds the work and what would end the hold.
    row(
        REPORT,
        &["bf report"],
        REPORTERS,
        &[part_when(
            "note",
            &["note"],
            Check::Filled,
            "result",
            &["blocked"],
        )],
    ),
    row(
        EVIDENCE_ATTACH,
        &["bf evidence attach"],
        &["verifier", "uiux-verifier", "design-reviewer"],
        &[part_when(
            "says",
            &["says"],
            Check::Filled,
            "outcome",
            &["met", "failed", "unreachable"],
        )],
    ),
    row(
        EVIDENCE_JUDGE,
        &["bf evidence run --judge"],
        &["reviewer"],
        &[part("reason", &["reason"], Check::Filled)],
    ),
    row(
        VERDICT_FINDINGS,
        &["bf unit accept --judge", "bf checkpoint finding --judge"],
        &["findings-judge"],
        &[],
    ),
    row(
        VERDICT_RELEASE,
        &["bf unit release --judge", "bf checkpoint release --judge"],
        &["release-judge"],
        &[],
    ),
    row(VERDICT_AMEND, &["bf amend judge"], &["repair-judge"], &[]),
    row(
        KNOWLEDGE_NOTE,
        &["bf knowledge put"],
        &["knowledge-writer"],
        &[
            part("purpose", &["note"], Check::Heading("Purpose and users")),
            part("flows", &["note"], Check::Heading("Main parts and flows")),
            part("build", &["note"], Check::Heading("Build test and run")),
            part("conventions", &["note"], Check::Heading("Conventions")),
            part("traps", &["note"], Check::Heading("Traps")),
            part("proposed", &["note"], Check::Heading("Proposed behaviours")),
            part("coverage", &["note"], Check::Heading("Coverage")),
        ],
    ),
    row(
        RULE_PROPOSAL,
        &["bf rules propose"],
        &["rule-proposer"],
        &[
            part("text", &["proposals"], Check::Each(&["text"])),
            part(
                "findings",
                &["proposals"],
                Check::Each(&["findings", "finding"]),
            ),
            part("touches", &["proposals"], Check::Each(&["touches"])),
        ],
    ),
    row(
        REVIEW_SPLIT,
        &["bf review split"],
        DESIGNER,
        &[part("stages", &["stages"], Check::Filled)],
    ),
    row(
        CHECKPOINT_SCOPE,
        &["bf checkpoint scope"],
        &["fix-designer"],
        &[part("verdict", &["verdict"], Check::Filled)],
    ),
    row(
        UNIT_RESTORE,
        &["bf unit restore"],
        &["builder"],
        &[part("paths", &["paths"], Check::Filled)],
    ),
    // `bf roles claim --token` (C-28) reads a token and hands in nothing to keep.
    row(CLAIM, &["bf roles claim"], REPORTERS, &[]),
    row(SPACE_SHOW, &["bf space show"], &[], &[]),
    row(SPACE_EDIT, &["bf space edit"], &[], &[]),
];

/// The row of an artifact name.
pub fn find(name: &str) -> Option<&'static Row> {
    ROWS.iter().find(|r| r.name == name)
}

impl Row {
    /// The key of the row in the strings: the name with each colon turned into an underscore.
    pub fn key(&self) -> String {
        self.name.replace(':', "_")
    }

    /// The reason a row names no part, or none for a row that names parts.
    pub fn reason(&self) -> Option<String> {
        if self.parts.is_empty() {
            Some(t(&format!("artifacts.reason.{}", self.key()), &[]))
        } else {
            None
        }
    }

    /// The first part the value misses, in the order of the row.
    pub fn first_missing(&self, value: &Value) -> Option<&Part> {
        self.parts
            .iter()
            .find(|p| p.applies(value) && !p.holds(value))
    }
}

/// A value that holds something: a text that is not blank, a list or a table with an entry, a number
/// or a switch.
fn filled(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::String(s) => !s.trim().is_empty(),
        Value::Array(a) => !a.is_empty() && a.iter().all(filled),
        Value::Object(o) => !o.is_empty(),
        _ => true,
    }
}

/// Whether the text has a section headed `## <heading>` with a line under it before the next one.
fn has_section(text: &str, heading: &str) -> bool {
    let wanted = heading.to_lowercase();
    let mut inside = false;
    for line in text.lines() {
        if let Some(h) = line.trim_end().strip_prefix("## ") {
            if inside {
                return false;
            }
            inside = h.trim().to_lowercase().starts_with(&wanted);
        } else if inside && !line.trim().is_empty() {
            return true;
        }
    }
    false
}

/// Whether the text of a link names a record of the prefix: `D-12` for `D`.
fn is_link(link: &str, prefix: &str) -> bool {
    link.strip_prefix(prefix)
        .and_then(|r| r.strip_prefix('-'))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

impl Part {
    /// Whether the part binds this value: a part with a condition binds only when the field holds one
    /// of its words.
    pub fn applies(&self, value: &Value) -> bool {
        match self.when {
            None => true,
            Some((field, words)) => value
                .get(field)
                .and_then(|v| v.as_str())
                .is_some_and(|w| words.contains(&w)),
        }
    }

    /// Whether the value holds the part: any one of the fields it is read from passes the check.
    pub fn holds(&self, value: &Value) -> bool {
        self.reads.iter().any(|field| {
            let Some(v) = value.get(field) else {
                return false;
            };
            match self.check {
                Check::Filled => filled(v),
                Check::Present => v.is_array(),
                Check::Link(prefix) => v.as_array().is_some_and(|a| {
                    a.iter()
                        .any(|l| l.as_str().is_some_and(|l| is_link(l, prefix)))
                }),
                Check::Heading(heading) => v.as_str().is_some_and(|s| has_section(s, heading)),
                Check::Each(keys) => v.as_array().is_some_and(|a| {
                    !a.is_empty()
                        && a.iter()
                            .all(|e| keys.iter().any(|k| e.get(k).is_some_and(filled)))
                }),
            }
        })
    }

    /// The one line that says what the check asks, from the strings.
    pub fn line(&self) -> String {
        match self.check {
            Check::Filled => t("artifacts.check.filled", &[]),
            Check::Present => t("artifacts.check.present", &[]),
            Check::Link(prefix) => t("artifacts.check.link", &[("prefix", prefix)]),
            Check::Heading(heading) => t("artifacts.check.heading", &[("heading", heading)]),
            Check::Each(keys) => t("artifacts.check.each", &[("keys", &join(keys))]),
        }
    }

    /// The fields or sections the part is read from, as a sentence part.
    pub fn reads_text(&self) -> String {
        join(self.reads)
    }
}

/// The names joined by the word `or`, each in backticks.
fn join(names: &[&str]) -> String {
    names
        .iter()
        .map(|n| t("artifacts.join.field", &[("field", n)]))
        .collect::<Vec<_>>()
        .join(&t("artifacts.join.or", &[]))
}

/// The intake check of an artifact handed in with a token (D-202): the first required part the value
/// misses is refused with the four-part refusal that names the part and the artifact and the step that
/// adds it. It runs only in a project whose installed harness is the new one, where the kinds that write
/// the artifacts exist; with the old harness the artifact is taken as at the base (D-201). A name that
/// is on no row is refused there too, so no kind of artifact escapes the table.
pub fn require(p: &Project, name: &str, value: &Value) -> R<()> {
    if !kinds::new_harness(p) {
        return Ok(());
    }
    let Some(row) = find(name) else {
        return Err(from_key("artifacts.unknown", &[("artifact", name)]));
    };
    match row.first_missing(value) {
        None => Ok(()),
        Some(part) => Err(from_key(
            "artifacts.missing",
            &[
                ("artifact", name),
                ("form", row.forms.first().copied().unwrap_or("")),
                ("part", part.name),
                ("reads", &part.reads_text()),
                ("check", &part.line()),
            ],
        )),
    }
}

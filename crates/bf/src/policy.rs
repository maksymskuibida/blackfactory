//! The space policy and settings: the policy types and the default policy file (component: the space policy and settings). Moved out of `store.rs` with no change of behaviour (C-1).

use crate::strings;
use serde::{Deserialize, Serialize};

pub mod check;
pub mod space;

/// The defaults of D-57: what a key that an accepted policy or an old record lacks reads. They live
/// here and nowhere else in code; no accepted copy, record or log is rewritten to add them.
pub mod defaults {
    pub const FIX_DESIGNER_TIER: &str = "strong";
    pub const FIX_DESIGNER_EFFORT: &str = "high";
    pub const KNOWLEDGE_WRITER_TIER: &str = "standard";
    pub const KNOWLEDGE_WRITER_EFFORT: &str = "medium";
    pub const RULE_PROPOSER_TIER: &str = "strong";
    pub const RULE_PROPOSER_EFFORT: &str = "medium";
    /// `[rules] note_bytes`.
    pub const RULES_NOTE_BYTES: usize = 8000;
    /// `[budget] unknown_limit`: it holds nothing in a space with no cap.
    pub const UNKNOWN_LIMIT: u32 = 5;
    /// `[human] name_same_wait`.
    pub const NAME_SAME_WAIT: bool = false;
    /// `[budget] unit` when an accepted copy names none.
    pub const BUDGET_UNIT: &str = "USD";
}

/// The sections that describe the machine, the human and the guard: one for the workspace, held in
/// the default space's file (D-56). `absent` and `disk` describe the machine and the human's flag, so
/// they stay with them.
pub const WORKSPACE_SECTIONS: [&str; 8] = [
    "exec", "guard", "human", "roles", "context", "evidence", "absent", "disk",
];
/// The sections that steer the work: each space's own (D-56).
pub const SPACE_SECTIONS: [&str; 12] = [
    "gates",
    "limits",
    "tiers",
    "efforts",
    "models",
    "budget",
    "review",
    "unit_checks",
    "ledger",
    "rules",
    "repo",
    "targets",
];

/// The default policy file. `exec_path` and `git` are captured from the human's shell at `bf init`.
pub fn default_policy_text(exec_path: &str, git: &str) -> String {
    // A config template the engine parses back: kept in code, not in a key (the parser and the
    // writer must agree on it).
    format!(
        r#"# Black Factory policy. Only the human edits this file.
[limits]
max_rounds = 3        # review rounds before a unit is parked
idle_minutes = 60     # a running unit with no event for this long is reported idle (never parked for it)
max_attempts = 10     # failing check runs and blocked reports in a row before a unit is parked
checkpoint_reviews = 3 # reviews a checkpoint may have before it parks with a high or medium finding open

[context]
max_share = 40        # percent of the context window a conductor's session may fill before the hook says so
max_age_seconds = 900 # a saved share older than this is not used: no note is made

[tiers]               # model tier by kind of work: cheap, standard or strong
conductor = "standard"          # conducting the build loop
designer = "strong"             # a design stage
amender = "strong"              # an amendment
advisor = "strong"              # advising the conductor on a question that needs judgment
builder = "standard"            # building
reviewer = "strong"             # reviewing a unit
checkpoint_reviewer = "strong"  # reviewing a checkpoint
verifier = "standard"           # verifying

[efforts]             # effort by kind of work: low, medium or high
conductor = "medium"
designer = "high"
amender = "high"
advisor = "high"
builder = "medium"
reviewer = "high"
checkpoint_reviewer = "high"
verifier = "low"

# A model named outright for a harness replaces the harness's choice for the tier. Optional, one table
# per kind of work, for example a [models.builder] table holding claude = "a-model-name".

[budget]
cap = 0.0             # 0 means no cap; with a cap, every `bf report` must carry --cost
unit = "USD"

[review]
required = true       # a unit needs a clean review before it can land
# A plan repair with no design part is judged by a strong model: a straightforward one inside the limits
# below is approved with no human, any other one asks the human. false: every plan repair goes to the
# human as before.
repair_judge = true
# The limits of that judge (the human's bound): the most a checkpoint's scope may change, in percent of
# its estimate, counted over this repair and the judged repairs the human has not seen; and the longest
# run of waves in a row that hold one unit of a checkpoint each that a repair may make or lengthen.
judge_scope_percent = 30
judge_chain_waves = 3
# A fix for a critical, high or medium finding of a checkpoint review is designed as a whole by a strong
# designer before a builder starts, and the designer says itself whether the fix waits for the human's
# yes (R-64). false: the builder starts at once, as before.
fix_design = true

[repo]
# How a code repository's main branch comes in from its remote when a stage needs the newer commit:
# "auto" lets the engine do it (`bf repo sync`, a fast-forward that cannot lose work); "ask" takes the
# human's word once, with --quote, and then goes on as "auto".
sync = "auto"

[unit_checks]
# Checks every unit must pass, each with its exact command, for example the lint step and the whole
# test suite: list = [{{ name = "lint", command = "cargo clippy -- -D warnings" }}]. Empty as shipped.
list = []

[ledger]
kinds = ["requirement", "component", "screen", "journey", "target", "threat", "decision"]

[evidence]
tail_bytes = 4000
max_attach_bytes = 5242880

[human]
sessions = []         # session ids that count as the human's own; empty means any session
# A decision is the quote the conductor names from the human's message; the engine stores both. These
# two lists only add a visible caution beside the decision ("the message also contains: not"). They
# never refuse anything.
approval_words = {approve}
refusal_words = {refuse}
transcript_root = "~/.claude/projects"   # where the harness keeps its transcripts
# "soft" records the turn from the hook payload and only notes what the transcript says (match, differs,
# unparsed, absent). "strict" refuses a turn unless the transcript, under the root above, already ends
# with the prompt; the harness may write the transcript only after the hook runs.
transcript_match = "soft"

[gates]
in_order = true       # a design gate opens only after the earlier ones are approved, and only with records behind it

[roles]
tokens = true         # `bf report` needs the one-use token that `bf next` handed out for the role

[exec]
# Checks run through /bin/sh with exactly this PATH and `git` is this program, whatever the caller's
# environment says. Captured at `bf init`; only the human edits it.
path = {path}
git = {git}
sandbox = true        # run checks and git under sandbox-exec where it works (macOS); see `bf doctor`
network = false       # true lets checks reach the network under the sandbox
env = []              # extra environment variable names a check may see, e.g. ["JAVA_HOME"]
# {cc_comment}
compile_cache = ""

[guard]
allow = "abstain"     # "abstain" prints {{}} and leaves the decision to the harness's own prompts; "allow" approves
protected_extra = []  # more paths agents may not write
"#,
        path = toml::Value::String(exec_path.to_string()),
        git = toml::Value::String(git.to_string()),
        cc_comment = strings::t("cli.policy.compile_cache.comment", &[]),
        approve = toml::Value::Array(
            DEFAULT_APPROVAL
                .iter()
                .map(|w| toml::Value::String(w.to_string()))
                .collect()
        ),
        refuse = toml::Value::Array(
            DEFAULT_REFUSAL
                .iter()
                .map(|w| toml::Value::String(w.to_string()))
                .collect()
        ),
    )
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Limits {
    pub max_rounds: u32,
    pub idle_minutes: u64,
    pub max_attempts: u32,
    /// Reviews a checkpoint may have before it parks with a high or medium finding still open.
    pub checkpoint_reviews: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_rounds: 3,
            idle_minutes: 60,
            max_attempts: 10,
            checkpoint_reviews: 3,
        }
    }
}
/// How full a conductor's session may let its context get, and how old a saved share may be.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ContextPol {
    /// Percent of the context window; above it the hook adds a note for the conductor.
    pub max_share: f64,
    /// A share saved longer ago than this many seconds is not used.
    pub max_age_seconds: u64,
}
impl Default for ContextPol {
    fn default() -> Self {
        ContextPol {
            max_share: 40.0,
            max_age_seconds: 900,
        }
    }
}
/// The disk a run holds (D-109): two levels at which the engine warns. It never refuses for the disk.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct DiskPol {
    /// Gigabytes `.bf/work` may hold before the engine warns.
    pub warn_gb: u64,
    /// Gigabytes the volume of `.bf/work` may have free before the engine warns more strongly.
    pub low_free_gb: u64,
}
impl Default for DiskPol {
    fn default() -> Self {
        DiskPol {
            warn_gb: 20,
            low_free_gb: 10,
        }
    }
}
/// The kinds of work in the factory, in the order the policy lists them. Each has a tier, an effort
/// and optionally a model per harness.
pub const WORK_KINDS: [&str; 8] = [
    "conductor",
    "designer",
    "amender",
    "advisor",
    "builder",
    "reviewer",
    "checkpoint_reviewer",
    "verifier",
];

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Tiers {
    pub conductor: String,
    pub designer: String,
    pub amender: String,
    pub advisor: String,
    pub builder: String,
    pub reviewer: String,
    pub checkpoint_reviewer: String,
    pub verifier: String,
    pub fix_designer: String,
    pub knowledge_writer: String,
    pub rule_proposer: String,
}
impl Default for Tiers {
    fn default() -> Self {
        Tiers {
            conductor: "standard".into(),
            designer: "strong".into(),
            amender: "strong".into(),
            advisor: "strong".into(),
            builder: "standard".into(),
            reviewer: "strong".into(),
            checkpoint_reviewer: "strong".into(),
            verifier: "standard".into(),
            fix_designer: defaults::FIX_DESIGNER_TIER.into(),
            knowledge_writer: defaults::KNOWLEDGE_WRITER_TIER.into(),
            rule_proposer: defaults::RULE_PROPOSER_TIER.into(),
        }
    }
}
impl Tiers {
    pub fn get(&self, kind: &str) -> &str {
        match kind {
            "conductor" => &self.conductor,
            "designer" => &self.designer,
            "amender" => &self.amender,
            "advisor" => &self.advisor,
            "reviewer" => &self.reviewer,
            "checkpoint_reviewer" => &self.checkpoint_reviewer,
            "verifier" => &self.verifier,
            "fix_designer" => &self.fix_designer,
            "knowledge_writer" => &self.knowledge_writer,
            "rule_proposer" => &self.rule_proposer,
            _ => &self.builder,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Efforts {
    pub conductor: String,
    pub designer: String,
    pub amender: String,
    pub advisor: String,
    pub builder: String,
    pub reviewer: String,
    pub checkpoint_reviewer: String,
    pub verifier: String,
    pub fix_designer: String,
    pub knowledge_writer: String,
    pub rule_proposer: String,
}
impl Default for Efforts {
    fn default() -> Self {
        Efforts {
            conductor: "medium".into(),
            designer: "high".into(),
            amender: "high".into(),
            advisor: "high".into(),
            builder: "medium".into(),
            reviewer: "high".into(),
            checkpoint_reviewer: "high".into(),
            verifier: "low".into(),
            fix_designer: defaults::FIX_DESIGNER_EFFORT.into(),
            knowledge_writer: defaults::KNOWLEDGE_WRITER_EFFORT.into(),
            rule_proposer: defaults::RULE_PROPOSER_EFFORT.into(),
        }
    }
}
impl Efforts {
    pub fn get(&self, kind: &str) -> &str {
        match kind {
            "conductor" => &self.conductor,
            "designer" => &self.designer,
            "amender" => &self.amender,
            "advisor" => &self.advisor,
            "reviewer" => &self.reviewer,
            "checkpoint_reviewer" => &self.checkpoint_reviewer,
            "verifier" => &self.verifier,
            "fix_designer" => &self.fix_designer,
            "knowledge_writer" => &self.knowledge_writer,
            "rule_proposer" => &self.rule_proposer,
            _ => &self.builder,
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Budget {
    pub cap: f64,
    pub unit: String,
    /// How many spends of unknown cost the work may add before it stops (D-58). It holds nothing in a
    /// space with no cap.
    pub unknown_limit: u32,
    /// The price table by model, then by kind of token; the cost unit reads it (H-14). With none, a
    /// cost in money is unknown and the tokens are still recorded.
    pub prices: std::collections::BTreeMap<String, std::collections::BTreeMap<String, f64>>,
}
impl Default for Budget {
    fn default() -> Self {
        Budget {
            cap: 0.0,
            unit: defaults::BUDGET_UNIT.into(),
            unknown_limit: defaults::UNKNOWN_LIMIT,
            prices: Default::default(),
        }
    }
}

/// The `[rules]` section of a space (D-56).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct RulesPol {
    pub note_bytes: usize,
}
impl Default for RulesPol {
    fn default() -> Self {
        RulesPol {
            note_bytes: defaults::RULES_NOTE_BYTES,
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Review {
    pub required: bool,
    /// Whether a plan repair with no design part is judged by the repair judge (R-69, D-90). Off: every
    /// plan repair goes to the human.
    pub repair_judge: bool,
    /// The most a checkpoint's scope may change in a judged go, in percent (D-88).
    pub judge_scope_percent: u32,
    /// The longest run of one-unit waves of a checkpoint that a judged go may make or lengthen (D-88).
    pub judge_chain_waves: u32,
    /// Whether a fix opened for a critical, high or medium finding is designed before a builder starts
    /// (R-64). A fix open before this switch existed has no design step either way (R-9).
    pub fix_design: bool,
}
impl Default for Review {
    fn default() -> Self {
        Review {
            required: true,
            repair_judge: true,
            judge_scope_percent: 30,
            judge_chain_waves: 3,
            fix_design: true,
        }
    }
}
/// The words `[repo] sync` may hold.
pub const REPO_SYNC_WORDS: [&str; 2] = ["auto", "ask"];

/// The `[repo]` section: how a code repository's main branch is brought in from its remote.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct RepoPol {
    /// `auto` (the engine brings main in by itself) or `ask` (the human's word is taken once). Any other
    /// word is read as `ask`: the careful reading; `bf doctor` and `bf policy diff` name it.
    pub sync: String,
}
impl Default for RepoPol {
    fn default() -> Self {
        RepoPol {
            sync: "auto".into(),
        }
    }
}
impl RepoPol {
    /// Whether the human's word is needed once before the engine brings main in.
    pub fn asks(&self) -> bool {
        self.sync != "auto"
    }
}

/// One check every unit must pass: a name and the exact command.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UnitCheckDef {
    pub name: String,
    pub command: String,
}

/// The checks every unit must pass (R-76). Empty as shipped; only the human edits it.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct UnitChecksPol {
    pub list: Vec<UnitCheckDef>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct LedgerPol {
    pub kinds: Vec<String>,
}
impl Default for LedgerPol {
    fn default() -> Self {
        LedgerPol {
            kinds: [
                "requirement",
                "component",
                "screen",
                "journey",
                "target",
                "threat",
                "decision",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct EvidencePol {
    pub tail_bytes: usize,
    pub max_attach_bytes: u64,
}
impl Default for EvidencePol {
    fn default() -> Self {
        EvidencePol {
            tail_bytes: 4000,
            max_attach_bytes: 5_242_880,
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct GuardPol {
    pub allow: String,
    pub protected_extra: Vec<String>,
    /// Names or prefixes of tools that run a command line or a script, added to the adapter's list (U-69).
    pub command_tools: Vec<String>,
    /// Names or prefixes of tools that type or send a message, added to the adapter's list (U-69).
    pub input_tools: Vec<String>,
}
impl Default for GuardPol {
    fn default() -> Self {
        GuardPol {
            allow: "abstain".into(),
            protected_extra: vec![],
            command_tools: vec![],
            input_tools: vec![],
        }
    }
}

/// The `[absent]` section: the human-absent flag (R-72, D-93).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AbsentPol {
    /// false: the command sets nothing and says so.
    pub enabled: bool,
    pub judge_turns: u32,
    pub deny_tools: Vec<String>,
    pub stop_guard: bool,
    /// Read by the judge of findings (U-74).
    pub judge_findings: bool,
    /// true: the judge of findings may also send a low or medium finding to a fix.
    pub judge_fix: bool,
    /// true: the judge may release a parked or blocked unit.
    pub judge_release_units: bool,
    /// true: the judge may release a parked checkpoint review.
    pub judge_release_reviews: bool,
    /// true: the judge may release a parked checkpoint fix or fix review.
    pub judge_release_fixes: bool,
    /// The judged releases of one unit or checkpoint in one absence.
    pub judge_releases: u32,
}
impl Default for AbsentPol {
    fn default() -> Self {
        AbsentPol {
            enabled: true,
            judge_turns: 3,
            deny_tools: vec![],
            stop_guard: true,
            judge_findings: true,
            judge_fix: true,
            judge_release_units: true,
            judge_release_reviews: true,
            judge_release_fixes: true,
            judge_releases: 2,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct HumanPol {
    /// Session ids that count as the human's. Empty means any session.
    pub sessions: Vec<String>,
    /// Words that mark a message as an approval.
    pub approval_words: Vec<String>,
    /// Words that mark a message as a refusal; a message holding one cannot approve anything.
    pub refusal_words: Vec<String>,
    /// Where the harness keeps its transcripts. A turn is recorded only if its transcript is there.
    pub transcript_root: String,
    /// `soft` (the default): the turn is recorded from the payload, and what the transcript says is a
    /// note only. `strict`: the transcript's last human message must already be the prompt.
    pub transcript_match: String,
    /// `[human] name_same_wait`: ask for the intent's name whenever the same step waits in more than
    /// one intent (D-57). Off by default.
    pub name_same_wait: bool,
}
fn words(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| s.to_string()).collect()
}
impl Default for HumanPol {
    fn default() -> Self {
        HumanPol {
            sessions: vec![],
            approval_words: words(DEFAULT_APPROVAL),
            refusal_words: words(DEFAULT_REFUSAL),
            transcript_root: "~/.claude/projects".into(),
            transcript_match: "soft".into(),
            name_same_wait: defaults::NAME_SAME_WAIT,
        }
    }
}

pub const DEFAULT_APPROVAL: &[&str] = &[
    // English
    "approve",
    "approved",
    "yes",
    "ok",
    "okay",
    "go ahead",
    "lgtm",
    "agreed",
    "accept",
    "accepted",
    "fine",
    "proceed",
    "merge it",
    // German
    "ja",
    "genehmigt",
    "freigegeben",
    "einverstanden",
    "okay",
    "passt",
    "weiter",
    "los",
    // French
    "oui",
    "approuve",
    "approuvé",
    "d'accord",
    // Spanish
    "sí",
    "si",
    "vale",
    "aprobado",
    "adelante",
];
pub const DEFAULT_REFUSAL: &[&str] = &[
    // English
    "not",
    "no",
    "nope",
    "don't",
    "dont",
    "never",
    "reject",
    "rejected",
    "stop",
    "wait",
    "hold",
    "cancel",
    "disapprove",
    "change",
    "changes",
    "revise",
    "redo",
    "rework",
    "wrong",
    "instead",
    // German
    "nicht",
    "nein",
    "kein",
    "keine",
    "nie",
    "niemals",
    "ablehnen",
    "abgelehnt",
    "stopp",
    "warte",
    "halt",
    "ändern",
    "falsch",
    // French
    "non",
    "pas",
    "jamais",
    "rejeter",
    "arrêtez",
    "attendez",
    "changer",
    // Spanish
    "nunca",
    "rechazo",
    "rechazar",
    "espera",
    "cambiar",
    "incorrecto",
];

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct GatesPol {
    /// Design gates open in order and never empty (see `bf gate open`).
    pub in_order: bool,
}
impl Default for GatesPol {
    fn default() -> Self {
        GatesPol { in_order: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct RolesPol {
    pub tokens: bool,
}
impl Default for RolesPol {
    fn default() -> Self {
        RolesPol { tokens: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ExecPol {
    pub path: String,
    pub git: String,
    /// Run checks and git under the system's sandbox where there is one.
    pub sandbox: bool,
    /// Let checks use the network under the sandbox (default no).
    pub network: bool,
    /// More environment variable names a check may see, beyond the short built-in list.
    pub env: Vec<String>,
    /// The absolute path of the sccache program, or empty for no shared compile cache (R-76).
    pub compile_cache: String,
}
impl Default for ExecPol {
    fn default() -> Self {
        ExecPol {
            path: String::new(),
            git: String::new(),
            sandbox: true,
            network: false,
            env: Vec::new(),
            compile_cache: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Policy {
    pub gates: GatesPol,
    pub human: HumanPol,
    pub roles: RolesPol,
    pub exec: ExecPol,
    pub limits: Limits,
    pub context: ContextPol,
    pub disk: DiskPol,
    pub tiers: Tiers,
    pub efforts: Efforts,
    /// A model named outright, by kind of work and then by harness.
    pub models: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    pub budget: Budget,
    pub review: Review,
    pub ledger: LedgerPol,
    pub evidence: EvidencePol,
    pub guard: GuardPol,
    pub absent: AbsentPol,
    pub unit_checks: UnitChecksPol,
    pub rules: RulesPol,
    pub repo: RepoPol,
    /// The standing targets of the space (R-110, D-206): a measure of `plan::standing` and its whole
    /// bound. The values are kept as written so the policy check can name one that is not a whole
    /// number above zero; the measures read only those that are.
    pub targets: std::collections::BTreeMap<String, toml::Value>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub project: String,
    /// Names the project's state folder (key, log head, role tokens) outside the project tree.
    pub project_id: String,
    pub main_branch: String,
    pub branch_prefix: String,
}
impl Default for Config {
    fn default() -> Self {
        Config {
            project: "project".into(),
            project_id: String::new(),
            main_branch: "main".into(),
            branch_prefix: "bf/".into(),
        }
    }
}

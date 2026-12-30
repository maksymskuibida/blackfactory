//! The space policy and settings: the policy types and the default policy file (component: the space policy and settings).

use crate::words::decide::Words;
use serde::{Deserialize, Serialize};

pub mod check;
pub mod lists;
pub mod space;

/// The defaults: what a key that an accepted policy or an old record lacks reads. They live
/// here and nowhere else in code; no accepted copy, record or log is rewritten to add them.
pub mod defaults {
    /// `[human] name_same_wait`.
    pub const NAME_SAME_WAIT: bool = false;
}

/// The sections that describe the machine, the human and the guard: one for the workspace, held in
/// the default space's file.
pub const WORKSPACE_SECTIONS: [&str; 5] = ["exec", "guard", "human", "evidence", "absent"];
/// The sections that steer the work: each space's own.
pub const SPACE_SECTIONS: [&str; 1] = ["repo"];

/// The default policy file. `exec_path` and `git` are captured from the human's shell at `bf init`.
pub fn default_policy_text(exec_path: &str, git: &str) -> String {
    // A config template the engine parses back: kept in code, not in a key (the parser and the
    // writer must agree on it).
    format!(
        r#"# Black Factory policy.
[repo]
# How `bf repo sync` brings a code repository's main branch in from its remote, by a fast-forward that
# cannot lose work: "auto" lets the engine do it whenever the command is run; "ask" takes the
# human's word once, with --quote, and then goes on as "auto".
sync = "auto"

[evidence]
tail_bytes = 4000     # how much of a run's output a receipt keeps

[human]
sessions = []         # session ids that count as the human's own; empty means any session
# A decision is the quote the conductor names from the human's message; the engine stores both. A message
# that holds a word of refusal, or of putting off, approves nothing as a whole: the command has to leave out
# what stands beside that word, and the rest is approved only with a word of approval in the message. The
# harmless phrases are taken out of the message before the words of refusal are looked for.
approval_words = {approve}
refusal_words = {refuse}
harmless_phrases = {harmless}
# A rule or a duty is taken off only by a message that has one of these right beside its name: "drop ..." stands before
# the name, "... off" after it, and one with no dots on either side. Add the words of your own language here. A message
# that also holds a word of refusal takes nothing off.
removal_words = {removal}
# A log that does not verify is taken as it stands (`bf head accept`) only when the human's whole message is one of
# these sentences, with the log's name behind it or without. Add those of your own language here.
taking_words = {taking}
transcript_root = "~/.claude/projects"   # where the harness keeps its transcripts
# "soft" records the turn from the hook payload and only notes what the transcript says (match, differs,
# unparsed, absent). "strict" refuses a turn unless the transcript, under the root above, already ends
# with the prompt; the harness may write the transcript only after the hook runs.
transcript_match = "soft"

[exec]
# Checks run through /bin/sh with exactly this PATH and `git` is this program, whatever the caller's
# environment says. Captured at `bf init`; only the human edits it.
path = {path}
git = {git}
sandbox = true        # run checks and git under sandbox-exec where it works (macOS); see `bf doctor`
network = false       # true lets checks reach the network under the sandbox
env = []              # extra environment variable names a check may see, e.g. ["JAVA_HOME"]

[guard]
allow = "abstain"     # "abstain" prints {{}} and leaves the decision to the harness's own prompts; "allow" approves
"#,
        path = toml::Value::String(exec_path.to_string()),
        git = toml::Value::String(git.to_string()),
        approve = toml::Value::Array(
            DEFAULT_APPROVAL
                .iter()
                .map(|w| toml::Value::String(w.to_string()))
                .collect()
        ),
        refuse = toml::Value::Array(
            default_refusal()
                .into_iter()
                .map(toml::Value::String)
                .collect()
        ),
        removal = toml::Value::Array(
            default_removal()
                .into_iter()
                .map(toml::Value::String)
                .collect()
        ),
        taking = toml::Value::Array(
            default_taking()
                .into_iter()
                .map(toml::Value::String)
                .collect()
        ),
        harmless = toml::Value::Array(
            default_harmless()
                .into_iter()
                .map(toml::Value::String)
                .collect()
        ),
    )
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

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct EvidencePol {
    pub tail_bytes: usize,
}
impl Default for EvidencePol {
    fn default() -> Self {
        EvidencePol { tail_bytes: 4000 }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct GuardPol {
    pub allow: String,
    /// Names or prefixes of tools that run a command line or a script, added to the adapter's list.
    pub command_tools: Vec<String>,
    /// Names or prefixes of tools that type or send a message, added to the adapter's list.
    pub input_tools: Vec<String>,
}
impl Default for GuardPol {
    fn default() -> Self {
        GuardPol {
            allow: "abstain".into(),
            command_tools: vec![],
            input_tools: vec![],
        }
    }
}

/// The `[absent]` section: the human-absent flag.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AbsentPol {
    /// false: the command sets nothing and says so.
    pub enabled: bool,
    /// No longer used: the guard refuses no tool for the flag. `check` names the key as retired.
    pub deny_tools: Vec<String>,
}
impl Default for AbsentPol {
    fn default() -> Self {
        AbsentPol {
            enabled: true,
            deny_tools: vec![],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct HumanPol {
    /// Session ids that count as the human's. Empty means any session.
    pub sessions: Vec<String>,
    /// Words that mark a message as an approval.
    #[serde(deserialize_with = "approval_of_today")]
    pub approval_words: Vec<String>,
    /// Words that mark a message as a refusal; a message holding one cannot approve anything.
    #[serde(deserialize_with = "refusal_of_today")]
    pub refusal_words: Vec<String>,
    /// Phrases that are no refusal though they hold such a word. They are taken out of a message first.
    pub harmless_phrases: Vec<String>,
    /// Words that take a rule off right beside its name: `drop ...` before it, `... off` after it, or on either side.
    pub removal_words: Vec<String>,
    /// The sentences that take a log as it stands. The human's whole message is one of them.
    #[serde(deserialize_with = "taking_of_today")]
    pub taking_words: Vec<String>,
    /// Where the harness keeps its transcripts. A turn is recorded only if its transcript is there.
    pub transcript_root: String,
    /// `soft` (the default): the turn is recorded from the payload, and what the transcript says is a
    /// note only. `strict`: the transcript's last human message must already be the prompt.
    pub transcript_match: String,
    /// `[human] name_same_wait`: ask for the intent's name whenever the same step waits in more than
    /// one intent. Off by default.
    pub name_same_wait: bool,
}
fn words(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| s.to_string()).collect()
}
impl HumanPol {
    /// The word lists, as the engine reads a message with them.
    pub fn words(&self) -> Words {
        Words {
            approve: self.approval_words.clone(),
            refuse: self.refusal_words.clone(),
            harmless: self.harmless_phrases.clone(),
        }
    }
}
impl Default for HumanPol {
    fn default() -> Self {
        HumanPol {
            sessions: vec![],
            approval_words: words(DEFAULT_APPROVAL),
            refusal_words: default_refusal(),
            harmless_phrases: default_harmless(),
            removal_words: default_removal(),
            taking_words: default_taking(),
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
    "good",
    "proceed",
    "merge it",
    // German
    "ja",
    "genehmigt",
    "freigegeben",
    "einverstanden",
    "okay",
    "passt",
    "gut",
    "weiter",
    "los",
    // French
    "oui",
    "bon",
    "approuve",
    "approuvé",
    "d'accord",
    // Spanish
    "sí",
    "si",
    "vale",
    "bien",
    "aprobado",
    "adelante",
];
/// `bf init` writes the default lists into the policy file, so an older project holds the defaults of its day. These are
/// the hashes of the defaults that were shipped before: a list that equals one was never edited, and it is read as the
/// default of today. When a default changes, the hash of the one before goes in here.
const OLDER_APPROVAL: &[&str] =
    &["8f2b8285a91493c3bbf55355f22de8fa06b86e652e97bcc43f4d1ddfcdbdb3c9"];
const OLDER_REFUSAL: &[&str] = &[
    "8ce4918166d0198b86f85e5c783600141039b1b8bce2be71816b0254a1f0f807",
    "1474332a5832b200320e7960f901da9665d772c41a935350fcf3f194bc6e6645",
    "f8a1b5b8dac43654854f82741afa47971c6bf35fedd3362d14b15c68a077e3f2",
    "290443762c533d65129e6a439b9822d62ffd97f5d127812081f4623cf9c95d93",
    "855ea0a3e40e5d5004fa9442866c9797244078ebf4225d33a5ac24fdc3b35629",
    "1c319da9e879d329813410766653653f5b942af61b0def34b360558efb3793a3",
];

const OLDER_TAKING: &[&str] = &[
    "83e6a470cfb097a71c9f7c1b795af28180020bc5b5e08cf9a5cd6c14489c6ce0",
    "c0f8ffd8713cfae9dc52f487ffb30c71c6ab7dc711b46b03b8b1d554b3b1bc3e",
    "790592627545e14e1d1a2edcf6871249027cc8190fa59a2585e2e4c31d49133e",
    "49291369f19ae5b2673f588c47e34d4dcffad1674927624b4af0df8f7e978496",
];

fn hash_of(list: &[String]) -> String {
    crate::util::sha256_hex(list.join("\n").as_bytes())
}

fn approval_of_today<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let list = Vec::<String>::deserialize(d)?;
    let shipped = OLDER_APPROVAL.contains(&hash_of(&list).as_str());
    Ok(if shipped {
        words(DEFAULT_APPROVAL)
    } else {
        list
    })
}

fn refusal_of_today<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let list = Vec::<String>::deserialize(d)?;
    let shipped = OLDER_REFUSAL.contains(&hash_of(&list).as_str());
    Ok(if shipped { default_refusal() } else { list })
}

fn taking_of_today<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let list = Vec::<String>::deserialize(d)?;
    let shipped = OLDER_TAKING.contains(&hash_of(&list).as_str());
    Ok(if shipped { default_taking() } else { list })
}

/// The phrases of a text of the strings.
fn phrases(key: &str) -> Vec<String> {
    let all = crate::strings::t(key, &[]);
    all.split('|').map(|p| p.trim().to_string()).collect()
}

/// The words of refusal of a new project. "change" alone is none, because an honest yes speaks of changes too; the
/// phrases that ask for one are, and so are those that throw one away.
pub fn default_refusal() -> Vec<String> {
    let mut all = words(DEFAULT_REFUSAL);
    all.extend(phrases("policy.words.asks_for_a_change"));
    all.extend(phrases("policy.words.throws_away"));
    all
}

/// The phrases of a new project that are no refusal.
pub fn default_harmless() -> Vec<String> {
    phrases("policy.words.harmless")
}

/// The words of a new project that take a rule off, in English.
pub fn default_removal() -> Vec<String> {
    phrases("policy.words.removal")
}

/// The sentences of a new project that take a log as it stands, in English.
pub fn default_taking() -> Vec<String> {
    phrases("policy.words.taking")
}

pub const DEFAULT_REFUSAL: &[&str] = &[
    // English
    "not",
    "no",
    "nope",
    "don't",
    "dont",
    "never",
    "cannot",
    "nobody",
    "reject",
    "rejected",
    "stop",
    "wait",
    "hold",
    "cancel",
    "disapprove",
    "revise",
    "redo",
    "fix",
    "restore",
    "revert",
    "undo",
    "rework",
    "wrong",
    "unclear",
    "unsure",
    "confused",
    "confusing",
    "doubt",
    "doubts",
    "question",
    "questions",
    "problem",
    "problems",
    "instead",
    // Putting it off is no yes. "wait" stands above, and "not" holds "not now" and "not yet".
    "later",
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
    "später",
    "ändern",
    "falsch",
    // French
    "non",
    "pas",
    "jamais",
    "rejeter",
    "arrêtez",
    "attendez",
    "tard",
    "changer",
    // Spanish
    "nunca",
    "rechazo",
    "rechazar",
    "espera",
    "luego",
    "tarde",
    "cambiar",
    "incorrecto",
];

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
}
impl Default for ExecPol {
    fn default() -> Self {
        ExecPol {
            path: String::new(),
            git: String::new(),
            sandbox: true,
            network: false,
            env: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Policy {
    pub human: HumanPol,
    pub exec: ExecPol,
    pub evidence: EvidencePol,
    pub guard: GuardPol,
    pub absent: AbsentPol,
    pub repo: RepoPol,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub project: String,
    /// Names the project's state folder (key, log head, role tokens) outside the project tree.
    pub project_id: String,
    pub main_branch: String,
    pub branch_prefix: String,
    /// The one branch of the factory's repository that `bf sync` carries; empty until the first sync.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub state_branch: String,
    /// Somebody picked the state branch by its name. It can be the branch of a session, so no sync sends product files on it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub state_picked: bool,
    /// For a project whose folder is its one repository: whether that repository is public.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public: Option<bool>,
}
impl Default for Config {
    fn default() -> Self {
        Config {
            project: "project".into(),
            project_id: String::new(),
            main_branch: "main".into(),
            branch_prefix: "bf/".into(),
            state_branch: String::new(),
            state_picked: false,
            public: None,
        }
    }
}

#[cfg(test)]
mod word_list_tests {
    use super::*;

    /// A default list that changes leaves every project made before with the old one, unless its hash is kept.
    #[test]
    fn a_changed_default_keeps_the_hash_of_the_one_before() {
        let say =
            "a default list changed: add this hash to the older ones, then put the new one here";
        assert_eq!(
            hash_of(&words(DEFAULT_APPROVAL)),
            "fb32fb0bb56a9c3f9db2f0b75a65326012fa62b323d9f6b475a94482a5bba106",
            "{say}"
        );
        assert_eq!(
            hash_of(&default_refusal()),
            "94f091574dc22e4542170f5769b7cc5da169432306fbebc48bdc508ac10cfb1f",
            "{say}"
        );
    }

    #[test]
    fn a_list_nobody_edited_is_the_default_of_today() {
        let old = include_str!("../tests/fixtures/old_project/project/factory/policy.toml");
        let human = toml::from_str::<Policy>(old).unwrap().human;
        assert_eq!(human.refusal_words, default_refusal());
        assert_eq!(human.approval_words, words(DEFAULT_APPROVAL));
        assert_eq!(human.harmless_phrases, default_harmless());
        // One word more, and the list is the project's own.
        let edited = old.replace("refusal_words = [", "refusal_words = [\"nah\", ");
        let human = toml::from_str::<Policy>(&edited).unwrap().human;
        assert_eq!(human.refusal_words[0], "nah");
        assert!(human.refusal_words.contains(&"change".to_string()));
    }
}

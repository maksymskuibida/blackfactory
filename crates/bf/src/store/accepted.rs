//! The accepted texts of the rule files, as the quick copy in the state folder holds them. The policy, the settings of a
//! space and the programs are read by them, so the reading of the copy stands here. How the copy is made from the
//! lines of the workspace log stands in `state::rulefiles::copy`.
//!
//! A machine without the key keeps the copy in the project's local folder.

use super::{layout, Project};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const FILE: &str = "rulefiles.json";
/// Beside the copy, one small number: how often an accepted text changed on this machine.
pub(crate) const VERSION_FILE: &str = "rulefiles.version";
/// In `project.init`: the policy files that the command wrote itself, by name, each with the hash of its text.
pub(crate) const INIT_WROTE: &str = "wrote";
/// The format of the copy. A copy of another format is made again.
pub(crate) const FORMAT: u64 = 14;

/// What stands for the text of a file that is none, or is too large: this, and the hash of its bytes. No text holds a
/// NUL byte, so nothing else reads like it.
pub(crate) const RAW: &str = "\0raw:";
/// What stands for the text of a link that leads to no file: this, and where the link leads.
pub(crate) const LINK: &str = "\0link:";

pub fn is_raw(text: Option<&str>) -> bool {
    text.is_some_and(|t| t.starts_with(RAW))
}

/// Whether the text only stands for something that is no text.
pub fn stands_for_other(text: Option<&str>) -> bool {
    text.is_some_and(|t| t.starts_with('\0'))
}

pub fn advice_path(prefix: &str) -> String {
    format!("{prefix}factory/policy.md")
}

/// A message of the human that a line rests on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub log: String,
    pub seq: u64,
    pub at: String,
}

/// The accepted text of one rule file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub text: Option<String>,
    /// The text comes from a first sight, which changes no rule.
    pub sight: bool,
    /// Where the file led when it was accepted as a link to another file.
    pub link: Option<String>,
    pub from: String,
    /// The session whose ask, or whose record of the human's word, had it accepted.
    pub by: String,
    /// The version of this copy at which the text last changed.
    pub version: u64,
    /// The words of its lists that an asked change itself brought or took away.
    #[serde(default)]
    pub asked_words: crate::policy::lists::Asked,
    /// The settings of a settings file whose own lines an asked change touched, as `section.name`.
    #[serde(default)]
    pub asked: std::collections::BTreeSet<String>,
    /// The human's message that the last asked text of this file rests on. A text the engine ships leaves it.
    pub rests_on: Option<Message>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub id: String,
    pub path: String,
    /// Both texts, kept only while the proposal is open.
    pub old: Option<String>,
    pub new: Option<String>,
    pub old_sha: String,
    pub new_sha: String,
    /// The text that stood in the file afterwards, when it was not the accepted one.
    pub left_sha: Option<String>,
    pub session: String,
    pub why: String,
    pub open: bool,
    /// The rule that it adds, changes or takes out.
    pub step: Step,
    /// Set for a proposal of the command. The level itself follows from the path.
    pub level: Option<String>,
    /// The rule of an earlier engine's run that it carries over.
    pub carried: Option<Carried>,
    /// What a look into that run found of it.
    pub carried_as: Option<String>,
    /// The rule that it changes or takes out went another way, so the step cannot be made. The human is told so.
    pub overtaken: bool,
    /// The step was made once, so the proposal is done, whatever the file says later.
    pub done: bool,
}

/// One pair of texts the judge was asked about.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub path: String,
    pub old_sha: String,
    pub new_sha: String,
    pub proposal: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub seq: u64,
    pub at: String,
    pub who: String,
    pub pairs: Vec<Pair>,
    pub token_hash: String,
    /// The message that holds the quote.
    pub message: Message,
    pub open: bool,
}

/// The judge's `not asked` for a pair, with the sentence why.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotAsked {
    pub path: String,
    pub old_sha: String,
    pub new_sha: String,
    pub why: String,
    /// The message the ask rested on.
    pub message: Message,
}

/// An entry for the human: the files of a first sight, or an accepted change of the engine's settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub id: String,
    pub paths: Vec<String>,
    /// Those of them that a turn had changed before the first sight.
    pub changed: Vec<String>,
    /// Those of them that are no text, so that nobody watches what they hold.
    pub unread: Vec<String>,
    /// The human took a log in which this machine's key had not sealed these texts.
    #[serde(default)]
    pub taken: bool,
    /// Those of them that such a log says are deleted.
    #[serde(default)]
    pub gone: Vec<String>,
    /// What an accepted change of the settings replaced, and with what.
    #[serde(default)]
    pub texts: Option<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quick {
    pub(crate) format: u64,
    /// The length and the time of the log this copy was made from.
    pub(crate) stamp: (u64, u64),
    pub prefix: String,
    pub version: u64,
    pub files: BTreeMap<String, Held>,
    pub proposals: Vec<Proposal>,
    pub asks: Vec<Ask>,
    pub not_asked: Vec<NotAsked>,
    pub first_sights: Vec<Told>,
    pub settings_changed: Vec<Told>,
    /// The spaces that are archived.
    pub archived: BTreeSet<String>,
    /// The entries that a word of the human closed, with the message that holds the word.
    pub closed: BTreeMap<String, Message>,
}

impl Quick {
    /// The accepted text of the advisor's text. `None` while no line accepts one.
    pub fn policy(&self) -> Option<String> {
        let held = self.files.get(&advice_path(&self.prefix))?;
        Some(held.text.clone().unwrap_or_default())
    }

    /// The accepted text of `path`: `None` inside where the accepted state is "no file".
    pub fn accepted(&self, path: &str) -> Option<String> {
        self.files.get(path).and_then(|h| h.text.clone())
    }

    /// Whether the project's rule files had their first sight.
    pub fn begun(&self) -> bool {
        !self.files.is_empty()
    }

    /// The proposal for this pair of texts, open or not.
    pub fn proposal_of(&self, path: &str, old: &str, new: &str) -> Option<&Proposal> {
        self.proposals
            .iter()
            .find(|p| p.path == path && p.old_sha == old && p.new_sha == new)
    }

    /// The judge's sentence for a pair that was not asked for.
    pub fn why_not(&self, path: &str, old: &str, new: &str) -> Option<&str> {
        self.not_asked
            .iter()
            .rev()
            .find(|n| n.path == path && n.old_sha == old && n.new_sha == new)
            .map(|n| n.why.as_str())
    }
}

/// The one step that a proposal makes in the rules of its file. Without one the proposal brings a whole text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// The rule that it brings, in these words.
    pub rule: Option<String>,
    /// The rule that stands there, which it changes, or takes out when it brings none.
    pub replaces: Option<String>,
    /// For a rule of an earlier run the layer it stood in there, which the engine writes under it.
    #[serde(default)]
    pub layer: Option<String>,
}

impl Step {
    pub fn is_one(&self) -> bool {
        self.rule.is_some() || self.replaces.is_some()
    }
}

/// The rule of an earlier engine's run that a proposal carries over.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carried {
    /// The run, as `<space>/<intent>`.
    pub run: String,
    /// The id that the rule had there.
    pub rule: String,
}

/// The folder of the copy: the state folder, or the project's local folder on a machine without the key.
pub fn dir(p: &Project) -> PathBuf {
    match super::machine::is_reader(p) {
        true => layout::workspace_bf(&p.root),
        false => p.state_dir(),
    }
}

/// The same with no project opened, for a hook that only looks at the version.
pub fn dir_of_root(root: &Path) -> Option<PathBuf> {
    let state = Project::state_dir_of_root(root);
    [state, Some(layout::workspace_bf(root))]
        .into_iter()
        .flatten()
        .find(|d| d.join(VERSION_FILE).is_file())
}

/// How often an accepted text changed here.
pub fn version_in(dir: &Path) -> Option<u64> {
    let text = fs::read_to_string(dir.join(VERSION_FILE)).ok()?;
    text.trim().parse().ok()
}

/// The copy as it lies in `dir`, with no look at the log.
pub fn read(dir: &Path) -> Option<Quick> {
    let q: Quick = serde_json::from_slice(&fs::read(dir.join(FILE)).ok()?).ok()?;
    (q.format == FORMAT).then_some(q)
}

/// The settings file at `file` (`policy.toml` of the workspace or of a space) as the engine reads it: its
/// accepted text, or `Some(None)` for a file that is not accepted. A link that leads on to another link is
/// not watched, so it is not read either. `None` before the first sight, and for a file that was accepted by its hash:
/// it is then read as it is.
pub fn settings_text(p: &Project, file: &std::path::Path) -> Option<Option<String>> {
    let q = read(&p.state_dir())?;
    let below = file.strip_prefix(&p.root).ok()?.to_string_lossy();
    let text = q.accepted(&format!("{}{below}", q.prefix));
    if !q.begun() || is_raw(text.as_deref()) {
        return None;
    }
    Some(text.filter(|t| !stands_for_other(Some(t))))
}

/// The settings of the settings file at `file`, as `section.name`, whose own lines a change on the human's words
/// touched. A first sight takes a file as it stands, and an asked change of one line says nothing of the others.
pub fn asked_settings(p: &Project, file: &std::path::Path) -> std::collections::BTreeSet<String> {
    held_of(p, file).map(|held| held.asked).unwrap_or_default()
}

/// The words of the policy's lists at `file` that a change on the human's words itself brought or took away.
pub fn asked_words(p: &Project, file: &std::path::Path) -> crate::policy::lists::Asked {
    let held = held_of(p, file);
    held.map(|held| held.asked_words).unwrap_or_default()
}

fn held_of(p: &Project, file: &std::path::Path) -> Option<Held> {
    let mut q = read(&p.state_dir())?;
    let below = file.strip_prefix(&p.root).ok()?.to_string_lossy();
    q.files.remove(&format!("{}{below}", q.prefix))
}

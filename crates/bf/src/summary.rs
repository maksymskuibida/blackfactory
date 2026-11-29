//! The intent summaries (component: summaries, C-11, D-63): a derived, sealed short form of each
//! intent's state, kept under `.bf/` for the lists across intents. It is a cache and never the
//! truth: it is written with the append that changed the intent, trusted only while its seal, the
//! space and intent named inside it and its head match, and replayed and written again otherwise.

use crate::events::{self, Place};
use crate::intents::{derive, Registry, State};
use crate::refusal::R;
use crate::store::Project;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The file name of a summary inside the intent's folder under `.bf/`.
pub const FILE: &str = "summary.json";

/// The sealed short form of one intent (H-7). `waits` holds the entries of what waits and is filled
/// by the wait registry; `spend` is filled by the cost unit. Until then they are empty.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub space: String,
    pub intent: String,
    /// The state word: design, building or complete.
    pub state: String,
    pub merged: bool,
    /// The kinds of what the intent waits for, from its own state.
    pub wait_kinds: Vec<String>,
    /// The entries of what waits, filled by the wait registry.
    pub waits: Vec<serde_json::Value>,
    pub spend: Option<f64>,
    /// The commit each repository's main branch stood at in the head.
    pub base: BTreeMap<String, String>,
    /// A stamp of the plan files the state read (empty while the plan has not passed).
    pub plan_stamp: String,
    /// The count and last hash of the log this summary was derived from.
    pub head_count: u64,
    pub head_hash: String,
    /// The keyed hash of the content above, which holds the space and the intent.
    pub seal: String,
}

impl Summary {
    /// The state as the enum.
    pub fn state(&self) -> State {
        match self.state.as_str() {
            "complete" => State::Complete,
            "building" => State::Building,
            _ => State::Design,
        }
    }

    fn seal_of(&self, key: &str) -> String {
        let mut c = self.clone();
        c.seal = String::new();
        let body = serde_json::to_string(&c).unwrap_or_default();
        util::hmac_sha256_hex(key.as_bytes(), format!("summary\n{body}").as_bytes())
    }
}

fn file_of(q: &Project) -> std::path::PathBuf {
    q.layout.intent_bf().join(FILE)
}

fn head_of(q: &Project) -> (u64, String) {
    events::read_head(q)
        .map(|h| (h.count, h.last_hash))
        .unwrap_or_default()
}

/// Derive the summary of the intent `space`/`name` from its log, with no seal yet. `q` is the
/// project placed at that intent.
fn build(p: &Project, q: &Project, space: &str, name: &str) -> R<Summary> {
    let d = derive(p, space, name)?;
    Ok(build_from(q, space, name, d))
}

/// A stamp of the plan's record files (names, sizes, times), for an intent whose state reads the
/// plan: the state changes when a record changes, with no append. Empty while it reads no plan.
fn plan_stamp(q: &Project, state: State) -> String {
    if state == State::Design {
        return String::new();
    }
    let mut lines: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(q.records_dir()) {
        for e in rd.flatten() {
            // Only the checkpoint files are read by the state: no other file is statted.
            if !crate::intents::is_checkpoint_file(&e.file_name().to_string_lossy()) {
                continue;
            }
            if let Ok(m) = e.metadata() {
                let t = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                lines.push(format!(
                    "{}:{}:{}",
                    e.file_name().to_string_lossy(),
                    m.len(),
                    t
                ));
            }
        }
    }
    lines.sort();
    util::hmac_sha256_hex(b"plan-stamp", lines.join("\n").as_bytes())
}

/// What the head says about each repository's main branch, as the summary keeps it.
fn base_of(q: &Project) -> BTreeMap<String, String> {
    events::read_head(q)
        .unwrap_or_default()
        .repos
        .iter()
        .filter_map(|(k, r)| r.commit.clone().map(|c| (k.clone(), c)))
        .collect()
}

fn build_from(q: &Project, space: &str, name: &str, d: crate::intents::Derived) -> Summary {
    let h = events::read_head(q).unwrap_or_default();
    Summary {
        space: space.to_string(),
        intent: name.to_string(),
        state: d.state.word().to_string(),
        merged: d.merged,
        wait_kinds: d.waits,
        waits: Vec::new(),
        spend: None,
        base: base_of(q),
        plan_stamp: plan_stamp(q, d.state),
        head_count: h.count,
        head_hash: h.last_hash,
        seal: String::new(),
    }
}

fn store(q: &Project, s: &mut Summary) {
    if let Some(key) = q.read_key() {
        s.seal = s.seal_of(&key);
        if let Ok(text) = serde_json::to_string(s) {
            let _ = util::atomic_write(&file_of(q), text.as_bytes());
        }
    }
}

/// Write the summary of the intent in hand. Called by the append of the log under the locks it
/// holds, after the head moved, with the log the append already read and extended: the state comes
/// from that log with no second read, and from the checkpoint files alone once the plan has passed.
pub fn write_after_append(p: &Project, log: &events::Log) {
    let words = events::Words {
        approve: p.policy.human.approval_words.clone(),
        refuse: p.policy.human.refusal_words.clone(),
    };
    let st = events::replay_log_with(log, &words);
    if let Ok(d) = crate::intents::derive_from(p, &st) {
        let mut s = build_from(p, p.space(), p.intent(), d);
        store(p, &mut s);
    }
}

/// The summary file as it lies on disk when it is sealed by this workspace's key, names this space
/// and intent, was derived from the head the intent has now, holds the main-branch commits the head
/// holds now, and, for an intent that reads its plan, the plan files as they stand.
fn trusted(q: &Project, space: &str, name: &str) -> Option<Summary> {
    let key = q.read_key()?;
    let s: Summary = serde_json::from_str(&std::fs::read_to_string(file_of(q)).ok()?).ok()?;
    let (count, hash) = head_of(q);
    (s.seal == s.seal_of(&key)
        && s.space == space
        && s.intent == name
        && s.head_count == count
        && s.head_hash == hash
        && s.base == base_of(q)
        && s.plan_stamp == plan_stamp(q, s.state()))
    .then_some(s)
}

/// The sealed summary of the intent `space`/`name` (H-7): the file when its seal, its names and its
/// head check, otherwise the intent's log replayed and the summary written again. Only the lists
/// across intents read it; a command that acts on an intent replays the log (D-63).
pub fn read(p: &Project, space: &str, name: &str) -> R<Summary> {
    let q = p.clone().with_intent(space, name)?;
    // A shared hold keeps an append from finishing between the head and the replay.
    let _guard = Place::Intent.lock_shared(&q).ok();
    if let Some(s) = trusted(&q, space, name) {
        return Ok(s);
    }
    let mut s = build(p, &q, space, name)?;
    store(&q, &mut s);
    Ok(s)
}

/// One intent as the lists show it.
#[derive(Clone, Debug)]
pub struct IntentRow {
    pub space: String,
    pub name: String,
    /// The state the intent has, or had when it was archived.
    pub state: State,
    pub archived: bool,
    pub merged: bool,
    /// The kinds of what it waits for.
    pub waits: Vec<String>,
}

/// One space as the lists show it. A cost that no unit reads yet is unknown (`spend` is `None`).
#[derive(Clone, Debug)]
pub struct SpaceRow {
    pub name: String,
    pub archived: bool,
    pub design: usize,
    pub building: usize,
    pub complete: usize,
    pub intents_archived: usize,
    pub cap: Option<f64>,
    pub spend: Option<f64>,
    pub policy_waits: bool,
    pub change_waits: bool,
}

/// Every intent of the registry, archived ones included, read from the sealed summaries.
pub fn list(p: &Project) -> R<Vec<IntentRow>> {
    let reg = Registry::load(p)?;
    let mut out = Vec::new();
    for ((space, name), info) in &reg.intents {
        let d = read(p, space, name)?;
        out.push(IntentRow {
            space: space.clone(),
            name: name.clone(),
            state: d.state(),
            archived: info.archived,
            merged: d.merged,
            waits: d.wait_kinds,
        });
    }
    Ok(out)
}

/// Every space of the registry with the numbers of its intents by state.
pub fn spaces(p: &Project) -> R<Vec<SpaceRow>> {
    let reg = Registry::load(p)?;
    let rows = list(p)?;
    let mut by: BTreeMap<&str, Vec<&IntentRow>> = BTreeMap::new();
    for r in &rows {
        by.entry(r.space.as_str()).or_default().push(r);
    }
    let mut out = Vec::new();
    for (name, info) in &reg.spaces {
        let mine = by.get(name.as_str()).cloned().unwrap_or_default();
        let count = |s: State| mine.iter().filter(|r| !r.archived && r.state == s).count();
        out.push(SpaceRow {
            name: name.clone(),
            archived: info.archived,
            design: count(State::Design),
            building: count(State::Building),
            complete: count(State::Complete),
            intents_archived: mine.iter().filter(|r| r.archived).count(),
            cap: None,
            spend: None,
            policy_waits: false,
            change_waits: reg.change_waits.contains(name),
        });
    }
    Ok(out)
}

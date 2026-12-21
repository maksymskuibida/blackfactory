//! The intent summaries (component: summaries, C-11, D-63): a derived, sealed short form of each
//! intent's state, kept under `.bf/` for the lists across intents. It is a cache and never the
//! truth: it is written with the append that changed the intent, trusted only while its seal, the
//! space and intent named inside it and its head match, and replayed and written again otherwise.

use crate::events;
use crate::intents::State;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The file name of a summary inside the intent's folder under `.bf/`.
pub const FILE: &str = "summary.json";

/// The form of the summary this engine writes. A summary of no `form` reads as form 0 and is never
/// trusted (C-49).
pub const FORM: u32 = 2;

/// The sealed short form of one intent (H-7). `waits` holds the entries of what waits and is filled
/// by the wait registry; `spend` is filled by the cost unit. Until then they are empty.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// The form number, covered by the seal.
    #[serde(default)]
    pub form: u32,
    pub space: String,
    pub intent: String,
    /// The state word: design, building or complete.
    pub state: String,
    pub merged: bool,
    /// The units between start and landing and the checkpoint fix, sync or wave check at work, from
    /// the replayed state alone.
    #[serde(default)]
    pub busy: Vec<String>,
    /// The kinds of what the intent waits for, from its own state.
    pub wait_kinds: Vec<String>,
    /// The entries of what waits, filled by the wait registry.
    pub waits: Vec<serde_json::Value>,
    pub spend: Option<f64>,
    /// The commit each repository's main branch stood at in the head.
    pub base: BTreeMap<String, String>,
    /// A stamp of the plan files the state read (empty while the plan has not passed).
    pub plan_stamp: String,
    /// A stamp of the record files the entries of what waits read (the questions among them).
    #[serde(default)]
    pub records_stamp: String,
    /// How many reports of work carried no cost (D-58), for the hold of unknown costs.
    #[serde(default)]
    pub unknown: u64,
    /// The entries hold the steps of the state alone: the append wrote them with no work of `bf next`,
    /// so the cost of `bf next` is not paid at every append (F-982). A read of the entries rebuilds a
    /// partial summary; the sums and the state of a partial one are whole.
    #[serde(default)]
    pub partial: bool,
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

    /// The keyed hash of the content, with the seal itself left out.
    pub fn seal_of(&self, key: &str) -> String {
        let mut c = self.clone();
        c.seal = String::new();
        let body = serde_json::to_string(&c).unwrap_or_default();
        util::hmac_sha256_hex(key.as_bytes(), format!("summary\n{body}").as_bytes())
    }
}

fn file_of(q: &Project) -> std::path::PathBuf {
    q.layout.intent_bf().join(FILE)
}

/// The stat key of the summary file of `space`/`name` (size, change time with nanoseconds, inode), none
/// when it does not exist. A context keeps it beside a summary it read, to see a later write of the file.
pub fn file_stamp(p: &Project, space: &str, name: &str) -> Option<(u64, i64, i64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let q = p.clone().with_intent(space, name).ok()?;
    let m = std::fs::metadata(file_of(&q)).ok()?;
    Some((m.len(), m.ctime(), m.ctime_nsec(), m.ino()))
}

fn head_of(q: &Project) -> (u64, String) {
    events::read_head(q)
        .map(|h| (h.count, h.last_hash))
        .unwrap_or_default()
}

/// Derive the summary of the intent `space`/`name` from its log, with no seal yet. `q` is the
/// project placed at that intent.
fn build(p: &Project, q: &Project, space: &str, name: &str) -> R<Summary> {
    let _ = p;
    // The stamps are read before the state they stand on: an append or a record written meanwhile makes
    // the stamp older than the rows, never newer, so the next read sees it and builds again.
    let stamps = Stamps::now(q);
    let st = crate::statecache::loaded::replay_of_intent(q)?;
    let d = crate::intents::derive_from(q, &st)?;
    let entries = crate::waits::summary_entries(q, &st);
    let busy = crate::intents::busy_from(&st);
    Ok(build_from(space, name, d, entries, false, stamps, busy))
}

/// What a summary is stamped with: the head, the main-branch commits it holds and the record files.
struct Stamps {
    head: events::Head,
    base: BTreeMap<String, String>,
    records: String,
    plan: String,
}

impl Stamps {
    fn now(q: &Project) -> Stamps {
        Stamps {
            head: events::read_head(q).unwrap_or_default(),
            base: base_of(q),
            records: records_stamp(q),
            plan: plan_stamp(q, State::Building),
        }
    }
}

/// A stamp of the record files of the intent (names, sizes, times): the entries of what waits read
/// the questions among them, and a record changes with no append to the log.
fn records_stamp(q: &Project) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(q.records_dir()) {
        for e in rd.flatten() {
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
    util::hmac_sha256_hex(b"records-stamp", lines.join("\n").as_bytes())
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

fn build_from(
    space: &str,
    name: &str,
    d: crate::intents::Derived,
    entries: Vec<serde_json::Value>,
    partial: bool,
    stamps: Stamps,
    busy: Vec<String>,
) -> Summary {
    let h = stamps.head;
    Summary {
        form: FORM,
        busy,
        space: space.to_string(),
        intent: name.to_string(),
        state: d.state.word().to_string(),
        merged: d.merged,
        wait_kinds: d.waits,
        waits: entries,
        spend: Some(d.cost),
        unknown: d.unknown,
        partial,
        base: stamps.base,
        plan_stamp: if d.state == State::Design {
            String::new()
        } else {
            stamps.plan
        },
        records_stamp: stamps.records,
        head_count: h.count,
        head_hash: h.last_hash,
        seal: String::new(),
    }
}

/// Write the summary file; whether it was written. The flat first intent keeps none.
fn store(q: &Project, s: &mut Summary) -> bool {
    // The flat first intent of a project made before intents keeps no summary: a read changes no file
    // of it (R-9).
    if q.layout.flat_exists
        && q.space() == crate::store::layout::DEFAULT_SPACE
        && q.intent() == crate::store::layout::FIRST_INTENT
    {
        return false;
    }
    if let Some(key) = q.read_key() {
        s.seal = s.seal_of(&key);
        if let Ok(text) = serde_json::to_string(s) {
            return util::atomic_write(&file_of(q), text.as_bytes()).is_ok();
        }
    }
    false
}

/// Write the summary of the intent in hand. Called by the append of the log under the locks it
/// holds, after the head moved, with the log the append already read and extended: the state comes
/// from that log with no second read, and from the checkpoint files alone once the plan has passed.
pub fn write_after_append(p: &Project, log: &events::Log) {
    let words = events::Words {
        approve: p.policy.human.approval_words.clone(),
        refuse: p.policy.human.refusal_words.clone(),
    };
    let stamps = Stamps::now(p);
    let st = events::replay_log_with(log, &words);
    write_stamped(p, &st, stamps);
}

/// The same from a state a context already folded, with no read of the log: written only while the head
/// is the one the state stands at (`at`, the count and the last hash); with another writer's append in
/// between, nothing is written and the next reader of the summary builds it.
pub fn write_from_state(p: &Project, st: &events::State, at: (u64, &str)) {
    let stamps = Stamps::now(p);
    if stamps.head.count != at.0 || stamps.head.last_hash != at.1 {
        return;
    }
    write_stamped(p, st, stamps);
}

fn write_stamped(p: &Project, st: &events::State, stamps: Stamps) {
    if let Ok(d) = crate::intents::derive_from(p, st) {
        // Only the steps the state alone gives: the append pays nothing of `bf next` (F-982).
        let entries = crate::waits::state_entries(p.space(), p.intent(), st)
            .iter()
            .map(crate::waits::Entry::to_json)
            .collect();
        let busy = crate::intents::busy_from(st);
        let mut s = build_from(p.space(), p.intent(), d, entries, true, stamps, busy);
        store(p, &mut s);
    }
}

/// The summary file as it lies on disk when it is sealed by this workspace's key, names this space
/// and intent, was derived from the head the intent has now, holds the main-branch commits the head
/// holds now, and, for an intent that reads its plan, the plan files as they stand.
pub fn trusted(q: &Project, space: &str, name: &str) -> Option<Summary> {
    let s = trusted_busy(q, space, name)?;
    (s.base == base_of(q)
        && s.plan_stamp == plan_stamp(q, s.state())
        && s.records_stamp == records_stamp(q))
    .then_some(s)
}

/// The summary for its `busy` list alone: `busy` comes from the replayed state, so the seal, the
/// current form, the names and the head are enough. The state word and `merged` need `trusted`
/// (F-729).
pub fn trusted_busy(q: &Project, space: &str, name: &str) -> Option<Summary> {
    let key = q.read_key()?;
    let s: Summary = serde_json::from_str(&std::fs::read_to_string(file_of(q)).ok()?).ok()?;
    let (count, hash) = head_of(q);
    (s.seal == s.seal_of(&key)
        && s.form == FORM
        && s.space == space
        && s.intent == name
        && s.head_count == count
        && s.head_hash == hash)
        .then_some(s)
}

/// The sealed summary of the intent `space`/`name` (H-7): the file when its seal, its names and its
/// head check, otherwise the intent's log replayed and the summary written again. Only the lists
/// across intents read it; a command that acts on an intent replays the log (D-63).
pub fn read(p: &Project, space: &str, name: &str) -> R<Summary> {
    Ok(read_with(p, space, name, true)?.0)
}

/// `read`, and whether the read wrote the summary file itself (built it whole and stored it). A context
/// that holds the summary needs that to take the file's stat key after its own write.
pub fn read_stored(p: &Project, space: &str, name: &str) -> R<(Summary, bool)> {
    read_with(p, space, name, true)
}

/// The count and last hash of the head of another intent's log, one read of its head file.
pub fn head_of_intent(p: &Project, space: &str, name: &str) -> Option<(u64, String)> {
    let q = p.clone().with_intent(space, name).ok()?;
    Some(head_of(&q))
}

/// The record generation of another intent (`inputs.gen`), one read.
pub fn inputs_gen_of(p: &Project, space: &str, name: &str) -> Option<u64> {
    let q = p.clone().with_intent(space, name).ok()?;
    Some(crate::inputsgen::inputs(&q))
}

/// The same for a reader of the state, the sums and the holds only: a summary the append wrote with the
/// steps of the state alone is trusted as it lies (F-982).
pub fn read_state(p: &Project, space: &str, name: &str) -> R<Summary> {
    Ok(read_with(p, space, name, false)?.0)
}

fn read_with(p: &Project, space: &str, name: &str, whole: bool) -> R<(Summary, bool)> {
    crate::loadstats::bump(crate::loadstats::Kind::SummaryReads, 1);
    let q = p.clone().with_intent(space, name)?;
    // No lock is held across the replay: the stamps are read before it (`build`), and every load takes
    // the log's lock only for its read of the file.
    if let Some(s) = trusted(&q, space, name) {
        if !(whole && s.partial) {
            return Ok((s, false));
        }
    }
    let mut s = build(p, &q, space, name)?;
    let stored = store(&q, &mut s);
    Ok((s, stored))
}

/// What the intent has spent and how many of its reports carried no cost, from its sealed summary when
/// that holds, otherwise from its log. It builds no entries and writes no file, so the hold of a cap,
/// which a command of another intent asks, can never loop through the entries (D-58).
pub fn totals(p: &Project, space: &str, name: &str) -> R<(f64, u64)> {
    let q = p.clone().with_intent(space, name)?;
    if let Some(s) = trusted(&q, space, name) {
        return Ok((s.spend.unwrap_or(0.0), s.unknown));
    }
    let st = crate::statecache::loaded::replay_of_intent(&q)?;
    Ok((st.cost, st.unknown_costs))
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
    let mut cx = Cx::uncached(p);
    list_cx(&mut cx)
}

/// `list`, asking the command's context for the registry and each summary.
pub fn list_cx(cx: &mut Cx) -> R<Vec<IntentRow>> {
    let reg = cx.registry()?.clone();
    let mut out = Vec::new();
    for ((space, name), info) in &reg.intents {
        let d = cx.summary(space, name)?;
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
    let mut cx = Cx::uncached(p);
    spaces_cx(&mut cx)
}

/// `spaces`, asking the command's context.
pub fn spaces_cx(cx: &mut Cx) -> R<Vec<SpaceRow>> {
    let reg = cx.registry()?.clone();
    let rows = list_cx(cx)?;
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

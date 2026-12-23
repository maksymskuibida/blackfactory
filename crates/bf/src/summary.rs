//! The intent summaries (component: summaries, C-11, D-63): a derived, sealed short form of each
//! intent's state, kept under `.bf/` for the lists across intents. It is a cache and never the
//! truth: it is trusted only while its seal, the space and intent named inside it, its head and what was read
//! beside the log match, and built and written again by the next read otherwise.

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
pub const FORM: u32 = 5;

/// The sealed short form of one intent (H-7).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// The form number, covered by the seal.
    #[serde(default)]
    pub form: u32,
    pub space: String,
    pub intent: String,
    /// The state word: design, building, complete or old.
    pub state: String,
    /// The kinds of what the intent waits for, from its own state.
    pub wait_kinds: Vec<String>,
    /// The count and last hash of the log this summary was derived from.
    pub head_count: u64,
    pub head_hash: String,
    /// The hash of what was read beside the log ([`beside`]).
    pub beside: String,
    /// The keyed hash of the content above, which holds the space and the intent.
    pub seal: String,
}

impl Summary {
    /// The state as the enum.
    pub fn state(&self) -> State {
        match self.state.as_str() {
            "complete" => State::Complete,
            "building" => State::Building,
            "old" => State::Old,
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

/// The hash of everything a summary rests on that is not in the intent's log: the records, the lines without a
/// seal and the open entries about the rule files. Empty for a run of the old flow, whose state rests on nothing else.
fn beside(q: &Project) -> String {
    if crate::hook::shape::of(q) == crate::hook::shape::Shape::Old {
        return String::new();
    }
    let rules: Vec<String> = crate::rulefiles::list::entries(q)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let text = format!(
        "{:?}\n{:?}\n{rules:?}",
        crate::flowcmd::gather::records_as_they_lie(q),
        crate::reader::own::read(q),
    );
    util::sha256_hex(text.as_bytes())
}

/// Whether nothing a summary was derived from has changed since.
fn still_so(q: &Project, s: &Summary) -> bool {
    head_of(q) == (s.head_count, s.head_hash.clone()) && beside(q) == s.beside
}

/// The same for an intent by its name.
pub fn holds(p: &Project, space: &str, name: &str, s: &Summary) -> bool {
    p.clone()
        .with_intent(space, name)
        .is_ok_and(|q| still_so(&q, s))
}

/// Derive the summary of the intent `space`/`name` from its log and its files, with no seal yet. `q` is the
/// project placed at that intent.
fn build(q: &Project, space: &str, name: &str) -> R<Summary> {
    // The head and the files are read before the state is derived: a change meanwhile makes them older than what is
    // derived, never newer, so the next read sees it and builds again.
    let (head_count, head_hash) = head_of(q);
    let beside = beside(q);
    let d = crate::intents::derive_at(q)?;
    Ok(Summary {
        form: FORM,
        space: space.to_string(),
        intent: name.to_string(),
        state: d.state.word().to_string(),
        wait_kinds: d.waits,
        head_count,
        head_hash,
        beside,
        seal: String::new(),
    })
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

/// The summary file as it lies on disk when it is sealed by this workspace's key, names this space
/// and intent and was derived from what the intent has now.
fn trusted(q: &Project, space: &str, name: &str) -> Option<Summary> {
    let key = q.read_key()?;
    let s: Summary = serde_json::from_str(&std::fs::read_to_string(file_of(q)).ok()?).ok()?;
    (s.seal == s.seal_of(&key)
        && s.form == FORM
        && s.space == space
        && s.intent == name
        && still_so(q, &s))
    .then_some(s)
}

/// The summary of an intent, and whether the read wrote the summary file itself (built it and stored it).
/// A context that holds the summary needs that to take the file's stat key after its own write.
pub fn read_stored(p: &Project, space: &str, name: &str) -> R<(Summary, bool)> {
    crate::loadstats::bump(crate::loadstats::Kind::SummaryReads, 1);
    let q = p.clone().with_intent(space, name)?;
    if let Some(s) = trusted(&q, space, name) {
        return Ok((s, false));
    }
    let mut s = build(&q, space, name)?;
    let stored = store(&q, &mut s);
    Ok((s, stored))
}

/// One intent as the lists show it.
#[derive(Clone, Debug)]
pub struct IntentRow {
    pub space: String,
    pub name: String,
    /// The state the intent has, or had when it was archived.
    pub state: State,
    pub archived: bool,
    /// The kinds of what it waits for.
    pub waits: Vec<String>,
}

/// One space as the lists show it.
#[derive(Clone, Debug)]
pub struct SpaceRow {
    pub name: String,
    pub archived: bool,
    pub design: usize,
    pub building: usize,
    pub complete: usize,
    pub intents_archived: usize,
    pub change_waits: bool,
}

/// Every intent of the registry, archived ones included, read from the sealed summaries.
pub fn list(cx: &mut Cx) -> R<Vec<IntentRow>> {
    let reg = cx.registry()?.clone();
    let mut out = Vec::new();
    for ((space, name), info) in &reg.intents {
        let d = cx.summary(space, name)?;
        out.push(IntentRow {
            space: space.clone(),
            name: name.clone(),
            state: d.state(),
            archived: info.archived,
            waits: d.wait_kinds,
        });
    }
    Ok(out)
}

/// Every space of the registry with the numbers of its intents by state.
pub fn spaces(cx: &mut Cx) -> R<Vec<SpaceRow>> {
    let reg = cx.registry()?.clone();
    let rows = list(cx)?;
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
            change_waits: reg.change_waits.contains(name),
        });
    }
    Ok(out)
}

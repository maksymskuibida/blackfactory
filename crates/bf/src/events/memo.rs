//! The replay of the workspace log remembered between commands (T-15, C-48). Every command that asks for
//! the state of the spaces would otherwise check every line of the workspace log and replay it whole,
//! and that log grows with every change of a space's files.
//!
//! The memo lies in the state folder, beside the key and the head, in form 3. It holds the folded
//! workspace state and the cached head (the count, the byte length of the open log, its last hash, its
//! first event's hash and the sequence the open log begins at), and a first line with the HMAC of the
//! workspace key over the memo's own bytes, checked before any parse. A memo larger than 64 MiB or of
//! another form is not read. A warm command reads only the tail after the cached length
//! (`events::load_tail`) and folds it in; a log that does not extend the memo takes `events::load_whole`
//! once and the memo is written again. So the memo changes what a command costs, never what it finds.

use super::head::Place;
use super::workspace::{
    fold_events, replay_log_words, IntentSt, NoteSt, SpaceSt, SyncKey, SyncSt, TurnSt,
    WaitingChange,
};
use super::{CachedHead, Tail, WorkspaceState};
use crate::refusal::R;
use crate::store::Project;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;

/// The form of the memo; a memo of another form is not read.
const FORM: u32 = 3;

/// The largest memo that is read.
const LIMIT: u64 = 64 * 1024 * 1024;

/// The file of the memo in the state folder.
fn memo_path(p: &Project) -> std::path::PathBuf {
    p.state_dir().join("workspace.replay")
}

/// The remembered part: where the checked bytes end, their events and the state they replay into.
#[derive(Serialize, Deserialize)]
struct Body {
    form: u32,
    len: u64,
    count: u64,
    last: String,
    first_hash: String,
    first_seq: u64,
    /// The hash of the policy's approval and refusal words the turns were read with.
    words: String,
    spaces: BTreeMap<String, SpaceSt>,
    intents: Vec<((String, String), IntentSt)>,
    accepted: BTreeMap<String, BTreeMap<String, String>>,
    accepted_sizes: BTreeMap<String, BTreeMap<String, u64>>,
    waiting: BTreeMap<String, WaitingChange>,
    notes: Vec<((String, String), NoteSt)>,
    put_back: Vec<(String, String)>,
    synced: Vec<(SyncKey, SyncSt)>,
    sync_allowed: Vec<String>,
    turns: Vec<TurnSt>,
    used: Vec<(String, u64)>,
    last_human_seq: u64,
    moved_first: Option<u64>,
    decisions: Vec<serde_json::Value>,
    kept_turns: Vec<u64>,
    replay_events: Vec<serde_json::Value>,
    marked_first: Vec<(u64, (String, String, String))>,
}

impl Body {
    fn of(st: &WorkspaceState, head: &CachedHead, first_hash: &str, words: &str) -> Body {
        Body {
            form: FORM,
            len: head.len,
            count: head.count,
            last: head.last_hash.clone(),
            first_hash: first_hash.to_string(),
            first_seq: head.first_seq,
            words: words.to_string(),
            spaces: st.spaces.clone(),
            intents: st.intents.clone().into_iter().collect(),
            accepted: st.accepted.clone(),
            accepted_sizes: st.accepted_sizes.clone(),
            waiting: st.waiting.clone(),
            notes: st.notes.clone().into_iter().collect(),
            put_back: st.put_back.clone(),
            synced: st.synced.clone().into_iter().collect(),
            sync_allowed: st.sync_allowed.iter().cloned().collect(),
            turns: st.turns.clone(),
            used: st.used.iter().cloned().collect(),
            last_human_seq: st.last_human_seq,
            moved_first: st.moved_first,
            decisions: st.decisions.clone(),
            kept_turns: st.kept_turns.iter().copied().collect(),
            replay_events: st.replay_events.clone(),
            marked_first: st.marked_first.clone().into_iter().collect(),
        }
    }

    fn head(&self) -> CachedHead {
        CachedHead {
            count: self.count,
            len: self.len,
            last_hash: self.last.clone(),
            first_seq: self.first_seq,
        }
    }

    fn into_state(self) -> WorkspaceState {
        WorkspaceState {
            spaces: self.spaces,
            intents: self.intents.into_iter().collect(),
            accepted: self.accepted,
            accepted_sizes: self.accepted_sizes,
            waiting: self.waiting,
            notes: self.notes.into_iter().collect(),
            put_back: self.put_back,
            synced: self.synced.into_iter().collect(),
            sync_allowed: self.sync_allowed.into_iter().collect(),
            turns: self.turns,
            used: self.used.into_iter().collect(),
            last_human_seq: self.last_human_seq,
            moved_first: self.moved_first,
            decisions: self.decisions,
            kept_turns: self.kept_turns.into_iter().collect(),
            replay_events: self.replay_events,
            marked_first: self.marked_first.into_iter().collect(),
            turns_dirty: false,
            chain_ok: true,
            chain_error: None,
            head_error: None,
            count: self.count,
        }
    }
}

/// The policy's approval and refusal words, which the messages of the log are read with.
fn words_of(p: &Project) -> super::Words {
    super::Words {
        approve: p.policy.human.approval_words.clone(),
        refuse: p.policy.human.refusal_words.clone(),
    }
}

/// The hash of the words the turns of the workspace log are read with: a changed policy throws the memo away.
fn words_hash(p: &Project) -> String {
    let h = &p.policy.human;
    util::sha256_hex(
        serde_json::to_string(&(&h.approval_words, &h.refusal_words))
            .unwrap_or_default()
            .as_bytes(),
    )
}

/// The state of the spaces, as `replay_log` gives it for the whole workspace log. With a memo that the
/// key's tag holds, only the bytes after its cached length are read and checked; any other case reads
/// the whole log across its parts once, which says what is wrong.
pub fn replay_workspace(p: &Project) -> R<WorkspaceState> {
    Ok(workspace_state(p, Mode::Write)?.0)
}

/// The same, with the cached head the state stands at (the memo's after its tail, or the whole read's),
/// only when the log is sound: a context that appends to the log through the short section starts from it.
pub fn workspace_state_at(p: &Project) -> R<(WorkspaceState, Option<CachedHead>)> {
    workspace_state(p, Mode::Write)
}

/// Leave a memo of the empty workspace log in the state folder of a project made now, which has no log
/// file yet: the one case in which a memo is written for a log that does not exist. A project made
/// before has none, and a command that only reads it writes no file.
pub fn seed_workspace(p: &Project) {
    let _ = workspace_state(p, Mode::Seed);
}

/// What a replay may write.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// A memo, once the workspace log file exists.
    Write,
    /// A memo, the log file existing or not.
    Seed,
    /// No file.
    Peek,
}

/// The same state, with no file written: for a pass that must leave the state folder as it found it.
pub fn peek_workspace(p: &Project) -> R<WorkspaceState> {
    Ok(workspace_state(p, Mode::Peek)?.0)
}

fn workspace_state(p: &Project, mode: Mode) -> R<(WorkspaceState, Option<CachedHead>)> {
    let write = mode != Mode::Peek;
    let seed = mode == Mode::Seed;
    let place = Place::Workspace;
    let key = p.read_key();
    let words = words_hash(p);
    if let Some(k) = key.as_deref() {
        let mac = util::HmacKey::new(k.as_bytes());
        if let Some(b) = read_memo(p, &mac, &words) {
            // A tail that changed or does not follow the memo is no failure here: the whole read
            // below finds it and says what is wrong.
            if let Ok(Tail::Extends(t)) = super::load_tail(p, place, &b.head()) {
                let first_hash = b.first_hash.clone();
                let mut st = b.into_state();
                let grew = !t.events.is_empty();
                fold_events(&mut st, &t.events, t.head.count, &words_of(p));
                if grew && write {
                    remember(p, &mac, &t.head, &first_hash, &words, &st, seed);
                }
                return Ok((st, Some(t.head)));
            }
        }
    }
    let log = super::load_whole(p, place)?;
    let st = replay_log_words(&log, &words_of(p));
    let mut at = None;
    if st.chain_ok && st.head_error.is_none() {
        let (first_seq, first_hash) = first_event(p);
        let head = CachedHead {
            count: log.events.len() as u64,
            len: log.valid_len as u64,
            last_hash: log.last_hash.clone(),
            first_seq,
        };
        if let Some(k) = key.as_deref().filter(|_| write) {
            let mac = util::HmacKey::new(k.as_bytes());
            remember(p, &mac, &head, &first_hash, &words, &st, seed);
        }
        at = Some(head);
    }
    Ok((st, at))
}

/// The cached head a whole read of the workspace log ends at, for a caller that read it itself.
pub(crate) fn head_of_whole(p: &Project, log: &super::Log) -> CachedHead {
    CachedHead {
        count: log.events.len() as u64,
        len: log.valid_len as u64,
        last_hash: log.last_hash.clone(),
        first_seq: first_event(p).0,
    }
}

/// The sequence and the hash of the first event of the open workspace log: what a memo records of where
/// the open part begins.
fn first_event(p: &Project) -> (u64, String) {
    use std::io::{BufRead, BufReader};
    let Ok(f) = fs::File::open(Place::Workspace.log_path(p)) else {
        return (1, String::new());
    };
    let mut line = String::new();
    let _ = BufReader::new(f).read_line(&mut line);
    let hash = serde_json::from_str::<serde_json::Value>(&line)
        .ok()
        .and_then(|v| v["h"].as_str().map(str::to_string))
        .unwrap_or_default();
    (
        super::parts::first_seq_of(line.as_bytes()).unwrap_or(1),
        hash,
    )
}

/// The memo's body when its file is of the limit, its tag holds over its bytes (checked before any
/// parse), and it is of this form and of these words.
fn read_memo(p: &Project, mac: &util::HmacKey, words: &str) -> Option<Body> {
    let path = memo_path(p);
    if fs::metadata(&path).ok()?.len() > LIMIT {
        return None;
    }
    let memo = fs::read(&path).ok()?;
    let cut = memo.iter().position(|b| *b == b'\n')?;
    let (given, body) = (&memo[..cut], &memo[cut + 1..]);
    if mac.hex(body).as_bytes() != given {
        return None;
    }
    let b: Body = serde_json::from_slice(body).ok()?;
    (b.form == FORM && b.words == words).then_some(b)
}

/// Write the memo for the cached head and the state folded up to it. A memo that cannot be written is
/// no failure: the next command reads the whole log.
fn remember(
    p: &Project,
    mac: &util::HmacKey,
    head: &CachedHead,
    first_hash: &str,
    words: &str,
    st: &WorkspaceState,
    seed: bool,
) {
    // No state folder is made for a memo. A log with no event is remembered too (its head is a count of
    // zero), so the second ask of a command is served by the memo and not by another whole read; but
    // only when the workspace log file exists, or when the project is made now (`seed`): a project made
    // before has no such file and gets no memo, so a command that only reads it writes no file there.
    if !p.state_dir().is_dir() || !(seed || Place::Workspace.log_path(p).is_file()) {
        return;
    }
    let Ok(body) = serde_json::to_vec(&Body::of(st, head, first_hash, words)) else {
        return;
    };
    let mut out = mac.hex(&body).into_bytes();
    out.push(b'\n');
    out.extend_from_slice(&body);
    // A memo over the limit would never be read: write none, and take a stale one away, so the cost of
    // the whole read is plain and is not paid again for a memo that cannot serve.
    if out.len() as u64 > LIMIT {
        let _ = fs::remove_file(memo_path(p));
        return;
    }
    let _ = util::atomic_write(&memo_path(p), &out);
}

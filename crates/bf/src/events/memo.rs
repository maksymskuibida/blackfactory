//! The replay of the workspace log remembered between commands (T-15). Every command that asks for the
//! state of the spaces would otherwise check the seal of every line of the workspace log and replay it
//! whole, and that log grows with every change of a space's files.
//!
//! The memo lies in the state folder, beside the key and the head. It holds the state replayed from the
//! first `len` bytes of the log, the count and the last hash of those events, and a tag made with the key
//! over those very bytes and the rest of the memo. It is used only when the log still begins with the
//! same bytes and the tag agrees; then only the lines after them are checked and replayed. Any other
//! case, and any line or head that does not agree, takes the full check, which says what is wrong. So
//! the memo changes what a command costs, never what it finds.

use super::head::Place;
use super::workspace::{
    apply, replay_log, IntentSt, NoteSt, SpaceSt, SyncKey, SyncSt, WaitingChange,
};
use super::{check_tail, log_from_bytes_with, read_log_bytes, WorkspaceState};
use crate::refusal::R;
use crate::store::Project;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;

/// The form of the memo; a memo of another form is not read.
const FORM: u32 = 2;

/// The file of the memo in the state folder.
fn memo_path(p: &Project) -> std::path::PathBuf {
    p.state_dir().join("workspace.replay")
}

/// The remembered part: where the checked bytes end, their events and the state they replay into.
#[derive(Serialize, Deserialize)]
struct Body {
    form: u32,
    len: usize,
    count: u64,
    last: String,
    spaces: BTreeMap<String, SpaceSt>,
    intents: Vec<((String, String), IntentSt)>,
    accepted: BTreeMap<String, BTreeMap<String, String>>,
    accepted_sizes: BTreeMap<String, BTreeMap<String, u64>>,
    waiting: BTreeMap<String, WaitingChange>,
    notes: Vec<((String, String), NoteSt)>,
    put_back: Vec<(String, String)>,
    synced: Vec<(SyncKey, SyncSt)>,
    sync_allowed: Vec<String>,
}

impl Body {
    fn of(st: &WorkspaceState, len: usize, last: &str) -> Body {
        Body {
            form: FORM,
            len,
            count: st.count,
            last: last.to_string(),
            spaces: st.spaces.clone(),
            intents: st.intents.clone().into_iter().collect(),
            accepted: st.accepted.clone(),
            accepted_sizes: st.accepted_sizes.clone(),
            waiting: st.waiting.clone(),
            notes: st.notes.clone().into_iter().collect(),
            put_back: st.put_back.clone(),
            synced: st.synced.clone().into_iter().collect(),
            sync_allowed: st.sync_allowed.iter().cloned().collect(),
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
            chain_ok: true,
            chain_error: None,
            head_error: None,
            count: self.count,
        }
    }
}

/// The bytes of the log hashed on one thread; a longer log is hashed in pieces of this size at once.
const PIECE: usize = 256 * 1024;

/// The tag of a memo: the key over the length of the log's first bytes, the SHA-256 of each piece of
/// them, and the memo's own text.
fn tag(mac: &util::HmacKey, prefix: &[u8], body: &[u8]) -> String {
    let pieces: Vec<&[u8]> = prefix.chunks(PIECE).collect();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(8);
    let digests: Vec<[u8; 32]> = if pieces.len() < 2 || threads < 2 {
        pieces.iter().map(|x| digest(x)).collect()
    } else {
        let per = pieces.len().div_ceil(threads);
        std::thread::scope(|s| {
            let handles: Vec<_> = pieces
                .chunks(per)
                .map(|group| s.spawn(|| group.iter().map(|x| digest(x)).collect::<Vec<_>>()))
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        })
    };
    crate::loadstats::bump_at(
        crate::loadstats::Kind::LogBytesBeforeCached,
        Place::Workspace,
        prefix.len() as u64,
    );
    let len = (prefix.len() as u64).to_be_bytes();
    let mut parts: Vec<&[u8]> = vec![&len];
    parts.extend(digests.iter().map(|d| d.as_slice()));
    parts.push(body);
    mac.hex_parts(&parts)
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}

/// The state of the spaces, as `replay_log` gives it for the whole workspace log. The shared hold of the
/// workspace lock covers only the read of the head and the bytes (the head first, as every load reads it);
/// the memo, the check of the lines and the replay run once it is let go.
pub fn replay_workspace(p: &Project) -> R<WorkspaceState> {
    let place = Place::Workspace;
    let (head, text) = {
        let _guard = place.lock_shared(p).ok();
        let _hold = crate::loadstats::hold();
        let head = super::read_head_at(p, place).map(|h| (h.count, h.last_hash));
        (head, read_log_bytes(p, place)?)
    };
    #[cfg(feature = "test_seam")]
    super::probe::checking(p, place);
    let key = p.read_key();
    let valid_len = text
        .iter()
        .rposition(|b| *b == b'\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    if let Some(k) = key.as_deref() {
        let mac = util::HmacKey::new(k.as_bytes());
        if let Some(st) = from_memo(p, &mac, k, &text, valid_len, head.as_ref()) {
            return Ok(st);
        }
    }
    crate::loadstats::bump_at(crate::loadstats::Kind::LogWholeReads, place, 1);
    let log = log_from_bytes_with(p, place, &text, head);
    let st = replay_log(&log);
    if let Some(k) = key.as_deref() {
        if st.chain_ok && st.head_error.is_none() {
            let mac = util::HmacKey::new(k.as_bytes());
            remember(p, &mac, &text[..log.valid_len], &st, &log.last_hash);
        }
    }
    Ok(st)
}

/// The state from the memo and the lines after it, or none when the memo cannot be used.
fn from_memo(
    p: &Project,
    mac: &util::HmacKey,
    key: &str,
    text: &[u8],
    valid_len: usize,
    head: Option<&(u64, String)>,
) -> Option<WorkspaceState> {
    let memo = fs::read(memo_path(p)).ok()?;
    let cut = memo.iter().position(|b| *b == b'\n')?;
    let (given, body) = (&memo[..cut], &memo[cut + 1..]);
    // The form and the length are read first, so a log shorter than the memo is not hashed.
    #[derive(Deserialize)]
    struct Peek {
        form: u32,
        len: usize,
    }
    let peek: Peek = serde_json::from_slice(body).ok()?;
    if peek.form != FORM || peek.len > valid_len {
        return None;
    }
    if tag(mac, &text[..peek.len], body).as_bytes() != given {
        return None;
    }
    let b: Body = serde_json::from_slice(body).ok()?;
    let tail = String::from_utf8_lossy(&text[b.len..valid_len]);
    let (events, last) = check_tail(p, Place::Workspace, &tail, key, b.count, &b.last)?;
    crate::loadstats::bump_at(
        crate::loadstats::Kind::LogEventsAfterHead,
        Place::Workspace,
        events.len() as u64,
    );
    let total = b.count + events.len() as u64;
    // The head kept outside the project, compared as the full check compares it.
    let hash_at = |n: u64| -> Option<String> {
        if n == total {
            Some(last.clone())
        } else if n == b.count {
            Some(b.last.clone())
        } else if n > b.count && n < total {
            events[(n - b.count - 1) as usize]["h"]
                .as_str()
                .map(str::to_string)
        } else {
            None
        }
    };
    match head {
        Some((count, last_hash)) => {
            if total < *count || (*count > 0 && hash_at(*count)? != *last_hash) {
                return None;
            }
        }
        None if total > 0 => return None,
        None => {}
    }
    let grew = !events.is_empty();
    let mut st = b.into_state();
    for ev in &events {
        apply(&mut st, ev);
    }
    st.count = total;
    if grew {
        remember(p, mac, &text[..valid_len], &st, &last);
    }
    Some(st)
}

/// Write the memo for the log's first bytes `prefix` and the state they replay into. A memo that
/// cannot be written is no failure: the next command checks the whole log.
fn remember(p: &Project, mac: &util::HmacKey, prefix: &[u8], st: &WorkspaceState, last: &str) {
    // A log with no event has nothing worth remembering, and no state folder is made for a memo.
    if st.count == 0 || !p.state_dir().is_dir() {
        return;
    }
    let Ok(body) = serde_json::to_vec(&Body::of(st, prefix.len(), last)) else {
        return;
    };
    let mut out = tag(mac, prefix, &body).into_bytes();
    out.push(b'\n');
    out.extend_from_slice(&body);
    let _ = util::atomic_write(&memo_path(p), &out);
}

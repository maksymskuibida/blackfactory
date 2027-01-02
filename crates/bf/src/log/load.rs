//! Reading a log and checking every line of it and its head.

use super::damage::refuse_damaged;
use super::parts;
use super::remembered;
use super::sidecar;
use crate::base::numbers::ranges;
use crate::project::seal::event_hash_of;
use crate::refusal::R;
use crate::store::head::{self, read_head_at, Place};
use crate::store::Project;
use crate::strings;
use crate::util;
use serde_json::{Map, Value};
use std::fs;

#[derive(Clone)]
pub struct Log {
    pub events: Vec<Value>,
    pub chain_ok: bool,
    pub chain_error: Option<String>,
    /// Set when the log disagrees with the head record kept outside the project.
    pub head_error: Option<String>,
    pub last_hash: String,
    /// Byte length of the valid, newline-terminated part of the file.
    pub valid_len: usize,
    pub file_len: usize,
}

/// Read the log of the intent in hand and compare it with its head. A shared hold on the log lock
/// keeps an append from finishing between the two reads, so a reader never sees a head one event
/// ahead of the log it read.
pub fn load_log(p: &Project) -> R<Log> {
    load_log_at(p, Place::Intent)
}

/// Read the workspace log and compare it with its head.
pub fn load_workspace_log(p: &Project) -> R<Log> {
    load_log_at(p, Place::Workspace)
}

/// Read the log of a place and compare it with its head. The shared hold of the log's lock covers only
/// the read of the file and its head, so an append waits for that read alone (milliseconds), never for
/// the check of every line, which runs once the lock is let go on the bytes and the head read under it.
pub fn load_log_at(p: &Project, place: Place) -> R<Log> {
    let snap = {
        let _guard = place.lock_shared(p).ok();
        let _hold = crate::loadstats::hold();
        snapshot(p, place)?
    };
    finish(p, place, snap)
}

/// The same for a caller that holds the log's lock already (the append, under its exclusive hold).
pub(crate) fn load_log_unlocked(p: &Project, place: Place) -> R<Log> {
    let snap = snapshot(p, place)?;
    finish(p, place, snap)
}

/// What a load takes from the files while the lock is held: either the stamp of a log this process
/// remembers, or the bytes with the head as it was read before them.
enum Snap {
    Kept(remembered::Stamp),
    Read {
        text: Vec<u8>,
        head: Option<(u64, String)>,
        keep: Option<remembered::Stamp>,
    },
}

/// The part of a load that reads the files. The head is read before the bytes: an append writes its
/// line before it moves the head, so even a read made with no lock (the wait for it ran out) never
/// finds a head that is ahead of the bytes it read.
fn snapshot(p: &Project, place: Place) -> R<Snap> {
    remembered::note_load();
    crate::loadstats::bump_at(crate::loadstats::Kind::LogLoads, place, 1);
    let stamp = remembered::stamp(p, place);
    if let Some(s) = &stamp {
        if remembered::holds(s) {
            return Ok(Snap::Kept(s.clone()));
        }
    }
    let head = match &stamp {
        Some(s) => s.head_mark(),
        None => read_head_at(p, place).map(|h| (h.count, h.last_hash)),
    };
    remembered::note_read();
    crate::loadstats::bump_at(crate::loadstats::Kind::LogWholeReads, place, 1);
    let text = read_log_bytes(p, place)?;
    // Only a log that was read as the stamp described it is kept: a write between the stamp and the
    // read changes the file, and the next load sees a different stamp.
    let keep = stamp
        .filter(|s| s.len == text.len() as u64 && remembered::stamp(p, place).as_ref() == Some(s));
    Ok(Snap::Read { text, head, keep })
}

/// The part of a load that checks: every line and the head, with no lock held.
fn finish(p: &Project, place: Place, snap: Snap) -> R<Log> {
    match snap {
        Snap::Kept(s) => match remembered::get(&s) {
            Some(log) => Ok(log),
            None => load_log_unlocked(p, place),
        },
        Snap::Read { text, head, keep } => {
            let log = log_from_bytes_with(p, place, &text, head);
            if let Some(s) = keep {
                remembered::put(s, &log);
            }
            Ok(log)
        }
    }
}

/// The bytes of a place's log, none when it has no file yet.
pub(crate) fn read_log_bytes(p: &Project, place: Place) -> R<Vec<u8>> {
    match fs::read(place.log_path(p)) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

/// The log that `text` holds, every line checked, and compared with a head already read (its count and
/// last hash): the one read together with the bytes under the log's lock.
pub(crate) fn log_from_bytes_with(
    p: &Project,
    place: Place,
    text: &[u8],
    head: Option<(u64, String)>,
) -> Log {
    #[cfg(feature = "test_seam")]
    super::probe::checking(p, place);
    let file_len = text.len();
    let valid_len = text
        .iter()
        .rposition(|b| *b == b'\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let body = String::from_utf8_lossy(&text[..valid_len]);
    let mut events = Vec::new();
    let mut prev = String::new();
    let key = p.read_key();
    let mut chain_ok = true;
    let mut chain_error = None;
    let mut unread: Vec<usize> = Vec::new();
    if key.is_none() && !body.trim().is_empty() {
        chain_ok = false;
        chain_error = Some(strings::t("sweep_core.events.load_log_unlocked.1", &[]).to_string());
    }
    let want_name = place.seal_name(p);
    let path = place.log_path(p);
    let shown = path
        .strip_prefix(&p.root)
        .unwrap_or(&path)
        .to_string_lossy();
    let lines: Vec<&str> = body.lines().collect();
    let parsed = parse_lines(&lines, key.as_deref());
    // The lines were parsed on this thread's behalf: they count for the hold open on it, if any.
    crate::loadstats::hold_parsed(parsed.len() as u64);
    let mut parsed = parsed.into_iter();
    for (i, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match parsed.next().flatten() {
            Some((m, self_ok)) => {
                let want_seq = events.len() as u64 + 1;
                let ok_seq = m.get("seq").and_then(|v| v.as_u64()) == Some(want_seq);
                let ok_prev = m.get("prev").and_then(|v| v.as_str()) == Some(prev.as_str());
                let h = m
                    .get("h")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                // The line's own hash was checked against the `prev` it names; that is this chain's
                // when the `prev` agrees with the line before.
                let ok_hash = key.is_some() && ok_prev && self_ok;
                if chain_ok && !(ok_seq && ok_prev && ok_hash) {
                    chain_ok = false;
                    chain_error = Some(strings::t(
                        "sweep_core.events.load_log_unlocked.2",
                        &[("v1", &(i + 1).to_string()), ("log", &shown)],
                    ));
                }
                // The name inside the seal: a line whose name is not the place it lies in is
                // refused; a line with no name verifies only in the flat place.
                if chain_ok {
                    let named = m.get(head::PLACE_KEY).and_then(|v| v.as_str());
                    if named != want_name.as_deref() {
                        chain_ok = false;
                        chain_error = Some(crate::strings::t(
                            "events.place.mismatch",
                            &[
                                ("line", &(i + 1).to_string()),
                                ("place", &place.show(p)),
                                ("named", named.unwrap_or("")),
                            ],
                        ));
                    }
                }
                prev = h;
                events.push(Value::Object(m));
            }
            None => {
                unread.push(i + 1);
                if chain_ok {
                    chain_ok = false;
                    chain_error = Some(strings::t(
                        "sweep_core.events.load_log_unlocked.3",
                        &[("v1", &(i + 1).to_string())],
                    ));
                }
            }
        }
    }
    // The numbers alone: anybody who may push can have written such a line.
    if let Some(why) = chain_error.as_mut().filter(|_| !unread.is_empty()) {
        let (n, lines) = (unread.len().to_string(), ranges(&unread));
        let of = [("n", n.as_str()), ("lines", lines.as_str())];
        *why = format!("{why}; {}", strings::t("rebuild.unread_lines", &of));
    }
    // Compare with the head kept outside the project.
    let mut head_error = None;
    match head {
        Some((count, last_hash)) => {
            if (events.len() as u64) < count {
                let short = strings::t(
                    "sweep_core.events.load_log_unlocked.4",
                    &[
                        ("len", &events.len().to_string()),
                        ("count", &count.to_string()),
                    ],
                );
                let back = match chain_ok || events.is_empty() {
                    true => super::open_copy::way_back(p, place, &events),
                    false => None,
                };
                let copy = super::damage::kept_copy(p, place, &events, &last_hash);
                let all: Vec<String> = [Some(short), back, copy].into_iter().flatten().collect();
                head_error = Some(all.join("; "));
            } else if count > 0
                && events[count as usize - 1]["h"].as_str() != Some(last_hash.as_str())
            {
                head_error = Some(strings::t(
                    "sweep_core.events.load_log_unlocked.5",
                    &[("count", &count.to_string()), ("log", &shown)],
                ));
            }
        }
        None => {
            if !events.is_empty() {
                head_error =
                    Some(strings::t("sweep_core.events.load_log_unlocked.6", &[]).to_string());
            }
        }
    }
    Log {
        events,
        chain_ok,
        chain_error,
        head_error,
        last_hash: prev,
        valid_len,
        file_len,
    }
}

/// The cold path: the closed parts in order, then the open part, every link and HMAC, every
/// closed part against the hash its `log.rotated` event carries, every snapshot file an event names
/// against its sealed hash, and the head. Events count across the parts; `valid_len` and `file_len`
/// are those of the open part.
pub fn load_whole(p: &Project, place: Place) -> R<Log> {
    remembered::note_load();
    remembered::note_read();
    crate::loadstats::bump_at(crate::loadstats::Kind::LogLoads, place, 1);
    crate::loadstats::bump_at(crate::loadstats::Kind::LogWholeReads, place, 1);
    let (closed, head, open) = {
        let _guard = place.lock_shared(p).ok();
        let _hold = crate::loadstats::hold();
        let head = read_head_at(p, place).map(|h| (h.count, h.last_hash));
        let open = read_log_bytes(p, place)?;
        let closed = parts::read_closed(p, place, &open);
        (closed, head, open)
    };
    // Events a `log.rotated` event names as closed are read from their part; a cut rotation leaves
    // them in the open log too, and they are skipped there.
    let skip = closed.skip_in_open(&open);
    let mut text = closed.bytes();
    let closed_len = text.len();
    text.extend_from_slice(&open[skip..]);
    let mut log = log_from_bytes_with(p, place, &text, head);
    log.valid_len = (log.valid_len + skip).saturating_sub(closed_len);
    log.file_len = open.len();
    let bad = closed.check().or_else(|| {
        log.chain_ok
            .then(|| sidecar::check_events(p, place, &log.events))
            .flatten()
    });
    if let Some(e) = bad {
        log.chain_ok = false;
        log.chain_error = Some(e);
    }
    Ok(log)
}

/// Each line of a text as the log of this place may hold it, blank ones left out: the object, or none, and whether this
/// machine's key sealed that line for this place on the line that it names. None on a machine without the key.
pub(crate) fn seals_of(p: &Project, place: Place, text: &str) -> Option<Vec<(Value, bool)>> {
    let key = p.read_key()?;
    let name = place.seal_name(p);
    let lines: Vec<&str> = text.lines().collect();
    let sealed = parse_lines(&lines, Some(&key)).into_iter().map(|line| {
        let Some((m, holds)) = line else {
            return (Value::Null, false);
        };
        let named = m.get(head::PLACE_KEY).and_then(Value::as_str);
        let is_good = holds && named == name.as_deref();
        (Value::Object(m), is_good)
    });
    Some(sealed.collect())
}

/// The text of a log as it lies on the disk, the closed parts and the open one put together, and where each of them
/// begins in it.
pub(crate) fn whole_text(p: &Project, place: Place) -> R<(Vec<u8>, Vec<usize>)> {
    let _guard = place.lock_shared(p).ok();
    let open = read_log_bytes(p, place)?;
    let closed = parts::read_closed(p, place, &open);
    let mut starts = Vec::new();
    let mut at = 0;
    for (_, bytes) in &closed.parts {
        starts.push(at);
        at += bytes.as_ref().map_or(0, Vec::len);
    }
    starts.push(at);
    let mut text = closed.bytes();
    text.extend_from_slice(&open[closed.skip_in_open(&open)..]);
    Ok((text, starts))
}

/// The whole check of the workspace log, taken by the signed steps until the context's cold form does
/// it for them: one `load_whole`, refused with the texts of `require_chain` when the log's chain
/// or its head does not hold.
pub fn require_whole_workspace(p: &Project) -> R<()> {
    refuse_damaged(Place::Workspace, &load_whole(p, Place::Workspace)?)
}

/// Refuse now when the log of this place would take no line. Every append refuses by itself. A command that changes
/// files, or writes to another log, before its line asks here first, so that it does nothing by halves. A machine
/// without the key cannot check a log, and its commands say so themselves.
pub fn require_writable(p: &Project, place: Place) -> R<()> {
    if crate::reader::is_reader(p) {
        return Ok(());
    }
    refuse_damaged(place, &load_log_at(p, place)?)
}

/// One slot for each line that is not blank: the object the line holds and whether its hash is the one
/// its own `prev` gives (checked on several threads for a long log), or none for a line that is no object.
pub(crate) fn parse_lines(
    lines: &[&str],
    key: Option<&str>,
) -> Vec<Option<(Map<String, Value>, bool)>> {
    let work: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let mac = key.map(|k| util::HmacKey::new(k.as_bytes()));
    let one = |line: &&str| -> Option<(Map<String, Value>, bool)> {
        match serde_json::from_str::<Value>(line) {
            Ok(Value::Object(mut m)) => {
                let ok = mac.as_ref().is_some_and(|k| {
                    let prev = m
                        .get("prev")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let h = m
                        .get("h")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    // One way only: the event is written out again without its hash, as it was
                    // when it was sealed, so a changed line fails here.
                    event_hash_of(k, &prev, &mut m) == h
                });
                Some((m, ok))
            }
            _ => None,
        }
    };
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(8);
    if work.len() < 256 || threads < 2 {
        return work.iter().map(one).collect();
    }
    let per = work.len().div_ceil(threads);
    std::thread::scope(|s| {
        let handles: Vec<_> = work
            .chunks(per)
            .map(|chunk| s.spawn(|| chunk.iter().map(one).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

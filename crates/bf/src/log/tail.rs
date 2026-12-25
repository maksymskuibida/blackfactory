//! Reading only the lines that a log has got since a head that a command still holds.

use super::damage::damaged;
use super::load::parse_lines;
use super::{parts, remembered};
use crate::refusal::R;
use crate::store::head::{self, read_head_at, Place};
use crate::store::Project;
use crate::strings;
use serde_json::Value;
use std::fs;

/// The lines of a log after a part already checked, each checked as `log_from_bytes_with` checks it: sealed
/// with the key over its own `prev`, numbered on from `count`, chained on from `prev` and naming the
/// place. The events and the last hash, or none when any line is not so (the caller then checks the
/// whole log, which says what is wrong).
pub(crate) fn check_tail(
    p: &Project,
    place: Place,
    tail: &str,
    key: &str,
    count: u64,
    prev: &str,
) -> Option<(Vec<Value>, String)> {
    let want_name = place.seal_name(p);
    let lines: Vec<&str> = tail.lines().collect();
    let mut prev = prev.to_string();
    let mut out = Vec::new();
    for slot in parse_lines(&lines, Some(key)) {
        let (m, self_ok) = slot?;
        let seq_ok = m.get("seq").and_then(|v| v.as_u64()) == Some(count + out.len() as u64 + 1);
        let prev_ok = m.get("prev").and_then(|v| v.as_str()) == Some(prev.as_str());
        let named = m.get(head::PLACE_KEY).and_then(|v| v.as_str());
        if !(self_ok && seq_ok && prev_ok && named == want_name.as_deref()) {
            return None;
        }
        prev = m.get("h").and_then(|v| v.as_str())?.to_string();
        out.push(Value::Object(m));
    }
    Some((out, prev))
}

/// What a command keeps of a log between two reads: how many events it held, the byte length of the
/// open part they came from, the hash of the last and the sequence the open part begins at.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CachedHead {
    pub count: u64,
    pub len: u64,
    pub last_hash: String,
    pub first_seq: u64,
}

/// The new events after a cached head, and the head they bring the cache to.
#[derive(Clone, Debug)]
pub struct TailRead {
    pub events: Vec<Value>,
    pub head: CachedHead,
}

/// The answer of `load_tail`.
#[derive(Clone, Debug)]
pub enum Tail {
    /// The log extends the cached head by these events.
    Extends(TailRead),
    /// The log was rotated, rewritten or cut short since the cache, or its head and bytes disagree:
    /// the caller takes the cold path, `load_whole`.
    NotExtending,
}

/// The warm path (C-48): under the log's shared lock read the head file and the bytes after the cached
/// length only, then, with the lock let go, check that the first new event follows the cached hash and
/// that every new event's chain and HMAC hold. A new event that was changed is refused; a log that does
/// not extend the cached head is reported as such.
pub fn load_tail(p: &Project, place: Place, from: &CachedHead) -> R<Tail> {
    remembered::note_load();
    crate::loadstats::bump_at(crate::loadstats::Kind::LogLoads, place, 1);
    let Some(key) = p.read_key() else {
        return Ok(Tail::NotExtending);
    };
    let read = {
        let _guard = place.lock_shared(p).ok();
        let _hold = crate::loadstats::hold();
        read_after_unlocked(p, place, from)
    };
    check_after(p, place, from, &key, read)
}

/// What the warm path reads of the files: the head file and the bytes after the cached length, in that
/// order. It takes no lock: its caller holds one.
pub(crate) struct AfterRead {
    head: Option<(u64, String)>,
    bytes: Option<Vec<u8>>,
    /// The open part begins at the sequence the cache knew.
    same_open: bool,
}

pub(crate) fn read_after_unlocked(p: &Project, place: Place, from: &CachedHead) -> AfterRead {
    use std::io::{Read, Seek, SeekFrom};
    // A log that was empty when it was cached has no head file and may have no log file yet: its head
    // is a count of zero at the cached hash, so a memo of an empty log serves the next ask of a command
    // like any other. A log that has grown since fails the count check below and is read whole.
    let empty = from.count == 0 && from.len == 0;
    let head = read_head_at(p, place)
        .map(|h| (h.count, h.last_hash))
        .or_else(|| empty.then(|| (0, from.last_hash.clone())));
    let mut same_open = true;
    let bytes = (|| -> Option<Vec<u8>> {
        let mut f = match fs::File::open(place.log_path(p)) {
            Ok(f) => f,
            Err(e) if empty && e.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
            Err(_) => return None,
        };
        if f.metadata().ok()?.len() < from.len {
            return None;
        }
        // The first line of the open part names where it begins: another sequence is a rotation. It is
        // read in small pieces from the start, and every byte read counts as first-line bytes, not as bytes before the cached length.
        let mut first: Vec<u8> = Vec::new();
        let mut read = 0u64;
        let mut buf = [0u8; 512];
        while first.len() < 65536 {
            let n = f.read(&mut buf).ok()?;
            read += n as u64;
            if n == 0 {
                break;
            }
            match buf[..n].iter().position(|b| *b == b'\n') {
                Some(i) => {
                    first.extend_from_slice(&buf[..i]);
                    break;
                }
                None => first.extend_from_slice(&buf[..n]),
            }
        }
        crate::loadstats::bump_at(crate::loadstats::Kind::LogFirstLineBytes, place, read);
        if parts::first_seq_of(&first).is_some_and(|n| n != from.first_seq) {
            same_open = false;
        }
        f.seek(SeekFrom::Start(from.len)).ok()?;
        let mut b = Vec::new();
        f.read_to_end(&mut b).ok()?;
        Some(b)
    })();
    AfterRead {
        head,
        bytes,
        same_open,
    }
}

/// The check of the bytes after a cached head: the new events and the head they bring the cache to,
/// the byte length of the open file with any torn last line, or not extending.
pub(crate) fn check_after_sized(
    p: &Project,
    place: Place,
    from: &CachedHead,
    key: &str,
    read: AfterRead,
) -> R<Option<(TailRead, u64)>> {
    let (Some((hcount, hlast)), Some(bytes)) = (read.head, read.bytes) else {
        return Ok(None);
    };
    if !read.same_open {
        return Ok(None);
    }
    let valid = bytes
        .iter()
        .rposition(|b| *b == b'\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let text = String::from_utf8_lossy(&bytes[..valid]);
    let lines: Vec<&str> = text.lines().collect();
    let slots = parse_lines(&lines, Some(key));
    let want_name = place.seal_name(p);
    let mut prev = from.last_hash.clone();
    let mut events = Vec::with_capacity(slots.len());
    for (i, slot) in slots.into_iter().enumerate() {
        let Some((m, self_ok)) = slot else {
            if i == 0 {
                return Ok(None);
            }
            return Err(damaged(
                place,
                &strings::t(
                    "events.tail.changed",
                    &[("seq", &(from.count + i as u64 + 1).to_string())],
                ),
            ));
        };
        let seq = from.count + i as u64 + 1;
        let prev_ok = m.get("prev").and_then(|v| v.as_str()) == Some(prev.as_str());
        if i == 0 && !prev_ok {
            return Ok(None);
        }
        let seq_ok = m.get("seq").and_then(|v| v.as_u64()) == Some(seq);
        let named = m.get(head::PLACE_KEY).and_then(|v| v.as_str());
        if !(self_ok && seq_ok && prev_ok && named == want_name.as_deref()) {
            return Err(damaged(
                place,
                &strings::t("events.tail.changed", &[("seq", &seq.to_string())]),
            ));
        }
        prev = m
            .get("h")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        events.push(Value::Object(m));
    }
    crate::loadstats::bump_at(
        crate::loadstats::Kind::LogEventsAfterHead,
        place,
        events.len() as u64,
    );
    let count = from.count + events.len() as u64;
    // The head file may lag the log (a process killed between the line write and the head write): the
    // base path accepts it when it names an event of the log, and so does this one. A head ahead of the
    // log, or naming another hash, does not extend.
    let named = if hcount > count {
        None
    } else if hcount == count {
        Some(prev.clone())
    } else if hcount > from.count {
        events[(hcount - from.count) as usize - 1]["h"]
            .as_str()
            .map(str::to_string)
    } else if hcount == from.count {
        Some(from.last_hash.clone())
    } else {
        open_event_hash(p, place, from.first_seq, hcount)
    };
    if named.as_deref() != Some(hlast.as_str()) {
        return Ok(None);
    }
    let file_len = from.len + bytes.len() as u64;
    Ok(Some((
        TailRead {
            events,
            head: CachedHead {
                count,
                len: from.len + valid as u64,
                last_hash: prev,
                first_seq: from.first_seq,
            },
        },
        file_len,
    )))
}

/// The hash of the event with sequence `seq` read from the open part, which begins at `first_seq`, or none
/// when the event lies in a closed part or is not there. It takes no lock: its caller holds one.
fn open_event_hash(p: &Project, place: Place, first_seq: u64, seq: u64) -> Option<String> {
    use std::io::{BufRead, BufReader};
    if seq == 0 || seq < first_seq {
        return None;
    }
    let file = fs::File::open(place.log_path(p)).ok()?;
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    let mut read = 0u64;
    let mut found = None;
    for _ in first_seq..=seq {
        line.clear();
        let got = reader.read_line(&mut line).ok()?;
        read += got as u64;
        if got == 0 {
            break;
        }
    }
    if !line.is_empty() {
        crate::loadstats::hold_parsed(1);
        found = serde_json::from_str::<Value>(&line)
            .ok()
            .filter(|v| v["seq"].as_u64() == Some(seq))
            .and_then(|v| v["h"].as_str().map(str::to_string));
    }
    crate::loadstats::bump_at(crate::loadstats::Kind::LogBytesBeforeCached, place, read);
    found
}

fn check_after(
    p: &Project,
    place: Place,
    from: &CachedHead,
    key: &str,
    read: AfterRead,
) -> R<Tail> {
    Ok(match check_after_sized(p, place, from, key, read)? {
        Some((t, _)) => Tail::Extends(t),
        None => Tail::NotExtending,
    })
}

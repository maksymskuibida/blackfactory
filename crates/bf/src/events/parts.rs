//! The closed parts of a log (C-48, C-57, D-237): a sealed file `parts/<nnnnnn>.jsonl` beside the open
//! log, named by its part number, holding the whole events from the start of the open log to the last
//! event checked whole when it was closed. The `log.rotated` event that names a part carries its
//! number, SHA-256, length, first and last sequence and last event hash. The path of a part is built
//! from its number, never from a name in an event, and a part no `log.rotated` event names is not part
//! of the history.

use super::{Place, Project};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// What a `log.rotated` event says of the part it closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rotated {
    pub part: u64,
    pub first: u64,
    pub last: u64,
    pub sha256: String,
    pub length: u64,
    pub last_hash: String,
}

/// The folder of the closed parts of a place's log.
pub(crate) fn dir(p: &Project, place: Place) -> PathBuf {
    place
        .log_path(p)
        .parent()
        .map(|d| d.join("parts"))
        .unwrap_or_else(|| PathBuf::from("parts"))
}

/// The file name of closed part number `n`.
pub(crate) fn file_name(n: u64) -> String {
    format!("{n:06}.jsonl")
}

/// The path of closed part number `n`.
pub(crate) fn path_of(p: &Project, place: Place, n: u64) -> PathBuf {
    dir(p, place).join(file_name(n))
}

/// The part a `log.rotated` event describes, none for any other event or a malformed one.
pub(crate) fn rotated_of(ev: &Value) -> Option<Rotated> {
    if ev.get("kind")?.as_str()? != "log.rotated" {
        return None;
    }
    Some(Rotated {
        part: ev.get("part")?.as_u64()?,
        first: ev.get("first_seq")?.as_u64()?,
        last: ev.get("last_seq")?.as_u64()?,
        sha256: ev.get("sha256")?.as_str()?.to_string(),
        length: ev.get("length")?.as_u64()?,
        last_hash: ev.get("last_hash")?.as_str()?.to_string(),
    })
}

fn rotated_of_line(line: &str) -> Option<Rotated> {
    serde_json::from_str::<Value>(line)
        .ok()
        .as_ref()
        .and_then(rotated_of)
}

/// The sequence of the first event of a byte string of lines.
pub(crate) fn first_seq_of(bytes: &[u8]) -> Option<u64> {
    let line = bytes.split(|b| *b == b'\n').next()?;
    serde_json::from_slice::<Value>(line)
        .ok()?
        .get("seq")?
        .as_u64()
}

/// The closed parts the `log.rotated` events of the open log name (and, walking back, the first event
/// of each part names the one before it), each with its bytes when the file could be read. The read
/// counts as bytes read from closed parts (C-47).
pub(crate) struct Closed {
    /// In order of part number.
    pub parts: Vec<(Rotated, Option<Vec<u8>>)>,
    /// A part below the top one whose first event does not name the part before it.
    pub unnamed: Option<u64>,
}

/// Read the closed parts named from the bytes of the open log.
pub(crate) fn read_closed(p: &Project, place: Place, open: &[u8]) -> Closed {
    let mut named: BTreeMap<u64, Rotated> = BTreeMap::new();
    for line in String::from_utf8_lossy(open).lines() {
        if line.contains("log.rotated") {
            if let Some(r) = rotated_of_line(line) {
                named.entry(r.part).or_insert(r);
            }
        }
    }
    let mut bytes: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
    let mut unnamed = None;
    let mut total = 0u64;
    let Some(top) = named.keys().next_back().copied() else {
        return Closed {
            parts: Vec::new(),
            unnamed,
        };
    };
    let mut n = top;
    while n >= 1 {
        if let Ok(b) = fs::read(path_of(p, place, n)) {
            total += b.len() as u64;
            if n > 1 && !named.contains_key(&(n - 1)) {
                let first = String::from_utf8_lossy(&b)
                    .lines()
                    .next()
                    .and_then(rotated_of_line);
                match first {
                    Some(r) if r.part == n - 1 => {
                        named.insert(n - 1, r);
                    }
                    _ => {
                        unnamed = Some(n - 1);
                    }
                }
            }
            bytes.insert(n, b);
        }
        if n == 1 || !named.contains_key(&(n - 1)) {
            break;
        }
        n -= 1;
    }
    crate::loadstats::bump_at(crate::loadstats::Kind::LogBytesClosed, place, total);
    let parts = named
        .into_iter()
        .map(|(n, r)| {
            let b = bytes.remove(&n);
            (r, b)
        })
        .collect();
    Closed { parts, unnamed }
}

impl Closed {
    /// All the parts' bytes one after the other.
    pub(crate) fn bytes(&self) -> Vec<u8> {
        let mut v = Vec::new();
        for (_, b) in &self.parts {
            if let Some(b) = b {
                v.extend_from_slice(b);
            }
        }
        v
    }

    /// How many bytes at the start of the open log hold events a part already holds: a cut rotation
    /// leaves the open log whole, and a reader skips what a `log.rotated` event names as closed.
    pub(crate) fn skip_in_open(&self, open: &[u8]) -> usize {
        let Some(last) = self.parts.iter().map(|(r, _)| r.last).max() else {
            return 0;
        };
        let Some(first) = first_seq_of(open) else {
            return 0;
        };
        if first > last {
            return 0;
        }
        let mut skip = 0usize;
        let mut lines = (last - first + 1) as usize;
        for (i, b) in open.iter().enumerate() {
            if *b == b'\n' {
                lines -= 1;
                skip = i + 1;
                if lines == 0 {
                    break;
                }
            }
        }
        skip
    }

    /// The first thing wrong with the parts, as a message: a part a `log.rotated` event names that is
    /// missing, that holds fewer events than its range, or whose length, hash or last event hash is not
    /// the one the event carries.
    pub(crate) fn check(&self) -> Option<String> {
        let args = |r: &Rotated| [("first", r.first.to_string()), ("last", r.last.to_string())];
        let say = |key: &str, r: &Rotated| {
            let a = args(r);
            crate::strings::t(key, &[(a[0].0, &a[0].1), (a[1].0, &a[1].1)])
        };
        for (r, bytes) in &self.parts {
            let Some(bytes) = bytes else {
                return Some(say("events.whole.part_missing", r));
            };
            let lines = bytes.iter().filter(|b| **b == b'\n').count() as u64;
            if lines != r.last - r.first + 1 {
                return Some(say("events.whole.part_cut", r));
            }
            let last_line = bytes
                .strip_suffix(b"\n")
                .and_then(|b| b.rsplit(|c| *c == b'\n').next());
            let last_h = last_line
                .and_then(|l| serde_json::from_slice::<Value>(l).ok())
                .and_then(|v| v.get("h").and_then(|h| h.as_str()).map(str::to_string));
            if bytes.len() as u64 != r.length
                || crate::util::sha256_hex(bytes) != r.sha256
                || last_h.as_deref() != Some(r.last_hash.as_str())
            {
                return Some(say("events.whole.part_changed", r));
            }
        }
        self.unnamed.map(|n| {
            crate::strings::t(
                "events.whole.part_missing",
                &[("first", &n.to_string()), ("last", &n.to_string())],
            )
        })
    }
}

/// The event with sequence `seq` in a closed part, none when no part holds it. The parts are those the
/// `log.rotated` events name: the open part's first line names the latest, and the first line of each part
/// names the one before it (a file in `parts/` that no event names is not part of the history). A part is
/// read whole, counted as bytes of closed parts (C-47), and used only when its length and SHA-256 are the
/// ones its event carries; every `log.rotated` line followed and the event returned must be sealed with
/// the key. Any line or part that does not check gives none.
pub(crate) fn event_in_parts(
    p: &Project,
    place: Place,
    seq: u64,
    key: &str,
    open_first: &str,
) -> Option<Value> {
    let sealed = |line: &str| -> Option<Rotated> {
        let v: Value = serde_json::from_str(line.trim_end()).ok()?;
        let at = v.get("seq")?.as_u64()?;
        super::sealed_line(p, place, key, line, at)?;
        rotated_of(&v)
    };
    let mut cur = sealed(open_first)?;
    loop {
        let bytes = fs::read(path_of(p, place, cur.part)).ok()?;
        crate::loadstats::bump_at(
            crate::loadstats::Kind::LogBytesClosed,
            place,
            bytes.len() as u64,
        );
        if bytes.len() as u64 != cur.length || crate::util::sha256_hex(&bytes) != cur.sha256 {
            return None;
        }
        let text = std::str::from_utf8(&bytes).ok()?;
        if cur.first <= seq && seq <= cur.last {
            let line = text.lines().nth((seq - cur.first) as usize)?;
            return super::sealed_line(p, place, key, line, seq);
        }
        if seq > cur.last || cur.part <= 1 {
            return None;
        }
        let before = sealed(text.lines().next()?)?;
        if before.part != cur.part - 1 {
            return None;
        }
        cur = before;
    }
}

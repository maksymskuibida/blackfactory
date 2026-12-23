//! The append-only run log and the state replayed from it.
//!
//! One JSON object per line in `factory/log/events.jsonl`. Every event carries a
//! sequence number, the hash of the previous event, and its own hash, so any
//! edit or deletion of a past line breaks the chain and is reported.
//! State is never stored: it is always replayed from the log. The one replay remembered, of the
//! workspace log, is used only while the log still begins with the very bytes it was made from (`memo`).

mod before_the_key;
pub(crate) mod copies;
pub mod head;
pub mod hooklog;
pub mod kinds;
mod memo;
pub(crate) mod parts;
pub mod rebuild;
pub mod rulefile;
pub(crate) mod sidecar;
pub mod takein;
pub mod told;
pub mod workspace;

pub use head::{
    create_head, ensure_head, read_head, read_head_at, read_note, update_head, write_head,
    write_head_at, write_note, write_note_accepted, Head, Place, RepoHead,
};
pub use workspace::{replay_workspace, workspace_count, WorkspaceState};

pub(crate) use crate::decisions::decision_turn_ok;
pub use crate::decisions::{Decide, Words};

use crate::lock::raw;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use crate::util;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::io::Write;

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

/// The keyed hash of one event: HMAC-SHA256 with the project's key over the previous hash and the
/// event's own fields. Without the key (it lives outside the project) no line can be made to verify.
pub fn event_hash(key: &str, prev: &str, ev: &Map<String, Value>) -> String {
    let mut m = ev.clone();
    event_hash_of(&util::HmacKey::new(key.as_bytes()), prev, &mut m)
}

/// The same for an event the caller owns: its `h` is taken out for the hash and put back, so the event
/// is not copied.
fn event_hash_of(key: &util::HmacKey, prev: &str, m: &mut Map<String, Value>) -> String {
    let h = m.remove("h");
    let body = serde_json::to_string(&*m).unwrap_or_default();
    if let Some(h) = h {
        m.insert("h".into(), h);
    }
    let mut msg = String::with_capacity(prev.len() + 1 + body.len());
    msg.push_str(prev);
    msg.push('\n');
    msg.push_str(&body);
    key.hex(msg.as_bytes())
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
fn load_log_unlocked(p: &Project, place: Place) -> R<Log> {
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

/// The log of a place remembered for the length of one process (not between commands). Every load
/// that finds the file as it was when the remembered copy was read, with the same head and key, is
/// given that copy; any other load reads and checks the file whole, so a check that runs on a read
/// today still runs on it. The stamp trusts the modified time, the change time and the inode: a rewrite of the
/// same length that keeps all three would be served from the copy, and no command of the engine rewrites a log. A test build counts the loads and the reads that really took place.
pub(crate) mod remembered {
    use super::{Log, Place, Project};
    #[cfg(feature = "test_seam")]
    use std::cell::Cell;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::fs;
    use std::io::{Read, Seek, SeekFrom};
    use std::path::PathBuf;
    use std::time::SystemTime;

    /// How many logs one process keeps (the log of the intent in hand and the workspace log, with room
    /// for a command that looks at a few intents).
    const KEEP: usize = 6;
    /// The last bytes of the file that are part of the stamp.
    const TAIL: u64 = 512;

    /// What the files looked like when a log was read.
    /// It holds the key, so it cannot be printed.
    #[derive(Clone, PartialEq, Eq)]
    pub(crate) struct Stamp {
        path: PathBuf,
        pub(super) len: u64,
        modified: Option<SystemTime>,
        inode: u64,
        changed: (i64, i64),
        tail: Vec<u8>,
        head: Option<String>,
        key: Option<String>,
        seal: Option<String>,
    }

    thread_local! {
        static KEPT: RefCell<HashMap<PathBuf, (Stamp, Log)>> = RefCell::new(HashMap::new());
        #[cfg(feature = "test_seam")]
        static LOADS: Cell<u64> = const { Cell::new(0) };
        #[cfg(feature = "test_seam")]
        static READS: Cell<u64> = const { Cell::new(0) };
    }

    /// The stamp of the place now, or none when the log cannot be stamped (no file, no key).
    pub(super) fn stamp(p: &Project, place: Place) -> Option<Stamp> {
        let path = place.log_path(p);
        let mut f = fs::File::open(&path).ok()?;
        let m = f.metadata().ok()?;
        let len = m.len();
        let mut tail = Vec::new();
        f.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
        f.take(TAIL).read_to_end(&mut tail).ok()?;
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(&m);
        #[cfg(not(unix))]
        let inode = 0;
        // The time of the last change of the file's own record: it moves even when a rewrite puts the
        // modified time back.
        #[cfg(unix)]
        let changed = (
            std::os::unix::fs::MetadataExt::ctime(&m),
            std::os::unix::fs::MetadataExt::ctime_nsec(&m),
        );
        #[cfg(not(unix))]
        let changed = (0, 0);
        Some(Stamp {
            path,
            len,
            modified: m.modified().ok(),
            inode,
            changed,
            tail,
            head: fs::read_to_string(place.head_path(p)).ok(),
            key: p.read_key(),
            seal: place.seal_name(p),
        })
    }

    impl Stamp {
        /// The count and last hash of the head file as this stamp read it.
        pub(super) fn head_mark(&self) -> Option<(u64, String)> {
            super::head::mark_of(self.head.as_deref()?)
        }
    }

    /// Whether this process remembers the log of this stamp.
    pub(super) fn holds(s: &Stamp) -> bool {
        KEPT.with(|k| k.borrow().get(&s.path).is_some_and(|(old, _)| old == s))
    }

    /// Keep the log an append of this process just wrote, under the append's lock: the stamp is of
    /// the files as the append left them.
    pub(super) fn keep_written(p: &Project, place: Place, log: &Log) {
        if let Some(s) = stamp(p, place) {
            if s.len == log.file_len as u64
                && s.head_mark().as_ref() == Some(&(log.events.len() as u64, log.last_hash.clone()))
            {
                put(s, log);
            }
        }
    }

    pub(super) fn get(s: &Stamp) -> Option<Log> {
        KEPT.with(|k| {
            k.borrow()
                .get(&s.path)
                .filter(|(old, _)| old == s)
                .map(|(_, log)| log.clone())
        })
    }

    pub(super) fn note_load() {
        #[cfg(feature = "test_seam")]
        LOADS.with(|c| c.set(c.get() + 1));
    }

    pub(super) fn note_read() {
        #[cfg(feature = "test_seam")]
        READS.with(|c| c.set(c.get() + 1));
    }

    pub(super) fn put(s: Stamp, log: &Log) {
        KEPT.with(|k| {
            let mut k = k.borrow_mut();
            if k.len() >= KEEP && !k.contains_key(&s.path) {
                k.clear();
            }
            k.insert(s.path.clone(), (s, log.clone()));
        });
    }

    /// How many log loads were asked for and how many of them really read and checked a file, in
    /// this process. A test build writes them out (see `cli::seam_stats`).
    #[cfg(feature = "test_seam")]
    pub fn counts() -> (u64, u64) {
        (LOADS.with(Cell::get), READS.with(Cell::get))
    }
}

/// The appends of a process that is about to end. The stop hook ends its process while `bf next` may
/// still run on a thread of it; before it does, it closes the appends here: one that is writing finishes,
/// and one that comes after waits until the process ends, so a log line is never cut by the end.
pub mod ending {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::time::{Duration, Instant};

    /// The writes of one process: how many are under way and whether new ones may start.
    #[derive(Default)]
    pub struct Gate {
        writing: AtomicUsize,
        closed: AtomicBool,
    }

    /// Held while an append writes.
    pub struct Writing<'a>(&'a Gate);

    impl Drop for Writing<'_> {
        fn drop(&mut self) {
            self.0.writing.fetch_sub(1, SeqCst);
        }
    }

    impl Gate {
        pub const fn new() -> Gate {
            Gate {
                writing: AtomicUsize::new(0),
                closed: AtomicBool::new(false),
            }
        }

        /// Start a write, or, once the gate is closed, wait for the end of the process (`limit` at most,
        /// then refuse: a gate closed in a process that did not end must not hang it).
        pub fn enter(&self, limit: Duration) -> Option<Writing<'_>> {
            // Counted first, then the gate looked at: a close that saw no write under way is seen here.
            self.writing.fetch_add(1, SeqCst);
            if !self.closed.load(SeqCst) {
                return Some(Writing(self));
            }
            self.writing.fetch_sub(1, SeqCst);
            let start = Instant::now();
            while start.elapsed() < limit {
                std::thread::sleep(Duration::from_millis(50));
            }
            None
        }
    }

    static GATE: Gate = Gate::new();

    /// How long a write that comes after the close waits for the end of the process before it is refused.
    const AFTER_CLOSE: Duration = Duration::from_secs(60);

    pub(crate) fn enter() -> super::R<Writing<'static>> {
        GATE.enter(AFTER_CLOSE)
            .ok_or_else(|| crate::refusal::from_key("events.ending.closed", &[]))
    }
}

/// A test build's look at the locks while a log is being checked: a test sets a probe, and every check
/// of a log (a whole one or the lines after a memo) calls it first, on the thread that checks.
#[cfg(feature = "test_seam")]
pub mod probe {
    use super::{Place, Project};
    use std::sync::Mutex;

    type Probe = Box<dyn Fn(&Project, Place) + Send + Sync>;
    static PROBE: Mutex<Option<Probe>> = Mutex::new(None);

    /// Set the probe (or none).
    pub fn set(f: Option<Probe>) {
        *PROBE.lock().unwrap_or_else(|e| e.into_inner()) = f;
    }

    pub(crate) fn checking(p: &Project, place: Place) {
        if let Some(f) = PROBE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            f(p, place);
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

/// The lines of a log on the disk that cannot be read, an unfinished last one included: sealing the log anew leaves
/// them out.
fn damaged_lines(p: &Project, place: Place) -> R<Vec<String>> {
    let (text, _) = whole_text(p, place)?;
    let text = String::from_utf8_lossy(&text);
    let is_bad =
        |l: &&str| !l.trim().is_empty() && serde_json::from_str::<Map<String, Value>>(l).is_err();
    let mut out: Vec<String> = text.lines().filter(is_bad).map(str::to_string).collect();
    let tail = text.rsplit('\n').next().unwrap_or("");
    if !tail.trim().is_empty() && !out.iter().any(|l| l == tail) {
        out.push(tail.to_string());
    }
    Ok(out)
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
    probe::checking(p, place);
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
                // refused; a line with no name verifies only in the flat place (TH-9).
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
        let (n, lines) = (unread.len().to_string(), rebuild::ranges(&unread));
        let of = [("n", n.as_str()), ("lines", lines.as_str())];
        *why = format!("{why}; {}", strings::t("rebuild.unread_lines", &of));
    }
    // Compare with the head kept outside the project.
    let mut head_error = None;
    match head {
        Some((count, last_hash)) => {
            if (events.len() as u64) < count {
                head_error = Some(strings::t(
                    "sweep_core.events.load_log_unlocked.4",
                    &[
                        ("len", &events.len().to_string()),
                        ("count", &count.to_string()),
                    ],
                ));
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
struct AfterRead {
    head: Option<(u64, String)>,
    bytes: Option<Vec<u8>>,
    /// The open part begins at the sequence the cache knew.
    same_open: bool,
}

fn read_after_unlocked(p: &Project, place: Place, from: &CachedHead) -> AfterRead {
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
fn check_after_sized(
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

/// The cold path (C-48): the closed parts in order, then the open part, every link and HMAC, every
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

/// The steps that must take the whole check, `load_whole`, whatever a cache holds (D-229): each calls it
/// and reads its receipts from their files.
pub const WHOLE_CHECK_STEPS: &[&str] = &[
    "bf log --verify",
    "bf doctor",
    "bf gate approve",
    "bf log rotate",
];

/// Whether the words of a command (its positional words, with `--verify` for the log check) begin with
/// the words of one of the steps of `WHOLE_CHECK_STEPS` (the entry's words after the program name): a
/// word the command ignores after them (`bf doctor x`) leaves it the step.
pub fn is_whole_check_step(words: &[&str]) -> bool {
    WHOLE_CHECK_STEPS.iter().any(|step| {
        let own: Vec<&str> = step.split(' ').skip(1).collect();
        words.len() >= own.len() && words[..own.len()] == own[..]
    })
}

/// The whole check of the workspace log, taken by the signed steps until the context's cold form does
/// it for them (U-240): one `load_whole`, refused with the texts of `require_chain` when the log's chain
/// or its head does not hold.
pub fn require_whole_workspace(p: &Project) -> R<()> {
    refuse_damaged(Place::Workspace, &load_whole(p, Place::Workspace)?)
}

/// One slot for each line that is not blank: the object the line holds and whether its hash is the one
/// its own `prev` gives (checked on several threads for a long log), or none for a line that is no object.
fn parse_lines(lines: &[&str], key: Option<&str>) -> Vec<Option<(Map<String, Value>, bool)>> {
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

/// The kind of the first line of an intent's log (the one flow).
pub const INTENT_BEGUN: &str = "intent.begun";

/// In `head.accept`: the last seal of the log that the human replaced with the one that stood there, and the newest
/// commit of the remote's state branch whose lines were here then, or a list with those of all branches that were asked.
/// The history up to them is no witness any more.
pub const REPLACED: &str = "replaced";
pub const REPLACED_AT: &str = "replaced_at";

/// The commits that the line of a taking names, one or a list. Anything that is no whole id of a commit is left out: on a
/// machine without the key nobody vouches for the line, and what it holds goes to git.
pub(crate) fn commits_named(line: &Value) -> Vec<String> {
    let all = match &line[REPLACED_AT] {
        Value::Array(all) => all.iter().collect(),
        one => vec![one],
    };
    let is_id = |s: &&str| {
        matches!(s.len(), 40 | 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    };
    let texts = all.into_iter().filter_map(Value::as_str);
    texts.filter(is_id).map(str::to_string).collect()
}

/// In `head.accept`: the message whose words took the log, by its name in the spool, in the line of each log that was
/// taken and in the one that rests on the words. That one says nothing of what it replaced: the others do.
pub const TAKING: &str = "taking";
/// In `head.accept`: the text of each line that could not be read. It is in the log nowhere else.
pub const DAMAGED: &str = "damaged";
/// In `rulefile.accepted`: the human took a log in which this machine's key had not sealed this text.
pub const TAKEN: &str = "taken";

/// An entry of the hook table was set: the whole entry, as the table holds it, in `entry`. Workspace log. When it was
/// set on the human's word, `word` holds `quote`, `message`, `log` and `turn`.
/// Numbers: `word.turn`, the message in the log that `word.log` names.
pub const HOOK_ADDED: &str = "hook.added";
/// An entry was taken out or ended: the whole entry in `entry`, its `id` and `why`. Workspace log. With
/// `word`, as above.
/// Numbers: `word.turn`, the message in the log that `word.log` names.
pub const HOOK_REMOVED: &str = "hook.removed";
/// The lead named one more session that sets rules, and took one off again. Workspace log.
pub const SETTER_ADDED: &str = "hook.setter.added";
pub const SETTER_DROPPED: &str = "hook.setter.dropped";
/// A duty was set, dropped, and shown with a record or a piece of evidence. The intent's log.
pub const DUTY_ADDED: &str = "duty.added";
pub const DUTY_DROPPED: &str = "duty.dropped";
pub const DUTY_PROVED: &str = "duty.proved";
/// A job was handed back with `bf job handback`: the lines on its duties as they were written. The intent's log.
pub const HANDED_BACK: &str = "job.handback";
/// A check that ran on a remote machine, as Claude recorded it. The intent's log.
pub const REMOTE_CHECK: &str = "check.remote";

/// The one list of the lines of the lead's tools, and of the state folder, a joined log and the rule files. The
/// replay reads past them: they decide nothing, use no message and count as no work of the factory. Of the
/// lead's tools, a line that sets or takes off a rule on the human's word names the message in `word.turn`, in the
/// log that `word.log` names. That is its only number of a line, and neither field may stand at the top of the line:
/// the replay would count the message as used. What the other kinds name is said at each below.
pub const LEAD_KINDS: &[&str] = &[
    HOOK_ADDED,
    HOOK_REMOVED,
    SETTER_ADDED,
    SETTER_DROPPED,
    DUTY_ADDED,
    DUTY_DROPPED,
    DUTY_PROVED,
    HANDED_BACK,
    REMOTE_CHECK,
    STATE_CARRIED,
    LOG_JOINED,
    WAITING_TAKEN,
    STATE_BRANCH,
    LINE_TAKEN_OUT,
    RULEFILE_ACCEPTED,
    RULEFILE_PROPOSED,
    RULEFILE_ASKED,
    RULEFILE_JUDGED,
    RULEFILE_CLOSED,
];

// The sealed lines of the state folder, of a joined log and of the rule files. All but `log.joined` go to the workspace
// log.
// A field that holds the number (`seq`) of a line says so here, because a sync that joins two logs moves those
// numbers.
// None of these lines may carry a field named `turn` or `batch`: the replay reads those as the use of a message.

/// It stands where a taking took a line out that had no good seal, so that the others keep their numbers. It says nothing.
/// No numbers.
pub const LINE_TAKEN_OUT: &str = "log.taken_out";
/// The state folder of a machine from before these lines was carried over, once. `hooks`: how many entries.
/// No numbers.
pub const STATE_CARRIED: &str = "state.carried";
/// A sync joined two sides that both hold a message of the human. It stands in the joined log itself, the log of an
/// intent. `sessions`: the sessions of both sides.
/// Numbers: `first` and `last`, the moved lines in the same log.
pub const LOG_JOINED: &str = "log.joined";
/// A sync took in a waiting branch. `branch`: its name. `commit`: the whole hash of the commit it stood at. Workspace
/// log. No number of a line.
pub const WAITING_TAKEN: &str = "waiting.taken";
/// The branch that carries the factory's state, in `branch`, as the sync of a machine with the key found it. The first
/// sync writes it, and the next one after the branch changed. The newest line holds. Workspace log. No number of a line.
pub const STATE_BRANCH: &str = "state.branch";
/// A text of a rule file that is in force. `path`: from the top of the factory's repository. `text`: the whole
/// text, absent when the accepted change deleted the file. `sha256`: the hash of the text, absent with it.
/// `from`: where it comes from, one word: `first` (first sight), `engine` (a text this engine ships), `verdict`
/// or `human`.
/// `message_log`: the log that holds the human's message the text rests on (`space/intent`, or `workspace`), and
/// `message_at`, when it was recorded, with `from` = `verdict` or `human`. `session`: who recorded that word, with
/// `from` = `human`. `changed`: true where a first sight came only at the end of a turn that had changed the file. `link`: where the file led, when it was accepted as a link to another file. `sight`: one name for all lines of a first sight, which has a line without a text for a rule
/// folder and for a file that is not there.
/// Numbers: `message`, that message in the log that `message_log` names, and `judged`, the line `rulefile.judged`
/// in the same log, with `from` = `verdict` only.
///
/// A text that starts with a NUL byte stands for something that is no text: `raw:` and the hash of a file that is no
/// text or too large, or `link:` and where a link leads that leads to no file.
pub const RULEFILE_ACCEPTED: &str = "rulefile.accepted";
/// A change that no verdict covers, kept before the accepted text goes back. `id`: `RP-1` and on. `path`.
/// `old` and `new`: both texts, absent where there is no file. `old_sha256`, `new_sha256`. `session`. `why`: the
/// judge's sentence, when there is one. `left_sha256`: the text that stayed in the file, where that is not `old`.
/// No numbers; the `id` is counted by the engine.
pub const RULEFILE_PROPOSED: &str = "rulefile.proposed";
/// The judge is asked about changes of rule files. `who`: who asked. `pairs`: for each file `path`, `old_sha256`,
/// `new_sha256` and, for a proposal, its `proposal` id. `quote`. `token_hash`: the hash of the one-use token.
/// `message_log`: the log that holds the quoted message (`space/intent`, or `workspace`).
/// `message_at`: when the message was recorded.
/// Numbers: `message`, the quoted message in the log that `message_log` names.
pub const RULEFILE_ASKED: &str = "rulefile.asked";
/// The judge's answer, or a refused try. `who`: who answered. `answers`: for each file `path`, `old_sha256`,
/// `new_sha256`, `asked` (true or false), `why` and, for a proposal, its `proposal` id. `refused`: why a try was
/// refused, and then no `answers`.
/// Numbers: `ask`, the line `rulefile.asked` in the same log.
pub const RULEFILE_JUDGED: &str = "rulefile.judged";
/// A word of the human closed entries about rule files. They show in every intent, so the line that closes them
/// lies in the workspace log. `ids`: the entries. `word_log`: the log of the word (`space/intent`).
/// `message_log` and `message_at`: the log of the human's message and when it was recorded.
/// Numbers: `word`, the line `word.recorded` in the log that `word_log` names, and `message`, the human's message in
/// the log that `message_log` names. An id `RP-1` in `ids` follows its
/// proposal when a sync gives that a new one.
pub const RULEFILE_CLOSED: &str = "rulefile.closed";

/// The field of a line that a sync moved: the seal it had first. No number.
pub const FIRST_SEAL: &str = "first_h";
/// The field of a line that a sync moved: the lines from elsewhere that were put before it, as a list of ranges
/// `{"from", "to"}`, both ends included. Numbers: both, in the log the line lies in.
pub const PUT_BEFORE: &str = "put_before";
/// The field of `verify.started` and of `verdict.asked` that holds the SHA-256 of the act's token. No number.
pub const TOKEN_HASH: &str = "token_hash";
/// The field of `intent.archived` that holds how many lines the intent's log had then: the tokens given out up to
/// there are over. The number of a line, in the log of the intent that the line names.
pub const INTENT_LINES: &str = "intent_lines";

/// Every event kind this version adds to the list (C-4): spaces, intents, sessions, rules, the
/// changes of a space's files, code knowledge, costs and fix designs. A kind of today is not here.
pub const NEW_KINDS: &[&str] = &[
    "space.created",
    "space.archived",
    // What the commands of an old run said about it (`bf oldrun`).
    "oldrun.started",
    "oldrun.done",
    "oldrun.aside",
    "space.unarchived",
    "space.edit.listed",
    "space.edit.accepted",
    "space.edit.dropped",
    "space.edit.put_back",
    "intent.created",
    "intent.archived",
    "intent.unarchived",
    "session.switched",
    "intent.current.set",
    "message.used",
    "rule.proposed",
    "rule.accepted",
    "rule.declined",
    "rule.retired",
    "knowledge.asked",
    "knowledge.refreshed",
    "knowledge.put",
    "repo.synced",
    "repo.sync.stopped",
    "repo.sync.allowed",
    "cost.recorded",
    "fix.designed",
    "policy.listed",
    "policy.accepted",
    "checks.inherited",
    "link.checked",
    "cleanup.added",
    "cleanup.removed",
    "cleanup.stays",
    "policy.noticed",
    HOOK_ADDED,
    HOOK_REMOVED,
    SETTER_ADDED,
    SETTER_DROPPED,
    DUTY_ADDED,
    DUTY_DROPPED,
    DUTY_PROVED,
    HANDED_BACK,
    REMOTE_CHECK,
    // The human took the workspace log as it stands, in a session that works on no intent.
    "head.accept",
    STATE_CARRIED,
    LOG_JOINED,
    WAITING_TAKEN,
    STATE_BRANCH,
    LINE_TAKEN_OUT,
    RULEFILE_ACCEPTED,
    RULEFILE_PROPOSED,
    RULEFILE_ASKED,
    RULEFILE_JUDGED,
    RULEFILE_CLOSED,
];

/// Where an event is appended: to the log of an intent, or to the workspace log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Intent { space: String, intent: String },
    Workspace,
}

/// One event to append: its kind and its fields.
#[derive(Clone, Debug)]
pub struct Event {
    pub kind: String,
    pub data: Value,
}

impl Event {
    pub fn new(kind: &str, data: Value) -> Event {
        Event {
            kind: kind.to_string(),
            data,
        }
    }
}

/// Append an event to a scope: to the log of an intent or to the workspace log, chained and sealed
/// with the workspace's key. Only a kind of the list of this version is taken here.
pub fn append_to(p: &Project, scope: &Scope, event: Event) -> R<Value> {
    let mut out = append_many_to(p, scope, vec![event])?;
    Ok(out.remove(0))
}

/// Append several events to one scope in one write (one load of the log, one lock). Only kinds of the list of this version are taken.
pub fn append_many_to(p: &Project, scope: &Scope, events: Vec<Event>) -> R<Vec<Value>> {
    for event in &events {
        if !NEW_KINDS.contains(&event.kind.as_str()) {
            return Err(crate::refusal::from_key(
                "events.append_to.unknown_kind",
                &[("kind", &event.kind)],
            ));
        }
    }
    let items: Vec<(String, Value)> = events.into_iter().map(|e| (e.kind, e.data)).collect();
    match scope {
        Scope::Workspace => append_many_at(p, Place::Workspace, items),
        Scope::Intent { space, intent } => {
            let q = p.clone().with_intent(space, intent)?;
            append_many_at(&q, Place::Intent, items)
        }
    }
}

/// Append one event. Takes a file lock so two processes never share a sequence number.
/// Returns the stored event.
pub fn append(p: &Project, kind: &str, data: Value) -> R<Value> {
    let mut out = append_many(p, vec![(kind.to_string(), data)])?;
    Ok(out.remove(0))
}

/// Append several events in one write to the log of the intent in hand, so a process cut off leaves
/// none of them or all of them (R-34).
pub fn append_many(p: &Project, items: Vec<(String, Value)>) -> R<Vec<Value>> {
    append_many_at(p, Place::Intent, items)
}

/// The recheck of a decision's message under the log's lock, just before the decision's event is
/// written: a decision of the log judged the message free before it took the lock, and a `message.used`
/// mark of a registry decision (a creation, a switch) may have been written since, which would leave
/// the event ignored on replay while the command prints it done (D-50, D-52, K-11 finding r4.2). The events
/// of the registry's own decisions name their log and are exempt: their mark and their event are one
/// step under the lock they hold.
fn refuse_used_message(log: &Log, items: &[(String, Value)]) -> R<()> {
    let mut replayed: Option<State> = None;
    for (kind, data) in items {
        if !crate::decisions::judges_turn(kind) || data.get("log").is_some() {
            continue;
        }
        let Some(turn) = data["turn"].as_u64() else {
            continue;
        };
        // A decision of this log that already used the turn is found by the replay of the log as loaded
        // under the lock (K-11 finding r6.2): the check and the append are one step.
        let st = replayed.get_or_insert_with(|| replay_log(log));
        if st.turns.iter().any(|t| t.seq == turn && t.used) {
            return Err(crate::refusal::from_key("decisions.quote_used", &[]));
        }
    }
    Ok(())
}

/// The event kinds that change no part of the guard table (C-48, D-232): a closed list, so a kind that
/// is added counts as a guard input until a test of the table says otherwise.
pub const NO_GUARD_INPUT_KINDS: &[&str] = &["human.turn.rejected"];

/// Whether an event of this kind, marked quiet or not, may change the guard table.
pub fn is_guard_input(kind: &str, quiet: bool) -> bool {
    !NO_GUARD_INPUT_KINDS.contains(&kind) && !(kind == "human.turn" && quiet)
}

/// One event of an append: its kind and fields, and the quiet mark that only a `human.turn` may carry
/// (set only by the spool drain, when it knows the human-absent flag is off).
#[derive(Clone, Debug)]
pub struct Item {
    pub kind: String,
    pub data: Value,
    pub quiet: bool,
}

impl Item {
    pub fn new(kind: &str, data: Value) -> Item {
        Item {
            kind: kind.to_string(),
            data,
            quiet: false,
        }
    }
}

/// The answer of the append section.
#[derive(Clone, Debug)]
pub enum Appended {
    /// The events written, as `append_many_at` gives them.
    Done(Vec<Value>),
    /// The log does not extend the cached head (another process rotated or rewrote it): nothing was
    /// written and the lock is let go. The caller takes the cold path and calls again from that head.
    NotExtending,
}

/// The projects whose guard table an append could not renew: the end of the command tries again (C-48).
static GUARD_DUE: std::sync::Mutex<Vec<Project>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn leave_guard_due(p: &Project) {
    let mut due = GUARD_DUE.lock().unwrap_or_else(|e| e.into_inner());
    if !due.iter().any(|x| x.guard_path() == p.guard_path()) {
        due.push(p.clone());
    }
}

/// The after-append work, once per command: a guard renewal that failed after an append. The events are
/// durable by then, so the failure is the command's late failure, returned here and never as a failed
/// append. Called by `cli::run_command` after the command.
pub fn after_command() -> R<()> {
    let due: Vec<Project> =
        std::mem::take(&mut *GUARD_DUE.lock().unwrap_or_else(|e| e.into_inner()));
    due.iter().map(|p| p.write_guard()).fold(Ok(()), R::and)
}

fn quiet_refused(kind: &str) -> crate::refusal::Fail {
    crate::refusal::from_key("events.append.quiet_refused", &[("kind", kind)])
}

/// Append several events in one write to the log of a place, under that log's lock.
pub fn append_many_at(p: &Project, place: Place, items: Vec<(String, Value)>) -> R<Vec<Value>> {
    append_many_at_known(p, place, items, None)
}

/// The same, for a caller that read the log of the place a moment ago: when the file still has the
/// length it was read at, once the lock is held, that log serves and the file is not read again.
pub fn append_many_at_known(
    p: &Project,
    place: Place,
    items: Vec<(String, Value)>,
    known: Option<&Log>,
) -> R<Vec<Value>> {
    let items = items
        .into_iter()
        .map(|(kind, data)| Item {
            kind,
            data,
            quiet: false,
        })
        .collect();
    match append_core(p, place, items, known, None, OnDamage::Refuse, None)? {
        Appended::Done(v) => Ok(v),
        Appended::NotExtending => Ok(Vec::new()),
    }
}

/// The short section (C-48, D-230): under the log's exclusive lock stat the log, read the head and the
/// bytes after the cached length, check them as the warm path does, write the lines and the head. When
/// the bytes do not extend the cached head, nothing is written and `NotExtending` comes back.
pub fn append_items_at(
    p: &Project,
    place: Place,
    items: Vec<Item>,
    cached: &CachedHead,
) -> R<Appended> {
    append_core(p, place, items, None, Some(cached), OnDamage::Refuse, None)
}

/// The same for a context, which renews the guard table with what it holds: `owed` says whether that is due.
pub(crate) fn append_items_owing(
    p: &Project,
    place: Place,
    items: Vec<Item>,
    cached: &CachedHead,
    owed: &std::cell::Cell<bool>,
) -> R<Appended> {
    let on_damage = OnDamage::Refuse;
    append_core(p, place, items, None, Some(cached), on_damage, Some(owed))
}

/// Whether any item judged by a message of the log needs the log's events for its check.
fn needs_log_events(items: &[Item]) -> bool {
    items.iter().any(|i| {
        i.kind != "message.used"
            && crate::decisions::judges_turn(&i.kind)
            && i.data.get("log").is_none()
            && i.data.get("simulated").and_then(|s| s.as_bool()) != Some(true)
            && i.data.get("turn").is_some_and(|t| t.as_u64().is_some())
    })
}

/// The message that takes the logs, by its number, when it lies in the workspace log or waits for it: a session that works
/// on no intent names one on the command, and its messages go there. None when the intent's log has words of this session.
fn words_in_the_workspace(cx: &Cx, quote: &str, faults: &mut [told::Fault]) -> R<Option<u64>> {
    let p = cx.project();
    let Some(me) = crate::decisions::asking_session() else {
        return Ok(None);
    };
    let own = |e: &Value| e["kind"] == "human.turn" && e["session"] == me.as_str();
    let of = |q: &Project, place: Place| -> R<Log> {
        Ok(with_waiting(
            q,
            &settled_log(q, place, &load_whole(q, place)?)?,
        ))
    };
    let in_the_intent = of(p, Place::Intent)?;
    if in_the_intent.events.iter().any(own) {
        return Ok(None);
    }
    let mut w = p.clone();
    w.layout.intent = None;
    let then = of(&w, Place::Workspace)?;
    if !then.events.iter().any(own) {
        return Ok(None);
    }
    let (_, st) = crate::intents::turns_in(&w, &then, None);
    let kind = crate::decisions::Kind::Release;
    let (turn, _) =
        crate::decisions::decide_turn(&mut cx.at(&w), &st, 0, Decide::Approve, kind, quote)?;
    told::words_take_a_log(p, &st, turn, faults)?;
    told::answers(p, &message_of(&then, turn), faults)?;
    append_core(
        &w,
        Place::Workspace,
        Vec::new(),
        None,
        None,
        OnDamage::Write,
        None,
    )?;
    Ok(Some(turn))
}

/// What an append does with a log that does not verify: a line of it was changed, or lines that its recorded head
/// counts are gone from the file, for now, as in the middle of a rebase of the state, or for good, as after a rollback.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnDamage {
    /// Write nothing. A line behind a broken one rests on something nobody can check, and it would be lost when the
    /// good copy of the file is put back.
    Refuse,
    /// Write all the same: the human takes the log as it stands, and their message is needed for that. The same step
    /// seals the whole log anew.
    Write,
}

/// The field of a taking that holds what the lines without a good seal said, and the mark `true` on an older word of the
/// human that a new key left without one.
pub const UNSEALED: &str = "unsealed";

/// Which of these lines count. Each has a good seal for this log, stands there for the first time, and behind no line that
/// was written after it. A line that an engine of before wrote behind a damaged log can have a smaller number than the one
/// before, and then its time says so. A copy, or a line put elsewhere, is none.
pub(crate) fn lines_that_hold(p: &Project, place: Place, key: &str, events: &[Value]) -> Vec<bool> {
    let mut seals = Seals::new(key);
    let name = place.seal_name(p);
    let (mut seen, mut last, mut newest) = (BTreeSet::new(), 0, String::new());
    let each = events.iter().map(|e| {
        let named = e[head::PLACE_KEY].as_str() == name.as_deref();
        let first = e[FIRST_SEAL].as_str().or(e["h"].as_str()).unwrap_or("");
        let (seq, at) = (
            e["seq"].as_u64().unwrap_or(0),
            e["at"].as_str().unwrap_or(""),
        );
        let holds = named && seals.hold(e) && (seq > last || at >= newest.as_str());
        if !holds || !seen.insert(first.to_string()) {
            return false;
        }
        last = last.max(seq);
        if at > newest.as_str() {
            newest = at.to_string();
        }
        true
    });
    each.collect()
}

/// The lines that say what a log or an intent is. They give no leave and rest on no word, and without them the log could not
/// be read as what it is, so a taking keeps them, each with these fields alone. Anything else on such a line, a text that
/// it accepts for one, would be a right that the line does not have.
const KEPT: &[(&str, &[&str])] = &[
    (INTENT_BEGUN, &["format"]),
    ("project.init", &["project"]),
    ("intent.created", &["space", "intent"]),
    ("space.created", &["space"]),
];

/// What a taking keeps of a line without a good seal, or none when it takes the line out. A line that begins a log is one
/// only where it is the `first`. A name that no space and no intent can have is made by nobody but a forger.
pub(crate) fn kept_of(e: &Value, first: bool) -> Option<Value> {
    let kind = e["kind"].as_str()?;
    let (_, fields) = KEPT.iter().find(|(k, _)| *k == kind)?;
    if !first && matches!(kind, INTENT_BEGUN | "project.init") {
        return None;
    }
    let is_name = |k: &str| {
        e[k].as_str()
            .is_some_and(crate::store::layout::name_rule_ok)
    };
    let mut names = ["space", "intent"]
        .into_iter()
        .filter(|k| fields.contains(k));
    if !names.all(is_name) {
        return None;
    }
    let mut out = json!({"kind": kind, "at": e["at"].as_str().unwrap_or("")});
    for field in fields.iter().filter(|k| !e[**k].is_null()) {
        out[*field] = e[*field].clone();
    }
    // A strict judge stays strict. A line that nobody sealed makes none less strict.
    if e["judge_mode"] == "strict" && kind == INTENT_BEGUN {
        out["judge_mode"] = json!("strict");
    }
    Some(out)
}

/// The lines of a log as a taking leaves them, and what the others said. Every line that counts keeps its number, because
/// other lines, here and in other logs, name it by that. A line that does not count is taken out, and an empty one stands
/// where a number would be missing. So a taking turns no line without a good seal into one that counts. The lines from before
/// a new key was made have none through no fault of theirs, and stay. Nothing new can rest on a word of the human
/// among them.
fn settled(p: &Project, place: Place, key: &str, events: &[Value]) -> R<(Vec<Value>, Vec<String>)> {
    let holds = lines_that_hold(p, place, key, events);
    let old = before_the_key::lines_of(p, place)?;
    let name = place.seal_name(p);
    let mut out: Vec<Value> = Vec::new();
    let (mut kept, mut taken_out) = (VecDeque::new(), Vec::new());
    for (i, (e, holds)) in events.iter().zip(holds).enumerate() {
        let mut e = e.clone();
        if !holds && i >= old {
            taken_out.push(e.to_string());
            kept.extend(kept_of(&e, out.is_empty() && kept.is_empty()));
            continue;
        }
        if !holds && e["kind"] == "human.turn" {
            e[UNSEALED] = json!(true);
        }
        let number = e["seq"].as_u64().unwrap_or(0) as usize;
        if holds || number <= out.len() + events.len() {
            while out.len() + 1 < number {
                let empty = || json!({"kind": LINE_TAKEN_OUT, "at": e["at"]});
                out.push(kept.pop_front().unwrap_or_else(empty));
            }
        }
        out.push(e);
    }
    out.extend(kept);
    // The number of a line at the end that was taken out is not given to another one.
    while out.len() < events.len() {
        let at = events.last().map_or(Value::Null, |e| e["at"].clone());
        out.push(json!({"kind": LINE_TAKEN_OUT, "at": at}));
    }
    for (i, e) in out.iter_mut().enumerate() {
        e["seq"] = json!(i as u64 + 1);
        if let Some(name) = &name {
            e[head::PLACE_KEY] = json!(name);
        }
    }
    Ok((out, taken_out))
}

/// The log as a taking leaves it, for a judge of the words that take it.
fn settled_log(p: &Project, place: Place, log: &Log) -> R<Log> {
    let mut log = log.clone();
    if let Some(key) = p.read_key() {
        log.events = settled(p, place, &key, &log.events)?.0;
    }
    Ok(log)
}

/// Whether there is a workspace log, or was one that the head still knows.
pub fn workspace_is_known(p: &Project) -> bool {
    p.workspace_log_path().is_file() || told::gone(p, Place::Workspace).is_some()
}

/// Whether a log holds fewer events than its recorded head counts.
fn is_short(p: &Project, place: Place, log: &Log) -> bool {
    log.head_error.is_some()
        && read_head_at(p, place).is_some_and(|h| (log.events.len() as u64) < h.count)
}

/// The "no" to a log that does not verify, or nothing when it does.
fn refuse_damaged(place: Place, log: &Log) -> R<()> {
    refuse_unsound(
        place,
        log.chain_ok,
        log.chain_error.as_deref(),
        log.head_error.as_deref(),
    )
}

/// Whether these lines still go behind the damage of this log: the human's messages, which the hooks and any command that
/// finds one waiting write, and what they do to the absent flag, in the log of an intent that lost no line. A human who
/// comes back has to be able to end the flag while that log is damaged. The workspace log holds no flag, and takes nothing.
fn words_may_go(p: &Project, place: Place, log: &Log, items: &[(String, Value)]) -> bool {
    place == Place::Intent
        && !is_short(p, place, log)
        && items.iter().all(|(kind, _)| kind.starts_with("absent."))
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

fn append_core(
    p: &Project,
    place: Place,
    items: Vec<Item>,
    known: Option<&Log>,
    cached: Option<&CachedHead>,
    on_damage: OnDamage,
    owed: Option<&std::cell::Cell<bool>>,
) -> R<Appended> {
    if let Some(bad) = items.iter().find(|i| i.quiet && i.kind != "human.turn") {
        return Err(quiet_refused(&bad.kind));
    }
    let log_path = place.log_path(p);
    // The engine writes nothing to a run of the old flow, whatever command asks: its log is history, and
    // `bf oldrun` takes it over.
    if place == Place::Intent
        && crate::hook::shape::of_log(&log_path) == crate::hook::shape::Shape::Old
    {
        return Err(crate::refusal::from_key("events.old_run", &[]));
    }
    if crate::reader::is_reader(p) {
        return Err(crate::reader::no_write(p));
    }
    if let Some(dir) = log_path.parent() {
        fs::create_dir_all(dir)?;
    }
    let lock = place.lock(p)?;
    let hold = crate::loadstats::hold();
    let key = p.read_key().ok_or_else(|| crate::reader::no_write(p))?;
    // The base the new lines go after: the whole log read as before, or only the tail after a cached head.
    let mut whole: Option<Log> = None;
    let (count0, last0, valid0, file0, healthy) = match cached {
        Some(from) => {
            remembered::note_load();
            crate::loadstats::bump_at(crate::loadstats::Kind::LogLoads, place, 1);
            let read = read_after_unlocked(p, place, from);
            match check_after_sized(p, place, from, &key, read)? {
                None => return Ok(Appended::NotExtending),
                Some((t, file_len)) => {
                    if place == Place::Workspace
                        || needs_log_events(&items)
                        || crate::turn_spool::has_pending(p)
                    {
                        // The checks that need every event of the log read it, once, inside the section.
                        let l = load_log_unlocked(p, place)?;
                        let r = (
                            l.events.len() as u64,
                            l.last_hash.clone(),
                            l.valid_len as u64,
                            l.file_len as u64,
                            l.chain_ok && l.head_error.is_none(),
                        );
                        whole = Some(l);
                        r
                    } else {
                        (
                            t.head.count,
                            t.head.last_hash.clone(),
                            t.head.len,
                            file_len,
                            true,
                        )
                    }
                }
            }
        }
        None => {
            let l = match known {
                Some(k)
                    if k.chain_ok
                        && k.head_error.is_none()
                        && fs::metadata(&log_path)
                            .is_ok_and(|m| m.len() as usize == k.file_len) =>
                {
                    k.clone()
                }
                _ => load_log_unlocked(p, place)?,
            };
            let r = (
                l.events.len() as u64,
                l.last_hash.clone(),
                l.valid_len as u64,
                l.file_len as u64,
                l.chain_ok && l.head_error.is_none(),
            );
            whole = Some(l);
            r
        }
    };
    let warm = whole.is_none();
    // Behind a damaged log a line gets the number that it keeps when the human takes the log.
    let is_empty = count0 == 0;
    let count0 = match &whole {
        Some(l) if !healthy => settled(p, place, &key, &l.events)?.0.len() as u64,
        _ => count0,
    };
    let plain: Vec<(String, Value)> = items
        .iter()
        .map(|i| (i.kind.clone(), i.data.clone()))
        .collect();
    if let Some(l) = &whole {
        if on_damage == OnDamage::Refuse && !healthy && !words_may_go(p, place, l, &plain) {
            // A drain alone leaves the human's messages in the spool: the next one finds them there.
            if plain.is_empty() {
                return Ok(Appended::Done(Vec::new()));
            }
            refuse_damaged(place, l)?;
        }
        refuse_used_message(l, &plain)?;
    }
    // The human's messages the prompt hook wrote to the spool and not yet to this log go first, under
    // the same lock: a message keeps its place before anything written after it.
    // What the state folder still owes the workspace log goes with the next line that is written to it.
    let due = match &whole {
        Some(l) if place == Place::Workspace && healthy => hooklog::due(p, l, &plain),
        _ => hooklog::Due::default(),
    };
    let (spooled, spooled_done) = match &whole {
        Some(l) => crate::turn_spool::pending_for(p, place, &key, l),
        None => (Vec::new(), Vec::new()),
    };
    let own = items.len();
    let mut quiets: Vec<bool> = vec![false; spooled.len() + due.items.len()];
    quiets.extend(items.iter().map(|i| i.quiet));
    let mut items: Vec<(String, Value)> = spooled
        .iter()
        .map(|(_, k, d)| (k.clone(), d.clone()))
        .chain(due.items.iter().cloned())
        .chain(plain)
        .collect();
    let spooled_n = items.len() - own;
    if items.is_empty() {
        for f in &spooled_done {
            let _ = fs::remove_file(f);
        }
        return Ok(Appended::Done(Vec::new()));
    }
    // The first line of an intent's log says its format, whichever command appends first.
    let mut begun = 0usize;
    if place == Place::Intent
        && is_empty
        && items.first().map(|i| i.0.as_str()) != Some(INTENT_BEGUN)
    {
        items.insert(0, (INTENT_BEGUN.to_string(), json!({"format": 1})));
        quiets.insert(0, false);
        begun = 1;
    }
    let items = items;
    // From here to the head the files change: a process that is ending lets this part finish and
    // starts no new one (`ending`).
    let writing = ending::enter()?;
    // Heal a torn last line left by a killed process.
    if file0 != valid0 {
        let f = fs::OpenOptions::new().write(true).open(&log_path)?;
        f.set_len(valid0)?;
    }
    let name = place.seal_name(p);
    let mut line = String::new();
    let mut stored: Vec<Map<String, Value>> = Vec::new();
    let mut prev = last0.clone();
    for (n, (kind, data)) in items.iter().enumerate() {
        let mut m = match data.clone() {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        if name.is_none() {
            // The flat place's lines hold no name: a caller's own `_in` would fail its name check.
            m.remove(head::PLACE_KEY);
        }
        m.insert("seq".into(), json!(count0 + 1 + n as u64));
        m.insert("at".into(), json!(util::now()));
        m.insert("kind".into(), json!(kind));
        m.insert("prev".into(), json!(prev));
        if let Some(nm) = &name {
            m.insert(head::PLACE_KEY.into(), json!(nm));
        }
        let h = event_hash(&key, &prev, &m);
        m.insert("h".into(), json!(h));
        prev = h;
        line.push_str(&serde_json::to_string(&Value::Object(m.clone()))?);
        line.push('\n');
        stored.push(m);
    }
    let h = prev;
    let kinds: Vec<String> = items.iter().map(|x| x.0.clone()).collect();
    let is_due: BTreeSet<usize> = (0..due.items.len())
        .map(|i| begun + spooled.len() + i)
        .collect();
    // The last event that may change the guard table (D-232).
    let input = stored
        .iter()
        .zip(kinds.iter().zip(quiets.iter()))
        .rfind(|(_, (k, q))| is_guard_input(k, **q))
        .map(|(m, _)| {
            (
                m.get("seq").and_then(|v| v.as_u64()).unwrap_or(0),
                m.get("h")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
            )
        });
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    f.write_all(line.as_bytes())?;
    f.flush()?;
    if spooled_n > 0 || !spooled_done.is_empty() {
        // The spooled messages are in the log now: their files go. A stop before this leaves files
        // whose `spool` id the log holds, and the next drain only removes them.
        let _ = f.sync_all();
        for (path, _, _) in &spooled {
            let _ = fs::remove_file(path);
        }
        for path in &spooled_done {
            let _ = fs::remove_file(path);
        }
    }
    // The head moves with the log, but only while the two agree: a log that has been rolled back
    // must not be able to drag the head along with it.
    // Lines from elsewhere that nobody took in yet stand before the new ones. The head then stays where it is, so
    // that they are taken in with everything that rests on them, and are not passed over.
    let mut foreign = read_head_at(p, place).is_some_and(|h| h.count < count0);
    if healthy && place == Place::Workspace {
        if let Some(l) = &whole {
            let new: Vec<Value> = stored.iter().cloned().map(Value::Object).collect();
            let mut all = l.events.clone();
            all.extend(new.iter().cloned());
            // The lines are written. A quick copy that could not be is made by the taking in of the same lines.
            foreign |= hooklog::follow(p, &all, &new, &due).is_err();
        }
    }
    if healthy && !foreign {
        let old_head = read_head_at(p, place);
        let old_known = old_head.is_some();
        let old = old_head.unwrap_or_default();
        let (input_seq, input_hash) = match &input {
            Some((n, x)) => (Some(*n), Some(x.clone())),
            // A head with no `input_seq` counts its count as it (D-232): an append of events that are
            // no guard input writes that count down, so the count moving is not read as an input moving.
            None if old.input_seq.is_none() && old_known => {
                (Some(old.count), Some(old.last_hash.clone()))
            }
            None => (old.input_seq, old.input_hash.clone()),
        };
        write_head_at(
            p,
            place,
            &Head {
                count: count0 + stored.len() as u64,
                last_hash: h,
                repos: old.repos,
                policy_hash: old.policy_hash,
                policy_at: old.policy_at,
                input_seq,
                input_hash,
            },
        )?;
    }
    drop(writing);
    if healthy && !warm {
        if let Some(mut full) = whole {
            // The log already read, with the new lines as a load would read them back: the next load of
            // this process reads no file.
            let old_count = full.events.len() as u64;
            let old_last = full.last_hash.clone();
            if let Some((evs, last)) = check_tail(p, place, &line, &key, old_count, &old_last) {
                full.events.extend(evs);
                full.last_hash = last;
                full.valid_len += line.len();
                full.file_len = full.valid_len;
                remembered::keep_written(p, place, &full);
            }
        }
    }
    drop(hold);
    drop(lock);
    if healthy && foreign {
        // A caller that holds a lock which ranks after the workspace's leaves it to the next command.
        let _ = takein::run(p);
    }
    // What was due is no work of this session.
    let kinds: Vec<String> = kinds
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !is_due.contains(i))
        .map(|(_, k)| k)
        .collect();
    // The conductor mark is set once the log's lock is let go, so the renewal of the guard table, which
    // takes the workspace lock that ranks before it, is not refused (D-51, D-53).
    crate::session::note_event_kinds(p, &kinds);
    let renews = cached.is_some() && input.is_some();
    if let Some(owed) = owed.filter(|_| renews) {
        owed.set(true);
    } else if renews && p.write_guard().is_err() {
        // An append that moved `input_seq` renews the guard table, outside the lock. The events are durable:
        // a failed renewal is left due for the end of the command and never read as a failed append, which
        // a retrying caller would write twice.
        leave_guard_due(p);
    }
    // A caller with events of its own gets its own events back; a drain alone gets the messages it wrote.
    let skip = begun + if own == 0 { 0 } else { spooled_n };
    Ok(Appended::Done(
        stored.into_iter().skip(skip).map(Value::Object).collect(),
    ))
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Turn {
    pub seq: u64,
    pub text: String,
    pub at: String,
    pub used: bool,
    /// What the harness's transcript said about this prompt when it was recorded:
    /// `match`, `differs`, `unparsed` or `absent`. Information only.
    pub transcript: String,
    /// The session the hook saw the message in; empty for an older record.
    pub session: String,
    /// The id the harness gave the prompt; empty for an older record.
    pub prompt: String,
    /// The space and the intent the session worked on when the message was written; empty for an
    /// older record or a session tied to nothing (D-52).
    pub space: String,
    pub intent: String,
    /// The count of the workspace log when the message was recorded; zero for an older record.
    pub count: u64,
    /// The session was tied with no words since its message before (D-52). Only a log a build of the
    /// unclosed checkpoint K-11 wrote holds it: no build since amendment A-54 writes it.
    pub mark: bool,
    /// The hook gave the notice with this message: its session works on no intent (D-51). Read as
    /// false when absent.
    pub notice: bool,
    /// An earlier turn of the same session id in the same log has `notice` set; for a turn with no
    /// session id, an earlier turn with no session id in that log (D-51). Read as false when absent.
    pub after_notice: bool,
    /// The message was recorded by the hook with no session id of the payload, by an engine that
    /// stores the notice's fields: a message with no session id, as opposed to an older record that
    /// carries no session id because that engine stored none (D-51, D-52).
    pub no_id: bool,
    /// The session carried the conductor mark when the message was recorded (D-51).
    pub conductor: bool,
    /// The line had no good seal when a log was taken after a new key was made (`UNSEALED`). It decides nothing new.
    pub unsealed: bool,
    /// The question this message answers, when the human picked it in a question box. Claude wrote it, so it is
    /// never a word of the human: it only says what the answer is about.
    pub asked: String,
    /// The human picked this message in a question box.
    pub picked: bool,
}

impl Turn {
    /// What the message is about, for a check of names: its text, with the question it answers before it.
    pub fn about(&self) -> String {
        if !self.picked {
            return self.text.clone();
        }
        [self.asked.as_str(), &self.text].join("\n")
    }
}

/// What the replay of an intent's log leaves: whether the log is whole, the human's messages and which
/// of them decided something, the human-absent flag and the published pages. The gates, verdicts,
/// verifications and the lists of the intent are read from the log's events by `flowcmd::events`.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub chain_ok: bool,
    pub chain_error: Option<String>,
    pub head_error: Option<String>,
    pub words_approve: Vec<String>,
    pub words_refuse: Vec<String>,
    pub words_harmless: Vec<String>,
    pub event_count: usize,
    pub turns: Vec<Turn>,
    /// How many messages of the human the log holds, recorded or rejected.
    pub human_events: usize,
    /// The workspace log holds a message of the human since the intent was created.
    pub human_elsewhere: bool,
    /// How many events tell of work, and not of the start of the project, a message or the flag.
    pub work_events: usize,
    /// Page name -> (its address, when it was published).
    pub pages: BTreeMap<String, (String, String)>,
    /// What the replay did not take in, one sentence each.
    pub ignored: Vec<String>,
    /// The messages a decision of the registry marked used, with what it was: (decision, thing, hash).
    pub marked_first: BTreeMap<u64, (String, String, String)>,
    /// The human-absent flag.
    pub absent: crate::absent::Flag,
    /// The sessions started by another session: their messages move no flag.
    pub absent_nested: std::collections::BTreeSet<String>,
    /// The sessions whose first mark was read.
    pub absent_known: std::collections::BTreeSet<String>,
    /// The log positions of the words the replay took as the human's.
    pub human_words: std::collections::BTreeSet<u64>,
    /// Where the flag moved or was kept: the log position, and whether it is on from there.
    pub absent_moves: BTreeMap<u64, bool>,
    /// Where the newest gate was opened and where the page of each gate was linked.
    pub flow_positions: crate::flowcmd::events::Positions,
    /// The ids the harness gave the prompts of the human's messages.
    pub prompts: std::collections::BTreeSet<String>,
    /// The lines that a moved message did not know, because a sync put them before it: by the position of the message.
    #[serde(default)]
    pub unknown_to: BTreeMap<u64, Vec<(u64, u64)>>,
    /// The words of the human that said something of the absent flag.
    #[serde(default)]
    pub absent_words: std::collections::BTreeSet<u64>,
    /// The highest number of each kind of entry the engine numbers.
    pub flow_numbers: crate::flowcmd::numbered::Numbers,
}

impl State {
    /// The lines that this line, or the message it names, did not know.
    fn unknown_for(&self, ev: &Value) -> Vec<(u64, u64)> {
        let mut unknown = crate::flowcmd::events::put_before(ev);
        let of = ev["turn"].as_u64().and_then(|t| self.unknown_to.get(&t));
        unknown.extend(of.into_iter().flatten());
        unknown
    }

    /// Whether one of these lines set, kept or ended the absent flag.
    fn absence_set_in(&self, ranges: &[(u64, u64)]) -> bool {
        ranges.iter().any(|(from, to)| {
            self.absent_words.range(from..=to).next().is_some()
                || self.absent_moves.range(from..=to).next().is_some()
        })
    }

    /// The position the human's message must lie after to move the absent flag: the last line that set, kept or
    /// ended it, but for the lines in `hides`, which the message did not know. Zero for a word that moves no flag.
    pub fn absence_before(&self, acts: &[crate::flow::decide::Act], hides: &[(u64, u64)]) -> u64 {
        let moves =
            |a: &crate::flow::decide::Act| matches!(a, crate::flow::decide::Act::SetAbsent { .. });
        if !acts.iter().any(moves) {
            return 0;
        }
        let known = |seq: &&u64| !hides.iter().any(|(from, to)| (from..=to).contains(seq));
        let by_word = self.absent_words.iter().rev().find(known);
        let by_hook = self.absent_moves.keys().rev().find(known);
        by_word.max(by_hook).copied().unwrap_or(0)
    }

    /// Whether an act that sets the judge or the absent flag comes too late: the message of `turn` was written before
    /// the setting was made that stands now, but for what it did not know. The other acts of its line count all the same.
    pub fn too_late(
        &self,
        act: &crate::flow::decide::Act,
        turn: u64,
        hides: &[(u64, u64)],
    ) -> bool {
        use crate::flow::decide::Act;
        let one = std::slice::from_ref(act);
        match act {
            Act::LoosenMode => self.flow_positions.after_hiding(one, hides) >= turn,
            Act::SetAbsent { .. } => self.absence_before(one, hides) >= turn,
            _ => false,
        }
    }

    /// One line of information when the factory has been at work and not one message of the human has
    /// been recorded or rejected since the project started: the hook that records them is not loaded.
    pub fn human_turns_note(&self) -> Option<String> {
        if self.work_events > 0 && self.human_events == 0 && !self.human_elsewhere {
            Some(strings::t("sweep_core.events.human_turns_note.1", &[]).to_string())
        } else {
            None
        }
    }
}

pub fn replay(p: &Project) -> R<State> {
    crate::loadstats::bump(crate::loadstats::Kind::Replays, 1);
    let log = load_log(p)?;
    let mut st = replay_log_with(&log, &Words::of(&p.policy.human));
    derive(p, &mut st);
    Ok(st)
}

/// The pass that runs again over a folded state: `human_elsewhere` from the workspace state, with no read
/// of the workspace log as text (C-49, D-228).
pub fn derive(p: &Project, st: &mut State) {
    if st.work_events > 0 && st.human_events == 0 {
        st.human_elsewhere = human_elsewhere(p);
    }
}

/// The same, answered from the workspace state a command's context holds.
pub fn derive_human_with(p: &Project, st: &mut State, ws: &WorkspaceState) {
    if st.work_events > 0 && st.human_events == 0 {
        st.human_elsewhere = human_elsewhere_with(p, ws);
    }
}

/// Does the workspace's own log hold a message of the human, recorded or rejected, from the one the
/// creation of the intent in hand used onwards? A session tied to no intent records its messages there,
/// so an intent made on those words holds none in its own log, and the hook that recorded them is
/// loaded all the same (J17). Messages from before the intent was made say nothing of the hook now.
/// Answered from `last_human_seq` and the intent's `created_turn` of the workspace state.
fn human_elsewhere(p: &Project) -> bool {
    if p.workspace_log_path() == p.log_path() || p.intent().is_empty() {
        return false;
    }
    memo::peek_workspace(p)
        .map(|ws| ws.human_elsewhere(p.space(), p.intent()))
        .unwrap_or(false)
}

/// `human_elsewhere` from a workspace state in hand.
fn human_elsewhere_with(p: &Project, ws: &WorkspaceState) -> bool {
    if p.workspace_log_path() == p.log_path() || p.intent().is_empty() {
        return false;
    }
    ws.human_elsewhere(p.space(), p.intent())
}

pub fn replay_log(log: &Log) -> State {
    let h = crate::store::HumanPol::default();
    replay_log_with(log, &Words::of(&h))
}

/// The replay of a log as a fold over its events: events appended later extend it, and `derive` runs on a
/// copy of the folded state (C-49, D-228).
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Fold {
    pub st: State,
    /// The log position of a message -> its place in `st.turns`.
    turn_ix: HashMap<u64, usize>,
}

impl Fold {
    pub fn new(words: &Words) -> Fold {
        Fold {
            st: State {
                words_approve: words.approve.clone(),
                words_refuse: words.refuse.clone(),
                words_harmless: words.harmless.clone(),
                ..Default::default()
            },
            turn_ix: HashMap::new(),
        }
    }

    /// Take the events after the ones folded. The state is what a fold over all of them gives.
    pub fn extend(&mut self, events: &[Value]) {
        for ev in events {
            self.take(ev);
        }
    }

    /// The state the fold gives, before the derived pass.
    pub fn into_state(self) -> State {
        self.st
    }

    /// A copy of the state the fold gives, for the derived pass to work on.
    pub fn state(&self) -> State {
        self.st.clone()
    }

    fn take(&mut self, ev: &Value) {
        let st = &mut self.st;
        st.event_count += 1;
        let seq = ev["seq"].as_u64().unwrap_or(0);
        let at = ev["at"].as_str().unwrap_or("");
        let sv = |k: &str| ev.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let kind = ev["kind"].as_str().unwrap_or("");
        match kind {
            "human.turn" | "human.turn.rejected" => st.human_events += 1,
            INTENT_BEGUN | "project.init" | "head.accept" => {}
            k if k.starts_with("absent.") => {}
            k if LEAD_KINDS.contains(&k) => {}
            _ => st.work_events += 1,
        }
        match kind {
            "human.turn" => {
                self.turn_ix.insert(seq, st.turns.len());
                let hides = crate::flowcmd::events::put_before(ev);
                if !hides.is_empty() {
                    st.unknown_to.insert(seq, hides);
                }
                // A turn recorded with a wrapper that marks text written by a program or another session
                // (an older build recorded some) can never decide anything.
                let machine = crate::gates::recorded_text_is_host(&sv("text"));
                // One prompt that two hooks delivered is one message: the second line decides nothing.
                let prompt = sv("prompt_id");
                let again = !prompt.is_empty() && !st.prompts.insert(prompt.clone());
                st.turns.push(Turn {
                    seq,
                    text: sv("text"),
                    at: at.to_string(),
                    used: machine || again,
                    transcript: sv("transcript"),
                    session: sv("session"),
                    prompt,
                    space: sv("space"),
                    intent: sv("intent"),
                    count: ev["count"].as_u64().unwrap_or(0),
                    mark: ev["mark"].as_bool().unwrap_or(false),
                    notice: ev["notice"].as_bool().unwrap_or(false),
                    after_notice: ev["after_notice"].as_bool().unwrap_or(false),
                    no_id: sv("session").is_empty()
                        && ev.get("notice").is_some_and(|n| n.is_boolean()),
                    conductor: ev["conductor"].as_bool().unwrap_or(false),
                    unsealed: ev[UNSEALED] == true,
                    asked: crate::gates::question_of(ev),
                    picked: ev["picked"].is_array(),
                });
                crate::absent::replay_turn(st, seq);
            }
            // The newer word about the absence stays: a moved line does not change what the lines set that a sync put
            // before it. Its message is used all the same.
            "absent.set" | "absent.stay" | "absent.release"
                if st.absence_set_in(&st.unknown_for(ev)) =>
            {
                if let Some(&i) = ev["turn"].as_u64().and_then(|t| self.turn_ix.get(&t)) {
                    st.turns[i].used = true;
                }
            }
            "absent.session" | "absent.set" | "absent.stay" | "absent.release" => {
                crate::absent::replay(st, &self.turn_ix, ev, seq, at);
            }
            // A decision of the registry, a tie or a move marked the message used in its own log (D-52).
            "message.used" => {
                if let Some(&i) = ev["turn"].as_u64().and_then(|t| self.turn_ix.get(&t)) {
                    if !st.turns[i].used {
                        st.marked_first
                            .insert(st.turns[i].seq, (sv("decision"), sv("thing"), sv("hash")));
                    }
                    st.turns[i].used = true;
                }
            }
            "page.published" => {
                if !sv("name").is_empty() && !sv("url").is_empty() {
                    st.pages.insert(sv("name"), (sv("url"), at.to_string()));
                }
            }
            // The one without a message says of its own log that it was taken, and the message lies elsewhere.
            "head.accept" if ev["turn"].is_null() => {}
            "head.accept" => {
                let tseq = ev["turn"].as_u64().unwrap_or(0);
                if decision_turn_ok(
                    kind,
                    st,
                    &self.turn_ix,
                    tseq,
                    0,
                    seq,
                    &sv("quote"),
                    Decide::Approve,
                ) {
                    st.turns[self.turn_ix[&tseq]].used = true;
                }
            }
            "word.recorded" => {
                // One human turn, with every act it carried. The command stored the position the turn must
                // lie after (the page of the gate, or the opening of the list it answers); a line with none
                // counts for nothing.
                let tseq = ev["turn"].as_u64().unwrap_or(0);
                // The log itself says where the page was linked and the list was shown: a line that names
                // an earlier position counts no more than one that names the right one.
                let acts = crate::flowcmd::events::acts_in(ev);
                let unknown = st.unknown_for(ev);
                // An act that comes too late is passed over alone, as the deciding function does.
                let mut in_time = acts.clone();
                in_time.retain(|a| !st.too_late(a, tseq, &unknown));
                let after = ev["after"]
                    .as_u64()
                    .unwrap_or(u64::MAX)
                    .max(st.flow_positions.after_hiding(&in_time, &unknown));
                let some_left = acts.is_empty() || !in_time.is_empty();
                if some_left
                    && decision_turn_ok(
                        kind,
                        st,
                        &self.turn_ix,
                        tseq,
                        after,
                        seq,
                        &sv("quote"),
                        crate::flowcmd::events::decide_of(&acts),
                    )
                {
                    let turn = &mut st.turns[self.turn_ix[&tseq]];
                    turn.used = true;
                    let session = turn.session.clone();
                    st.human_words.insert(seq);
                    st.flow_positions.counted(&in_time, &unknown);
                    // "Absent" and "back" in a word move the one flag the typed command moves.
                    if let Some(on) = crate::flowcmd::events::absent_of(ev) {
                        let moves = |a: &crate::flow::decide::Act| {
                            matches!(a, crate::flow::decide::Act::SetAbsent { .. })
                        };
                        if in_time.iter().any(moves) && !st.absence_set_in(&unknown) {
                            crate::absent::by_word(st, on, session, seq, at);
                        }
                        st.absent_words.insert(seq);
                    }
                } else {
                    st.ignored.push(strings::t(
                        "flowcmd.word.ignored",
                        &[("seq", &seq.to_string())],
                    ));
                }
            }
            _ => {}
        }
        st.flow_positions.take(ev);
        st.flow_numbers.take(ev);
    }
}

pub fn replay_log_with(log: &Log, words: &Words) -> State {
    let mut f = Fold::new(words);
    f.st.chain_ok = log.chain_ok;
    f.st.chain_error = log.chain_error.clone();
    f.st.head_error = log.head_error.clone();
    f.extend(&log.events);
    f.into_state()
}

/// Refuse when the log's hash chain is broken.
pub fn require_chain(p: &Project) -> R<State> {
    let st = replay(p)?;
    require_sound(&st)?;
    Ok(st)
}

/// The refusal of `require_chain` for a state already folded (asked of a command's context, C-66).
pub fn require_sound(st: &State) -> R<()> {
    refuse_unsound(
        Place::Intent,
        st.chain_ok,
        st.chain_error.as_deref(),
        st.head_error.as_deref(),
    )
}

/// The refusal for a log whose chain is broken or whose head does not match.
fn refuse_unsound(
    place: Place,
    chain_ok: bool,
    chain_error: Option<&str>,
    head_error: Option<&str>,
) -> R<()> {
    let why = match chain_ok {
        true => head_error,
        false => Some(chain_error.unwrap_or_default()),
    };
    why.map_or(Ok(()), |why| Err(damaged(place, why)))
}

/// The one text of every "no" that rests on a log which does not verify. It names the ways on: the file is put back, the
/// human takes the log, or the work goes on in another session.
pub fn damaged(place: Place, why: &str) -> crate::refusal::Fail {
    let of = match place {
        Place::Workspace => "workspace",
        Place::Intent => "intent",
    };
    let text = |part: &str| strings::t(&format!("events.damaged_log.{part}.{of}"), &[]);
    crate::refusal::from_key(
        "events.damaged_log",
        &[
            ("which", &text("which")),
            ("why", why),
            ("elsewhere", &text("elsewhere")),
        ],
    )
}

/// The log as it would stand with the messages that wait in the spool written after it.
fn with_waiting(p: &Project, log: &Log) -> Log {
    let mut then = log.clone();
    for mut e in crate::turn_spool::spooled_for(p, log) {
        e["seq"] = json!(then.events.len() as u64 + 1);
        then.events.push(e);
    }
    then
}

/// The line of a message, by the number that a replay of this log gives it.
fn message_of(log: &Log, turn: u64) -> Value {
    let at = turn as usize - 1;
    log.events.get(at).cloned().unwrap_or_default()
}

/// `bf head accept`: the human takes the log as it now stands. The whole log is chained again under
/// the current key and the head is set to its end. Receipts sealed with a key that is gone must be run again.
pub fn accept_head(cx: &Cx, quote: &str) -> R<Value> {
    let p = cx.project();
    let _kept = crate::gitx::remember();
    // The log of a run of the old flow is history: nothing here reads it as this flow's, or writes it again.
    let is_old = crate::hook::shape::of_log(&p.log_path()) == crate::hook::shape::Shape::Old;
    if is_old && told::first_line_unread(p)?.is_none() {
        return Err(crate::refusal::from_key("events.old_run", &[]));
    }
    let mut faults = told::faults_to_take(p)?;
    let judge = |log: &Log, faults: &[told::Fault]| {
        let kind = crate::decisions::Kind::Release;
        let st = replay_log(log);
        let turn =
            crate::decisions::decide_turn(&mut cx.at(p), &st, 0, Decide::Approve, kind, quote)?;
        told::words_take_a_log(p, &st, turn.0, faults)?;
        R::Ok(turn)
    };
    let mut log = load_log(p)?;
    let was = replaced_by(p, Place::Intent, &log, false);
    // The words take away what stands behind the last line break when they are written, so it is read before.
    let mut damaged = damaged_lines(p, Place::Intent)?;
    // A log that is shorter than its head takes no message, so the words that accept it wait in the spool. They
    // are judged there first: a message that decides nothing keeps its place until the file is put back.
    let elsewhere = words_in_the_workspace(cx, quote, &mut faults)?;
    if elsewhere.is_some() {
        // They were judged there.
    } else if is_short(p, Place::Intent, &log) {
        let then = with_waiting(p, &settled_log(p, Place::Intent, &log)?);
        let turn = judge(&then, &faults)?.0;
        told::answers(p, &message_of(&then, turn), &mut faults)?;
        append_core(
            p,
            Place::Intent,
            Vec::new(),
            None,
            None,
            OnDamage::Write,
            None,
        )?;
        log = load_log(p)?;
    } else {
        let log = settled_log(p, Place::Intent, &log)?;
        let turn = judge(&log, &faults)?.0;
        told::answers(p, &message_of(&log, turn), &mut faults)?;
    }
    let turn = match elsewhere {
        Some(turn) => turn,
        None => judge(&settled_log(p, Place::Intent, &log)?, &faults)?.0,
    };
    let key = p.read_key().ok_or_else(|| crate::reader::no_write(p))?;
    let _repo_locks = if crate::lock::repo_held() {
        Vec::new()
    } else {
        head::lock_repos(p, &p.repos, "lock.step.note_main_branch")?
    };
    // The workspace log is one of the logs a command needs whole, so it is taken in the same step. Its lock
    // ranks before the lock of the intent's log.
    let text_of = |place: Place| {
        let one = faults.iter().find(|f| f.place == place);
        one.map(told::Fault::text)
    };
    let workspace = accept_workspace(p, &key, text_of(Place::Workspace))?;
    let lock = Place::Intent.lock(p)?;
    let hold = crate::loadstats::hold();
    let more = damaged_lines(p, Place::Intent)?;
    damaged.extend(
        more.into_iter()
            .filter(|l| !damaged.contains(l))
            .collect::<Vec<_>>(),
    );
    let (settled_events, unsealed) = settled(p, Place::Intent, &key, &log.events)?;
    log.events = settled_events;
    let prev = chain_again(p, Place::Intent, &log, &key)?;
    let old = read_head(p).unwrap_or_default();
    // The human also accepts where each repository's main branch stands now, under the branch name
    // the config files give.
    let mut repos = old.repos.clone();
    for r in &p.repos {
        let e = repos.entry(r.name.clone()).or_default();
        e.branch = Some(r.configured.clone());
        if crate::gitx::branch_exists(&r.path, &r.configured) {
            if let Ok(c) = crate::gitx::must(&r.path, &["rev-parse", &r.configured]) {
                e.commit = Some(c);
            }
        }
    }
    write_note_accepted(p, &old.repos, &repos)?;
    write_head(
        p,
        &Head {
            count: log.events.len() as u64,
            last_hash: prev,
            repos,
            policy_hash: old.policy_hash.clone(),
            policy_at: old.policy_at,
            ..Default::default()
        },
    )?;
    drop(hold);
    drop(lock);
    let mut line = json!({"turn": turn, "quote": quote, "events": log.events.len(), "head_was": old.count,
        "problem": text_of(Place::Intent).or(log.head_error).or(log.chain_error),
        "workspace_events": workspace.as_ref().map(|w| w.events),
        "workspace_problem": workspace.as_ref().map(|w| w.problem.clone())});
    join_fields(&mut line, was);
    if !damaged.is_empty() {
        line[DAMAGED] = json!(damaged);
    }
    if !unsealed.is_empty() {
        line[UNSEALED] = json!(unsealed);
    }
    if elsewhere.is_some() {
        line["log"] = json!(head::WORKSPACE_WORD);
    }
    let ev = append(p, "head.accept", line)?;
    damaged.extend(workspace.iter().flat_map(|w| w.damaged.clone()));
    Ok(
        json!({"accepted": true, "problems": faults.iter().map(told::Fault::text).collect::<Vec<_>>(),
        "events": log.events.len() + 1, "event": ev["seq"],
        "workspace_events": workspace.as_ref().map(|w| w.events),
        DAMAGED: damaged.len(),
        "rules_taken": workspace.as_ref().map(|w| w.rules.clone()).unwrap_or_default(),
        "hooks_ended": workspace.map(|w| w.ended).unwrap_or_default()}),
    )
}

/// Write the log of a place again with every line sealed under `key`, and give the last hash.
fn chain_again(p: &Project, place: Place, log: &Log, key: &str) -> R<String> {
    let mut prev = String::new();
    let mut out = String::new();
    for (i, e) in log.events.iter().enumerate() {
        let mut m = e.as_object().cloned().unwrap_or_default();
        m.insert("seq".into(), json!(i as u64 + 1));
        m.insert("prev".into(), json!(prev));
        let h = event_hash(key, &prev, &m);
        m.insert("h".into(), json!(h));
        prev = h;
        out.push_str(&serde_json::to_string(&Value::Object(m))?);
        out.push('\n');
    }
    util::atomic_write(&place.log_path(p), out.as_bytes())?;
    Ok(prev)
}

/// What is wrong with the workspace log, or none when it verifies or does not exist.
pub fn workspace_problem(p: &Project) -> R<Option<String>> {
    if !workspace_is_known(p) {
        return Ok(None);
    }
    let log = load_log_at(p, Place::Workspace)?;
    Ok(log.chain_error.or(log.head_error))
}

/// The one line that `bf status` gives when the workspace log does not verify. None on a machine that cannot check it,
/// which says so itself.
pub fn workspace_line(p: &Project) -> Option<String> {
    if crate::reader::is_reader(p) {
        return None;
    }
    let why = match workspace_problem(p) {
        Ok(why) => {
            let why = why?;
            told::spoke();
            why
        }
        Err(e) => e.to_string(),
    };
    Some(strings::t("events.workspace_log.status", &[("why", &why)]))
}

/// `bf head accept` in a session that works on no intent: the human takes the workspace log alone, with words of
/// that session, which lie in the workspace log. The logs of the intents are taken in a session of each.
pub fn accept_workspace_log(cx: &Cx, quote: &str) -> R<Value> {
    let p = cx.project();
    let mut faults = told::faults_to_take(p)?;
    // A log that does not verify takes no message, so the words wait in the spool and are judged there first.
    let log = load_whole(p, Place::Workspace)?;
    let then = with_waiting(p, &settled_log(p, Place::Workspace, &log)?);
    let (place, st) = crate::intents::turns_in(p, &then, None);
    let kind = crate::decisions::Kind::Release;
    let (turn, _) =
        crate::decisions::decide_turn(&mut cx.at(p), &st, 0, Decide::Approve, kind, quote)?;
    told::words_take_a_log(p, &st, turn, &faults)?;
    told::answers(p, &message_of(&then, turn), &mut faults)?;
    let Some(key) = p.read_key() else {
        return Err(crate::reader::no_write(p));
    };
    let TakenLog {
        events,
        problem,
        ended,
        rules,
        damaged,
    } = {
        // The words lie in the log before it is sealed anew.
        append_core(
            p,
            Place::Workspace,
            Vec::new(),
            None,
            None,
            OnDamage::Write,
            None,
        )?;
        accept_workspace(p, &key, faults.first().map(told::Fault::text))?.unwrap_or_default()
    };
    append_to(
        p,
        &Scope::Workspace,
        Event::new(
            "head.accept",
            json!({"turn": turn, "log": place, "quote": quote, "events": events, "problem": problem, TAKING: true}),
        ),
    )?;
    Ok(
        json!({"accepted": true, "problems": faults.iter().map(told::Fault::text).collect::<Vec<_>>(),
        "workspace_events": events, "hooks_ended": ended,
        DAMAGED: damaged.len(), "rules_taken": rules}),
    )
}

/// The workspace log as the human took it.
#[derive(Default)]
struct TakenLog {
    events: usize,
    /// What was wrong with it.
    problem: String,
    /// The entries of the hook table that were ended, each with what it ran.
    ended: Vec<String>,
    /// The rule files whose accepted text this machine's key had not sealed.
    rules: Vec<String>,
    /// The text of each line that could not be read.
    damaged: Vec<String>,
}

/// Tells the lines that a key sealed itself, each against the `prev` that it names. A line that stands there twice
/// counts once.
struct Seals<'a> {
    key: &'a str,
    seen: BTreeSet<String>,
}

impl<'a> Seals<'a> {
    fn new(key: &'a str) -> Seals<'a> {
        Seals {
            key,
            seen: BTreeSet::new(),
        }
    }

    fn hold(&mut self, e: &Value) -> bool {
        let seal = e["h"].as_str().unwrap_or("");
        let prev = e["prev"].as_str().unwrap_or("");
        let line = e.as_object().cloned().unwrap_or_default();
        event_hash(self.key, prev, &line) == seal && self.seen.insert(seal.to_string())
    }
}

/// How many lines from the start of a log are good: each sealed by this machine's key on the one before.
pub(crate) fn good_lines(p: &Project, events: &[Value]) -> usize {
    let Some(key) = p.read_key() else {
        return 0;
    };
    let (mut seals, mut prev) = (Seals::new(&key), "");
    let good = events.iter().take_while(|e| {
        let follows = e["prev"].as_str() == Some(prev) && seals.hold(e);
        prev = e["h"].as_str().unwrap_or("");
        follows
    });
    good.count()
}

/// Whether this machine's key sealed any of these lines.
fn any_line_holds(p: &Project, events: &[Value]) -> bool {
    p.read_key().is_some_and(|key| {
        let mut seals = Seals::new(&key);
        events.iter().any(|e| seals.hold(e))
    })
}

fn join_fields(line: &mut Value, more: Value) {
    if let (Some(line), Value::Object(more)) = (line.as_object_mut(), more) {
        line.extend(more);
    }
}

/// What a `head.accept` line says of the log it replaces.
fn replaced_by(p: &Project, place: Place, log: &Log, was_told: bool) -> Value {
    let seal = log.events.last().and_then(|e| e["h"].as_str());
    let mut out = json!({});
    if let Some(seal) = seal {
        out[REPLACED] = json!(seal);
    }
    match crate::remote::witness::commits_known(p, place, was_told).as_slice() {
        [] => {}
        [one] => out[REPLACED_AT] = json!(one),
        all => out[REPLACED_AT] = json!(all),
    }
    out
}

/// Take the workspace log as it stands when it does not verify, as after `bf init --new-key`: how many events
/// it holds and what was wrong. A workspace log that verifies, or that does not exist, is left alone.
fn accept_workspace(p: &Project, key: &str, told: Option<String>) -> R<Option<TakenLog>> {
    if !workspace_is_known(p) {
        return Ok(None);
    }
    let _lock = Place::Workspace.lock(p)?;
    let _hold = crate::loadstats::hold();
    let mut log = load_log_unlocked(p, Place::Workspace)?;
    let Some(problem) = log.chain_error.clone().or(log.head_error.clone()) else {
        return Ok(None);
    };
    let problem = told.unwrap_or(problem);
    // Every line gets this machine's seal below. An entry that would run something here on the strength of that
    // seal alone is ended in the same write.
    let copy = crate::around::hooktable::read_copy(&p.state_dir());
    let (last_hash, taken) = seal_log_anew(
        p,
        Place::Workspace,
        key,
        &mut log,
        problem,
        copy.as_ref(),
        (&Value::Null, false),
    )?;
    // The copies first: a command cut off in between leaves a log that still has to be taken.
    hooklog::write_copy(p, &log.events)?;
    rulefile::write_copies(p, &log.events)?;
    let old = read_head_at(p, Place::Workspace).unwrap_or_default();
    write_head_at(
        p,
        Place::Workspace,
        &Head {
            count: log.events.len() as u64,
            last_hash,
            ..old
        },
    )?;
    Ok(Some(taken))
}

/// Seal every line of a log anew under this machine's key, and end it with the lines that say what that did. Gives the
/// last seal. The lock of the log is held.
fn seal_log_anew(
    p: &Project,
    place: Place,
    key: &str,
    log: &mut Log,
    problem: String,
    copy: Option<&crate::around::hooktable::QuickCopy>,
    (taking, was_told): (&Value, bool),
) -> R<(String, TakenLog)> {
    // An entry that would run something here on the strength of that seal alone is ended in the same write.
    let (mut taken, mut more) = (TakenLog::default(), Vec::new());
    if place == Place::Workspace {
        let (ended, ends) = hooklog::unproven(&log.events, key, copy);
        let (rules, texts) = rulefile::unproven(p, &log.events, key);
        more.extend(ends.into_iter().chain(texts));
        (taken.ended, taken.rules) = (ended, rules);
    }
    // The line that rests on the human's words may lie in another log, so this one says it here.
    let mut line = json!({"events": log.events.len(), "problem": problem});
    join_fields(&mut line, replaced_by(p, place, log, was_told));
    if !taking.is_null() {
        line[TAKING] = taking.clone();
    }
    taken.damaged = damaged_lines(p, place)?;
    if !taken.damaged.is_empty() {
        line[DAMAGED] = json!(taken.damaged);
    }
    let (events, unsealed) = settled(p, place, key, &log.events)?;
    log.events = events;
    if !unsealed.is_empty() {
        line[UNSEALED] = json!(unsealed);
    }
    more.push(("head.accept".to_string(), line));
    for (kind, mut line) in more {
        line["kind"] = json!(kind);
        line["at"] = json!(util::now());
        if let Some(name) = place.seal_name(p) {
            line[head::PLACE_KEY] = json!(name);
        }
        log.events.push(line);
    }
    let last_hash = chain_again(p, place, log, key)?;
    (taken.events, taken.problem) = (log.events.len(), problem);
    Ok((last_hash, taken))
}

/// Take a log on a machine whose state folder still has to be made again: nothing but the log is written.
/// Its lock is held.
/// `was_told` says whether the "no" to it named the good lines that the human gives up.
fn seal_anew(
    p: &Project,
    place: Place,
    key: &str,
    problem: &str,
    taking: &Value,
    was_told: bool,
) -> R<TakenLog> {
    let mut log = load_whole(p, place)?;
    let problem = problem.to_string();
    let sealed = seal_log_anew(p, place, key, &mut log, problem, None, (taking, was_told));
    sealed.map(|(_, taken)| taken)
}

/// The place, among the messages that wait for the rebuild, of the one whose words take the logs as they stand.
fn judge_the_taking(cx: &Cx, waiting: &[Value], quote: &str, faults: &[told::Fault]) -> R<u64> {
    let log = Log {
        events: waiting.to_vec(),
        chain_ok: true,
        chain_error: None,
        head_error: None,
        last_hash: String::new(),
        valid_len: 0,
        file_len: 0,
    };
    let kind = crate::decisions::Kind::Release;
    // Nothing can say yet who wrote the policy, so it takes no words away and adds none that take a log.
    let mut p = cx.project().clone();
    p.policy = crate::store::programs::unchecked(&p.policy);
    let p = &p;
    let st = replay_log_with(&log, &Words::of(&p.policy.human));
    let (turn, _) =
        crate::decisions::decide_turn(&mut cx.at(p), &st, 0, Decide::Approve, kind, quote)?;
    told::words_take_a_log(p, &st, turn, faults)?;
    Ok(turn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(seq: u64, prev: &str, kind: &str, extra: Value) -> Value {
        let mut m = extra.as_object().cloned().unwrap_or_default();
        m.insert("seq".into(), json!(seq));
        m.insert("at".into(), json!("2026-01-01T00:00:00Z"));
        m.insert("kind".into(), json!(kind));
        m.insert("prev".into(), json!(prev));
        let h = event_hash("k", prev, &m);
        m.insert("h".into(), json!(h));
        Value::Object(m)
    }

    fn log_of(items: &[(&str, Value)]) -> Log {
        let mut events = Vec::new();
        let mut prev = String::new();
        for (i, (k, d)) in items.iter().enumerate() {
            let e = ev(i as u64 + 1, &prev, k, d.clone());
            prev = e["h"].as_str().unwrap().to_string();
            events.push(e);
        }
        Log {
            events,
            chain_ok: true,
            chain_error: None,
            head_error: None,
            last_hash: prev,
            valid_len: 0,
            file_len: 0,
        }
    }

    fn replay_log(log: &Log) -> State {
        let h = crate::store::HumanPol::default();
        replay_log_with(log, &Words::of(&h))
    }

    /// A line of the one flow's word: a turn, its quote, the position it must lie after, one approval.
    fn word_line(turn: u64, quote: &str, after: u64, gate: &str) -> (&'static str, Value) {
        let act = json!({"act": "approve_gate", "gate": gate, "except": []});
        (
            "word.recorded",
            json!({"turn": turn, "quote": quote, "after": after, "acts": [act]}),
        )
    }

    #[test]
    fn a_word_counts_only_from_a_later_unused_turn_that_holds_the_quote() {
        let log = log_of(&[
            ("human.turn", json!({"text":"I approve it early"})),
            (
                "gate.opened",
                json!({"gate":"plan","gate_kind":"design","snapshot":[],"shown":[]}),
            ),
            ("page.published", json!({"name":"gate-plan","url":"u"})),
            // From before the page, then words that are not in the message, then a turn that is none.
            word_line(1, "I approve it early", 2, "plan"),
            ("human.turn", json!({"text":"I approve the plan."})),
            word_line(5, "I approve everything", 2, "plan"),
            word_line(2, "I approve the plan", 0, "plan"),
            word_line(99, "I approve the plan", 0, "plan"),
            word_line(5, "I approve the plan", 2, "plan"),
        ]);
        let st = replay_log(&log);
        assert_eq!(st.human_words.iter().copied().collect::<Vec<_>>(), [9]);
        assert_eq!(st.ignored.len(), 4, "{:?}", st.ignored);
        assert!(!st.turns[0].used && st.turns[1].used);
    }

    #[test]
    fn a_turn_makes_one_word_and_no_second() {
        let opened = |gate: &str| {
            let line = json!({"gate":gate,"gate_kind":"design","snapshot":[],"shown":[]});
            ("gate.opened", line)
        };
        let log = log_of(&[
            opened("a"),
            ("page.published", json!({"name":"gate-a","url":"u"})),
            opened("b"),
            ("page.published", json!({"name":"gate-b","url":"u"})),
            ("human.turn", json!({"text":"I approve it"})),
            word_line(5, "I approve it", 0, "a"),
            word_line(5, "I approve it", 0, "b"),
        ]);
        let st = replay_log(&log);
        assert_eq!(st.human_words.iter().copied().collect::<Vec<_>>(), [6]);
        assert_eq!(st.ignored.len(), 1);
    }

    #[test]
    fn a_simulated_word_counts_for_nothing_with_or_without_a_run() {
        let simulated = |turn: Option<u64>| {
            let act = json!({"act": "approve_gate", "gate": "plan", "except": []});
            let mut line =
                json!({"simulated": true, "run": "run-1", "quote": "", "after": 0, "acts": [act]});
            if let Some(turn) = turn {
                line["turn"] = json!(turn);
            }
            ("word.recorded", line)
        };
        let log = log_of(&[
            ("human.turn", json!({"text":"Tell me about the plan"})),
            (
                "testmode.grant",
                json!({"run":"run-1","turn":1,"quote":"Tell me about the plan"}),
            ),
            ("run.start", json!({"run":"run-1"})),
            simulated(None),
            simulated(Some(1)),
        ]);
        let st = replay_log(&log);
        assert!(st.human_words.is_empty(), "{:?}", st.human_words);
        assert!(st.ignored.len() >= 2, "{:?}", st.ignored);
    }
}

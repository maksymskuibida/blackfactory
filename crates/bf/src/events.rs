//! The append-only run log and the state replayed from it.
//!
//! One JSON object per line in `factory/log/events.jsonl`. Every event carries a
//! sequence number, the hash of the previous event, and its own hash, so any
//! edit or deletion of a past line breaks the chain and is reported.
//! State is never stored: it is always replayed from the log. The one replay remembered, of the
//! workspace log, is used only while the log still begins with the very bytes it was made from (`memo`).

pub mod head;
mod memo;
pub(crate) mod parts;
pub(crate) mod sidecar;
pub mod workspace;

pub use head::{
    create_head, ensure_head, read_head, read_head_at, read_note, set_commits, update_head,
    write_head, write_head_at, write_note, write_note_accepted, Head, Place, RepoHead,
};
pub use workspace::{replay_workspace, workspace_count, WorkspaceState};

/// See `memo::seed_workspace`.
pub fn seed_workspace_memo(p: &Project) {
    memo::seed_workspace(p);
}

pub(crate) use crate::decisions::decision_turn_ok;
pub use crate::decisions::{caution, check_decision, Decide, Words};

use crate::refusal::{refuse, R};
use crate::store::Project;
use crate::strings;
use crate::util;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;

/// The gates of the design phase: a test-mode grant may satisfy these before a run starts.
pub const DESIGN_GATES: &[&str] = &["idea", "requirements", "ui", "architecture", "plan"];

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
    #[derive(Clone, PartialEq, Eq, Debug)]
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

/// How many log loads this thread asked for and how many really read a file (a test build only).
#[cfg(feature = "test_seam")]
pub fn load_counts() -> (u64, u64) {
    remembered::counts()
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

        /// Close the gate and wait, up to `limit`, until no write is under way. Whether none is.
        pub fn close(&self, limit: Duration) -> bool {
            self.closed.store(true, SeqCst);
            let start = Instant::now();
            loop {
                if self.writing.load(SeqCst) == 0 {
                    return true;
                }
                if start.elapsed() >= limit {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    static GATE: Gate = Gate::new();

    /// How long a write that comes after the close waits for the end of the process before it is refused.
    const AFTER_CLOSE: Duration = Duration::from_secs(60);

    pub(crate) fn enter() -> super::R<Writing<'static>> {
        GATE.enter(AFTER_CLOSE)
            .ok_or_else(|| crate::refusal::from_key("events.ending.closed", &[]))
    }

    /// Close the appends of this process before it ends; waits up to `limit` for one under way.
    pub fn close(limit: Duration) -> bool {
        GATE.close(limit)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_close_waits_for_the_write_under_way_and_no_write_starts_after_it() {
            let gate = Gate::new();
            let w = gate.enter(Duration::ZERO).expect("open gate");
            assert!(
                !gate.close(Duration::from_millis(30)),
                "a write under way keeps the close waiting"
            );
            drop(w);
            assert!(gate.close(Duration::from_millis(30)));
            assert!(gate.enter(Duration::from_millis(60)).is_none());
        }

        #[test]
        fn timing_a_write_after_the_close_waits_its_limit_before_it_is_refused() {
            let gate = Gate::new();
            assert!(gate.close(Duration::from_millis(30)));
            let t = Instant::now();
            assert!(gate.enter(Duration::from_millis(60)).is_none());
            assert!(
                t.elapsed() >= Duration::from_millis(60),
                "a late write waits"
            );
        }

        #[test]
        fn a_close_ends_the_wait_of_a_write_on_another_thread() {
            let gate = std::sync::Arc::new(Gate::new());
            let g = gate.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let w = std::thread::spawn(move || {
                let _w = g.enter(Duration::ZERO).unwrap();
                tx.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(50));
            });
            rx.recv().unwrap();
            assert!(gate.close(Duration::from_secs(20)));
            w.join().unwrap();
        }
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
    if key.is_none() && !body.trim().is_empty() {
        chain_ok = false;
        chain_error = Some(strings::t("sweep_core.events.load_log_unlocked.1", &[]).to_string());
    }
    let want_name = place.seal_name(p);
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
                        &[("v1", &(i + 1).to_string())],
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
                    &[("count", &count.to_string())],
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

fn tail_refused(what: String) -> crate::refusal::Fail {
    crate::refusal::from_key("events.tail.refused", &[("what", &what)])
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
            return Err(tail_refused(strings::t(
                "events.tail.changed",
                &[("seq", &(from.count + i as u64 + 1).to_string())],
            )));
        };
        let seq = from.count + i as u64 + 1;
        let prev_ok = m.get("prev").and_then(|v| v.as_str()) == Some(prev.as_str());
        if i == 0 && !prev_ok {
            return Ok(None);
        }
        let seq_ok = m.get("seq").and_then(|v| v.as_u64()) == Some(seq);
        let named = m.get(head::PLACE_KEY).and_then(|v| v.as_str());
        if !(self_ok && seq_ok && prev_ok && named == want_name.as_deref()) {
            return Err(tail_refused(strings::t(
                "events.tail.changed",
                &[("seq", &seq.to_string())],
            )));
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

/// The event with sequence `seq`, found in its closed part or in the open part, so a position a receipt
/// or a page names reads after a rotation. The line is returned only when its seal holds (the HMAC with
/// the key over its own `prev`, its sequence and the place it names), and a closed part is taken from the
/// `log.rotated` events that name it, from the open part's first line back, and read only when its length
/// and SHA-256 are the ones the event carries. None when no part holds it, and also when the line or the
/// part does not check: a caller that must tell a forged event from a missing one takes `load_whole`.
pub fn event_at(p: &Project, place: Place, seq: u64) -> R<Option<Value>> {
    use std::io::{BufRead, BufReader};
    if seq == 0 {
        return Ok(None);
    }
    let Some(key) = p.read_key() else {
        return Ok(None);
    };
    let _guard = place.lock_shared(p).ok();
    let _hold = crate::loadstats::hold();
    let file = match fs::File::open(place.log_path(p)) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    let mut read = 0u64;
    let got = reader.read_line(&mut line)?;
    read += got as u64;
    let first_line = line.clone();
    let base = parts::first_seq_of(line.as_bytes());
    let in_open = base.is_some_and(|b| b <= seq);
    let found = match base {
        Some(base) if base <= seq => {
            let mut hit = None;
            let mut cur = line;
            for _ in base..seq {
                cur.clear();
                let got = reader.read_line(&mut cur)?;
                read += got as u64;
                if got == 0 {
                    break;
                }
            }
            if !cur.is_empty() {
                hit = sealed_line(p, place, &key, &cur, seq);
            }
            hit
        }
        _ => None,
    };
    // The open part has no cached length: every byte of it read here lies before one.
    crate::loadstats::bump_at(crate::loadstats::Kind::LogBytesBeforeCached, place, read);
    if found.is_some() || in_open {
        return Ok(found);
    }
    Ok(parts::event_in_parts(p, place, seq, &key, &first_line))
}

/// The event a line holds when it is the one with sequence `seq` and its seal holds: the HMAC with the key
/// over its own `prev`, its place name and its sequence, as `check_tail` checks a line.
pub(crate) fn sealed_line(
    p: &Project,
    place: Place,
    key: &str,
    line: &str,
    seq: u64,
) -> Option<Value> {
    crate::loadstats::hold_parsed(1);
    let v: Value = serde_json::from_str(line.trim_end()).ok()?;
    let prev = v.get("prev")?.as_str()?.to_string();
    let (mut evs, _) = check_tail(p, place, line.trim_end(), key, seq.checked_sub(1)?, &prev)?;
    evs.pop().filter(|e| e["seq"].as_u64() == Some(seq))
}

/// The steps that must take the whole check, `load_whole`, whatever a cache holds (D-229): each calls it
/// and reads its receipts from their files.
pub const WHOLE_CHECK_STEPS: &[&str] = &[
    "bf log --verify",
    "bf doctor",
    "bf gate approve",
    "bf gate reject",
    "bf checkpoint close",
    "bf run stop",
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
    let log = load_whole(p, Place::Workspace)?;
    refuse_unsound(
        log.chain_ok,
        log.chain_error.as_deref(),
        log.head_error.as_deref(),
    )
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

/// Every event kind this version adds to the list (C-4): spaces, intents, sessions, rules, the
/// changes of a space's files, code knowledge, costs and fix designs. A kind of today is not here.
pub const NEW_KINDS: &[&str] = &[
    "space.created",
    "space.archived",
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
];

/// The event kinds that change what the unit map shows: a unit's state, a checkpoint's state or the
/// plan. A kind that moves only a pause mark, a cost, a base commit, a hold or a setting of the run is
/// left out: the map draws none of them (a test holds the list to what the map draws).
/// A record put changes the plan without an event of its own before the plan is approved, and
/// afterwards only through an amendment, so the amendment's events stand for it.
pub const MAP_EVENTS: &[&str] = &[
    "unit.start",
    "unit.report",
    "unit.land",
    "unit.park",
    "unit.release",
    "unit.unblock",
    "unit.order",
    "unit.finding.accept",
    "checkpoint.close",
    "checkpoint.sync",
    "checkpoint.sync.open",
    "checkpoint.sync.built",
    "checkpoint.sync.reviewed",
    "checkpoint.sync.park",
    "checkpoint.sync.block",
    "checkpoint.sync.unblock",
    "checkpoint.sync.release",
    "checkpoint.sync.abort",
    "checkpoint.fix.open",
    "checkpoint.fix.built",
    "checkpoint.fix.blocked",
    "checkpoint.fix.park",
    "checkpoint.fix.release",
    "checkpoint.fix.abort",
    "checkpoint.fix.done",
    "checkpoint.review.open",
    "checkpoint.review.done",
    "checkpoint.review.release",
    "amend.checkpoint",
    "amend.checkpoint.clear",
    "amend.approve",
    "amend.withdraw",
];

/// Whether an event of this kind changes what the unit map shows.
pub fn changes_map(kind: &str) -> bool {
    MAP_EVENTS.contains(&kind)
}

/// The revision of the live map page: a page published with this revision redraws itself from the data
/// rows a push writes into its database. A page recorded with an older revision (or none) is republished
/// whole instead. It equals `MAP_LIVE_REV` in `views/templates/parts/map.html`; a test holds the two together.
pub const MAP_LIVE_REV: u64 = 2;

/// The log position an event brings the unit map up to, when it is a "map updated" event. This is the one
/// place that says which events count: a publish of the `map` page (it covers its own position) and a
/// data push (`map.pushed`, it covers the position its data was built at). The map is behind when a
/// `MAP_EVENTS` event comes after the highest such position. To add another way of updating the map,
/// add its kind here.
pub fn map_updated_at(ev: &Value, seq: u64) -> Option<u64> {
    match ev["kind"].as_str()? {
        "page.published"
            if ev["name"].as_str() == Some("map")
                && !ev["url"].as_str().unwrap_or("").is_empty() =>
        {
            Some(seq)
        }
        "map.pushed" => Some(ev["covers"].as_u64().unwrap_or(0).min(seq)),
        _ => None,
    }
}

/// Set when this process appended an event that changes the map.
static MAP_TOUCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this process appended an event that changes the map since the last call.
pub fn take_map_touched() -> bool {
    MAP_TOUCHED.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// Where an event is appended: to the log of an intent, or to the workspace log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Intent { space: String, intent: String },
    Workspace,
}

impl Scope {
    /// The scope of the intent a context names, or the workspace when it names none.
    pub fn of(ctx: &crate::session::Ctx) -> Scope {
        match &ctx.intent {
            Some(i) => Scope::Intent {
                space: ctx.space.clone(),
                intent: i.clone(),
            },
            None => Scope::Workspace,
        }
    }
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
        if kind == "message.used"
            || !crate::decisions::judges_event(kind, data)
            || data.get("log").is_some()
            || data.get("simulated").and_then(|s| s.as_bool()) == Some(true)
        {
            continue;
        }
        // Every field the replay passes to `decision_turn_ok`: the event's own `turn`, and the `human.turn`
        // of a fix opened by a pick (K-11 finding f1.1).
        let cited = [
            data.get("turn"),
            data.get("human").and_then(|h| h.get("turn")),
        ];
        for turn in cited.into_iter().flatten().filter_map(|t| t.as_u64()) {
            let marked = log
                .events
                .iter()
                .any(|e| e["kind"] == "message.used" && e["turn"].as_u64() == Some(turn));
            // A decision of this log that already used the turn is found by the replay of the log as
            // loaded under the lock (K-11 finding r6.2): the check and the append are one step.
            // The message a batch of one command settles several findings with is free to that batch's
            // own events; any other event of the log that cites it has used it.
            let own = crate::decisions::batch_turn() == Some(turn);
            let used = if own {
                marked
                    || log.events.iter().any(|e| {
                        e["batch"].as_u64() != Some(turn)
                            && [e.get("turn"), e.get("human").and_then(|h| h.get("turn"))]
                                .into_iter()
                                .flatten()
                                .any(|t| t.as_u64() == Some(turn))
                            && crate::decisions::judges_event(e["kind"].as_str().unwrap_or(""), e)
                    })
            } else {
                marked || {
                    let st = replayed.get_or_insert_with(|| replay_log(log));
                    st.turns.iter().any(|t| t.seq == turn && t.used)
                }
            };
            if used {
                return Err(crate::refusal::from_key("decisions.quote_used", &[]));
            }
        }
    }
    Ok(())
}

/// The event kinds that change no part of the guard table (C-48, D-232): a closed list, so a kind that
/// is added counts as a guard input until a test of the table says otherwise.
pub const NO_GUARD_INPUT_KINDS: &[&str] = &["human.turn.rejected", "cost.recorded"];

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
    pub fn quiet_turn(data: Value) -> Item {
        Item {
            kind: "human.turn".to_string(),
            data,
            quiet: true,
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

/// The work an append leaves for the end of the command (C-48).
struct Due {
    p: Project,
    summary: bool,
    holds: bool,
    /// The guard table renewal after an append failed and waits for the end of the command.
    guard: bool,
    /// The state the context folded to after its last append, and the head it stands at: the summary is
    /// written from it with no read of the log.
    state: Option<(State, u64, String)>,
}

static DUE: std::sync::Mutex<Vec<Due>> = std::sync::Mutex::new(Vec::new());

fn leave_due(p: &Project, summary: bool, holds: bool, guard: bool) {
    let mut d = DUE.lock().unwrap_or_else(|e| e.into_inner());
    match d.iter_mut().find(|x| {
        x.p.log_path() == p.log_path() && x.p.workspace_log_path() == p.workspace_log_path()
    }) {
        Some(x) => {
            x.summary |= summary;
            x.holds |= holds;
            x.guard |= guard;
            // A later append makes the state handed before it older than the log.
            x.state = None;
        }
        None => d.push(Due {
            p: p.clone(),
            summary,
            holds,
            guard,
            state: None,
        }),
    }
}

/// Hand the state a context folded to, and the head it stands at, to the after-append work its append left
/// due, so the end of the command writes the summary from it and reads no log. The last one handed is the
/// one kept; none is kept when no work is due for this log.
pub fn hand_state(p: &Project, st: State, at: &CachedHead) {
    let mut d = DUE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = d.iter_mut().find(|x| {
        x.p.log_path() == p.log_path() && x.p.workspace_log_path() == p.workspace_log_path()
    }) {
        if x.summary {
            x.state = Some((st, at.count, at.last_hash.clone()));
        }
    }
}

/// The after-append work, once per command: the summary write and the observation of holds that the
/// short appends of the command left due (C-48), the counter moves that failed after a write that was
/// durable (`inputsgen::settle_due`), and a guard renewal that failed after an append: the events are
/// durable by then, so the failure is the command's late failure, returned here and never as a failed
/// append. Called by `cli::run_command` after the command, also after an error.
///
/// A command that ends the process with `std::process::exit` skips it. None of those sites appends
/// through the short section at this checkpoint: the section (`append_items_at`) has no production caller
/// but `Cx`, and `Cx` has none before the arms that build the context (U-237), which must route an exit
/// through this function; the base path does its after-append work inline.
pub fn after_command() -> R<()> {
    let mut late: R<()> = Ok(());
    let due: Vec<Due> = std::mem::take(&mut *DUE.lock().unwrap_or_else(|e| e.into_inner()));
    for d in due {
        if d.summary {
            match &d.state {
                // Written only while the head is the one the state was folded to; otherwise nothing is
                // written and the next reader of the summary builds it.
                Some((st, count, hash)) => {
                    crate::summary::write_from_state(&d.p, st, (*count, hash.as_str()));
                }
                None => {
                    if let Ok(log) = load_log(&d.p) {
                        if log.chain_ok && log.head_error.is_none() {
                            crate::summary::write_after_append(&d.p, &log);
                        }
                    }
                }
            }
        }
        if d.holds {
            let _ = crate::run::observe_holds(&d.p);
        }
        if d.guard {
            if let Err(e) = d.p.write_guard() {
                if late.is_ok() {
                    late = Err(e);
                }
            }
        }
    }
    if let Err(e) = crate::inputsgen::settle_due() {
        if late.is_ok() {
            late = Err(e.into());
        }
    }
    late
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
    match append_core(p, place, items, known, None)? {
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
    append_core(p, place, items, None, Some(cached))
}

/// Whether any item judged by a message of the log needs the log's events for its check.
fn needs_log_events(items: &[Item]) -> bool {
    items.iter().any(|i| {
        i.kind != "message.used"
            && crate::decisions::judges_event(&i.kind, &i.data)
            && i.data.get("log").is_none()
            && i.data.get("simulated").and_then(|s| s.as_bool()) != Some(true)
            && [
                i.data.get("turn"),
                i.data.get("human").and_then(|h| h.get("turn")),
            ]
            .into_iter()
            .flatten()
            .any(|t| t.as_u64().is_some())
    })
}

fn append_core(
    p: &Project,
    place: Place,
    items: Vec<Item>,
    known: Option<&Log>,
    cached: Option<&CachedHead>,
) -> R<Appended> {
    if let Some(bad) = items.iter().find(|i| i.quiet && i.kind != "human.turn") {
        return Err(quiet_refused(&bad.kind));
    }
    let log_path = place.log_path(p);
    if let Some(dir) = log_path.parent() {
        fs::create_dir_all(dir)?;
    }
    let lock = place.lock(p)?;
    let hold = crate::loadstats::hold();
    let key = p.read_key().ok_or_else(|| {
        refuse(
            strings::t("sweep_core.events.append_many_at.1", &[]),
            strings::t("sweep_core.events.append_many_at.2", &[]),
            &[
                &strings::t("sweep_core.events.append_many_at.3", &[]),
                &strings::t("sweep_core.events.append_many_at.4", &[]),
            ],
            strings::t("sweep_core.events.append_many_at.5", &[]),
        )
    })?;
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
                    if needs_log_events(&items) || crate::turn_spool::has_pending(p) {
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
    let plain: Vec<(String, Value)> = items
        .iter()
        .map(|i| (i.kind.clone(), i.data.clone()))
        .collect();
    if let Some(l) = &whole {
        refuse_used_message(l, &plain)?;
    }
    // The human's messages the prompt hook wrote to the spool and not yet to this log go first, under
    // the same lock: a message keeps its place before anything written after it.
    let (spooled, spooled_done) = match &whole {
        Some(l) => crate::turn_spool::pending_for(p, place, &key, l),
        None => (Vec::new(), Vec::new()),
    };
    let own = items.len();
    let mut quiets: Vec<bool> = vec![false; spooled.len()];
    quiets.extend(items.iter().map(|i| i.quiet));
    let mut items: Vec<(String, Value)> = spooled
        .iter()
        .map(|(_, k, d)| (k.clone(), d.clone()))
        .chain(plain)
        .collect();
    let spooled_n = items.len() - own;
    if items.is_empty() {
        for f in &spooled_done {
            let _ = fs::remove_file(f);
        }
        return Ok(Appended::Done(Vec::new()));
    }
    if let Some(b) = crate::decisions::batch_turn() {
        for (_, data) in items.iter_mut() {
            let cites = [
                data.get("turn"),
                data.get("human").and_then(|h| h.get("turn")),
            ]
            .into_iter()
            .flatten()
            .any(|t| t.as_u64() == Some(b));
            if cites {
                data["batch"] = json!(b);
            }
        }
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
        // The event that begins a wait holds the hash of what the human is shown (C-10, TH-6).
        if place == Place::Intent {
            if let Some(h) = crate::waits::begin_hash(kind, data) {
                m.insert("shown_hash".into(), json!(h));
            }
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
    if kinds.iter().any(|k| changes_map(k)) {
        MAP_TOUCHED.store(true, std::sync::atomic::Ordering::SeqCst);
    }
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
    if healthy {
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
    let mut summary_due = false;
    if healthy && !warm {
        if let Some(log) = whole {
            // The log already read, with the new lines as a load would read them back: no second read
            // of the file, by the summary (D-63) or by the next load of this process.
            let old_count = log.events.len() as u64;
            let old_last = log.last_hash.clone();
            let mut full = log;
            let checked = check_tail(p, place, &line, &key, old_count, &old_last);
            match &checked {
                Some((evs, last)) => {
                    full.events.extend(evs.iter().cloned());
                    full.last_hash = last.clone();
                }
                None => full
                    .events
                    .extend(stored.iter().cloned().map(Value::Object)),
            }
            full.valid_len += line.len();
            full.file_len = full.valid_len;
            if checked.is_some() {
                remembered::keep_written(p, place, &full);
            }
            if place == Place::Intent {
                if cached.is_some() {
                    summary_due = true;
                } else {
                    crate::summary::write_after_append(p, &full);
                }
            }
        }
    } else if healthy && place == Place::Intent {
        summary_due = true;
    }
    drop(hold);
    drop(lock);
    // The conductor mark is set once the log's lock is let go, so the renewal of the guard table, which
    // takes the workspace lock that ranks before it, is not refused (D-51, D-53).
    crate::session::note_event_kinds(p, &kinds);
    let holds_due = place == Place::Intent && kinds.iter().any(|k| can_change_hold(k));
    if cached.is_some() {
        // A short append leaves the summary and the hold observation for the end of the command.
        // An append that moved `input_seq` renews the guard table, outside the lock. The events are
        // durable: a failed renewal is left due for the end of the command and never read as a failed
        // append, which a retrying caller would write twice.
        let guard_failed = input.is_some() && p.write_guard().is_err();
        if summary_due || holds_due || guard_failed {
            leave_due(p, summary_due, holds_due, guard_failed);
        }
    } else if holds_due {
        // After an event that can start or end a hold, the engine logs the change (never after a hold event).
        let _ = crate::run::observe_holds(p);
    }
    // A caller with events of its own gets its own events back; a drain alone gets the messages it wrote.
    let skip = if own == 0 { 0 } else { spooled_n };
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
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Gate {
    pub id: String,
    pub kind: String,
    pub refr: Option<String>,
    pub round: u32,
    pub open_seq: u64,
    pub open_at: String,
    pub status: String,
    pub simulated: bool,
    pub decided_seq: Option<u64>,
    pub turn: Option<u64>,
    pub note: String,
    /// The words of the human's message that were taken as the decision.
    pub quote: String,
    /// The whole message of the human that the decision rests on.
    pub message: String,
    /// A visible caution about the message (see `caution`); empty when there is none.
    pub caution: String,
    /// What the transcript said about the human's message when it was recorded (information only).
    pub transcript: String,
    pub snapshot: Value,
    /// The gate was opened by an engine that marks the tests rule (R-62, F-151).
    pub tests_rule: bool,
    /// For a round the engine closed because an approved amendment changed its records: that
    /// amendment's ID (status `superseded`). Empty otherwise.
    pub superseded_by: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Run {
    pub id: String,
    pub start_seq: u64,
    pub start_at: String,
    pub test_mode: bool,
    pub ended: bool,
    pub simulated_used: bool,
    /// The checks switched off for this run, with the reason for each: the project default when the
    /// run started, then what the human confirmed for this run.
    pub checks_off: BTreeMap<String, String>,
    /// The wave checks this run uses, as the human confirmed them: `{source, checks}` where `source` is
    /// `default`, `override` or `none`. None until the human decides at the plan stage.
    pub wave: Option<Value>,
    /// The checks every unit must pass in this run: `{mode, checks}` where `mode` is `project`,
    /// `override` or `none`. None until the human decides at the plan stage.
    pub unit_checks: Option<Value>,
}

/// A proposal about the wave checks or the checks every unit must pass, shown to the human before they
/// are asked. `topic` is `wave` or `unitchecks`.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SettingProposal {
    pub seq: u64,
    pub topic: String,
    /// `run`, `default` (wave checks only) or `both`.
    pub scope: String,
    pub value: Value,
    pub run: String,
    pub used: bool,
}

/// A wave check run: for a checkpoint and a wave, the content it ran on and how it ended.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct WaveRun {
    pub checkpoint: String,
    pub wave: u32,
    pub content: String,
    /// `running`, `passed`, `failed` or `stale` (units landed while it ran, so it counts for nothing).
    pub state: String,
    pub failed: Vec<Value>,
    pub start_seq: u64,
    pub start_at: String,
    pub receipts: Vec<String>,
}

/// One change of the check settings: a check name and, when it is switched off, the reason.
/// `None` switches the check on.
pub type CheckChange = (String, Option<String>);

/// A proposal of check settings that was shown to the human before they were asked.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CheckProposal {
    pub seq: u64,
    /// `run`, `default` or `both`.
    pub scope: String,
    pub changes: Vec<CheckChange>,
    /// The run that was active when the proposal was made; empty when none.
    pub run: String,
    /// True once a setting recorded it: a proposal is confirmed only once.
    pub used: bool,
}

pub fn changes_to_json(c: &[CheckChange]) -> Value {
    Value::Array(
        c.iter()
            .map(|(n, r)| json!({"check": n, "off": r}))
            .collect(),
    )
}

pub fn changes_from_json(v: &Value) -> Vec<CheckChange> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|x| {
                    (
                        x["check"].as_str().unwrap_or("").to_string(),
                        x["off"].as_str().map(|s| s.to_string()),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn apply_changes(off: &mut BTreeMap<String, String>, changes: &[CheckChange]) {
    for (n, r) in changes {
        if crate::checks::by_name(n).is_none() {
            continue;
        }
        match r {
            Some(r) if !r.trim().is_empty() => {
                off.insert(n.clone(), r.clone());
            }
            Some(_) => {}
            None => {
                off.remove(n);
            }
        }
    }
}

/// A grant of files beyond a unit's list, as the log has it (R-84).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ScopeGrant {
    pub n: u32,
    pub seq: u64,
    pub at: String,
    /// `{path, why, patch}` for each file.
    pub files: Vec<Value>,
    /// `{path, mark}` for each marked file.
    pub marks: Vec<Value>,
    /// The log position of the request this grant answers.
    pub request: u64,
    /// The human's words and the time, when the grant was withdrawn.
    pub withdrawn: Option<(String, String)>,
    /// Whether the unit was sent back to undo changes the grant allowed.
    pub undo: bool,
}

/// An open request of a builder for files beyond its unit's list.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ScopeReq {
    pub seq: u64,
    pub at: String,
    pub from: String,
    pub files: Vec<Value>,
}

/// Everything the log says about a unit's files beyond its list.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ScopeSt {
    pub open: Option<ScopeReq>,
    pub grants: Vec<ScopeGrant>,
    /// Requests refused as an extension or by a hard rule: `{seq, at, refusal, files}`.
    pub refused: Vec<Value>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct UnitSt {
    pub state: String,
    pub rounds: u32,
    pub started_at: String,
    pub last_seq: u64,
    pub last_at: String,
    pub cost: f64,
    pub parked_reason: String,
    /// Failing check runs and blocked reports since the unit last went to review or was released.
    pub attempts: u32,
    /// The state before it was blocked or parked, so a release can put it back to work.
    pub prev_state: String,
    /// Whether the unit's park is a parked review (its round limit, or a park while it was in review): only
    /// then are its findings the human's to accept (R-71, R-95).
    pub parked_in_review: bool,
    pub landed_hash: String,
    pub landed_run: String,
    /// The amendment that last sent this unit back to work.
    pub reopened_by: String,
    /// The commit of the checkpoint branch the unit's branch was cut from.
    pub base_commit: String,
    pub notes: Vec<String>,
    /// The note of the report that last blocked the unit; empty when that report had none.
    pub blocked_note: String,
    /// Every review round: number, the content it judged, its commit and what it covered.
    pub review_rounds: Vec<Value>,
    /// Paused by the human (`unit.pause`), until `unit.resume`.
    pub paused: bool,
    /// Set when a blocked unit is to be reconsidered (A-73).
    pub reconsider: bool,
    /// The finding IDs of the unit's reviews that are neither fixed nor accepted (D-91).
    pub open_findings: Vec<String>,
    /// The log position of the report that closed the unit's latest review round; 0 while none did.
    pub review_seq: u64,
    /// The level each finding of the unit's reports was filed with, as its report event kept it (D-98).
    /// A finding of a report that kept none has no entry.
    pub finding_levels: BTreeMap<String, String>,
    /// The review round whose report filed each finding of the unit.
    pub finding_rounds: BTreeMap<String, u32>,
}

/// A finding the human accepted in their own words, of a unit's review or of a checkpoint fix's review (D-91).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Accepted {
    /// `unit` or `fix`.
    pub scope: String,
    /// The unit, or the checkpoint of the fix.
    pub subject: String,
    /// The finding's ID for a unit; empty for a fix.
    pub id: String,
    /// For a fix: the review round and the finding's number inside it, from 1.
    pub round: u32,
    pub index: u32,
    /// The finding's level (its severity); empty when the log does not say.
    pub level: String,
    /// The log position of the human's message, its words as quoted, and the log position of the accept.
    pub turn: u64,
    pub quote: String,
    pub seq: u64,
    /// For a fix: the log position of the opening of the fix the accept was given for, so an accept can
    /// never be taken for a finding of another fix. 0 for a unit.
    pub fix_open: u64,
    /// `judge` when the judge accepted the finding (R-75); empty for the human's own accept. The quote of
    /// such an accept is the judge's reason, and `turn` is 0.
    pub by: String,
    /// The log position of the judge's verdict that the accept stands on; 0 for the human's.
    pub judge_seq: u64,
}

/// A grant of files to a checkpoint fix: for each file its path, the reason and the patch the reviewer saw.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct FixGrant {
    pub files: Vec<String>,
    pub reasons: Vec<String>,
    pub patches: Vec<String>,
    pub seq: u64,
}

/// One repository of an open sync: where the checkpoint branch stood before, the main branch's commit
/// being taken in, and the files left in conflict (none when the merge was clean).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SyncRepo {
    pub repo: String,
    pub main: String,
    pub before: String,
    pub files: Vec<String>,
    pub merge: String,
    /// Patterns of the files the resolver may change here: what either side changed since the merge
    /// base, and new test files beside them.
    pub allowed: Vec<String>,
}

/// A sync of the main branch into a checkpoint that stopped at a conflict, while agents resolve it.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SyncOpen {
    pub checkpoint: String,
    pub repos: Vec<SyncRepo>,
    /// `resolve` (a builder works), `review` (a reviewer judges), `blocked` (the conductor judges the
    /// resolver's reason, U-103) or `parked` (the human decides).
    pub phase: String,
    pub rounds: u32,
    pub reason: String,
    pub findings: Vec<Value>,
    pub open_seq: u64,
    /// The seq of the event that parked the sync last; 0 while it never parked.
    pub park_seq: u64,
    /// The newest receipt on file when the sync started: receipts after it count for the joined content.
    pub floor: u64,
    /// The checkpoint checks that failed on the joined content when the sync opened.
    pub failed: Vec<Value>,
    /// How many times the conductor put the resolver back to work since the human's last own act (U-103).
    pub unblocks: u32,
    /// The seq of the resolver's blocked report that left the sync in `blocked`; 0 while it is not.
    pub block_seq: u64,
    /// The seq of the conductor's `wait` judgment of that blocked report; 0 with none.
    pub wait_seq: u64,
}

/// A checkpoint fix that was aborted.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CkFixAbort {
    pub checkpoint: String,
    /// The (round, number) of each finding the aborted fix was opened for.
    pub ids: Vec<(u32, u32)>,
    pub seq: u64,
    /// The folder under the evidence folder that holds the work the fix left; empty when none was saved.
    pub saved: String,
}

/// A fix of a checkpoint that failed a check or drew findings: a builder works in the checkpoint's own
/// working copy, a reviewer judges it, and the checkpoint's checks run again.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CkFixOpen {
    pub checkpoint: String,
    /// `check` (a check failed) or `review` (the checkpoint review filed findings).
    pub source: String,
    /// `fix` (a builder works), `review` (a reviewer judges), `parked` or `gap` (the human decides).
    pub phase: String,
    /// Review rounds that ended in findings.
    pub rounds: u32,
    /// Failing check runs and blocked reports since the fix opened or was released.
    pub attempts: u32,
    pub reason: String,
    /// The notes of the builder's blocked reports over checks marked `unreachable` (D-110): the fix stayed
    /// in its phase, and each report counted as an attempt.
    pub blocked_notes: Vec<String>,
    /// What is missing, when the fix is a plan gap.
    pub missing: Vec<String>,
    /// The findings the builder has to fix now.
    pub findings: Vec<Value>,
    /// The failing checks the builder has to fix now: check, command, exit, tail.
    pub failed: Vec<Value>,
    /// Patterns of the files the fix may change, and the test folders where it may add new test files.
    pub allowed: Vec<String>,
    pub test_dirs: Vec<String>,
    pub units: Vec<String>,
    /// Where each repository's checkpoint branch stood when the fix opened: (repository, commit).
    pub before: Vec<(String, String)>,
    /// The content of the checkpoint when the fix opened.
    pub content: String,
    pub open_seq: u64,
    /// The seq of the latest event that parked the fix; 0 while it was never parked.
    pub park_seq: u64,
    /// The seq of the event that put the fix in `gap`; 0 while it is not.
    pub gap_seq: u64,
    /// The seq of the event right after which the fix went from `gap` back to `fix`; 0 when it never did (R-81).
    pub gap_left: u64,
    /// What set the fix off, as the opening event recorded it: the failed checks, or the findings.
    pub origin_failed: Vec<Value>,
    pub origin_findings: Vec<Value>,
    /// The round and the number inside the round (from 1) of each finding the fix was opened for. Empty for
    /// a fix opened before the pairs were recorded, and for a fix that no review finding opened.
    pub origin_ids: Vec<(u32, u32)>,
    /// Every review round: number, the content it judged, the commits, what it covered, its outcome.
    pub rounds_log: Vec<Value>,
    /// The findings of every earlier round, with the round they were filed in.
    pub history: Vec<Value>,
    /// The wave a wave fix is for; 0 for every other fix.
    pub wave: u32,
    /// The opening event cites a human turn of its own (a pick with words).
    pub own_turn: bool,
    /// The files the fix's builder asked for, while the phase is `scope`: `{path, why, patch}` each.
    pub request: Vec<Value>,
    /// Files granted to this fix, in order.
    pub grants: Vec<FixGrant>,
    /// Requests refused: `{seq, files, refusal}`.
    pub refused: Vec<Value>,
    /// The folder of the saved work this fix started from; empty when it started clean.
    pub from_saved: String,
    /// The (review round, log position of its report) of each review round of this fix.
    pub round_seqs: Vec<(u32, u64)>,
    /// Whether the fix is parked (or `low`) by its review's findings: only then are they the human's to
    /// accept. A fix parked by a failing attempt or by `checkpoint.fix.park` is not (R-71, R-95).
    pub parked_in_review: bool,
    /// The findings of this fix's review the human accepted, and the earlier words kept from a fix of the
    /// same checkpoint that was aborted.
    pub accepted: Vec<Accepted>,
    /// The words the human gave to an earlier, aborted fix of the same checkpoint: kept to be shown, never
    /// counted for a finding of this fix (its review rounds and numbers are its own).
    pub inherited: Vec<Accepted>,
    /// Opened under the engine that leaves its findings answered when it ends (R-78, D-160).
    pub confirm: bool,
    /// The findings the human sent to this fix while it waited, with their ids (`r<round>.<number>` or
    /// `<K>-FF-<round>.<number>`) and values (R-79).
    pub added: Vec<(String, Value)>,
    /// The ids of the findings the human filed that joined this fix while it was open: outside the stored
    /// design of the fix (R-81, D-170).
    pub outside_design: Vec<String>,
    /// How many times the builder reported the fix built (R-40): a fix with one is a built fix, whose abort
    /// needs the human's words.
    pub built: u32,
    /// The seq of the latest report of the builder or the reviewer of this fix.
    pub work_seq: u64,
    /// The seq of the latest listing of what an abort would lose; the words of an abort come after it (R-40).
    pub abort_listed: u64,
    /// The findings the human accepted or declined while the fix was open and that the fix had taken (R-57,
    /// D-27): `{id, fate, finding, had_commits, seq}` each.
    pub decided: Vec<Value>,
    /// The step of the fix's design (R-64): `work` while the fix designer works, `ask` while a design with
    /// the word `ask` waits for the human's yes, empty when there is none (a fix with no design step, or
    /// one whose design said `go` or was approved).
    pub design_step: String,
    /// The latest design stored for the fix: `{word, why, items, marked, seq}`; Null before one is reported.
    pub design: Value,
    /// How many designs were reported for this fix.
    pub designs: u32,
    /// The seq of the latest design event, or of the event that sent the design back: the human's words
    /// that approve or turn down a design come after it.
    pub design_seq: u64,
    /// The words that turned a design down and sent it back to the fix designer, with the log position.
    pub design_words: Vec<(u64, String)>,
}

/// A hold the engine logged for a checkpoint: `marked`, `question` or `wave`, what it names, and the seq
/// of the event that started it.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CkHold {
    pub cause: String,
    pub detail: String,
    pub seq: u64,
    /// A `marked` hold whose marks are all `unreachable` (D-110): the human's words still count.
    pub unreachable_only: bool,
    /// A `marked` hold for which the engine opens no fix (`ckfix::opens_fix`: a mark is `unreachable`, or the
    /// failed check is switched off), so its failed marks go to the human at once.
    pub no_fix: bool,
}

/// The human's request that checks of a checkpoint run again, in their own words (`--person-asked`). From its
/// seq on, a receipt written up to `receipt_floor` and a round opened before it no longer settle the check at
/// `content`; a result recorded after it does.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Rerun {
    pub seq: u64,
    pub checkpoint: String,
    pub checks: Vec<String>,
    /// The round sources the checks map to: empty for the checkpoint review, the check id for an audit.
    pub sources: Vec<String>,
    pub content: String,
    pub receipt_floor: u64,
    pub turn: u64,
    pub quote: String,
    pub at: String,
}

/// The human's accept of a blocked check of a checkpoint, in their own words (D-110).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CheckAccept {
    pub seq: u64,
    pub content: String,
    pub mark: String,
    pub reason: String,
    pub turn: u64,
    pub quote: String,
    /// The human skipped the check (`bf checkpoint check <K> --skip`): it holds at any content, and `content`
    /// is empty.
    pub skipped: bool,
}

/// Whether a failed mark of checkpoint `k` at `content` can be put to the human: its fix was turned down (the
/// content is declined) or is parked. Until then the engine opens or keeps the check's fix and gives no
/// `decide-check`, so no words count for the accept (D-110). An `unreachable` mark needs no fix.
pub fn failed_mark_offered(st: &State, k: &str, content: &str) -> bool {
    st.ck_declined.contains(&format!("{k}@{content}"))
        || st.ck_holds.get(k).is_some_and(|h| h.cause == "marked" && h.no_fix)
        // A parked or low fix of any checkpoint: `ckfix::maybe_open` opens nothing while one stands.
        || st
            .ck_fix
            .as_ref()
            .is_some_and(|f| matches!(f.phase.as_str(), "parked" | "low"))
}

/// A reason the human is not being asked about a checkpoint's findings. Each carries what a refusal names.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Hold {
    /// A sync of main into this checkpoint is open (any phase, parked included).
    Sync { checkpoint: String },
    /// A checkpoint fix of this checkpoint is at work (open and not parked, the gap phase included).
    Fix { checkpoint: String },
    /// These checks of the checkpoint are marked failed or unreachable at its content.
    Marked {
        checkpoint: String,
        checks: Vec<String>,
    },
    /// A worker's question on the checkpoint is unanswered.
    Question { checkpoint: String, id: String },
    /// A wave check holds the checkpoint's close.
    Wave { checkpoint: String, reason: String },
    /// `bf next` returns before its checkpoints: the latest plan gate of the run is open or not approved.
    Run { checkpoint: String, gate: RunHold },
    /// The budget cap is reached: `bf next` refuses.
    Budget { checkpoint: String },
}

/// The state of the run in which `bf next` returns before it reaches the checkpoints: the latest plan gate of
/// the active run is not approved.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum RunHold {
    /// The plan gate is open and waits for the human's decision.
    Open { gate: String },
    /// The plan gate is rejected or was never opened.
    NotOpen { rejected: bool },
}

/// `Some` while the latest plan gate of the active run is open, rejected or not yet opened. `bf next` returns
/// before its checkpoint loop exactly then, and `hold` reads the same function.
pub fn run_hold(st: &State) -> Option<RunHold> {
    st.active_run()?;
    match st.latest_gate("plan", None) {
        Some(g) if g.status == "approved" => None,
        Some(g) if g.status == "open" => Some(RunHold::Open { gate: g.id.clone() }),
        Some(g) if g.status == "rejected" => Some(RunHold::NotOpen { rejected: true }),
        // A round superseded by an amendment, or none: the plan gate is not open and not approved.
        Some(_) | None => Some(RunHold::NotOpen { rejected: false }),
    }
}

impl Hold {
    /// The checkpoint the hold is of (for a sync or a fix, that of the sync or the fix).
    pub fn checkpoint(&self) -> &str {
        match self {
            Hold::Sync { checkpoint }
            | Hold::Fix { checkpoint }
            | Hold::Marked { checkpoint, .. }
            | Hold::Question { checkpoint, .. }
            | Hold::Wave { checkpoint, .. }
            | Hold::Run { checkpoint, .. }
            | Hold::Budget { checkpoint } => checkpoint,
        }
    }
    /// The hold in words, for a refusal ("because ...").
    pub fn because(&self) -> String {
        match self {
            Hold::Sync { checkpoint } => strings::t(
                "sweep_core.events.because.1",
                &[("checkpoint", &checkpoint.to_string())],
            ),
            Hold::Fix { checkpoint } => strings::t(
                "sweep_core.events.because.2",
                &[("checkpoint", &checkpoint.to_string())],
            ),
            Hold::Marked { checkpoint, checks } => strings::t(
                "sweep_core.events.because.3",
                &[
                    ("checkpoint", &checkpoint.to_string()),
                    ("v2", &checks.join(", ").to_string()),
                ],
            ),
            Hold::Question { checkpoint, id } => strings::t(
                "sweep_core.events.because.4",
                &[
                    ("checkpoint", &checkpoint.to_string()),
                    ("id", &id.to_string()),
                ],
            ),
            Hold::Wave { checkpoint, reason } => strings::t(
                "sweep_core.events.because.5",
                &[
                    ("checkpoint", &checkpoint.to_string()),
                    ("reason", &reason.to_string()),
                ],
            ),
            Hold::Run { gate, .. } => match gate {
                RunHold::Open { gate } => strings::t(
                    "sweep_core.events.because.6",
                    &[("gate", &gate.to_string())],
                ),
                RunHold::NotOpen { rejected: true } => {
                    strings::t("sweep_core.events.because.7", &[]).to_string()
                }
                RunHold::NotOpen { rejected: false } => {
                    strings::t("sweep_core.events.because.8", &[]).to_string()
                }
            },
            Hold::Budget { .. } => strings::t("sweep_core.events.because.9", &[]).to_string(),
        }
    }
    /// The hold in words of the past, for the note of an ignored event.
    pub fn during(&self) -> String {
        match self {
            Hold::Sync { checkpoint } => strings::t(
                "sweep_core.events.during.1",
                &[("checkpoint", &checkpoint.to_string())],
            ),
            Hold::Fix { .. } => strings::t("sweep_core.events.during.2", &[]).to_string(),
            Hold::Marked { checkpoint, checks } => strings::t(
                "sweep_core.events.during.3",
                &[
                    ("checkpoint", &checkpoint.to_string()),
                    ("v2", &checks.join(", ").to_string()),
                ],
            ),
            Hold::Question { checkpoint, id } => strings::t(
                "sweep_core.events.during.4",
                &[
                    ("checkpoint", &checkpoint.to_string()),
                    ("id", &id.to_string()),
                ],
            ),
            Hold::Wave { checkpoint, reason } => strings::t(
                "sweep_core.events.during.5",
                &[
                    ("checkpoint", &checkpoint.to_string()),
                    ("reason", &reason.to_string()),
                ],
            ),
            Hold::Run { gate, .. } => match gate {
                RunHold::Open { gate } => {
                    strings::t("sweep_core.events.during.6", &[("gate", &gate.to_string())])
                }
                RunHold::NotOpen { .. } => {
                    strings::t("sweep_core.events.during.7", &[]).to_string()
                }
            },
            Hold::Budget { .. } => strings::t("sweep_core.events.during.8", &[]).to_string(),
        }
    }
}

/// A finding of a checkpoint review that the human accepted, or declined with a reason.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CkSettled {
    pub checkpoint: String,
    pub round: u32,
    /// The finding's number inside its round, from 1.
    pub index: u32,
    /// `accepted` or `declined`.
    pub fate: String,
    pub reason: String,
    /// `judge` when the judge accepted it (R-75); empty for the human's own act.
    pub by: String,
}

/// An approved amendment that answers findings of checkpoint reviews (R-38): when the units it re-opened
/// or added have landed, the next review of each checkpoint judges those findings on the new content.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct AmendPending {
    pub amend: String,
    /// The findings it answers, `K-1/r1.2`.
    pub answers: Vec<String>,
    /// The units it re-opened or added.
    pub units: Vec<String>,
    pub done: bool,
}

/// The replay of R-38 after each event: an amendment whose units have all landed again leaves the findings
/// it answers as answered by a finished fix would be, for the next review of the checkpoint to confirm.
fn amend_ready(st: &mut State, seq: u64) {
    if st.amend_pending.iter().all(|a| a.done) {
        return;
    }
    let landed: Vec<usize> = st
        .amend_pending
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            !a.done
                && a.units
                    .iter()
                    .all(|u| st.units.get(u).is_some_and(|x| x.state == "landed"))
        })
        .map(|(i, _)| i)
        .collect();
    for i in landed {
        st.amend_pending[i].done = true;
        let a = st.amend_pending[i].clone();
        let mut by_k: BTreeMap<String, Vec<(u32, u32)>> = BTreeMap::new();
        for id in &a.answers {
            let Some((k, rest)) = id.split_once('/') else {
                continue;
            };
            let pair = rest
                .strip_prefix('r')
                .and_then(|x| x.split_once('.'))
                .and_then(|(r, n)| Some((r.parse::<u32>().ok()?, n.parse::<u32>().ok()?)));
            if let Some(pair) = pair {
                by_k.entry(k.to_string()).or_default().push(pair);
            }
        }
        for (k, ids) in by_k {
            st.ck_answers.push(CkFixDone {
                id: a.amend.clone(),
                checkpoint: k,
                units: a.units.clone(),
                ids,
                seq,
                confirm: true,
                ..Default::default()
            });
        }
    }
}

/// A checkpoint fix that was reviewed clean and whose checks passed again.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CkFixDone {
    pub id: String,
    pub checkpoint: String,
    pub source: String,
    pub files: Vec<String>,
    pub units: Vec<String>,
    /// File -> the units whose file lists hold it.
    pub by_file: Value,
    /// File -> its mark (`format only`, R-58); Null for a fix recorded before marks were kept.
    pub marks: Value,
    pub rounds_log: Vec<Value>,
    /// The findings each of the fix's review rounds filed, `{round, findings}` (S-7).
    pub history: Vec<Value>,
    /// The log position of the opening of the fix, which an accept of its findings carries as `fix_open`.
    pub open_seq: u64,
    pub origin_failed: Vec<Value>,
    pub origin_findings: Vec<Value>,
    /// The (round, number) pairs the fix was opened for; empty for a fix recorded before they were kept.
    pub ids: Vec<(u32, u32)>,
    /// The latest review round of the checkpoint that had reported when the fix opened.
    pub from_round: u32,
    pub seq: u64,
    /// Opened under the engine that leaves its findings answered (R-78): a fix with no `confirm` is a fix
    /// of today, and its findings are fixed when it ends.
    pub confirm: bool,
    /// Where each repository's checkpoint branch stood when the fix opened and when it ended.
    pub before: Vec<(String, String)>,
    pub after: Vec<(String, String)>,
    /// The findings the human decided while the fix was open (R-57, D-27).
    pub decided: Vec<Value>,
}

/// What one round of a source said of the answered findings, as the replay keeps it (R-78).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CkConfirm {
    pub checkpoint: String,
    pub round: u32,
    pub source: String,
    pub seq: u64,
    /// The ids (`r<round>.<number>`) the round named confirmed.
    pub confirmed: Vec<String>,
    /// The ids the round named still open.
    pub still_open: Vec<String>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Amend {
    pub id: String,
    /// One sentence in plain words that says what the amendment is; empty when none was given (older logs).
    pub title: String,
    pub ids: Vec<String>,
    pub impact: Value,
    pub keep: Vec<String>,
    pub waive: Vec<String>,
    pub reasons: Value,
    /// `open`, `narrowed`, `approved` or `withdrawn`.
    pub status: String,
    /// For a withdrawn amendment: why.
    pub withdrawn_why: String,
    /// The log position of its latest narrowing or revision: an approval needs a human message after it.
    pub changed_seq: u64,
    /// The log position where it was opened: words of the human written before it cannot lift its rule.
    pub opened_seq: u64,
    /// Opened with the plan repair mark (R-41).
    pub repair: bool,
    /// The checkpoint insertions and splits asked for inside it, in order (R-64). They take effect
    /// only when the human approves the amendment.
    pub ops: Vec<Value>,
    /// The records those operations change or create, with their old and new numbers.
    pub touched: Vec<String>,
    /// What the human approved, ID -> {h, unit}: the hash of each record of the set as it stood at the
    /// approval. `None` for an approval recorded before the content was kept.
    pub approved: Option<BTreeMap<String, Value>>,
    /// Everything that differed from the last approved content when the amendment was narrowed: the
    /// list the page shows and the fingerprint covers. Empty until it is narrowed.
    pub changes: Vec<Value>,
    /// The fingerprint of the latest narrowing (its `set_hash`).
    pub fingerprint: String,
    /// Opened from a fix design's marked item (D-30, R-64): never judged.
    pub from_design: bool,
    /// The human's for good: it once had a verdict `ask` or a failed judge, or was opened `from_design`.
    pub human_only: bool,
    /// The judge's verdict on its latest judged narrowing: verdict, reasons, model, seq, fingerprint.
    pub verdict: Option<Value>,
    /// The judge's turns, one for each token: `{fingerprint, seq, at}`.
    pub judge_turns: Vec<Value>,
    /// The failed judge's turn, if one failed: `{fingerprint, reason, seq}`.
    pub failed: Option<Value>,
    /// Approved by the judge with no human message (counted on replay).
    pub judged: bool,
    /// The human said they saw the judge's approval or `ask`.
    pub seen: bool,
    /// The open findings of checkpoint reviews it answers, `K-1/r1.2` (R-38).
    pub answers: Vec<String>,
}

/// A closed checkpoint: where it closed in the log, the content it closed on, and whether it was merged.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Closed {
    pub seq: u64,
    pub hash: String,
    pub merged: bool,
    /// Whether the close event recorded which checks were off and which IDs they left unproven.
    /// A close from before that was recorded is judged by the settings of the latest run.
    pub recorded: bool,
    /// The run the checkpoint closed in.
    pub run: String,
    /// The names of the checks that were switched off when the checkpoint closed.
    pub off: Vec<String>,
    /// The IDs left unproven at the close because every check that proves them was off, with those names.
    pub waived: BTreeMap<String, Vec<String>>,
    /// Repository -> the commit the checkpoint branch stood at when the close was recorded (TH-8).
    pub tips: BTreeMap<String, String>,
}

/// A counted fix opening by the human's words: (checkpoint, turn, quote, the findings as (round, number)).
pub type CkPick = (String, u64, String, Vec<(u32, u32)>);

/// One `mockup.attached` event: the snapshot's hash, the canvas link and the time (C-31, D-66).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MockupAttach {
    pub seq: u64,
    pub hash: String,
    pub canvas: String,
    pub at: String,
}

/// Maps with a key that is no string, kept as a list of pairs, since JSON has no such key.
pub(crate) mod pairs {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S, M, K, V>(m: &M, s: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        for<'a> &'a M: IntoIterator<Item = (&'a K, &'a V)>,
        K: Serialize,
        V: Serialize,
    {
        s.collect_seq(m)
    }

    pub fn deserialize<'de, D, M, K, V>(d: D) -> Result<M, D::Error>
    where
        D: Deserializer<'de>,
        M: FromIterator<(K, V)>,
        K: Deserialize<'de>,
        V: Deserialize<'de>,
    {
        Ok(Vec::<(K, V)>::deserialize(d)?.into_iter().collect())
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct State {
    /// Every snapshot attach, in log order; the last one is the current snapshot.
    pub mockups: Vec<MockupAttach>,
    /// The human's words that settled an unreadable canvas: (the words, seq). Each used up one human
    /// message (R-26, TH-5). One counts only while no snapshot was attached after it.
    pub mockup_unreadable: Vec<(String, u64, String)>,
    /// The seq of each `mockup.hold`: the engine's note that the ui gate was refused for a missing
    /// snapshot. A settling needs a human turn after the latest one (F-157).
    pub mockup_holds: Vec<u64>,
    pub chain_ok: bool,
    pub chain_error: Option<String>,
    pub head_error: Option<String>,
    pub words_approve: Vec<String>,
    pub words_refuse: Vec<String>,
    pub event_count: usize,
    pub turns: Vec<Turn>,
    pub gates: Vec<Gate>,
    pub runs: Vec<Run>,
    pub units: BTreeMap<String, UnitSt>,
    pub amends: Vec<Amend>,
    /// ID -> (log position of the approval, {h, unit}): the content the latest approved amendment
    /// covering the ID approved.
    pub approved_content: BTreeMap<String, (u64, Value)>,
    /// Log positions of the `designer.lift`, `review.finding.accept` and `design-review.release`
    /// events that count: each cites a valid, unused message of the human with the quote, written after
    /// the work it answers (the amendment's opening or the stage's gate before, the park). The readers
    /// of the design review and of the designer rule take these and no other.
    pub answers: std::collections::BTreeSet<u64>,
    /// Review subject -> log position of its latest park.
    pub review_parks: BTreeMap<String, u64>,
    pub pending_grants: Vec<u64>,
    pub closed: BTreeMap<String, Closed>,
    /// (repository, unit or checkpoint ID) -> the commit the engine last left that branch at: the base
    /// at a unit's start, the result of each landing and of each sync, the head at a close (TH-8, D-54).
    #[serde(with = "pairs")]
    pub tips: BTreeMap<(String, String), String>,
    /// Repository -> the commit of its main branch the intent started from, set at its first working
    /// copy and never changed (D-55).
    pub base: BTreeMap<String, String>,
    pub cost: f64,
    /// How many reports of work carried no cost (D-58): the spends of unknown cost.
    pub unknown_costs: u64,
    /// Check ID -> highest receipt number that no longer counts (an amendment re-opened the work).
    pub reopen_floor: BTreeMap<String, u64>,
    /// Check ID -> the amendment whose approval set its floor (the latest to raise it).
    pub reopen_by: BTreeMap<String, String>,
    /// Events of the human's messages, recorded or rejected (`human.turn`, `human.turn.rejected`).
    pub human_events: usize,
    /// Another log of the workspace (its own, or another intent's) holds a message of the human: the hook
    /// that records them is loaded, though this log holds none (J17). Set by `replay` only when this log
    /// holds work and no message.
    pub human_elsewhere: bool,
    /// Where each page was published: name -> (url, when). The latest event for a name wins.
    pub pages: BTreeMap<String, (String, String)>,
    /// The log position at which the page named `map` was last published, if it ever was.
    pub map_published_seq: Option<u64>,
    /// The position of the latest event that changes what the unit map shows (`MAP_EVENTS`).
    pub map_changed_seq: u64,
    /// The `MAP_LIVE_REV` the latest publish of the `map` page was recorded with (0: none or older).
    pub map_live_rev: u64,
    /// Events from a conductor at work: anything but the project's start, the human's messages and
    /// the acceptance of the policy or the log.
    pub work_events: usize,
    /// Design gates the human skipped: (kind, the words, seq). Only `ui` can be skipped.
    pub skipped: Vec<(String, String, u64)>,
    /// Legal records the human accepted: (record, the words, seq). Each used up one human message.
    pub legal_accepts: Vec<(String, String, u64)>,
    /// Where each checkpoint branch took the main branch in: (checkpoint, repository, main's commit).
    pub synced: Vec<(String, String, String)>,
    /// A sync that stopped at a conflict and is being resolved.
    pub sync_open: Option<SyncOpen>,
    /// A checkpoint fix being worked on.
    pub ck_fix: Option<CkFixOpen>,
    /// Every checkpoint fix that was finished, in log order.
    pub ck_fixes: Vec<CkFixDone>,
    /// Every fix design stored, in log order: `{checkpoint, word, marked, seq}` (R-64, H-27).
    pub ck_designs: Vec<Value>,
    /// The answers of approved amendments to findings (R-38), kept apart from the fixes: an answer is no
    /// fix, and no fix is numbered or listed for it.
    pub ck_answers: Vec<CkFixDone>,
    /// The approved amendments that name findings they answer and wait for their units to land (R-38).
    pub amend_pending: Vec<AmendPending>,
    /// Checkpoint -> the fix review rounds it had, over all its fixes: the round of a `<K>-FF-<round>.<number>`.
    pub ck_fix_rounds: BTreeMap<String, u32>,
    /// `<checkpoint>@<content>` of fixes the human turned down: no fix opens for that content again.
    pub ck_declined: Vec<String>,
    /// The seq of the latest event that ended, aborted or parked a checkpoint fix, of any checkpoint; 0 when none.
    pub ck_end_seq: u64,
    /// The seq of the latest approval of an amendment; 0 when none. A fix in `gap` can be released once
    /// an amendment was approved after the gap (FU-83).
    pub amend_approved_seq: u64,
    /// Checkpoint -> the hold the engine logged for it (a marked check, an unanswered question, a wave
    /// check), with the seq it started at. Kept by `checkpoint.hold`.
    pub ck_holds: BTreeMap<String, CkHold>,
    /// (checkpoint, check) -> the human's accept of a check marked failed or unreachable, for the content
    /// it names (D-110). A change of the content ends it.
    #[serde(with = "pairs")]
    pub check_accepts: BTreeMap<(String, String), CheckAccept>,
    /// Findings of checkpoint reviews that the human accepted or declined, in log order.
    pub ck_settled: Vec<CkSettled>,
    /// Every checkpoint review round that reported: (checkpoint, round, seq of the report).
    pub ck_round_done: Vec<(String, u32, u64)>,
    /// The source of each review round: (checkpoint, round) -> the check id of an audit, empty for the review.
    #[serde(with = "pairs")]
    pub ck_round_source: HashMap<(String, u32), String>,
    /// The seqs of the filings the replay counted.
    pub ck_human_seqs: std::collections::HashSet<u64>,
    /// The seqs of the aborting `checkpoint.review.done` events the replay ignored (K-11 finding f1.1).
    pub ck_abort_ignored: std::collections::HashSet<u64>,
    /// Checkpoint -> the (round, number) of the human findings filed with a fix that no fix holds yet (R-81).
    pub ck_human_wait: BTreeMap<String, Vec<(u32, u32)>>,
    /// Checkpoint -> the seq of the first `unit.start` of a unit of it: the floor of the words a finding of the
    /// human may be filed from.
    pub ck_first_start: BTreeMap<String, u64>,
    /// The audit sources that confirm nothing now: (checkpoint, check id) of a check switched off for the run or
    /// no longer listed by the checkpoint. Filled by `replay` from the plan, never by the log (R-78).
    pub ck_unconfirming: std::collections::HashSet<(String, String)>,
    /// What each round that reported said of the answered findings, in log order (R-78).
    pub ck_confirms: Vec<CkConfirm>,
    /// Every checkpoint fix that was aborted: (checkpoint, the findings it was opened for as (round, number),
    /// seq of the abort).
    pub ck_fix_aborts: Vec<CkFixAbort>,
    /// The fix openings of review findings by the human's words that the replay counted: the seq of the
    /// opening to (checkpoint, turn, quote, the findings as (round, number)). A fix reopened after an abort
    /// for the same findings may keep these words by citing one of them (R-71).
    pub ck_picks: HashMap<u64, CkPick>,
    /// Checkpoint ->the review round the human released it at: reviews before it no longer count towards
    /// the number of reviews a checkpoint may have.
    pub ck_review_floor: BTreeMap<String, u32>,
    /// Checkpoint -> the review round that is open now (opened, not yet reported).
    pub ck_review_open: BTreeMap<String, u32>,
    /// Checkpoints whose latest review round reported parked and that the human has not released.
    pub ck_review_parked: std::collections::BTreeSet<String>,
    /// Checkpoint -> the reviews of a parked checkpoint the human asked for in their own words (D-26).
    pub ck_asks: BTreeMap<String, u32>,
    /// The human's requests that checks of a checkpoint run again (`--person-asked`), in log order.
    pub ck_reruns: Vec<Rerun>,
    /// Events that were well-formed but not valid, e.g. a simulated approval outside a test run.
    pub ignored: Vec<String>,
    /// The messages a `message.used` mark took while nothing else had used them: the message's number
    /// and the mark's kind of decision, thing and hash. A resend of that same decision may complete it
    /// (D-52).
    pub marked_first: BTreeMap<u64, (String, String, String)>,
    pub last_at: String,
    /// The project default: checks switched off, with the reason for each.
    pub checks_default: BTreeMap<String, String>,
    /// Proposals of check settings shown to the human, in log order.
    pub checks_proposals: Vec<CheckProposal>,
    /// The project's default wave checks, kept by the engine: `{enabled, checks}`. None when the project
    /// has no default.
    pub wave_default: Option<Value>,
    /// Proposals about the wave checks and the checks every unit must pass, in log order.
    pub setting_proposals: Vec<SettingProposal>,
    /// The latest wave check run of each checkpoint and wave.
    #[serde(with = "pairs")]
    pub wave_runs: BTreeMap<(String, u32), WaveRun>,
    /// Unit -> its open request, its grants and its refused requests.
    pub scope: BTreeMap<String, ScopeSt>,
    /// Record ID -> the amendment whose narrowing of an unseen `ask` or failed judge changed it, kept
    /// when that amendment is withdrawn, until its `amend.judge.seen` (D-91).
    pub asked: BTreeMap<String, String>,
    /// The amendments the judge approved that the human has not yet said they saw, in log order.
    pub judged_unseen: Vec<String>,
    /// Every finding the human accepted on a parked unit review or a checkpoint-fix review, in log order.
    pub accepted: Vec<Accepted>,
    /// Orders between units set after the plan was made: `{unit, after, path, seq}`.
    pub orders: Vec<Value>,
    /// The run's human-absent flag (R-72, D-94).
    pub absent: crate::absent::Flag,
    /// The sessions the log marks as started by another session, and every session the hook has seen.
    pub absent_nested: std::collections::BTreeSet<String>,
    pub absent_known: std::collections::BTreeSet<String>,
    /// The repairs the judge approved while the run's human-absent flag was on (D-97).
    pub judged_absent: std::collections::BTreeSet<String>,
    /// The judge's tokens, verdicts and accepts of findings, with the accepts the human has not seen (R-75).
    pub judged_findings: crate::judge::findings::Judged,
    pub judged_releases: crate::judge::release::Judged,
    /// The level of each finding of a checkpoint review round, as its report event filed it: (checkpoint,
    /// round) -> the severities in the order of the findings. They never change.
    #[serde(with = "pairs")]
    pub ck_levels: HashMap<(String, u32), Vec<String>>,
}

impl State {
    /// The snapshot attached last: it is the current one.
    pub fn current_mockup(&self) -> Option<&MockupAttach> {
        self.mockups.last()
    }
    /// The seq of the latest hold noted since the last snapshot attach, if any.
    pub fn mockup_hold_seq(&self) -> Option<u64> {
        let last_attach = self.mockups.last().map(|a| a.seq).unwrap_or(0);
        self.mockup_holds
            .iter()
            .rev()
            .copied()
            .find(|q| *q > last_attach)
    }
    /// The human's words that settled the canvas as unreadable, while no snapshot was attached after them.
    pub fn mockup_unreadable_words(&self) -> Option<&str> {
        let last_attach = self.mockups.last().map(|a| a.seq).unwrap_or(0);
        self.mockup_unreadable
            .iter()
            .rev()
            .find(|(_, q, _)| *q > last_attach)
            .map(|(w, _, _)| w.as_str())
    }
    /// The time the words of `mockup_unreadable_words` were recorded.
    pub fn mockup_unreadable_at(&self) -> Option<&str> {
        let last_attach = self.mockups.last().map(|a| a.seq).unwrap_or(0);
        self.mockup_unreadable
            .iter()
            .rev()
            .find(|(_, q, _)| *q > last_attach)
            .map(|(_, _, at)| at.as_str())
    }
    pub fn active_run(&self) -> Option<&Run> {
        self.runs.iter().rev().find(|r| !r.ended)
    }
    pub fn gate(&self, id: &str) -> Option<&Gate> {
        self.gates.iter().find(|g| g.id == id)
    }
    pub fn latest_gate(&self, kind: &str, refr: Option<&str>) -> Option<&Gate> {
        self.gates
            .iter()
            .rev()
            .find(|g| g.kind == kind && g.refr.as_deref() == refr)
    }
    /// A gate kind counts as passed when its latest round is approved.
    /// The words the human gave to skip this gate, if they did.
    /// One line of information when the factory has been at work and not one message of the human has
    /// been recorded or rejected since the project started: the hook that records them is not loaded.
    pub fn human_turns_note(&self) -> Option<String> {
        if self.work_events > 0 && self.human_events == 0 && !self.human_elsewhere {
            Some(strings::t("sweep_core.events.human_turns_note.1", &[]).to_string())
        } else {
            None
        }
    }
    pub fn skipped_words(&self, kind: &str) -> Option<&str> {
        self.skipped
            .iter()
            .find(|(k, _, _)| k == kind)
            .map(|(_, q, _)| q.as_str())
    }
    pub fn gate_passed(&self, kind: &str, refr: Option<&str>) -> bool {
        self.latest_gate(kind, refr)
            .map(|g| g.status == "approved")
            .unwrap_or(false)
    }
    /// The log position the map was published at, when a map page is recorded and an event that changes
    /// the map came after it. A project that never recorded a map is never behind.
    pub fn map_behind(&self) -> Option<u64> {
        self.map_published_seq
            .filter(|published| self.map_changed_seq > *published)
    }

    pub fn unit_state(&self, id: &str) -> &str {
        self.units.get(id).map(|u| u.state.as_str()).unwrap_or("")
    }
    pub fn run_has_simulated(&self) -> bool {
        self.runs.iter().any(|r| r.simulated_used)
    }
    /// The newest human turn after `after_seq` that nothing has used yet.
    pub fn unused_turn_after(&self, after_seq: u64) -> Option<&Turn> {
        self.turns
            .iter()
            .rev()
            .find(|t| t.seq > after_seq && !t.used)
    }
}

pub fn replay(p: &Project) -> R<State> {
    crate::loadstats::bump(crate::loadstats::Kind::Replays, 1);
    let log = load_log(p)?;
    let mut f = Fold::new(&Words {
        approve: p.policy.human.approval_words.clone(),
        refuse: p.policy.human.refusal_words.clone(),
    });
    f.st.chain_ok = log.chain_ok;
    f.st.chain_error = log.chain_error.clone();
    f.st.head_error = log.head_error.clone();
    f.run(&log.events);
    let mut st = f.into_state();
    derive(p, &mut st);
    Ok(st)
}

/// The passes that run again over a folded state: `mark_unconfirming` from the plan, and `human_elsewhere`
/// from the workspace state, with no read of the workspace log as text (C-49, D-228).
pub fn derive(p: &Project, st: &mut State) {
    mark_unconfirming(p, st);
    if st.work_events > 0 && st.human_events == 0 {
        st.human_elsewhere = human_elsewhere(p);
    }
}

/// The pass of `derive` that needs no plan: `human_elsewhere`, answered from the workspace state a
/// command's context holds.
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

/// Whether `mark_unconfirming` needs the plan: only a log with a fix that waits for an audit does.
pub fn marks_need_plan(st: &State) -> bool {
    st.ck_fixes
        .iter()
        .chain(st.ck_answers.iter())
        .any(|d| d.confirm)
}

/// R-78: a source that is switched off now, or whose check the checkpoint no longer lists, confirms nothing, so
/// the findings it would have confirmed read as fixed. Read from the plan at the time of the replay.
fn mark_unconfirming(p: &Project, st: &mut State) {
    thread_local! {
        static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    // Only a log with a fix that waits for an audit needs the plan; loading it replays the log again, which
    // must not mark again.
    if !marks_need_plan(st) || BUSY.with(|b| b.get()) {
        return;
    }
    BUSY.with(|b| b.set(true));
    let loaded = crate::statecache::loaded::plan_for_replay(p);
    BUSY.with(|b| b.set(false));
    let Ok(pl) = loaded else {
        return;
    };
    mark_unconfirming_with(st, &pl);
}

/// The marking of `mark_unconfirming` over a plan in hand.
pub fn mark_unconfirming_with(st: &mut State, pl: &crate::plan::Plan) {
    let pairs: std::collections::HashSet<(String, String)> = st
        .ck_round_source
        .iter()
        .filter(|(_, src)| crate::ckreview::is_audit(src))
        .map(|((k, _), src)| (k.clone(), src.clone()))
        .collect();
    for (k, src) in pairs {
        let off = pl
            .checks
            .iter()
            .any(|r| crate::store::s(r, "id") == src && crate::enforce::is_off(st, r));
        // The audit of an ask of the review is no check of the plan: it confirms while the review is on, and
        // with the review switched off it is offered no more, so it confirms nothing.
        let gone = if src == crate::ckreview::ASK_SOURCE {
            !crate::ckreview::required(st)
        } else {
            off || !crate::ckaudit::sources(pl, &k).contains(&src)
        };
        if gone {
            st.ck_unconfirming.insert((k, src));
        }
    }
}

pub fn replay_log(log: &Log) -> State {
    let h = crate::store::HumanPol::default();
    replay_log_with(
        log,
        &Words {
            approve: h.approval_words,
            refuse: h.refusal_words,
        },
    )
}

pub(crate) fn id_pairs(v: &Value) -> Vec<(u32, u32)> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|x| {
            (
                x["round"].as_u64().unwrap_or(0) as u32,
                x["index"].as_u64().unwrap_or(0) as u32,
            )
        })
        .collect()
}

/// The latest request of the human that the check `check` of `k` run again at `content`.
pub fn rerun_of<'a>(st: &'a State, k: &str, check: &str, content: &str) -> Option<&'a Rerun> {
    st.ck_reruns
        .iter()
        .rev()
        .find(|r| r.checkpoint == k && r.content == content && r.checks.iter().any(|c| c == check))
}

/// The latest request of the human that names the round source `source` of `k` (empty for the checkpoint
/// review, the check id for an audit) at `content`.
pub fn rerun_of_source<'a>(
    st: &'a State,
    k: &str,
    source: &str,
    content: &str,
) -> Option<&'a Rerun> {
    st.ck_reruns.iter().rev().find(|r| {
        r.checkpoint == k && r.content == content && r.sources.iter().any(|c| c == source)
    })
}

/// The seq of the report of a checkpoint's review round (the latest one, when it reported more than once);
/// 0 when none.
pub fn round_report_seq(st: &State, k: &str, round: u32) -> u64 {
    st.ck_round_done
        .iter()
        .filter(|(c, r, _)| c == k && *r == round)
        .map(|(_, _, q)| *q)
        .max()
        .unwrap_or(0)
}

/// The opening by the human's words that a fix of these findings may reopen with: the latest opening of the
/// checkpoint that the replay counted and that names any of them, when it names them all and an abort of them
/// all came after it. One abort pays for one reopen, because a reopen is itself a counted opening.
pub fn reusable_pick<'a>(st: &'a State, k: &str, ids: &[(u32, u32)]) -> Option<(u64, &'a CkPick)> {
    if ids.is_empty() {
        return None;
    }
    let (seq, c) = st
        .ck_picks
        .iter()
        .filter(|(_, c)| c.0 == k && ids.iter().any(|x| c.3.contains(x)))
        .max_by_key(|(seq, _)| **seq)?;
    let covered = ids.iter().all(|x| c.3.contains(x));
    let ended = st
        .ck_fix_aborts
        .iter()
        .any(|a| a.checkpoint == k && a.seq > *seq && ids.iter().all(|x| a.ids.contains(x)));
    (covered && ended).then_some((*seq, c))
}

/// The seq of the latest event that put these findings (round, number) of a checkpoint to the human: for
/// each, the later of the report of its round and the abort of the latest fix opened for it. A fix recorded
/// without finding ids is not matched to its abort. The latest over all the findings; 0 when none.
pub fn put_to_human_seq(st: &State, k: &str, ids: &[(u32, u32)]) -> u64 {
    ids.iter()
        .map(|id| {
            let abort = st
                .ck_fix_aborts
                .iter()
                .filter(|a| a.checkpoint == k && a.ids.contains(id))
                .map(|a| a.seq)
                .max()
                .unwrap_or(0);
            abort.max(round_report_seq(st, k, id.0))
        })
        .max()
        .unwrap_or(0)
}

/// The one bound of the human decisions on a checkpoint finding (accept, decline, a pick to fix, the release
/// of a parked review, the release of a parked fix). `None` while a checkpoint fix opened before
/// `opened_before` is at work (open and not parked, the gap phase counts as at work), whatever it was opened
/// for and whichever checkpoint it is of: then the human is not asked. Otherwise the later of `base` and the
/// latest end, abort or park of a checkpoint fix. Commands pass `u64::MAX` as `opened_before`; the replay
/// passes the seq of the event it judges. One rule for the command and for the replay.
pub fn decision_bound(st: &State, k: &str, base: u64, opened_before: u64) -> Result<u64, Hold> {
    decision_bound_in(st, k, base, opened_before, false)
}

/// `decision_bound` for the human's accept or decline of one finding while a fix of `k` is at work (R-57):
/// the fix is no hold then, every other hold stays, and the words must come after the fix opened.
pub fn decision_bound_mid_fix(
    st: &State,
    k: &str,
    base: u64,
    opened_before: u64,
) -> Result<u64, Hold> {
    let opened = st
        .ck_fix
        .as_ref()
        .filter(|f| f.checkpoint == k)
        .map(|f| f.open_seq)
        .unwrap_or(0);
    decision_bound_in(st, k, base.max(opened), opened_before, true)
}

fn decision_bound_in(
    st: &State,
    k: &str,
    base: u64,
    opened_before: u64,
    skip_fix: bool,
) -> Result<u64, Hold> {
    match hold_in(st, k, opened_before, skip_fix) {
        Some(Hold::Marked { .. }) if st.ck_holds.get(k).is_some_and(|h| h.unreachable_only) => {
            Ok(base.max(st.ck_end_seq))
        }
        Some(h) => Err(h),
        None => Ok(base.max(st.ck_end_seq)),
    }
}

/// Whether a fix in `gap` can be released: some amendment was approved after the gap (FU-83). The rule is
/// that an approval happened since, not which records it changed; the release still needs the human's words.
pub fn gap_closed(st: &State, f: &CkFixOpen) -> bool {
    f.phase == "gap" && st.amend_approved_seq > f.gap_seq
}

/// The bound of the release of a parked fix of `k`: `decision_bound`, except that the marks the fix exists to
/// repair do not hold it. A fix opened for failed checks parks while those checks are still marked; the
/// release sends it back to repair them and decides no finding, so those same marks cannot be what stops it.
/// A mark of a check the fix was not opened for still holds the release. One rule for the command and the
/// replay.
pub fn release_bound(st: &State, k: &str, base: u64, opened_before: u64) -> Result<u64, Hold> {
    // A fix in `gap` counts as at work for every other decision; its release is the human's answer to the
    // gap, so it is no hold of its own, and the words must come after the amendment that closed the gap.
    if let Some(f) = st
        .ck_fix
        .as_ref()
        .filter(|f| f.checkpoint == k && f.phase == "gap")
    {
        let base = base.max(f.gap_seq).max(st.amend_approved_seq);
        return match decision_bound_in(st, k, base, opened_before, true) {
            // The marks the fix was opened to repair do not hold its release, as for a parked fix.
            Err(Hold::Marked { checks, .. })
                if !checks.is_empty() && fix_repairs(st, k, &checks) =>
            {
                Ok(base.max(st.ck_end_seq))
            }
            r => r,
        };
    }
    match decision_bound(st, k, base, opened_before) {
        Err(Hold::Marked { checks, .. }) if !checks.is_empty() && fix_repairs(st, k, &checks) => {
            Ok(base.max(st.ck_end_seq))
        }
        r => r,
    }
}

/// Whether the open fix of `k` was opened for, or now works on, every one of `checks`.
fn fix_repairs(st: &State, k: &str, checks: &[String]) -> bool {
    let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == k) else {
        return false;
    };
    checks.iter().all(|c| {
        f.origin_failed
            .iter()
            .chain(f.failed.iter())
            .any(|x| x["check"].as_str() == Some(c.as_str()))
    })
}

/// The one predicate for "the human is not being asked about the findings of checkpoint `k`": a sync of main
/// into any checkpoint is open (every phase); any checkpoint fix opened before `opened_before` is at work
/// (open and not parked, the gap phase included); or the engine logged a hold of `k` (a check marked, a
/// worker's question unanswered, a wave check holding the close, the budget cap reached); or the latest plan
/// gate of the run is not approved (`run_hold`, where `bf next` returns before its checkpoints). `bf next` and
/// the five decisions share it.
pub fn hold(st: &State, k: &str, opened_before: u64) -> Option<Hold> {
    hold_in(st, k, opened_before, false)
}

fn hold_in(st: &State, k: &str, opened_before: u64, skip_fix: bool) -> Option<Hold> {
    if let Some(gate) = run_hold(st) {
        return Some(Hold::Run {
            checkpoint: k.to_string(),
            gate,
        });
    }
    if let Some(so) = st.sync_open.as_ref() {
        return Some(Hold::Sync {
            checkpoint: so.checkpoint.clone(),
        });
    }
    if let Some(f) = st.ck_fix.as_ref().filter(|_| !skip_fix) {
        if f.open_seq < opened_before && !matches!(f.phase.as_str(), "parked" | "low") {
            return Some(Hold::Fix {
                checkpoint: f.checkpoint.clone(),
            });
        }
    }
    let h = st.ck_holds.get(k)?;
    let checkpoint = k.to_string();
    match h.cause.as_str() {
        "marked" => Some(Hold::Marked {
            checkpoint,
            checks: h
                .detail
                .split(',')
                .filter(|c| !c.is_empty())
                .map(|c| c.to_string())
                .collect(),
        }),
        "question" => Some(Hold::Question {
            checkpoint,
            id: h.detail.clone(),
        }),
        "wave" => Some(Hold::Wave {
            checkpoint,
            reason: h.detail.clone(),
        }),
        "budget" => Some(Hold::Budget { checkpoint }),
        _ => None,
    }
}

/// The bound of the words that switch the checkpoint review off for the run: for each checkpoint in `open`
/// (the checkpoints not closed that have an open critical, high or medium finding) the bound of a decision on
/// its findings, with the proposal's seq as base. A hold of any of them refuses, naming the checkpoint whose
/// decision it holds; otherwise the latest bound. The command and the replay both use it.
pub fn review_off_bound(
    st: &State,
    open: &[String],
    proposal: u64,
    opened_before: u64,
) -> Result<u64, (String, Hold)> {
    let mut bound = proposal;
    for k in open.iter().filter(|k| !st.closed.contains_key(*k)) {
        bound =
            bound.max(decision_bound(st, k, proposal, opened_before).map_err(|h| (k.clone(), h))?);
    }
    Ok(bound)
}

/// Whether the checkpoint review is required now.
pub fn ckreview_required_now(st: &State) -> bool {
    crate::ckreview::required(st)
}

/// Whether the checkpoint review is required if `changes` were recorded in `scope` now.
pub fn review_required_after(st: &mut State, scope: &str, changes: &[CheckChange]) -> bool {
    let old_default = st.checks_default.clone();
    let old_run = st
        .runs
        .iter()
        .rev()
        .find(|r| !r.ended)
        .map(|r| r.checks_off.clone());
    if scope == "default" || scope == "both" {
        apply_changes(&mut st.checks_default, changes);
    }
    if scope == "run" || scope == "both" {
        if let Some(r) = st.runs.iter_mut().rev().find(|r| !r.ended) {
            apply_changes(&mut r.checks_off, changes);
        }
    }
    let after = crate::ckreview::required(st);
    st.checks_default = old_default;
    if let (Some(old), Some(r)) = (old_run, st.runs.iter_mut().rev().find(|r| !r.ended)) {
        r.checks_off = old;
    }
    after
}

/// The checkpoints not closed that have a critical, high or medium finding no one has settled, from the
/// rounds the replay keeps.
fn open_blocking_checkpoints(
    st: &State,
    rounds: &HashMap<(String, u32), Vec<Value>>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for ((k, round), findings) in rounds {
        if st.closed.contains_key(k) || out.contains(k) {
            continue;
        }
        if findings.iter().enumerate().any(|(i, f)| {
            crate::ckreview::blocking(f) && crate::ckconfirm::holds(st, k, *round, i, f)
        }) {
            out.push(k.clone());
        }
    }
    out.sort();
    out
}

/// Whether the checkpoint has a critical, high or medium finding in the rounds the replay keeps that no one
/// has settled or fixed. Human rounds are not counted, as in `ckreview::parked`.
fn has_open_blocking(st: &State, rounds: &HashMap<(String, u32), Vec<Value>>, k: &str) -> bool {
    rounds.iter().any(|((c, round), findings)| {
        c == k
            && !st
                .ck_round_source
                .get(&(k.to_string(), *round))
                .is_some_and(|src| crate::ckreview::is_human(src))
            && findings.iter().enumerate().any(|(i, f)| {
                crate::ckreview::blocking(f) && crate::ckreview::fate(st, k, *round, i, f).is_none()
            })
    })
}

/// The one bound of the words that release a parked sync (`release`: the later of its park and the latest
/// end of a hold) or record a sync resolved by hand (the later of its opening and the latest end). Words
/// written before it cannot decide. The commands and the replay both use it.
pub fn sync_bound(st: &State, so: &SyncOpen, release: bool) -> u64 {
    let from = if release {
        so.park_seq.max(so.wait_seq)
    } else {
        so.open_seq
    };
    from.max(st.ck_end_seq)
}

/// The `opened_before` of a review release's replay: the fix the release itself opened is the event just
/// before it, for the same checkpoint, with source `review` and no human turn of its own; only that fix is
/// set aside. Any other open fix counts.
fn release_opened_before(st: &State, k: &str, seq: u64) -> u64 {
    match st.ck_fix.as_ref() {
        Some(f)
            if f.open_seq + 1 == seq
                && f.checkpoint == k
                && f.source == "review"
                && !f.own_turn =>
        {
            seq.saturating_sub(1)
        }
        _ => seq,
    }
}

/// Whether an event of this kind can start or end a hold: the engine looks at the holds after it.
pub fn can_change_hold(kind: &str) -> bool {
    matches!(
        kind,
        "evidence.run"
            | "evidence.outcome"
            | "question.asked"
            | "question.answered"
            | "wave.check.run"
            | "unit.land"
            | "checkpoint.fix.done"
            | "checkpoint.fix.abort"
            | "checkpoint.fix.open"
            | "checkpoint.sync"
            | "checkpoint.sync.abort"
            | "checkpoint.sync.open"
            | "amend.approve"
            | "gate.open"
            | "gate.approve"
            | "gate.reject"
            | "gate.superseded"
    )
}

/// What a fold keeps beside the state between two events: the tables of its loop and the event before.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Aux {
    turn_ix: HashMap<u64, usize>,
    /// The review rounds that ended with findings (their findings), the rounds a report opened a fix for,
    /// and whether the log recorded the way any fix of review findings was opened.
    #[serde(with = "pairs")]
    ck_rounds: HashMap<(String, u32), Vec<Value>>,
    report_used: std::collections::HashSet<(String, u32)>,
    marked_seen: bool,
    parked_rounds: std::collections::HashSet<(String, u32)>,
    /// Checkpoints whose latest review round reported parked and that no release has freed.
    park_held: std::collections::HashSet<String>,
    was_gap: Option<String>,
    /// One message of the human that settles several findings (R-30).
    batch_seen: std::collections::HashSet<u64>,
    /// The last event folded.
    prev: Option<Value>,
}

/// The state and the aux before the last event, which reads the one after it, and that event.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct PreLast {
    st: Value,
    aux: Value,
    last: Value,
}

/// The replay of a log as a fold over its events: events appended later extend it, and the derived passes
/// of `replay` run on a copy of the folded state (C-49, D-228).
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Fold {
    pub st: State,
    aux: Aux,
    pre_last: Option<PreLast>,
}

impl Fold {
    pub fn new(words: &Words) -> Fold {
        Fold {
            st: State {
                words_approve: words.approve.clone(),
                words_refuse: words.refuse.clone(),
                ..Default::default()
            },
            aux: Aux::default(),
            pre_last: None,
        }
    }

    /// Take the events after the ones folded. The state is what a fold over all of them gives.
    pub fn extend(&mut self, events: &[Value]) -> Result<(), String> {
        let Some(pl) = self.pre_last.take() else {
            self.run(events);
            return Ok(());
        };
        let st: State = serde_json::from_value(pl.st).map_err(|e| e.to_string())?;
        let aux: Aux = serde_json::from_value(pl.aux).map_err(|e| e.to_string())?;
        self.st = st;
        self.aux = aux;
        let mut all = Vec::with_capacity(events.len() + 1);
        all.push(pl.last);
        all.extend_from_slice(events);
        self.run(&all);
        Ok(())
    }

    /// The state the fold gives, before the derived passes.
    pub fn into_state(self) -> State {
        self.st
    }

    /// A copy of the state the fold gives, for the derived passes to work on.
    pub fn state(&self) -> State {
        self.st.clone()
    }

    fn run(&mut self, events: &[Value]) {
        let mut st = std::mem::take(&mut self.st);
        let Aux {
            mut turn_ix,
            mut ck_rounds,
            mut report_used,
            mut marked_seen,
            mut parked_rounds,
            mut park_held,
            mut was_gap,
            mut batch_seen,
            prev: carried,
        } = std::mem::take(&mut self.aux);
        let mut pre_last: Option<PreLast> = None;
        let mut batch_restore: Vec<usize> = Vec::new();
        let prev_of = |ix: usize| -> Option<&Value> {
            if ix == 0 {
                carried.as_ref()
            } else {
                events.get(ix - 1)
            }
        };
        for (ix, ev) in events.iter().enumerate() {
            for i in batch_restore.drain(..) {
                st.turns[i].used = true;
            }
            // The one event that reads the event after it: the fold cannot be extended past it without
            // taking it again, so the state before it is kept when it is the last (D-228).
            if ix + 1 == events.len() && ev["kind"].as_str() == Some("checkpoint.fix.open") {
                let aux = Aux {
                    turn_ix: turn_ix.clone(),
                    ck_rounds: ck_rounds.clone(),
                    report_used: report_used.clone(),
                    marked_seen,
                    parked_rounds: parked_rounds.clone(),
                    park_held: park_held.clone(),
                    was_gap: was_gap.clone(),
                    batch_seen: batch_seen.clone(),
                    prev: prev_of(ix).cloned(),
                };
                if let (Ok(sv), Ok(av)) = (serde_json::to_value(&st), serde_json::to_value(&aux)) {
                    pre_last = Some(PreLast {
                        st: sv,
                        aux: av,
                        last: ev.clone(),
                    });
                }
            }
            st.event_count += 1;
            if let Some(b) = ev["batch"].as_u64() {
                let cited = [ev.get("turn"), ev.get("human").and_then(|h| h.get("turn"))];
                for t in cited.into_iter().flatten().filter_map(|t| t.as_u64()) {
                    if t != b {
                        continue;
                    }
                    if let Some(&i) = turn_ix.get(&t) {
                        if st.turns[i].used && batch_seen.contains(&b) {
                            st.turns[i].used = false;
                            batch_restore.push(i);
                        } else if !st.turns[i].used {
                            batch_seen.insert(b);
                        }
                    }
                }
            }
            let seq = ev["seq"].as_u64().unwrap_or(0);
            // A fix that the last event took out of `gap` is marked, so the replay can tell the moment (R-81).
            if let Some(o) = st.ck_fix.as_mut() {
                if was_gap.as_deref() == Some(o.checkpoint.as_str()) && o.phase == "fix" {
                    o.gap_left = prev_of(ix).map_or(0, |e| e["seq"].as_u64().unwrap_or(0));
                }
            }
            was_gap = st
                .ck_fix
                .as_ref()
                .filter(|o| o.phase == "gap")
                .map(|o| o.checkpoint.clone());
            let at = ev["at"].as_str().unwrap_or("").to_string();
            let sv = |k: &str| ev.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            st.last_at = at.clone();
            if let Some(u) = ev.get("unit").and_then(|v| v.as_str()) {
                if let Some(us) = st.units.get_mut(u) {
                    us.last_seq = seq;
                    us.last_at = at.clone();
                }
            }
            match ev["kind"].as_str().unwrap_or("") {
                "human.turn" | "human.turn.rejected" => st.human_events += 1,
                "project.init" | "head.accept" | "policy.accept" | "policy.listed"
                | "checks.inherited" => {}
                k if k.starts_with("absent.") => {}
                _ => st.work_events += 1,
            }
            let kind = ev["kind"].as_str().unwrap_or("");
            if changes_map(kind) {
                st.map_changed_seq = seq;
            }
            if let Some(upto) = map_updated_at(ev, seq) {
                st.map_published_seq = Some(st.map_published_seq.unwrap_or(0).max(upto));
            }
            match kind {
                "human.turn" => {
                    turn_ix.insert(seq, st.turns.len());
                    // A turn recorded with a wrapper that marks text written by a program or another session
                    // (an older build recorded some) can never decide anything.
                    let machine = crate::gates::recorded_text_is_host(&sv("text"));
                    st.turns.push(Turn {
                        seq,
                        text: sv("text"),
                        at: at.clone(),
                        used: machine,
                        transcript: sv("transcript"),
                        session: sv("session"),
                        space: sv("space"),
                        intent: sv("intent"),
                        count: ev["count"].as_u64().unwrap_or(0),
                        mark: ev["mark"].as_bool().unwrap_or(false),
                        notice: ev["notice"].as_bool().unwrap_or(false),
                        after_notice: ev["after_notice"].as_bool().unwrap_or(false),
                        no_id: sv("session").is_empty()
                            && ev.get("notice").is_some_and(|n| n.is_boolean()),
                        conductor: ev["conductor"].as_bool().unwrap_or(false),
                    });
                    crate::absent::replay_turn(&mut st, seq);
                }
                k if crate::decisions::replays(k) => {
                    match crate::decisions::replay(&mut st, &turn_ix, ev, seq, &at) {
                        crate::decisions::Flow::Skip => continue,
                        crate::decisions::Flow::Done => {}
                    }
                }
                "gate.open" => {
                    st.gates.push(Gate {
                        id: sv("gate"),
                        kind: sv("gate_kind"),
                        refr: ev
                            .get("ref")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                        round: ev["round"].as_u64().unwrap_or(1) as u32,
                        open_seq: seq,
                        open_at: at.clone(),
                        status: "open".into(),
                        simulated: false,
                        decided_seq: None,
                        turn: None,
                        note: String::new(),
                        quote: String::new(),
                        message: String::new(),
                        caution: String::new(),
                        transcript: String::new(),
                        snapshot: ev.get("snapshot").cloned().unwrap_or(Value::Null),
                        tests_rule: ev["tests_rule"].as_bool().unwrap_or(false),
                        superseded_by: String::new(),
                    });
                }
                "gate.superseded" => {
                    // Taken only for an open round and an amendment approved before it: the approval and
                    // this event are written together.
                    let gid = sv("gate");
                    let aid = sv("amend");
                    let approved = st
                        .amends
                        .iter()
                        .any(|a| a.id == aid && a.status == "approved");
                    match st.gates.iter_mut().find(|g| g.id == gid) {
                        Some(g) if g.status == "open" && approved => {
                            g.status = "superseded".into();
                            g.decided_seq = Some(seq);
                            g.superseded_by = aid;
                        }
                        _ => st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.superseded",
                            &[("seq", &seq.to_string()), ("gid", &gid)],
                        )),
                    }
                }
                "gate.approve" | "gate.reject" => {
                    let approve = ev["kind"] == "gate.approve";
                    let gid = sv("gate");
                    let simulated = ev["simulated"].as_bool().unwrap_or(false);
                    let Some(gi) = st.gates.iter().position(|g| g.id == gid) else {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.1",
                            &[("seq", &seq.to_string()), ("gid", &gid.to_string())],
                        ));
                        continue;
                    };
                    if st.gates[gi].status != "open" {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.2",
                            &[("seq", &seq.to_string()), ("gid", &gid.to_string())],
                        ));
                        continue;
                    }
                    // A run hold that stood just before the approval of the plan gate ends with it.
                    let run_hold_before = run_hold(&st).is_some();
                    if simulated {
                        // Valid only inside a granted test run that is still active, or, for the design
                        // gates, under a test-mode grant that is waiting for its run to start.
                        let rid = sv("run");
                        let design = DESIGN_GATES.contains(&st.gates[gi].kind.as_str());
                        let by_run = st
                            .runs
                            .iter()
                            .any(|r| r.id == rid && r.test_mode && !r.ended && r.start_seq < seq);
                        let by_grant = rid.is_empty()
                            && design
                            && ev
                                .get("grant")
                                .and_then(|v| v.as_u64())
                                .map(|g| st.pending_grants.contains(&g))
                                .unwrap_or(false);
                        if !(approve && (by_run || by_grant)) {
                            st.ignored.push(strings::t(
                                "sweep_core.events.replay_log_with.3",
                                &[("seq", &seq.to_string()), ("gid", &gid.to_string())],
                            ));
                            continue;
                        }
                        if let Some(r) = st.runs.iter_mut().find(|r| r.id == rid) {
                            r.simulated_used = true;
                        }
                        let g = &mut st.gates[gi];
                        g.status = "approved".into();
                        g.simulated = true;
                        g.decided_seq = Some(seq);
                    } else {
                        let tseq = ev["turn"].as_u64().unwrap_or(0);
                        let open_seq = st.gates[gi].open_seq;
                        if !decision_turn_ok(
                            kind,
                            &st,
                            &turn_ix,
                            tseq,
                            open_seq,
                            seq,
                            &sv("quote"),
                            if approve {
                                Decide::Approve
                            } else {
                                Decide::Reject
                            },
                        ) {
                            st.ignored.push(strings::t(
                                "sweep_core.events.replay_log_with.4",
                                &[("seq", &seq.to_string()), ("gid", &gid.to_string())],
                            ));
                            continue;
                        }
                        st.turns[turn_ix[&tseq]].used = true;
                        let message = st.turns[turn_ix[&tseq]].text.clone();
                        let tcheck = st.turns[turn_ix[&tseq]].transcript.clone();
                        let g = &mut st.gates[gi];
                        g.message = message;
                        g.transcript = tcheck;
                        g.status = if approve {
                            "approved".into()
                        } else {
                            "rejected".into()
                        };
                        g.decided_seq = Some(seq);
                        g.turn = Some(tseq);
                        g.note = sv("note");
                        g.quote = sv("quote");
                        g.caution = caution(
                            &g.message,
                            if approve {
                                Decide::Approve
                            } else {
                                Decide::Reject
                            },
                            &Words {
                                approve: st.words_approve.clone(),
                                refuse: st.words_refuse.clone(),
                            },
                        );
                    }
                    if approve
                        && run_hold_before
                        && st.gates[gi].kind == "plan"
                        && st.gates[gi].status == "approved"
                    {
                        st.ck_end_seq = seq;
                    }
                }
                // A decision of the registry, a tie or a move marked the message used in its own log (D-52).
                "message.used" => {
                    if let Some(&i) = ev["turn"].as_u64().and_then(|t| turn_ix.get(&t)) {
                        if !st.turns[i].used {
                            st.marked_first
                                .insert(st.turns[i].seq, (sv("decision"), sv("thing"), sv("hash")));
                        }
                        st.turns[i].used = true;
                    }
                }
                "testmode.grant" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        0,
                        seq,
                        &sv("quote"),
                        Decide::Grant,
                    ) {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.5",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    match ev.get("run").and_then(|v| v.as_str()) {
                        Some(rid) => {
                            if let Some(r) = st.runs.iter_mut().find(|r| r.id == rid && !r.ended) {
                                r.test_mode = true;
                            }
                        }
                        None => st.pending_grants.push(seq),
                    }
                }
                "run.start" => {
                    let mut test_mode = false;
                    if let Some(g) = ev.get("grant").and_then(|v| v.as_u64()) {
                        if let Some(i) = st.pending_grants.iter().position(|x| *x == g) {
                            st.pending_grants.remove(i);
                            test_mode = true;
                        }
                    }
                    st.runs.push(Run {
                        id: sv("run"),
                        start_seq: seq,
                        start_at: at.clone(),
                        test_mode,
                        ended: false,
                        simulated_used: false,
                        checks_off: st.checks_default.clone(),
                        wave: None,
                        unit_checks: None,
                    });
                }
                "wave.propose" | "unitchecks.propose" => {
                    st.setting_proposals.push(SettingProposal {
                        seq,
                        topic: if ev["kind"] == "wave.propose" {
                            "wave"
                        } else {
                            "unitchecks"
                        }
                        .into(),
                        scope: sv("scope"),
                        value: ev["value"].clone(),
                        run: st
                            .runs
                            .iter()
                            .rev()
                            .find(|r| !r.ended)
                            .map(|r| r.id.clone())
                            .unwrap_or_default(),
                        used: false,
                    });
                }
                "wave.set" | "unitchecks.set" => {
                    let topic = if ev["kind"] == "wave.set" {
                        "wave"
                    } else {
                        "unitchecks"
                    };
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let pseq = ev["proposal"].as_u64().unwrap_or(0);
                    let active = st
                        .runs
                        .iter()
                        .rev()
                        .find(|r| !r.ended)
                        .map(|r| r.id.clone())
                        .unwrap_or_default();
                    let prop = st.setting_proposals.iter().find(|x| x.seq == pseq).cloned();
                    let ok = prop
                        .as_ref()
                        .map(|x| {
                            x.topic == topic
                                && x.scope == sv("scope")
                                && x.value == ev["value"]
                                && !x.used
                                && !st
                                    .setting_proposals
                                    .iter()
                                    .any(|y| y.topic == topic && y.seq > x.seq && y.seq < tseq)
                                && (x.scope == "default" || (!active.is_empty() && x.run == active))
                        })
                        .unwrap_or(false)
                        && decision_turn_ok(
                            kind,
                            &st,
                            &turn_ix,
                            tseq,
                            pseq,
                            seq,
                            &sv("quote"),
                            Decide::Approve,
                        );
                    if !ok {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.6",
                            &[("seq", &seq.to_string()), ("topic", topic)],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    if let Some(x) = st.setting_proposals.iter_mut().find(|x| x.seq == pseq) {
                        x.used = true;
                    }
                    let scope = sv("scope");
                    let value = ev["value"].clone();
                    if topic == "wave" {
                        if scope == "default" || scope == "both" {
                            st.wave_default = Some(json!({
                                "enabled": value["source"] != "none",
                                "checks": value["checks"],
                            }));
                        }
                        if scope == "run" || scope == "both" {
                            if let Some(r) = st.runs.iter_mut().rev().find(|r| !r.ended) {
                                r.wave = Some(value);
                            }
                        }
                    } else if let Some(r) = st.runs.iter_mut().rev().find(|r| !r.ended) {
                        r.unit_checks = Some(value);
                    }
                }
                "wave.check.start" => {
                    let key = (sv("checkpoint"), ev["wave"].as_u64().unwrap_or(0) as u32);
                    st.wave_runs.insert(
                        key.clone(),
                        WaveRun {
                            checkpoint: key.0,
                            wave: key.1,
                            content: sv("content"),
                            state: "running".into(),
                            start_seq: seq,
                            start_at: at.clone(),
                            ..Default::default()
                        },
                    );
                }
                "wave.check.run" => {
                    let key = (sv("checkpoint"), ev["wave"].as_u64().unwrap_or(0) as u32);
                    let w = st.wave_runs.entry(key.clone()).or_insert_with(|| WaveRun {
                        checkpoint: key.0.clone(),
                        wave: key.1,
                        ..Default::default()
                    });
                    w.content = sv("content");
                    w.state = sv("state");
                    w.failed = ev["failed"].as_array().cloned().unwrap_or_default();
                    w.receipts = crate::store::str_list(ev, "receipts");
                }
                "checks.propose" => {
                    st.checks_proposals.push(CheckProposal {
                        seq,
                        scope: sv("scope"),
                        changes: changes_from_json(&ev["changes"]),
                        run: st
                            .runs
                            .iter()
                            .rev()
                            .find(|r| !r.ended)
                            .map(|r| r.id.clone())
                            .unwrap_or_default(),
                        used: false,
                    });
                }
                // The check settings a new intent started from, copied from its space's default when the
                // intent was created (R-18). Written by the engine; it holds no decision of its own.
                "checks.inherited" => {
                    if let Some(off) = ev["off"].as_object() {
                        for (n, r) in off {
                            st.checks_default
                                .insert(n.clone(), r.as_str().unwrap_or("").to_string());
                        }
                    }
                }
                "checks.set" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let pseq = ev["proposal"].as_u64().unwrap_or(0);
                    let changes = changes_from_json(&ev["changes"]);
                    let prop = st.checks_proposals.iter().find(|x| x.seq == pseq).cloned();
                    // Switching the checkpoint review off ends the hold of every open finding: its words are
                    // bound like the other decisions.
                    let mut bound = pseq;
                    if prop.is_some() && ckreview_required_now(&st) {
                        let scope = sv("scope");
                        if !review_required_after(&mut st, &scope, &changes) {
                            let open = open_blocking_checkpoints(&st, &ck_rounds);
                            match review_off_bound(&st, &open, pseq, seq) {
                                Ok(b) => bound = b,
                                Err((_, h)) => {
                                    st.ignored.push(strings::t(
                                        "sweep_core.events.replay_log_with.7",
                                        &[
                                            ("seq", &seq.to_string()),
                                            ("during", &h.during().to_string()),
                                        ],
                                    ));
                                    continue;
                                }
                            }
                        }
                    }
                    let ok = prop
                        .as_ref()
                        .map(|x| {
                            let active = st
                                .runs
                                .iter()
                                .rev()
                                .find(|r| !r.ended)
                                .map(|r| r.id.clone())
                                .unwrap_or_default();
                            x.scope == sv("scope")
                                && x.changes == changes
                                && !x.used
                                && !st
                                    .checks_proposals
                                    .iter()
                                    .any(|y| y.seq > x.seq && y.seq < tseq)
                                && (x.scope == "default" || (!active.is_empty() && x.run == active))
                        })
                        .unwrap_or(false)
                        && decision_turn_ok(
                            kind,
                            &st,
                            &turn_ix,
                            tseq,
                            bound,
                            seq,
                            &sv("quote"),
                            Decide::Approve,
                        );
                    if !ok {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.8",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    if let Some(x) = st.checks_proposals.iter_mut().find(|x| x.seq == pseq) {
                        x.used = true;
                    }
                    let scope = sv("scope");
                    if scope == "default" || scope == "both" {
                        apply_changes(&mut st.checks_default, &changes);
                    }
                    if scope == "run" || scope == "both" {
                        if let Some(r) = st.runs.iter_mut().rev().find(|r| !r.ended) {
                            apply_changes(&mut r.checks_off, &changes);
                        }
                    }
                }
                "run.stop" => {
                    let rid = sv("run");
                    if let Some(r) = st.runs.iter_mut().find(|r| r.id == rid) {
                        r.ended = true;
                    }
                }
                "unit.start" => {
                    let ck = unit_start_checkpoint(ev);
                    if !ck.is_empty() {
                        st.ck_first_start.entry(ck.clone()).or_insert(seq);
                    }
                    if !sv("repo").is_empty() && !sv("base_commit").is_empty() {
                        st.tips.insert((sv("repo"), sv("unit")), sv("base_commit"));
                    }
                    if !sv("repo").is_empty()
                        && !ck.is_empty()
                        && !sv("checkpoint_commit").is_empty()
                    {
                        st.tips
                            .insert((sv("repo"), ck.clone()), sv("checkpoint_commit"));
                    }
                    if !sv("repo").is_empty() && !sv("main_base").is_empty() {
                        st.base.entry(sv("repo")).or_insert_with(|| sv("main_base"));
                    }
                    let u = st.units.entry(sv("unit")).or_default();
                    u.state = "running".into();
                    u.base_commit = sv("base_commit");
                    u.started_at = at.clone();
                    u.last_seq = seq;
                    u.last_at = at.clone();
                }
                "branch.tip" => {
                    if !sv("repo").is_empty() && !sv("id").is_empty() && !sv("commit").is_empty() {
                        st.tips.insert((sv("repo"), sv("id")), sv("commit"));
                    }
                }
                "unit.report" => {
                    let u = st.units.entry(sv("unit")).or_default();
                    let to = sv("to");
                    if matches!(to.as_str(), "blocked" | "parked") && u.state != to {
                        u.prev_state = u.state.clone();
                    }
                    if to == "parked" {
                        u.parked_in_review = sv("from") == "review";
                    }
                    u.state = to.clone();
                    if ev["result"] == "findings" {
                        u.rounds += 1;
                    }
                    if ev["result"] == "blocked" {
                        u.attempts += 1;
                    }
                    if matches!(to.as_str(), "review" | "reviewed") {
                        u.attempts = 0;
                    }
                    let c = ev["cost"].as_f64().unwrap_or(0.0);
                    if ev["cost"].as_f64().is_none() {
                        st.unknown_costs += 1;
                    }
                    u.cost += c;
                    st.cost += c;
                    let note = sv("note");
                    if to == "blocked" {
                        u.blocked_note = note.clone();
                    }
                    if !note.is_empty() {
                        u.notes.push(note);
                    }
                    if ev["result"] == "findings" {
                        for f in ev["findings"].as_array().into_iter().flatten() {
                            if let Some(id) = f.as_str() {
                                if !u.open_findings.iter().any(|o| o == id) {
                                    u.open_findings.push(id.to_string());
                                }
                                // The level the report filed it with (D-98): a report that kept none leaves none.
                                if let Some(l) = ev["levels"][id].as_str() {
                                    u.finding_levels.insert(id.to_string(), l.to_string());
                                }
                                u.finding_rounds.insert(
                                    id.to_string(),
                                    ev["round"].as_u64().unwrap_or(0) as u32,
                                );
                            }
                        }
                    } else if ev["from"] == "fixing" {
                        // The builder's `fixed` report marks every open finding of the unit fixed.
                        u.open_findings.clear();
                    }
                    if ev.get("round").is_some() {
                        u.review_seq = seq;
                        u.review_rounds.push(json!({
                            "round": ev["round"], "content": ev["content"], "head": ev["head"],
                            "covered": ev["covered"], "result": ev["result"],
                        }));
                    }
                    u.last_seq = seq;
                    u.last_at = at.clone();
                }
                "unit.scope.request" => {
                    let u = st.units.entry(sv("unit")).or_default();
                    u.attempts += 1;
                    let c = ev["cost"].as_f64().unwrap_or(0.0);
                    u.cost += c;
                    u.last_seq = seq;
                    u.last_at = at.clone();
                    st.cost += c;
                    st.scope.entry(sv("unit")).or_default().open = Some(ScopeReq {
                        seq,
                        at: at.clone(),
                        from: sv("from"),
                        files: ev["files"].as_array().cloned().unwrap_or_default(),
                    });
                }
                "unit.scope.grant" => {
                    let sc = st.scope.entry(sv("unit")).or_default();
                    sc.open = None;
                    let n = sc.grants.len() as u32 + 1;
                    sc.grants.push(ScopeGrant {
                        n,
                        seq,
                        at: at.clone(),
                        files: ev["files"].as_array().cloned().unwrap_or_default(),
                        marks: ev["marks"].as_array().cloned().unwrap_or_default(),
                        request: ev["request"].as_u64().unwrap_or(0),
                        withdrawn: None,
                        undo: false,
                    });
                    let c = ev["cost"].as_f64().unwrap_or(0.0);
                    st.cost += c;
                    if let Some(u) = st.units.get_mut(&sv("unit")) {
                        u.cost += c;
                        u.last_seq = seq;
                        u.last_at = at.clone();
                    }
                }
                "unit.scope.refused" => {
                    // A hard refusal never opened a request, so it counts here; an extension's request
                    // was counted when it was made.
                    let hard = sv("refusal") == "hard";
                    let sc = st.scope.entry(sv("unit")).or_default();
                    sc.open = None;
                    sc.refused.push(json!({
                        "seq": seq, "at": at, "refusal": sv("refusal"), "files": ev["files"],
                    }));
                    let u = st.units.entry(sv("unit")).or_default();
                    if u.state != "blocked" {
                        u.prev_state = u.state.clone();
                    }
                    u.state = "blocked".into();
                    // The refusal replaces any older note; it carries its own note or none.
                    u.blocked_note = sv("note");
                    if hard {
                        u.attempts += 1;
                        let c = ev["cost"].as_f64().unwrap_or(0.0);
                        u.cost += c;
                        st.cost += c;
                    }
                    u.last_seq = seq;
                    u.last_at = at.clone();
                }
                "unit.scope.revert" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        0,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.9",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    let n = ev["n"].as_u64().unwrap_or(0) as u32;
                    let to = sv("to");
                    if let Some(g) = st
                        .scope
                        .get_mut(&sv("unit"))
                        .and_then(|sc| sc.grants.iter_mut().find(|g| g.n == n))
                    {
                        g.withdrawn = Some((sv("quote"), at.clone()));
                        g.undo = !to.is_empty();
                    }
                    if !to.is_empty() {
                        if let Some(u) = st.units.get_mut(&sv("unit")) {
                            if u.state != "landed" {
                                u.state = to;
                                u.last_seq = seq;
                                u.last_at = at.clone();
                            }
                        }
                    }
                }
                "unit.role-report" => {
                    // The cost a role reports counts in the total, and for a unit also in the unit's.
                    let c = ev["cost"].as_f64().unwrap_or(0.0);
                    if ev["cost"].as_f64().is_none() {
                        st.unknown_costs += 1;
                    }
                    st.cost += c;
                    if let Some(u) = st.units.get_mut(&sv("unit")) {
                        u.cost += c;
                    }
                }
                "cost.recorded" => {
                    // The engine's own reading of a cost (C-9): a new reading adds what it found over the
                    // one before it, replaces a cost passed by hand once, and ends the unknown it settles.
                    let c =
                        ev["delta"].as_f64().unwrap_or(0.0) - ev["hand"].as_f64().unwrap_or(0.0);
                    st.cost += c;
                    if let Some(u) = st.units.get_mut(&sv("unit")) {
                        u.cost += c;
                    }
                    if ev["was_unknown"] == true {
                        st.unknown_costs = st.unknown_costs.saturating_sub(1);
                    }
                    if ev["counts_unknown"] == true {
                        st.unknown_costs += 1;
                    }
                }
                "mockup.attached" => {
                    st.mockups.push(MockupAttach {
                        seq,
                        hash: sv("hash"),
                        canvas: sv("canvas"),
                        at: at.clone(),
                    });
                }
                "mockup.hold" => {
                    st.mockup_holds.push(seq);
                }
                "mockup.unreadable" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let Some(hold) = st.mockup_hold_seq() else {
                        st.ignored.push(crate::strings::t(
                            "sweep_core.join.canvas_no_hold",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    };
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        hold,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(crate::strings::t(
                            "sweep_core.join.canvas_no_turn",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    st.mockup_unreadable.push((sv("quote"), seq, at.clone()));
                }
                "unit.land" => {
                    if !sv("repo").is_empty()
                        && !sv("checkpoint").is_empty()
                        && !sv("tip").is_empty()
                    {
                        st.tips.insert((sv("repo"), sv("checkpoint")), sv("tip"));
                    }
                    let u = st.units.entry(sv("unit")).or_default();
                    u.state = "landed".into();
                    u.landed_hash = sv("hash");
                    u.landed_run = sv("run");
                    u.last_seq = seq;
                    u.last_at = at.clone();
                }
                "evidence.run" => {
                    if let Some(u) = st.units.get_mut(&sv("unit")) {
                        if ev["exit"].as_i64().unwrap_or(0) != 0
                            && matches!(u.state.as_str(), "running" | "fixing")
                        {
                            u.attempts += 1;
                        }
                    }
                }
                "checkpoint.sync.open" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        0,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.10",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    st.sync_open = Some(SyncOpen {
                        checkpoint: sv("checkpoint"),
                        repos: ev["repos"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|r| SyncRepo {
                                repo: r["repo"].as_str().unwrap_or("").to_string(),
                                main: r["main"].as_str().unwrap_or("").to_string(),
                                before: r["before"].as_str().unwrap_or("").to_string(),
                                files: crate::store::str_list(r, "files"),
                                merge: r["merge"].as_str().unwrap_or("").to_string(),
                                allowed: crate::store::str_list(r, "allowed"),
                            })
                            .collect(),
                        phase: "resolve".into(),
                        rounds: 0,
                        reason: String::new(),
                        findings: vec![],
                        open_seq: seq,
                        park_seq: 0,
                        floor: ev["receipt_floor"].as_u64().unwrap_or(0),
                        failed: ev["failed"].as_array().cloned().unwrap_or_default(),
                        unblocks: 0,
                        block_seq: 0,
                        wait_seq: 0,
                    });
                }
                "checkpoint.sync.built" => {
                    if let Some(o) = st.sync_open.as_mut() {
                        o.phase = "review".into();
                    }
                }
                "checkpoint.sync.reviewed" => {
                    if let Some(o) = st.sync_open.as_mut() {
                        o.rounds += 1;
                        o.phase = sv("to");
                        if o.phase == "parked" {
                            o.park_seq = seq;
                        }
                        o.reason = sv("reason");
                        o.findings = ev["findings"].as_array().cloned().unwrap_or_default();
                    }
                }
                "checkpoint.sync.park" => {
                    if let Some(o) = st.sync_open.as_mut() {
                        o.phase = "parked".into();
                        o.park_seq = seq;
                        o.reason = sv("reason");
                    }
                }
                "checkpoint.sync.block" => {
                    if let Some(o) = st.sync_open.as_mut() {
                        o.phase = "blocked".into();
                        o.block_seq = seq;
                        o.wait_seq = 0;
                        o.reason = sv("reason");
                    }
                }
                "checkpoint.sync.unblock" => {
                    if let Some(o) = st.sync_open.as_mut().filter(|o| o.phase == "blocked") {
                        if sv("judgment") == "fixed" {
                            o.phase = "resolve".into();
                            o.unblocks += 1;
                            o.reason.clear();
                            o.wait_seq = 0;
                        } else {
                            o.wait_seq = seq;
                        }
                    }
                }
                "checkpoint.sync.release" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let bound = st
                        .sync_open
                        .as_ref()
                        .map(|o| sync_bound(&st, o, true))
                        .unwrap_or(0);
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        bound,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.11",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    if let Some(o) = st.sync_open.as_mut() {
                        o.phase = "resolve".into();
                        o.rounds = 0;
                        o.unblocks = 0;
                        o.reason.clear();
                    }
                }
                "checkpoint.sync.abort" => {
                    if st.sync_open.take().is_some() {
                        st.ck_end_seq = seq;
                    }
                }
                "checkpoint.hold" => {
                    let k = sv("checkpoint");
                    let cause = sv("cause");
                    if cause.is_empty() {
                        // The end of a hold made only by `unreachable` marks moves no cut-off (D-110).
                        if st.ck_holds.remove(&k).is_some_and(|h| !h.unreachable_only) {
                            st.ck_end_seq = seq;
                        }
                    } else {
                        let started = st.ck_holds.get(&k).map(|h| h.seq).unwrap_or(seq);
                        // A hold that was more than `unreachable` marks and now is only those ends the part that
                        // decided nothing: the cut-off moves to this moment (D-110).
                        let now_only = ev["unreachable_only"].as_bool().unwrap_or(false);
                        if now_only && st.ck_holds.get(&k).is_some_and(|h| !h.unreachable_only) {
                            st.ck_end_seq = seq;
                        }
                        // A hold for which no fix opens any more ends the part that was not put to the human.
                        let now_no_fix = ev["no_fix"].as_bool().unwrap_or(false);
                        if now_no_fix && st.ck_holds.get(&k).is_some_and(|h| !h.no_fix) {
                            st.ck_end_seq = seq;
                        }
                        st.ck_holds.insert(
                            k,
                            CkHold {
                                cause,
                                detail: sv("detail"),
                                seq: started,
                                unreachable_only: ev["unreachable_only"].as_bool().unwrap_or(false),
                                no_fix: ev["no_fix"].as_bool().unwrap_or(false),
                            },
                        );
                    }
                }
                "checkpoint.check.accept" => {
                    let k = sv("checkpoint");
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let checks = crate::store::str_list(ev, "checks");
                    let bound = st
                        .ck_holds
                        .get(&k)
                        .filter(|h| h.cause == "marked")
                        .filter(|h| {
                            let named: Vec<&str> = h.detail.split(',').collect();
                            !checks.is_empty() && checks.iter().all(|c| named.contains(&c.as_str()))
                        })
                        // The words count only after the hold started and after the latest end of a fix: a
                        // failed mark is offered to the human when its fix is gone, not when it was made.
                        .map(|h| h.seq.max(st.ck_end_seq));
                    let marks_ev = ev["marks"].as_array().cloned().unwrap_or_default();
                    let offered = marks_ev.iter().all(|m| {
                        m["mark"].as_str() == Some("unreachable")
                            || failed_mark_offered(&st, &k, &sv("content_hash"))
                    });
                    let marked_hold =
                        offered && matches!(hold(&st, &k, seq), Some(Hold::Marked { .. }));
                    let Some(bound) = bound
                        .filter(|_| marked_hold && !st.closed.contains_key(&k) && !st.absent.on)
                    else {
                        st.ignored.push(crate::strings::t(
                            "check_accept.ignored.hold",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    };
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        bound,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(crate::strings::t(
                            "check_accept.ignored.turn",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    let marks = ev["marks"].as_array().cloned().unwrap_or_default();
                    for c in &checks {
                        let m = marks
                            .iter()
                            .find(|m| m["check"].as_str() == Some(c.as_str()));
                        st.check_accepts.insert(
                            (k.clone(), c.clone()),
                            CheckAccept {
                                seq,
                                content: sv("content_hash"),
                                mark: m.and_then(|m| m["mark"].as_str()).unwrap_or("").to_string(),
                                reason: m
                                    .and_then(|m| m["reason"].as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                turn: tseq,
                                quote: sv("quote"),
                                skipped: false,
                            },
                        );
                    }
                }
                "checkpoint.check.flaky" => {
                    let k = sv("checkpoint");
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let bound = crate::rerun::words_bound(&st, &k);
                    if crate::store::str_list(ev, "checks").is_empty()
                        || st.closed.contains_key(&k)
                        || st.absent.on
                        || !decision_turn_ok(
                            "checkpoint.check.flaky",
                            &st,
                            &turn_ix,
                            tseq,
                            bound,
                            seq,
                            &sv("quote"),
                            Decide::Approve,
                        )
                    {
                        st.ignored.push(crate::strings::t(
                            "ckflaky.ignored",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                }
                "checkpoint.check.human_skip" => {
                    let k = sv("checkpoint");
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let checks = crate::store::str_list(ev, "checks");
                    let bound = crate::rerun::words_bound(&st, &k);
                    if checks.is_empty()
                        || st.closed.contains_key(&k)
                        || st.absent.on
                        || !decision_turn_ok(
                            "checkpoint.check.human_skip",
                            &st,
                            &turn_ix,
                            tseq,
                            bound,
                            seq,
                            &sv("quote"),
                            Decide::Approve,
                        )
                    {
                        st.ignored.push(crate::strings::t(
                            "ckskip.ignored",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    for c in &checks {
                        st.check_accepts.insert(
                            (k.clone(), c.clone()),
                            CheckAccept {
                                seq,
                                content: String::new(),
                                mark: "skipped".to_string(),
                                reason: String::new(),
                                turn: tseq,
                                quote: sv("quote"),
                                skipped: true,
                            },
                        );
                    }
                }
                "checkpoint.sync" => {
                    // A sync that agents resolved was asked for in the human's words when it opened.
                    let via_open = ev["via_open"].as_bool().unwrap_or(false);
                    if !via_open {
                        let tseq = ev["turn"].as_u64().unwrap_or(0);
                        // The start of a sync is the human's request itself (no bound); a sync resolved by hand
                        // takes only words written after it opened.
                        let bound = st
                            .sync_open
                            .as_ref()
                            .filter(|o| o.checkpoint == sv("checkpoint"))
                            .map(|o| sync_bound(&st, o, false))
                            .unwrap_or(0);
                        if !decision_turn_ok(
                            kind,
                            &st,
                            &turn_ix,
                            tseq,
                            bound,
                            seq,
                            &sv("quote"),
                            Decide::Approve,
                        ) {
                            st.ignored.push(strings::t(
                                "sweep_core.events.replay_log_with.12",
                                &[("seq", &seq.to_string())],
                            ));
                            continue;
                        }
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                    if st
                        .sync_open
                        .as_ref()
                        .map(|o| o.checkpoint == sv("checkpoint"))
                        .unwrap_or(false)
                    {
                        st.sync_open = None;
                        st.ck_end_seq = seq;
                    }
                    for r in ev["repos"].as_array().into_iter().flatten() {
                        if let Some(t) = r["tip"].as_str().filter(|t| !t.is_empty()) {
                            st.tips.insert(
                                (
                                    r["repo"].as_str().unwrap_or("").to_string(),
                                    sv("checkpoint"),
                                ),
                                t.to_string(),
                            );
                        }
                        st.synced.push((
                            sv("checkpoint"),
                            r["repo"].as_str().unwrap_or("").to_string(),
                            r["main"].as_str().unwrap_or("").to_string(),
                        ));
                    }
                    // No receipt floor is raised here. A receipt names the content it ran at, so a sync that
                    // changes the content already puts the old receipts out of count by that hash. A sync that
                    // leaves the content as it was must not: the audit and the checkpoint review still count
                    // their round at that content as done, so nothing could produce a new receipt. The event
                    // still carries `reopen_checks` and `receipt_floor`; replay ignores them here.
                }
                "checkpoint.fix.open" => {
                    let ck = sv("checkpoint");
                    let source = sv("source");
                    let ids_all = id_pairs(&ev["finding_ids"]);
                    let findings_all = ev["findings"].as_array().cloned().unwrap_or_default();
                    // The human findings that waited for a fix and this opening takes (R-81) are judged apart: the
                    // other findings meet the rules of the way the fix was opened, as before.
                    let mut human_taken: Vec<(u32, u32)> = Vec::new();
                    let mut ids_named = ids_all.clone();
                    let mut findings_named = findings_all.clone();
                    if source != "check" && source != "wave" && ids_all.len() == findings_all.len()
                    {
                        let waiting = st.ck_human_wait.get(&ck).cloned().unwrap_or_default();
                        let (mut rest_ids, mut rest_findings) = (Vec::new(), Vec::new());
                        for ((r, i), f) in ids_all.iter().zip(&findings_all) {
                            let own = waiting.contains(&(*r, *i))
                                && ck_rounds
                                    .get(&(ck.clone(), *r))
                                    .and_then(|l| l.get((*i as usize).wrapping_sub(1)))
                                    == Some(f);
                            if own {
                                human_taken.push((*r, *i));
                            } else {
                                rest_ids.push((*r, *i));
                                rest_findings.push(f.clone());
                            }
                        }
                        ids_named = rest_ids;
                        findings_named = rest_findings;
                    }
                    let mut report_round: Option<(String, u32)> = None;
                    let why: Option<&str> = if source == "check" || source == "wave" {
                        if !findings_named.is_empty() || !ids_named.is_empty() {
                            Some(&strings::t("sweep_core.events.replay_log_with.13", &[]))
                        } else {
                            None
                        }
                    } else {
                        // Every source that is not a failed check or a wave is a fix of review findings, and is
                        // judged as one: a source no honest path writes has no way to be justified.
                        match ev.get("opened_by") {
                            None => {
                                if marked_seen {
                                    Some(&strings::t("sweep_core.events.replay_log_with.14", &[]))
                                } else {
                                    None
                                }
                            }
                            Some(v) => match v.as_str().unwrap_or("") {
                                "pick" => {
                                    if ev["human"]["turn"].as_u64().is_some() {
                                        None
                                    } else {
                                        Some(&strings::t(
                                            "sweep_core.events.replay_log_with.15",
                                            &[],
                                        ))
                                    }
                                }
                                "low" => {
                                    // Each finding the event names is looked up in the round the replay recorded.
                                    let recorded_low = |r: u32, i: u32| {
                                        i >= 1
                                            && ck_rounds
                                                .get(&(ck.clone(), r))
                                                .and_then(|l| l.get(i as usize - 1))
                                                .map(|f| f["severity"].as_str() == Some("low"))
                                                .unwrap_or(false)
                                    };
                                    if !findings_named.is_empty()
                                        && findings_named
                                            .iter()
                                            .all(|f| f["severity"].as_str() == Some("low"))
                                        && !ids_named.is_empty()
                                        && ids_named.iter().all(|(r, i)| recorded_low(*r, *i))
                                    {
                                        None
                                    } else {
                                        Some(&strings::t(
                                            "sweep_core.events.replay_log_with.16",
                                            &[],
                                        ))
                                    }
                                }
                                "release" => {
                                    let next = events.get(ix + 1);
                                    let ok = next
                                        .filter(|n| {
                                            n["kind"].as_str() == Some("checkpoint.review.release")
                                                && n["checkpoint"].as_str() == Some(ck.as_str())
                                        })
                                        .map(|n| {
                                            let base = round_report_seq(
                                                &st,
                                                &ck,
                                                n["after_round"].as_u64().unwrap_or(0) as u32,
                                            );
                                            let nseq = n["seq"].as_u64().unwrap_or(0);
                                            if n["by"].as_str() == Some(crate::judge::findings::BY)
                                            {
                                                return decision_bound(&st, &ck, base, seq).is_ok()
                                                    && crate::judge::release::backs(
                                                        &st, n, nseq, &ck, "review",
                                                    );
                                            }
                                            match decision_bound(&st, &ck, base, seq) {
                                                Ok(b) => decision_turn_ok(
                                                    kind,
                                                    &st,
                                                    &turn_ix,
                                                    n["turn"].as_u64().unwrap_or(0),
                                                    b,
                                                    n["seq"].as_u64().unwrap_or(0),
                                                    n["quote"].as_str().unwrap_or(""),
                                                    Decide::Approve,
                                                ),
                                                Err(_) => false,
                                            }
                                        })
                                        .unwrap_or(false);
                                    if ok {
                                        None
                                    } else {
                                        Some(&strings::t(
                                            "sweep_core.events.replay_log_with.17",
                                            &[],
                                        ))
                                    }
                                }
                                "report" => {
                                    if ids_named.is_empty() {
                                        if crate::ckreview::required(&st) {
                                            Some(&strings::t(
                                                "sweep_core.events.replay_log_with.18",
                                                &[],
                                            ))
                                        } else {
                                            None
                                        }
                                    } else {
                                        let round = ids_named[0].0;
                                        let key = (ck.clone(), round);
                                        if ids_named.iter().any(|i| i.0 != round) {
                                            Some(&strings::t(
                                                "sweep_core.events.replay_log_with.19",
                                                &[],
                                            ))
                                        } else {
                                            match ck_rounds.get(&key) {
                                                None => Some(&strings::t(
                                                    "sweep_core.events.replay_log_with.20",
                                                    &[],
                                                )),
                                                Some(list) if *list != findings_named => {
                                                    Some(&strings::t(
                                                        "sweep_core.events.replay_log_with.21",
                                                        &[],
                                                    ))
                                                }
                                                Some(_) if report_used.contains(&key) => {
                                                    Some(&strings::t(
                                                        "sweep_core.events.replay_log_with.22",
                                                        &[],
                                                    ))
                                                }
                                                Some(_) if parked_rounds.contains(&key) => {
                                                    Some(&strings::t(
                                                        "sweep_core.events.replay_log_with.23",
                                                        &[],
                                                    ))
                                                }
                                                Some(_)
                                                    if !prev_of(ix)
                                                        .map(|d| {
                                                            d["kind"].as_str()
                                                                == Some("checkpoint.review.done")
                                                                && d["checkpoint"].as_str()
                                                                    == Some(ck.as_str())
                                                                && d["round"].as_u64()
                                                                    == Some(round as u64)
                                                        })
                                                        .unwrap_or(false) =>
                                                {
                                                    Some(&strings::t(
                                                        "sweep_core.events.replay_log_with.24",
                                                        &[],
                                                    ))
                                                }
                                                Some(_) => {
                                                    report_round = Some(key);
                                                    None
                                                }
                                            }
                                        }
                                    }
                                }
                                "audit" => {
                                    // One fix after the audits: each finding it names is a blocking finding of a
                                    // round of an audit source, as the replay recorded it.
                                    let ok = !ids_named.is_empty()
                                        && ids_named.len() == findings_named.len()
                                        && ids_named.iter().zip(findings_named.iter()).all(
                                            |((r, i), f)| {
                                                *i >= 1
                                                    && matches!(
                                                        f["severity"].as_str(),
                                                        Some("critical" | "high" | "medium")
                                                    )
                                                    && ck_rounds
                                                        .get(&(ck.clone(), *r))
                                                        .and_then(|l| l.get(*i as usize - 1))
                                                        == Some(f)
                                            },
                                        );
                                    if ok {
                                        None
                                    } else {
                                        Some(&strings::t(
                                            "sweep_core.events.replay_log_with.25",
                                            &[],
                                        ))
                                    }
                                }
                                "human" => {
                                    // A fix opened for the human findings that wait: it holds at least one, and
                                    // every other finding it names is a blocking finding of an audit's round.
                                    let ok = !human_taken.is_empty()
                                        && ids_named.len() == findings_named.len()
                                        && ids_named.iter().zip(findings_named.iter()).all(
                                            |((r, i), f)| {
                                                *i >= 1
                                                    && crate::ckreview::blocking(f)
                                                    && st
                                                        .ck_round_source
                                                        .get(&(ck.clone(), *r))
                                                        .is_some_and(|x| {
                                                            crate::ckreview::is_audit(x)
                                                        })
                                                    && ck_rounds
                                                        .get(&(ck.clone(), *r))
                                                        .and_then(|l| l.get(*i as usize - 1))
                                                        == Some(f)
                                            },
                                        );
                                    if ok {
                                        None
                                    } else {
                                        marked_seen = true;
                                        st.ignored.push(crate::strings::t(
                                            "human_fix.ignored.open",
                                            &[("seq", &seq.to_string()), ("k", &ck)],
                                        ));
                                        continue;
                                    }
                                }
                                "reopen" => {
                                    // A fix reopened after an abort for the same findings keeps the human's
                                    // earlier words (R-71): it cites no turn of its own, only the latest opening
                                    // of these findings that the replay counted, which an abort has ended since;
                                    // one abort pays for one reopen. It meets every hold a pick meets.
                                    let named = ids_named.clone();
                                    let quote = ev["human"]["quote"].as_str().unwrap_or("");
                                    let base = put_to_human_seq(&st, &ck, &named);
                                    let held = decision_bound(&st, &ck, base, seq).is_err()
                                        || st.ck_fix.is_some()
                                        || st.sync_open.is_some();
                                    let ok = !held
                                        && ev["human"]["turn"].is_null()
                                        && reusable_pick(&st, &ck, &named).is_some_and(|(e, c)| {
                                            ev["human"]["earlier"].as_u64() == Some(e)
                                                && c.2 == quote
                                        });
                                    if ok {
                                        None
                                    } else {
                                        marked_seen = true;
                                        st.ignored.push(crate::strings::t(
                                            "accept.events.ignored.reopen",
                                            &[("seq", &seq.to_string())],
                                        ));
                                        continue;
                                    }
                                }
                                "judge" => {
                                    // The judge's `fix` while the human is absent (R-75): each finding it names is a
                                    // finding of its round as recorded, and the verdict backs every one.
                                    let same = !ids_named.is_empty()
                                        && ids_named.len() == findings_named.len()
                                        && ids_named.iter().zip(findings_named.iter()).all(
                                            |((r, i), f)| {
                                                *i >= 1
                                                    && ck_rounds
                                                        .get(&(ck.clone(), *r))
                                                        .and_then(|l| l.get(*i as usize - 1))
                                                        == Some(f)
                                            },
                                        );
                                    let base = put_to_human_seq(&st, &ck, &ids_named);
                                    let free = decision_bound(&st, &ck, base, seq).is_ok()
                                        && st.ck_fix.is_none()
                                        && st.sync_open.is_none();
                                    let named: Vec<(String, String)> = ids_named
                                        .iter()
                                        .map(|(r, i)| {
                                            let level = st
                                                .ck_levels
                                                .get(&(ck.clone(), *r))
                                                .and_then(|l| l.get((*i as usize).wrapping_sub(1)))
                                                .cloned()
                                                .unwrap_or_default();
                                            (format!("r{r}.{i}"), level)
                                        })
                                        .collect();
                                    if same
                                        && free
                                        && ev["human"].is_null()
                                        && crate::judge::findings::fix_counts(
                                            &mut st, ev, seq, &ck, &named, false,
                                        )
                                    {
                                        None
                                    } else {
                                        marked_seen = true;
                                        st.ignored.push(crate::strings::t(
                                            "judge_findings.ignored.fix",
                                            &[("seq", &seq.to_string())],
                                        ));
                                        continue;
                                    }
                                }
                                _ => Some(&strings::t("sweep_core.events.replay_log_with.26", &[])),
                            },
                        }
                    };
                    if ev.get("opened_by").is_some() {
                        marked_seen = true;
                    }
                    // The turn an opening cites is judged first (its own notes keep their words); a way that is not
                    // justified then ignores the event before the turn counts as used.
                    let mut cited: Option<u64> = None;
                    if let Some(tseq) = ev["human"]["turn"].as_u64() {
                        let quote = ev["human"]["quote"].as_str().unwrap_or("").to_string();
                        let ids = ids_named.clone();
                        let base = put_to_human_seq(&st, &sv("checkpoint"), &ids);
                        let bound = match decision_bound(&st, &sv("checkpoint"), base, seq) {
                            Ok(b) => b,
                            Err(h) => {
                                st.ignored.push(strings::t(
                                    "sweep_core.events.replay_log_with.27",
                                    &[
                                        ("seq", &seq.to_string()),
                                        ("during", &h.during().to_string()),
                                    ],
                                ));
                                continue;
                            }
                        };
                        if !decision_turn_ok(
                            kind,
                            &st,
                            &turn_ix,
                            tseq,
                            bound,
                            seq,
                            &quote,
                            Decide::Approve,
                        ) {
                            st.ignored.push(strings::t(
                                "sweep_core.events.replay_log_with.28",
                                &[("seq", &seq.to_string())],
                            ));
                            continue;
                        }
                        cited = Some(tseq);
                    }
                    if let Some(w) = why {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.29",
                            &[("seq", &seq.to_string()), ("w", w)],
                        ));
                        continue;
                    }
                    if let Some(tseq) = cited {
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                    if let Some(key) = report_round {
                        report_used.insert(key);
                    }
                    if !human_taken.is_empty() {
                        if let Some(w) = st.ck_human_wait.get_mut(&ck) {
                            w.retain(|x| !human_taken.contains(x));
                        }
                    }
                    let heads: Vec<(String, String)> = ev["before"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|r| {
                            (
                                r["repo"].as_str().unwrap_or("").to_string(),
                                r["head"].as_str().unwrap_or("").to_string(),
                            )
                        })
                        .collect();
                    let findings = ev["findings"].as_array().cloned().unwrap_or_default();
                    let counted_from = match ev["opened_by"].as_str() {
                        Some("pick") => ev["human"]["turn"]
                            .as_u64()
                            .map(|t| (t, ev["human"]["quote"].as_str().unwrap_or("").to_string())),
                        Some("reopen") => ev["human"]["earlier"]
                            .as_u64()
                            .and_then(|e| st.ck_picks.get(&e))
                            .map(|c| (c.1, c.2.clone())),
                        _ => None,
                    };
                    if let Some((t, q)) = counted_from {
                        st.ck_picks
                            .insert(seq, (sv("checkpoint"), t, q, ids_named.clone()));
                    }
                    // A fix at work is not a parked review: the human's pick or reopen, or the fix a release
                    // opens, ends the review's park until that fix ends.
                    st.ck_review_parked.remove(&sv("checkpoint"));
                    st.ck_fix = Some(CkFixOpen {
                        checkpoint: sv("checkpoint"),
                        source: sv("source"),
                        phase: "fix".into(),
                        history: if findings.is_empty() {
                            vec![]
                        } else {
                            vec![json!({"round": 0, "findings": findings})]
                        },
                        origin_findings: findings.clone(),
                        origin_ids: ev["finding_ids"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|x| {
                                (
                                    x["round"].as_u64().unwrap_or(0) as u32,
                                    x["index"].as_u64().unwrap_or(0) as u32,
                                )
                            })
                            .collect(),
                        origin_failed: ev["failed"].as_array().cloned().unwrap_or_default(),
                        findings,
                        failed: ev["failed"].as_array().cloned().unwrap_or_default(),
                        allowed: crate::store::str_list(ev, "allowed"),
                        test_dirs: crate::store::str_list(ev, "test_dirs"),
                        units: crate::store::str_list(ev, "units"),
                        before: heads,
                        content: sv("content"),
                        open_seq: seq,
                        wave: ev["wave"].as_u64().unwrap_or(0) as u32,
                        own_turn: ev["human"]["turn"].as_u64().is_some(),
                        from_saved: sv("from_saved"),
                        confirm: ev["confirm"].as_bool().unwrap_or(false),
                        design_step: if ev["design"].as_bool() == Some(true) {
                            "work".into()
                        } else {
                            String::new()
                        },
                        design: Value::Null,
                        // The human's earlier words on the same findings of this checkpoint stay with the
                        // fix reopened after an abort (R-71).
                        inherited: st
                            .accepted
                            .iter()
                            .filter(|a| a.scope == "fix" && a.subject == sv("checkpoint"))
                            .filter(|a| {
                                !sv("from_saved").is_empty()
                                    || ids_named.contains(&(a.round, a.index))
                            })
                            .cloned()
                            .collect(),
                        ..Default::default()
                    });
                }
                "checkpoint.fix.design"
                | "checkpoint.fix.design.approve"
                | "checkpoint.fix.design.redo" => {
                    if let Err(cause) =
                        crate::ckfix::design::replay(&mut st, &turn_ix, kind, ev, seq)
                    {
                        st.ignored.push(cause);
                        continue;
                    }
                }
                "checkpoint.fix.built" => {
                    if let Some(o) = st.ck_fix.as_mut() {
                        o.built += 1;
                        o.work_seq = seq;
                        // New work ends a settled review: the next review round judges it.
                        if let Some(last) = o.rounds_log.last_mut() {
                            last["accepted"] = json!(false);
                        }
                        o.phase = "review".into();
                        o.failed.clear();
                        o.request.clear();
                    }
                }
                "checkpoint.fix.attempt" => {
                    if let Some(o) = st.ck_fix.as_mut() {
                        o.attempts += 1;
                        o.phase = sv("to");
                        o.parked_in_review = false;
                        if matches!(o.phase.as_str(), "parked" | "low") {
                            o.park_seq = seq;
                            st.ck_end_seq = seq;
                        }
                        o.reason = sv("reason");
                        o.failed = ev["failed"].as_array().cloned().unwrap_or_default();
                        o.findings.clear();
                    }
                }
                "checkpoint.fix.reviewed" => {
                    if let Some(o) = st.ck_fix.as_mut() {
                        o.work_seq = seq;
                        // The fix review rounds of a checkpoint count on across all its fixes, aborted ones
                        // included, so the id `<K>-FF-<round>.<number>` of a finding never repeats in the checkpoint.
                        let ck_round = {
                            let n = st.ck_fix_rounds.entry(o.checkpoint.clone()).or_insert(0);
                            *n += 1;
                            *n
                        };
                        o.rounds_log.push(json!({
                        "round": ev["round"], "ck_round": ck_round, "content": ev["content"], "heads": ev["heads"],
                        "covered": ev["covered"], "result": ev["result"],
                    }));
                        o.round_seqs
                            .push((ev["round"].as_u64().unwrap_or(0) as u32, seq));
                        if sv("result") == "findings" {
                            o.rounds += 1;
                            o.phase = sv("to");
                            o.parked_in_review = matches!(o.phase.as_str(), "parked" | "low");
                            if matches!(o.phase.as_str(), "parked" | "low") {
                                o.park_seq = seq;
                                st.ck_end_seq = seq;
                            }
                            o.reason = sv("reason");
                            o.findings = ev["findings"].as_array().cloned().unwrap_or_default();
                            o.history
                                .push(json!({"round": ev["round"], "ck_round": ck_round,
                            "findings": o.findings}));
                        }
                    }
                }
                "checkpoint.fix.blocked" => {
                    if let Some(o) = st
                        .ck_fix
                        .as_mut()
                        .filter(|o| o.checkpoint == sv("checkpoint"))
                    {
                        o.attempts += 1;
                        o.blocked_notes.push(sv("note"));
                    }
                }
                "checkpoint.fix.park" => {
                    if let Some(o) = st.ck_fix.as_mut() {
                        o.phase = "parked".into();
                        o.parked_in_review = false;
                        o.park_seq = seq;
                        st.ck_end_seq = seq;
                        o.reason = sv("reason");
                    }
                }
                "checkpoint.fix.gap" => {
                    if let Some(o) = st.ck_fix.as_mut() {
                        o.phase = "gap".into();
                        o.gap_seq = seq;
                        o.reason = sv("reason");
                        o.missing = crate::store::str_list(ev, "missing");
                    }
                }
                "checkpoint.fix.release" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let Some(parked_at) = st
                        .ck_fix
                        .as_ref()
                        .filter(|f| {
                            matches!(f.phase.as_str(), "parked" | "low") || gap_closed(&st, f)
                        })
                        .map(|f| {
                            if f.phase == "gap" {
                                f.gap_seq
                            } else {
                                f.park_seq
                            }
                        })
                    else {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.30",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    };
                    let bound = match release_bound(&st, &sv("checkpoint"), parked_at, seq) {
                        Ok(b) => b,
                        Err(h) => {
                            st.ignored.push(strings::t(
                                "sweep_core.events.replay_log_with.31",
                                &[
                                    ("seq", &seq.to_string()),
                                    ("during", &h.during().to_string()),
                                ],
                            ));
                            continue;
                        }
                    };
                    if sv("by") == crate::judge::findings::BY {
                        // The judge's `release` of a parked fix while the human is absent (R-75).
                        let ck = sv("checkpoint");
                        let parked = st.ck_fix.as_ref().is_some_and(|f| f.phase == "parked");
                        if !parked || !crate::judge::release::counts(&mut st, ev, seq, &ck, "fix") {
                            st.ignored.push(crate::strings::t(
                                "judge_release.ignored.act",
                                &[("seq", &seq.to_string())],
                            ));
                            continue;
                        }
                    } else if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        bound,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.32",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    } else {
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                    if let Some(o) = st.ck_fix.as_mut() {
                        // A fix with no work left that has commits goes on to its review when it is released (R-57);
                        // one with none is ended by the event written with the release.
                        let to =
                            if ev["to"].as_str() == Some("review") && crate::ckfix::none_left(o) {
                                "review"
                            } else {
                                "fix"
                            };
                        // From the low findings, every open finding of the fix's review goes into the fix (R-79).
                        if o.phase == "low" {
                            let items = crate::ckfix::open_ids(o);
                            crate::ckfix::take_in(o, items);
                        }
                        o.phase = to.into();
                        o.rounds = 0;
                        o.attempts = 0;
                        o.reason.clear();
                        o.missing.clear();
                    }
                }
                "checkpoint.fix.add" if ev["human"].as_bool() == Some(true) => {
                    // The human findings that wait for a fix join the open one with no turn of their own (R-81).
                    let prev = prev_of(ix);
                    if let Err(cause) =
                        crate::ckhuman::replay_add(&mut st, &ck_rounds, ev, seq, prev)
                    {
                        st.ignored.push(cause);
                        continue;
                    }
                }
                "checkpoint.fix.add" => {
                    let ck = sv("checkpoint");
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let Some(fx) = st.ck_fix.clone().filter(|f| {
                        f.checkpoint == ck && matches!(f.phase.as_str(), "low" | "parked")
                    }) else {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.33",
                            &[("seq", &seq.to_string()), ("ck", &ck.to_string())],
                        ));
                        continue;
                    };
                    let pairs = id_pairs(&ev["finding_ids"]);
                    let mut items: Vec<(String, Value)> = Vec::new();
                    let mut bad: Option<String> = None;
                    for (r, i) in &pairs {
                        let id = format!("r{r}.{i}");
                        match ck_rounds
                            .get(&(ck.clone(), *r))
                            .and_then(|l| l.get((*i as usize).wrapping_sub(1)))
                        {
                            Some(v)
                                if !fx.origin_ids.contains(&(*r, *i))
                                    && crate::ckreview::fate(&st, &ck, *r, *i as usize - 1, v)
                                        .is_none() =>
                            {
                                items.push((id, v.clone()))
                            }
                            _ => bad = Some(id),
                        }
                    }
                    let open = crate::ckfix::open_ids(&fx);
                    // An id of the old form `f<round>.<number>` names the same finding of this fix (R-79).
                    let fix_ids: Vec<String> = ev["fix_findings"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|x| {
                            crate::ckfix::canon(Some(&fx), &ck, x["id"].as_str().unwrap_or(""))
                        })
                        .collect();
                    for (x, id) in ev["fix_findings"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .zip(&fix_ids)
                    {
                        let id = id.clone();
                        match open.iter().find(|o| o.0 == id) {
                            Some((_, v)) if *v == x["finding"] => items.push((id, v.clone())),
                            _ => bad = Some(id),
                        }
                    }
                    if let Some(id) = bad {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.34",
                            &[("seq", &seq.to_string()), ("id", &id.to_string())],
                        ));
                        continue;
                    }
                    if items.is_empty() {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.35",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    let mut base = put_to_human_seq(&st, &ck, &pairs);
                    for id in &fix_ids {
                        let round = crate::ckfix::resolve(&fx, id).map(|x| x.0).unwrap_or(0);
                        for (r, q) in &fx.round_seqs {
                            if *r == round {
                                base = base.max(*q);
                            }
                        }
                    }
                    let bound = match decision_bound(&st, &ck, base, seq) {
                        Ok(b) => b,
                        Err(h) => {
                            st.ignored.push(strings::t(
                                "sweep_core.events.replay_log_with.36",
                                &[
                                    ("seq", &seq.to_string()),
                                    ("during", &h.during().to_string()),
                                ],
                            ));
                            continue;
                        }
                    };
                    let _ = bound;
                    if sv("by") == crate::judge::findings::BY {
                        // The judge's `fix` while the human is absent (R-75): no human turn is used.
                        let named: Vec<(String, String)> = items
                            .iter()
                            .map(|(id, v)| {
                                let level = match id
                                    .strip_prefix('r')
                                    .and_then(|x| x.split_once('.'))
                                {
                                    Some((r, i)) => st
                                        .ck_levels
                                        .get(&(ck.clone(), r.parse().unwrap_or(0)))
                                        .and_then(|l| {
                                            l.get(i.parse::<usize>().unwrap_or(0).wrapping_sub(1))
                                        })
                                        .cloned()
                                        .unwrap_or_default(),
                                    None => v["severity"].as_str().unwrap_or("").to_string(),
                                };
                                (id.clone(), level)
                            })
                            .collect();
                        if !crate::judge::findings::fix_counts(&mut st, ev, seq, &ck, &named, false)
                        {
                            st.ignored.push(crate::strings::t(
                                "judge_findings.ignored.fix",
                                &[("seq", &seq.to_string())],
                            ));
                            continue;
                        }
                    } else if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        bound,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.37",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    } else {
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                    if let Some(o) = st.ck_fix.as_mut() {
                        crate::ckfix::take_in(o, items);
                        o.phase = "fix".into();
                        o.reason.clear();
                    }
                }
                "checkpoint.finding.settle" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let fate = sv("fate");
                    let ids = id_pairs(&ev["ids"]);
                    let base = put_to_human_seq(&st, &sv("checkpoint"), &ids);
                    // A finding decided while a fix of the checkpoint is at work (R-57): no hold, and the words
                    // come after the fix opened.
                    let mid = ev["mid_fix"].as_bool() == Some(true)
                        && st
                            .ck_fix
                            .as_ref()
                            .is_some_and(|o| o.checkpoint == sv("checkpoint"));
                    // A fix that waits for the human (parked, or in its low step) is open too: a finding decided then
                    // leaves it, whatever the event carries, so a log written before this was read has it leave too.
                    // The bound it has stays: the words after the park.
                    let waiting = st.ck_fix.as_ref().is_some_and(|o| {
                        o.checkpoint == sv("checkpoint")
                            && matches!(o.phase.as_str(), "parked" | "low")
                    });
                    let bound = match if mid {
                        decision_bound_mid_fix(&st, &sv("checkpoint"), base, seq)
                    } else {
                        decision_bound(&st, &sv("checkpoint"), base, seq)
                    } {
                        Ok(b) => b,
                        Err(h) => {
                            st.ignored.push(strings::t(
                                "sweep_core.events.replay_log_with.38",
                                &[
                                    ("seq", &seq.to_string()),
                                    ("during", &h.during().to_string()),
                                ],
                            ));
                            continue;
                        }
                    };
                    if fate == "declined" && sv("reason").trim().is_empty() {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.39",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    let by_judge = sv("by") == crate::judge::findings::BY;
                    if by_judge {
                        // The judge's accept counts only on its verdict, its token and the flag (R-75, D-98):
                        // no human turn is used.
                        let ck = sv("checkpoint");
                        let named: Vec<(String, String)> = ids
                            .iter()
                            .map(|(r, i)| {
                                let level = st
                                    .ck_levels
                                    .get(&(ck.clone(), *r))
                                    .and_then(|l| l.get((*i as usize).wrapping_sub(1)))
                                    .cloned()
                                    .unwrap_or_default();
                                (format!("r{r}.{i}"), level)
                            })
                            .collect();
                        if fate != "accepted"
                            || !crate::judge::findings::counts(&mut st, ev, seq, &ck, &named)
                        {
                            st.ignored.push(crate::strings::t(
                                "judge_findings.ignored.settle",
                                &[("seq", &seq.to_string())],
                            ));
                            continue;
                        }
                    } else if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        bound,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) || !matches!(fate.as_str(), "accepted" | "declined")
                    {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.40",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    } else {
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                    for id in ev["ids"].as_array().into_iter().flatten() {
                        let pair = (
                            id["round"].as_u64().unwrap_or(0) as u32,
                            id["index"].as_u64().unwrap_or(0) as u32,
                        );
                        if let Some(w) = st.ck_human_wait.get_mut(&sv("checkpoint")) {
                            w.retain(|x| *x != pair);
                        }
                        st.ck_settled.push(CkSettled {
                            checkpoint: sv("checkpoint"),
                            round: id["round"].as_u64().unwrap_or(0) as u32,
                            index: id["index"].as_u64().unwrap_or(0) as u32,
                            fate: fate.clone(),
                            reason: sv("reason"),
                            by: if by_judge { sv("by") } else { String::new() },
                        });
                    }
                    if mid || waiting {
                        if let Some(o) = st.ck_fix.as_mut() {
                            // An event with no `had_commits` is one an older engine wrote while the fix waited: the
                            // log shows commits only for a fix that was built, so that is what it is read as.
                            let had = ev["had_commits"]
                                .as_bool()
                                .unwrap_or(waiting && !mid && o.built > 0);
                            crate::ckfix::decide_in(o, &ids, &fate, had, seq);
                        }
                    }
                    // The park ends when no blocking finding is left open.
                    if !has_open_blocking(&st, &ck_rounds, &sv("checkpoint")) {
                        st.ck_review_parked.remove(&sv("checkpoint"));
                    }
                }
                "checkpoint.finding.resolve" => {
                    // The human's word that a finding of theirs is resolved: it needs no hold and no decision
                    // turn, only their words after the first unit started (as an edit does).
                    if let Err(cause) = crate::ckhuman::judge_resolve(&st, &ck_rounds, ev, seq) {
                        st.ignored.push(cause);
                        continue;
                    }
                    let ck = sv("checkpoint");
                    let ids = id_pairs(&ev["ids"]);
                    for (r, i) in &ids {
                        if let Some(w) = st.ck_human_wait.get_mut(&ck) {
                            w.retain(|x| x != &(*r, *i));
                        }
                        st.ck_settled.push(CkSettled {
                            checkpoint: ck.clone(),
                            round: *r,
                            index: *i,
                            fate: "resolved".to_string(),
                            reason: sv("reason"),
                            by: String::new(),
                        });
                    }
                    // The finding leaves a fix it waits in, as a decided one does (R-57).
                    let mid = ev["mid_fix"].as_bool() == Some(true)
                        && st.ck_fix.as_ref().is_some_and(|o| o.checkpoint == ck);
                    let waiting = st.ck_fix.as_ref().is_some_and(|o| {
                        o.checkpoint == ck && matches!(o.phase.as_str(), "parked" | "low")
                    });
                    if mid || waiting {
                        if let Some(o) = st.ck_fix.as_mut() {
                            let had = ev["had_commits"].as_bool().unwrap_or(false);
                            crate::ckfix::decide_in(o, &ids, "resolved", had, seq);
                        }
                    }
                    if !has_open_blocking(&st, &ck_rounds, &ck) {
                        st.ck_review_parked.remove(&ck);
                    }
                }
                "checkpoint.review.release" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let base = round_report_seq(
                        &st,
                        &sv("checkpoint"),
                        ev["after_round"].as_u64().unwrap_or(0) as u32,
                    );
                    // Only the fix this release itself opened (the event just before it) is set aside.
                    let before = release_opened_before(&st, &sv("checkpoint"), seq);
                    let bound = match decision_bound(&st, &sv("checkpoint"), base, before) {
                        Ok(b) => b,
                        Err(h) => {
                            st.ignored.push(strings::t(
                                "sweep_core.events.replay_log_with.41",
                                &[
                                    ("seq", &seq.to_string()),
                                    ("during", &h.during().to_string()),
                                ],
                            ));
                            continue;
                        }
                    };
                    if sv("by") == crate::judge::findings::BY {
                        // The judge's `release` while the human is absent (R-75): no human turn is used.
                        let ck = sv("checkpoint");
                        if !crate::judge::release::counts(&mut st, ev, seq, &ck, "review") {
                            st.ignored.push(crate::strings::t(
                                "judge_release.ignored.act",
                                &[("seq", &seq.to_string())],
                            ));
                            continue;
                        }
                    } else if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        bound,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.42",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    } else {
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                    st.ck_review_parked.remove(&sv("checkpoint"));
                    park_held.remove(&sv("checkpoint"));
                    st.ck_review_floor.insert(
                        sv("checkpoint"),
                        ev["after_round"].as_u64().unwrap_or(0) as u32,
                    );
                }
                "checkpoint.check.rerun" => {
                    let k = sv("checkpoint");
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let checks = crate::store::str_list(ev, "checks");
                    // Each request takes words written after the checkpoint's previous request and after its
                    // first unit started: one message asks once.
                    let bound = crate::rerun::words_bound(&st, &k);
                    if checks.is_empty()
                        || st.closed.contains_key(&k)
                        || !decision_turn_ok(
                            "checkpoint.check.rerun",
                            &st,
                            &turn_ix,
                            tseq,
                            bound,
                            seq,
                            &sv("quote"),
                            Decide::Approve,
                        )
                    {
                        st.ignored.push(crate::strings::t(
                            "rerun.ignored",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    st.ck_reruns.push(Rerun {
                        seq,
                        checkpoint: k,
                        checks,
                        sources: crate::store::str_list(ev, "sources"),
                        content: sv("content"),
                        receipt_floor: ev["receipt_floor"].as_u64().unwrap_or(0),
                        turn: tseq,
                        quote: sv("quote"),
                        at: sv("at"),
                    });
                }
                "checkpoint.review.ask" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    let base = round_report_seq(
                        &st,
                        &sv("checkpoint"),
                        ev["after_round"].as_u64().unwrap_or(0) as u32,
                    );
                    let bound = match decision_bound(&st, &sv("checkpoint"), base, seq) {
                        Ok(b) => b,
                        Err(h) => {
                            st.ignored.push(strings::t(
                                "sweep_core.events.replay_log_with.43",
                                &[
                                    ("seq", &seq.to_string()),
                                    ("during", &h.during().to_string()),
                                ],
                            ));
                            continue;
                        }
                    };
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        bound,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.44",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    *st.ck_asks.entry(sv("checkpoint")).or_insert(0) += 1;
                }
                "checkpoint.review.open" => {
                    st.ck_review_open
                        .insert(sv("checkpoint"), ev["round"].as_u64().unwrap_or(0) as u32);
                    st.ck_round_source.insert(
                        (sv("checkpoint"), ev["round"].as_u64().unwrap_or(0) as u32),
                        sv("source"),
                    );
                }
                "checkpoint.finding.edit" => {
                    match crate::ckhuman::judge_edit(&st, &ck_rounds, ev, seq) {
                        Err(cause) => {
                            st.ignored.push(cause);
                            continue;
                        }
                        Ok((r, i)) => {
                            if let Some(f) = ck_rounds
                                .get_mut(&(sv("checkpoint"), r))
                                .and_then(|l| l.get_mut(i))
                            {
                                crate::ckhuman::apply_edit(f, ev);
                            }
                            st.ck_human_seqs.insert(seq);
                        }
                    }
                }
                "checkpoint.finding.human" => {
                    let k = sv("checkpoint");
                    let n = ev["round"].as_u64().unwrap_or(0) as u32;
                    match crate::ckhuman::judge(&st, &ck_rounds, ev, seq) {
                        Err(cause) => {
                            st.ignored.push(cause);
                            continue;
                        }
                        Ok(_) => {
                            st.ck_human_seqs.insert(seq);
                        }
                    }
                    st.ck_round_source
                        .insert((k.clone(), n), crate::ckhuman::SOURCE.to_string());
                    if ev["fix"].as_bool().unwrap_or(false) {
                        let count = ev["findings"].as_array().map_or(0, |l| l.len()) as u32;
                        st.ck_human_wait
                            .entry(k.clone())
                            .or_default()
                            .extend((1..=count).map(|i| (n, i)));
                    }
                    st.ck_round_done.push((k.clone(), n, seq));
                    ck_rounds.insert(
                        (k, n),
                        ev["findings"].as_array().cloned().unwrap_or_default(),
                    );
                }
                "checkpoint.review.done" => {
                    st.ck_review_open.remove(&sv("checkpoint"));
                    if ev["parked"].as_bool().unwrap_or(false) {
                        st.ck_review_parked.insert(sv("checkpoint"));
                        park_held.insert(sv("checkpoint"));
                    } else {
                        st.ck_review_parked.remove(&sv("checkpoint"));
                        park_held.remove(&sv("checkpoint"));
                    }
                    if matches!(sv("result").as_str(), "clean" | "findings") {
                        let n = ev["round"].as_u64().unwrap_or(0) as u32;
                        let source = st
                            .ck_round_source
                            .get(&(sv("checkpoint"), n))
                            .cloned()
                            .unwrap_or_else(|| sv("source"));
                        st.ck_confirms.push(CkConfirm {
                            checkpoint: sv("checkpoint"),
                            round: n,
                            source,
                            seq,
                            confirmed: crate::store::str_list(ev, "confirmed"),
                            still_open: ev["still_open"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|x| x["id"].as_str().unwrap_or("").to_string())
                                .collect(),
                        });
                    }
                    if ev["supersedes"].as_bool().unwrap_or(false) {
                        let (k, n) = (sv("checkpoint"), ev["round"].as_u64().unwrap_or(0) as u32);
                        ck_rounds.retain(|(c, r), _| !(*c == k && *r < n));
                    }
                    // A round the human ended in their own words uses those words up.
                    // The words are judged as the abort judged them (K-11 finding r6.1): an abort that cites
                    // a used turn or words that are not an approval is ignored.
                    if ev["aborted_by_human"].as_bool().unwrap_or(false) {
                        let tseq = ev["turn"].as_u64().unwrap_or(0);
                        if !decision_turn_ok(
                            kind,
                            &st,
                            &turn_ix,
                            tseq,
                            st.ck_end_seq,
                            seq,
                            &sv("quote"),
                            Decide::Approve,
                        ) {
                            st.ignored.push(strings::t(
                                "sweep_core.events.replay_log_with.45",
                                &[("seq", &seq.to_string())],
                            ));
                            st.ck_abort_ignored.insert(seq);
                            continue;
                        }
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                    let key = (sv("checkpoint"), ev["round"].as_u64().unwrap_or(0) as u32);
                    if sv("result") == "findings" {
                        st.ck_levels.insert(
                            key.clone(),
                            ev["findings"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|f| f["severity"].as_str().unwrap_or("").to_string())
                                .collect(),
                        );
                    }
                    if ev["parked"].as_bool().unwrap_or(false) {
                        parked_rounds.insert(key.clone());
                    } else {
                        parked_rounds.remove(&key);
                    }
                    if sv("result") == "findings" {
                        ck_rounds
                            .insert(key, ev["findings"].as_array().cloned().unwrap_or_default());
                    } else {
                        ck_rounds.remove(&key);
                    }
                    st.ck_round_done.push((
                        sv("checkpoint"),
                        ev["round"].as_u64().unwrap_or(0) as u32,
                        seq,
                    ));
                }
                "checkpoint.fix.abort.listed" => {
                    if let Some(o) = st
                        .ck_fix
                        .as_mut()
                        .filter(|o| o.checkpoint == sv("checkpoint"))
                    {
                        o.abort_listed = seq;
                    }
                }
                "checkpoint.fix.abort" => {
                    // A fix with a built round is aborted only in the human's words, written after the list of
                    // what the abort loses was shown (R-40).
                    // An abort written before the engine logged the list (no listing, no turn) is a plain abort,
                    // so that an older log replays as it was written.
                    if let Some(o) = st.ck_fix.as_ref().filter(|o| {
                        o.built > 0 && (o.abort_listed != 0 || ev.get("turn").is_some())
                    }) {
                        let bound = o.work_seq.max(o.abort_listed);
                        let tseq = ev["turn"].as_u64().unwrap_or(0);
                        if o.abort_listed == 0
                            || o.work_seq > o.abort_listed
                            || !decision_turn_ok(
                                kind,
                                &st,
                                &turn_ix,
                                tseq,
                                bound,
                                seq,
                                &sv("quote"),
                                Decide::Approve,
                            )
                        {
                            st.ignored.push(crate::strings::t(
                                "ck_fix_rounds.ignored.abort",
                                &[("seq", &seq.to_string())],
                            ));
                            continue;
                        }
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                    if let Some(o) = st.ck_fix.take() {
                        // A fix that ends without fixing leaves a held park standing.
                        if park_held.contains(&o.checkpoint)
                            && has_open_blocking(&st, &ck_rounds, &o.checkpoint)
                        {
                            st.ck_review_parked.insert(o.checkpoint.clone());
                        }
                        st.ck_end_seq = seq;
                        // The human findings the fix held or was to take are open again, with no wait (R-81).
                        st.ck_human_wait.remove(&o.checkpoint);
                        st.ck_fix_aborts.push(CkFixAbort {
                            checkpoint: o.checkpoint.clone(),
                            ids: o.origin_ids.clone(),
                            seq,
                            saved: sv("saved"),
                        });
                        // An abort of a fix opened for a failed check marks no content declined: the check
                        // can be fixed again (R-70).
                        if o.source != "check" {
                            st.ck_declined
                                .push(format!("{}@{}", o.checkpoint, o.content));
                        }
                    }
                }
                "checkpoint.fix.done" => {
                    if let Some(o) = st.ck_fix.take() {
                        st.ck_end_seq = seq;
                        let n = st
                            .ck_fixes
                            .iter()
                            .filter(|f| f.checkpoint == o.checkpoint)
                            .count()
                            + 1;
                        st.ck_fixes.push(CkFixDone {
                            id: format!("{}-fix-{n}", o.checkpoint),
                            checkpoint: o.checkpoint.clone(),
                            source: o.source.clone(),
                            files: crate::store::str_list(ev, "files"),
                            units: crate::store::str_list(ev, "units"),
                            by_file: ev["by_file"].clone(),
                            marks: ev["marks"].clone(),
                            rounds_log: o.rounds_log.clone(),
                            history: o.history.clone(),
                            open_seq: o.open_seq,
                            origin_failed: o.origin_failed.clone(),
                            origin_findings: o.origin_findings.clone(),
                            ids: {
                                let mut ids = o.origin_ids.clone();
                                if !ids.is_empty() || o.origin_findings.is_empty() {
                                    for (id, _) in o.added.iter().filter(|a| a.0.starts_with('r')) {
                                        if let Some((r, i)) = id[1..].split_once('.') {
                                            if let (Ok(r), Ok(i)) =
                                                (r.parse::<u32>(), i.parse::<u32>())
                                            {
                                                if !ids.contains(&(r, i)) {
                                                    ids.push((r, i));
                                                }
                                            }
                                        }
                                    }
                                }
                                ids
                            },
                            from_round: st
                                .ck_round_done
                                .iter()
                                .filter(|(c, _, q)| *c == o.checkpoint && *q < o.open_seq)
                                .map(|(_, r, _)| *r)
                                .max()
                                .unwrap_or(0),
                            seq,
                            confirm: o.confirm,
                            before: o.before.clone(),
                            decided: o.decided.clone(),
                            after: ev["after"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|h| {
                                    (
                                        h["repo"].as_str().unwrap_or("").to_string(),
                                        h["head"].as_str().unwrap_or("").to_string(),
                                    )
                                })
                                .collect(),
                        });
                        // A fix whose every item is marked for a change of the plan answers no finding: they
                        // stay open for an amendment or the human, and no fix opens for this content again.
                        if ev["design_marked"].as_bool() == Some(true) {
                            if let Some(last) = st.ck_fixes.last_mut() {
                                last.ids.clear();
                                last.origin_findings.clear();
                            }
                            st.ck_declined
                                .push(format!("{}@{}", o.checkpoint, o.content));
                        }
                        if park_held.contains(&o.checkpoint)
                            && has_open_blocking(&st, &ck_rounds, &o.checkpoint)
                        {
                            st.ck_review_parked.insert(o.checkpoint.clone());
                        }
                    }
                }
                "page.published" => {
                    if !sv("name").is_empty() && !sv("url").is_empty() {
                        st.pages.insert(sv("name"), (sv("url"), at.clone()));
                        if sv("name") == "map" {
                            st.map_live_rev = ev["live_rev"].as_u64().unwrap_or(0);
                        }
                    }
                }
                "gate.skip" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        0,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) || sv("gate_kind") != "ui"
                    {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.46",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    st.skipped.push((sv("gate_kind"), sv("quote"), seq));
                }
                "legal.accept" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        0,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) || sv("record").is_empty()
                    {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.47",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    st.legal_accepts.push((sv("record"), sv("quote"), seq));
                }
                // The human's answers to a design review and the designer lift: each uses up the message it
                // cites, so no other decision can take the same words. One that cites no valid turn and
                // quote is ignored, as for every other decision of the human.
                // A record an approved amendment covered before it existed was put after the approval: the
                // content put is bound to the approval from here on.
                "amend.bind" => {
                    let id = sv("id");
                    if crate::gates::approved_missing(&st, &id) {
                        let mut e = json!({"h": sv("content_h")});
                        if !sv("unit").is_empty() {
                            e["unit"] = json!(sv("unit"));
                        }
                        st.approved_content.insert(id, (seq, e));
                    }
                }
                "design-review.park" => {
                    st.review_parks.insert(sv("subject"), seq);
                }
                "designer.lift" | "review.finding.accept" | "design-review.release" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    // The bound each command applies: a release answers the park, a lift answers the
                    // work it lifts. (The bound of an accept, the latest review of the kind, is read
                    // from the receipts by the review's own readers.)
                    let after = match kind {
                        "design-review.release" => {
                            st.review_parks.get(&sv("subject")).copied().unwrap_or(0)
                        }
                        "designer.lift" => {
                            let subject = sv("subject");
                            match st.amends.iter().find(|a| a.id == subject) {
                                Some(a) => a.opened_seq,
                                None => {
                                    let order = crate::gates::DESIGN_ORDER;
                                    let i = order.iter().position(|k| *k == subject).unwrap_or(0);
                                    order[..i]
                                        .iter()
                                        .filter_map(|k| st.latest_gate(k, None))
                                        .filter(|g| g.status == "approved")
                                        .filter_map(|g| g.decided_seq)
                                        .max()
                                        .unwrap_or(0)
                                }
                            }
                        }
                        _ => 0,
                    };
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        after,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.48",
                            &[("seq", &seq.to_string()), ("kind", kind)],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    st.answers.insert(seq);
                }
                "unit.release"
                    if sv("by") == crate::judge::findings::BY
                        && ev["release"].as_bool() == Some(true) =>
                {
                    // The judge's `release` of a parked or blocked unit while the human is absent (R-75).
                    let unit = sv("unit");
                    let waits = st
                        .units
                        .get(&unit)
                        .is_some_and(|u| matches!(u.state.as_str(), "parked" | "blocked"));
                    if !waits
                        || !matches!(sv("to").as_str(), "fixing" | "review" | "running")
                        || !crate::judge::release::counts(&mut st, ev, seq, &unit, "unit")
                    {
                        st.ignored.push(crate::strings::t(
                            "judge_release.ignored.act",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    if let Some(u) = st.units.get_mut(&unit) {
                        u.state = sv("to");
                        u.rounds = 0;
                        u.attempts = 0;
                        u.parked_reason.clear();
                        u.last_seq = seq;
                        u.last_at = at.clone();
                    }
                }
                "unit.release" if sv("by") == crate::judge::findings::BY => {
                    // The judge's `fix` on a unit parked in review (R-75): every finding it names is open on the
                    // unit, the verdict sends each to a fix and keeps none for the human.
                    let unit = sv("unit");
                    let ok_state = st
                        .units
                        .get(&unit)
                        .is_some_and(|u| u.state == "parked" && u.parked_in_review);
                    let named: Vec<(String, String)> = crate::store::str_list(ev, "findings")
                        .into_iter()
                        .map(|id| {
                            let level = st
                                .units
                                .get(&unit)
                                .and_then(|u| u.finding_levels.get(&id))
                                .cloned()
                                .unwrap_or_default();
                            (id, level)
                        })
                        .collect();
                    let all_open = st.units.get(&unit).is_some_and(|u| {
                        named.iter().all(|(id, _)| u.open_findings.contains(id))
                            && u.open_findings
                                .iter()
                                .all(|id| named.iter().any(|(n, _)| n == id))
                    });
                    if !ok_state
                        || !all_open
                        || sv("to") != "fixing"
                        || !crate::judge::findings::fix_counts(
                            &mut st, ev, seq, &unit, &named, true,
                        )
                    {
                        st.ignored.push(crate::strings::t(
                            "judge_findings.ignored.unit_release",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    if let Some(u) = st.units.get_mut(&unit) {
                        u.state = "fixing".into();
                        u.rounds = 0;
                        u.attempts = 0;
                        u.parked_reason.clear();
                        u.last_seq = seq;
                        u.last_at = at.clone();
                    }
                }
                "unit.release" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    if !decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        0,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.ignored.push(strings::t(
                            "sweep_core.events.replay_log_with.49",
                            &[("seq", &seq.to_string())],
                        ));
                        continue;
                    }
                    st.turns[turn_ix[&tseq]].used = true;
                    if let Some(u) = st.units.get_mut(&sv("unit")) {
                        if matches!(u.state.as_str(), "parked" | "blocked") {
                            u.state = sv("to");
                            u.rounds = 0;
                            u.attempts = 0;
                            u.parked_reason.clear();
                            u.last_seq = seq;
                            u.last_at = at.clone();
                        }
                    }
                }
                "unit.unblock" => {
                    // Only a `fixed` judgment moves the unit; rounds, attempts and the state it was
                    // blocked from stay, so a later loop still meets the park.
                    match st
                        .units
                        .get_mut(&sv("unit"))
                        .filter(|u| u.state == "blocked")
                    {
                        Some(u) => {
                            if sv("judgment") == "fixed" {
                                u.state = sv("to");
                                u.last_seq = seq;
                                u.last_at = at.clone();
                            }
                        }
                        None => st.ignored.push(crate::strings::t(
                            "unblock.ignored",
                            &[("seq", &seq.to_string())],
                        )),
                    }
                }
                "unit.park" => {
                    let u = st.units.entry(sv("unit")).or_default();
                    if u.state != "parked" {
                        u.prev_state = u.state.clone();
                        u.parked_in_review = u.state == "review";
                    }
                    u.state = "parked".into();
                    u.parked_reason = sv("reason");
                    u.last_seq = seq;
                    u.last_at = at.clone();
                }
                "checkpoint.close" => {
                    let k = sv("checkpoint");
                    st.ck_human_wait.remove(&k);
                    let merged = ev["merged"].as_bool().unwrap_or(false);
                    for t in ev["tips"].as_array().into_iter().flatten() {
                        let (r, c) = (
                            t["repo"].as_str().unwrap_or("").to_string(),
                            t["commit"].as_str().unwrap_or("").to_string(),
                        );
                        if !r.is_empty() && !c.is_empty() {
                            st.tips.insert((r.clone(), k.clone()), c.clone());
                            st.closed.entry(k.clone()).or_default().tips.insert(r, c);
                        }
                    }
                    let e = st.closed.entry(k).or_default();
                    if e.seq == 0 {
                        e.seq = seq;
                        e.hash = sv("hash");
                        if let Some(un) = ev.get("unproven_off").and_then(|v| v.as_array()) {
                            e.recorded = true;
                            e.run = sv("run");
                            e.off = crate::store::str_list(ev, "off_names");
                            for o in un {
                                let id = o["id"].as_str().unwrap_or("").to_string();
                                let names = o["checks"]
                                    .as_array()
                                    .map(|a| {
                                        a.iter()
                                            .filter_map(|x| x.as_str().map(String::from))
                                            .collect()
                                    })
                                    .unwrap_or_default();
                                e.waived.insert(id, names);
                            }
                        }
                    }
                    e.merged = e.merged || merged;
                }
                "amend.open" => st.amends.push(Amend {
                    id: sv("amend"),
                    title: sv("title"),
                    ids: crate::store::str_list(ev, "ids"),
                    impact: ev.get("impact").cloned().unwrap_or(Value::Null),
                    keep: crate::store::str_list(ev, "impact_ids"),
                    waive: vec![],
                    reasons: Value::Null,
                    status: "open".into(),
                    withdrawn_why: String::new(),
                    changed_seq: seq,
                    opened_seq: seq,
                    repair: ev["repair"].as_bool().unwrap_or(false),
                    answers: crate::store::str_list(ev, "answers"),
                    ops: vec![],
                    touched: vec![],
                    approved: None,
                    changes: vec![],
                    from_design: ev["from_design"].as_bool().unwrap_or(false)
                        || ev["from_design"].as_str().is_some_and(|d| !d.is_empty()),
                    human_only: ev["from_design"].as_bool().unwrap_or(false)
                        || ev["from_design"].as_str().is_some_and(|d| !d.is_empty()),
                    ..Default::default()
                }),
                "amend.checkpoint" => {
                    let id = sv("amend");
                    if let Some(a) = st
                        .amends
                        .iter_mut()
                        .find(|a| a.id == id && matches!(a.status.as_str(), "open" | "narrowed"))
                    {
                        if ev["replace"].as_bool().unwrap_or(false) {
                            a.ops.clear();
                        }
                        if let Some(op) = ev.get("op") {
                            a.ops.push(op.clone());
                        }
                        a.touched = crate::store::str_list(ev, "touched");
                        a.status = "open".into();
                        a.changed_seq = seq;
                    }
                }
                "amend.checkpoint.clear" => {
                    let id = sv("amend");
                    if let Some(a) = st
                        .amends
                        .iter_mut()
                        .find(|a| a.id == id && matches!(a.status.as_str(), "open" | "narrowed"))
                    {
                        a.ops.clear();
                        a.touched = vec![];
                        a.status = "open".into();
                        a.changed_seq = seq;
                    }
                }
                "amend.title" => {
                    let id = sv("amend");
                    if let Some(a) = st
                        .amends
                        .iter_mut()
                        .find(|a| a.id == id && matches!(a.status.as_str(), "open" | "narrowed"))
                    {
                        a.title = sv("title");
                    }
                }
                "amend.withdraw" => {
                    let id = sv("amend");
                    if let Some(a) = st
                        .amends
                        .iter_mut()
                        .find(|a| a.id == id && matches!(a.status.as_str(), "open" | "narrowed"))
                    {
                        a.status = "withdrawn".into();
                        a.withdrawn_why = sv("reason");
                    }
                }
                "amend.revise" => {
                    let id = sv("amend");
                    if let Some(a) = st
                        .amends
                        .iter_mut()
                        .find(|a| a.id == id && matches!(a.status.as_str(), "open" | "narrowed"))
                    {
                        a.ids = crate::store::str_list(ev, "ids");
                        if ev.get("answers").is_some() {
                            a.answers = crate::store::str_list(ev, "answers");
                        }
                        a.impact = ev.get("impact").cloned().unwrap_or(Value::Null);
                        a.keep = crate::store::str_list(ev, "impact_ids");
                        a.waive = vec![];
                        a.reasons = Value::Null;
                        a.changes = vec![];
                        a.status = "open".into();
                        a.changed_seq = seq;
                    }
                }
                "amend.narrow" => {
                    let id = sv("amend");
                    if let Some(a) = st
                        .amends
                        .iter_mut()
                        .find(|a| a.id == id && a.status != "approved")
                    {
                        a.keep = crate::store::str_list(ev, "keep");
                        a.waive = crate::store::str_list(ev, "waive");
                        a.reasons = ev.get("reasons").cloned().unwrap_or(Value::Null);
                        a.changes = ev
                            .get("changes")
                            .and_then(|c| c.as_array())
                            .cloned()
                            .unwrap_or_default();
                        a.status = "narrowed".into();
                        a.changed_seq = seq;
                        a.fingerprint = sv("set_hash");
                    }
                }
                "checkpoint.fix.scope.request" => {
                    let ck = sv("checkpoint");
                    match st.ck_fix.as_mut() {
                        Some(o) if o.checkpoint == ck && o.phase == "fix" => {
                            o.phase = "scope".into();
                            o.request = ev["files"].as_array().cloned().unwrap_or_default();
                        }
                        _ => st.ignored.push(crate::strings::t(
                            "events.k2.ignored.fix_scope_request",
                            &[("seq", &seq.to_string())],
                        )),
                    }
                }
                "checkpoint.fix.scope.grant" => {
                    let ck = sv("checkpoint");
                    match st.ck_fix.as_mut() {
                        Some(o) if o.checkpoint == ck && o.phase == "scope" => {
                            let files = ev["files"].as_array().cloned().unwrap_or_default();
                            let text = |k: &str| -> Vec<String> {
                                files
                                    .iter()
                                    .map(|f| f[k].as_str().unwrap_or("").to_string())
                                    .collect()
                            };
                            o.grants.push(FixGrant {
                                files: text("path"),
                                reasons: text("why"),
                                patches: text("patch"),
                                seq,
                            });
                            o.request.clear();
                            o.phase = "fix".into();
                        }
                        _ => st.ignored.push(crate::strings::t(
                            "events.k2.ignored.fix_scope_grant",
                            &[("seq", &seq.to_string())],
                        )),
                    }
                }
                "checkpoint.fix.scope.refuse" => {
                    let ck = sv("checkpoint");
                    match st.ck_fix.as_mut() {
                        Some(o) if o.checkpoint == ck && o.phase == "scope" => {
                            o.refused.push(json!({
                                "seq": seq, "files": ev["files"], "refusal": sv("refusal"),
                            }));
                            o.request.clear();
                            o.phase = "fix".into();
                        }
                        _ => st.ignored.push(crate::strings::t(
                            "events.k2.ignored.fix_scope_refuse",
                            &[("seq", &seq.to_string())],
                        )),
                    }
                }
                "checkpoint.fix.finding.settle" => {
                    crate::accept::replay_fix(&mut st, &turn_ix, ev, seq);
                }
                "unit.finding.accept" => {
                    crate::accept::replay_unit(&mut st, &turn_ix, ev, seq);
                }
                "unit.scope.resume" => crate::scope::wait::replay(&mut st, ev, seq, &at),
                "unit.pause" | "unit.resume" => crate::run::pause::replay(&mut st, ev, seq, &at),
                "unit.order" => crate::scope::order::replay(&mut st, ev, seq, &at),
                "unit.sync" => crate::run::unit_sync::replay(&mut st, ev, seq, &at),
                "tokens.reset" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    if decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        0,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                }
                "policy.accept" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    if decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        0,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                }
                "head.accept" => {
                    let tseq = ev["turn"].as_u64().unwrap_or(0);
                    if decision_turn_ok(
                        kind,
                        &st,
                        &turn_ix,
                        tseq,
                        0,
                        seq,
                        &sv("quote"),
                        Decide::Approve,
                    ) {
                        st.turns[turn_ix[&tseq]].used = true;
                    }
                }
                _ => {}
            }
            crate::run::pause::after_event(&mut st, kind, ev);
            crate::scope::reconsider::after_event(&mut st, kind, ev, seq, &at);
            amend_ready(&mut st, seq);
        }
        for i in batch_restore.drain(..) {
            st.turns[i].used = true;
        }
        let prev = events.last().cloned().or_else(|| carried.clone());
        self.st = st;
        self.aux = Aux {
            turn_ix,
            ck_rounds,
            report_used,
            marked_seen,
            parked_rounds,
            park_held,
            was_gap,
            batch_seen,
            prev,
        };
        self.pre_last = pre_last;
    }
}

pub fn replay_log_with(log: &Log, words: &Words) -> State {
    let mut f = Fold::new(words);
    f.st.chain_ok = log.chain_ok;
    f.st.chain_error = log.chain_error.clone();
    f.st.head_error = log.head_error.clone();
    f.run(&log.events);
    f.into_state()
}

/// The records the narrowing of an `ask` or a failed judge lists as changed belong to the amendment's
/// `asked` entry until its `amend.judge.seen`; a withdrawn amendment keeps them (F-213).
pub(crate) fn keep_asked(st: &mut State, amend: &str) {
    let ids: Vec<String> = st
        .amends
        .iter()
        .find(|a| a.id == amend)
        .map(|a| {
            a.changes
                .iter()
                .filter_map(|c| c["id"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    for id in ids {
        st.asked.insert(id, amend.to_string());
    }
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
        st.chain_ok,
        st.chain_error.as_deref(),
        st.head_error.as_deref(),
    )
}

/// The refusal for a log whose chain is broken or whose head does not match.
fn refuse_unsound(chain_ok: bool, chain_error: Option<&str>, head_error: Option<&str>) -> R<()> {
    if !chain_ok {
        return Err(refuse(
            strings::t("sweep_core.events.require_chain.1", &[]),
            strings::t(
                "sweep_core.events.require_chain.2",
                &[("v1", chain_error.unwrap_or_default())],
            ),
            &[
                &strings::t("sweep_core.events.require_chain.3", &[]),
                &strings::t("sweep_core.events.require_chain.4", &[]),
                &strings::t("sweep_core.events.require_chain.5", &[]),
            ],
            strings::t("sweep_core.events.require_chain.6", &[]),
        ));
    }
    if let Some(e) = head_error {
        return Err(refuse(
            strings::t("sweep_core.events.require_chain.7", &[]),
            strings::t("sweep_core.events.require_chain.8", &[("e", e)]),
            &[
                &strings::t("sweep_core.events.require_chain.9", &[]),
                &strings::t("sweep_core.events.require_chain.10", &[]),
                &strings::t("sweep_core.events.require_chain.11", &[]),
            ],
            strings::t("sweep_core.events.require_chain.12", &[]),
        ));
    }
    Ok(())
}

/// `bf head accept`: the human takes the log as it now stands. The whole log is chained again under
/// the current key and the head is set to its end. Receipts sealed with a key that is gone must be run again.
pub fn accept_head(p: &Project, quote: &str) -> R<Value> {
    let log = load_log(p)?;
    let st = replay_log(&log);
    let t = crate::decisions::decide_turn(
        p,
        &st,
        0,
        Decide::Approve,
        crate::decisions::Kind::Release,
        quote,
    )?;
    let key = p.read_key().ok_or_else(|| {
        refuse(
            strings::t("sweep_core.events.accept_head.1", &[]),
            strings::t("sweep_core.events.accept_head.2", &[]),
            &[
                &strings::t("sweep_core.events.accept_head.3", &[]),
                &strings::t("sweep_core.events.accept_head.4", &[]),
            ],
            strings::t("sweep_core.events.accept_head.5", &[]),
        )
    })?;
    let _repo_locks = if crate::lock::repo_held() {
        Vec::new()
    } else {
        crate::run::lock_repos(p, &p.repos, "lock.step.note_main_branch")?
    };
    let lock = Place::Intent.lock(p)?;
    let hold = crate::loadstats::hold();
    let mut prev = String::new();
    let mut out = String::new();
    for (i, e) in log.events.iter().enumerate() {
        let mut m = e.as_object().cloned().unwrap_or_default();
        m.insert("seq".into(), json!(i as u64 + 1));
        m.insert("prev".into(), json!(prev));
        let h = event_hash(&key, &prev, &m);
        m.insert("h".into(), json!(h));
        prev = h;
        out.push_str(&serde_json::to_string(&Value::Object(m))?);
        out.push('\n');
    }
    util::atomic_write(&p.log_path(), out.as_bytes())?;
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
    let ev = append(
        p,
        "head.accept",
        json!({"turn": t.0, "quote": quote, "events": log.events.len(), "head_was": old.count, "problem": log.head_error.or(log.chain_error)}),
    )?;
    Ok(json!({"accepted": true, "events": log.events.len() + 1, "event": ev["seq"]}))
}

/// The checkpoint a `unit.start` belongs to: its `checkpoint` field, or for an event written before that
/// field existed the id at the end of its `base` (the checkpoint branch, such as `bf/K-8`).
fn unit_start_checkpoint(ev: &Value) -> String {
    if let Some(c) = ev["checkpoint"].as_str().filter(|c| !c.is_empty()) {
        return c.to_string();
    }
    let base = ev["base"].as_str().unwrap_or("");
    let tail = base.rsplit('/').next().unwrap_or("");
    match tail.strip_prefix("K-") {
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => tail.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A parked fix of K-1 opened for `opened_for`, with `marked` marked failed.
    fn parked_with_marks(opened_for: &[&str], marked: &str) -> State {
        let mut st = State {
            ck_fix: Some(CkFixOpen {
                checkpoint: "K-1".into(),
                source: "check".into(),
                phase: "parked".into(),
                park_seq: 5,
                origin_failed: opened_for.iter().map(|c| json!({"check": c})).collect(),
                ..Default::default()
            }),
            ..Default::default()
        };
        st.ck_holds.insert(
            "K-1".into(),
            CkHold {
                cause: "marked".into(),
                detail: marked.into(),
                seq: 3,
                unreachable_only: false,
                no_fix: false,
            },
        );
        st
    }

    #[test]
    fn the_marks_a_parked_fix_repairs_do_not_hold_its_release() {
        let st = parked_with_marks(&["X-2"], "X-2");
        assert_eq!(release_bound(&st, "K-1", 5, u64::MAX), Ok(5));
        // Every other decision on the findings is still held by the mark.
        assert!(matches!(
            decision_bound(&st, "K-1", 5, u64::MAX),
            Err(Hold::Marked { .. })
        ));
    }

    #[test]
    fn a_mark_the_fix_was_not_opened_for_still_holds_its_release() {
        let st = parked_with_marks(&["X-2"], "X-2,X-3");
        assert!(matches!(
            release_bound(&st, "K-1", 5, u64::MAX),
            Err(Hold::Marked { .. })
        ));
        let st = parked_with_marks(&[], "X-2");
        assert!(matches!(
            release_bound(&st, "K-1", 5, u64::MAX),
            Err(Hold::Marked { .. })
        ));
    }

    #[test]
    fn a_unit_start_without_a_checkpoint_field_still_gives_the_floor_of_the_human_words() {
        let log = log_of(&[
            ("human.turn", json!({"text":"before"})),
            ("unit.start", json!({"unit":"U-1","base":"bf/K-8"})),
            ("human.turn", json!({"text":"after"})),
        ]);
        let st = replay_log(&log);
        assert_eq!(crate::ckhuman::words_floor(&st, "K-8"), Some(2));
        assert_eq!(crate::ckhuman::words_floor(&st, "K-9"), None);
    }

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

    #[test]
    fn scope_refusal_replaces_an_older_blocked_note() {
        let log = log_of(&[
            (
                "unit.report",
                json!({"unit":"U-1","from":"running","to":"blocked","result":"blocked","note":"old note"}),
            ),
            (
                "unit.scope.refused",
                json!({"unit":"U-1","refusal":"hard","files":["a"]}),
            ),
        ]);
        let st = replay_log(&log);
        let u = &st.units["U-1"];
        assert_eq!(u.state, "blocked");
        assert_eq!(u.blocked_note, "");
    }

    #[test]
    fn simulated_approval_outside_test_run_counts_for_nothing() {
        let log = log_of(&[
            (
                "gate.open",
                json!({"gate":"plan-r1","gate_kind":"plan","round":1}),
            ),
            ("run.start", json!({"run":"run-1"})),
            (
                "gate.approve",
                json!({"gate":"plan-r1","simulated":true,"run":"run-1"}),
            ),
        ]);
        let st = replay_log(&log);
        assert_eq!(st.gate("plan-r1").unwrap().status, "open");
        assert_eq!(st.ignored.len(), 1);
        assert!(!st.gate_passed("plan", None));
    }

    #[test]
    fn real_approval_needs_a_later_unused_turn() {
        let log = log_of(&[
            ("human.turn", json!({"text":"early"})),
            (
                "gate.open",
                json!({"gate":"plan-r1","gate_kind":"plan","round":1}),
            ),
            (
                "gate.approve",
                json!({"gate":"plan-r1","turn":1,"quote":"early"}),
            ),
            ("human.turn", json!({"text":"approve"})),
            (
                "gate.approve",
                json!({"gate":"plan-r1","turn":4,"quote":"approve"}),
            ),
        ]);
        let st = replay_log(&log);
        assert_eq!(st.gate("plan-r1").unwrap().status, "approved");
        assert_eq!(st.ignored.len(), 1, "{:?}", st.ignored);
        assert_eq!(st.gate("plan-r1").unwrap().turn, Some(4));
    }

    #[test]
    fn a_turn_approves_only_once() {
        let log = log_of(&[
            (
                "gate.open",
                json!({"gate":"a-r1","gate_kind":"a","round":1}),
            ),
            (
                "gate.open",
                json!({"gate":"b-r1","gate_kind":"b","round":1}),
            ),
            ("human.turn", json!({"text":"approve"})),
            (
                "gate.approve",
                json!({"gate":"a-r1","turn":3,"quote":"approve"}),
            ),
            (
                "gate.approve",
                json!({"gate":"b-r1","turn":3,"quote":"approve"}),
            ),
        ]);
        let st = replay_log(&log);
        assert!(st.gate_passed("a", None) && !st.gate_passed("b", None));
    }

    #[test]
    fn grant_marks_run_as_test_mode() {
        let log = log_of(&[
            ("human.turn", json!({"text":"yes, test run"})),
            ("testmode.grant", json!({"turn":1,"quote":"yes, test run"})),
            ("run.start", json!({"run":"run-1","grant":2})),
            (
                "gate.open",
                json!({"gate":"plan-r1","gate_kind":"plan","round":1}),
            ),
            (
                "gate.approve",
                json!({"gate":"plan-r1","simulated":true,"run":"run-1"}),
            ),
        ]);
        let st = replay_log(&log);
        assert!(st.gate_passed("plan", None));
        assert!(st.run_has_simulated());
    }
}

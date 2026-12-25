//! The log of a place remembered for the length of one process (not between commands). Every load
//! that finds the file as it was when the remembered copy was read, with the same head and key, is
//! given that copy; any other load reads and checks the file whole, so a check that runs on a read
//! today still runs on it. The stamp trusts the modified time, the change time and the inode: a rewrite of the
//! same length that keeps all three would be served from the copy, and no command of the engine rewrites a log. A test build counts the loads and the reads that really took place.

use super::load::Log;
use crate::store::head::{self, Place};
use crate::store::Project;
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
        head::mark_of(self.head.as_deref()?)
    }
}

/// Whether this process remembers the log of this stamp.
pub(super) fn holds(s: &Stamp) -> bool {
    KEPT.with(|k| k.borrow().get(&s.path).is_some_and(|(old, _)| old == s))
}

/// Keep the log an append of this process just wrote, under the append's lock: the stamp is of
/// the files as the append left them.
pub(crate) fn keep_written(p: &Project, place: Place, log: &Log) {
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

pub(crate) fn note_load() {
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

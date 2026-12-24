//! The load counters (C-47, D-243): how many loads, reads, replays, scans, parses, hashes and walks a
//! command does. They count in memory in every build, one set per thread; a command's counts are the
//! sum over its threads. Only a test-seam build writes them out (see `cli::seam_stats`).

use serde_json::{json, Map, Value};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// Whose log a count is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The log of an intent.
    Intent,
    /// The log of the workspace.
    Workspace,
}

/// What is counted. The first five kinds are kept apart for the intent's logs and the workspace log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A log load asked for.
    LogLoads,
    /// A whole read of the log with its check.
    LogWholeReads,
    /// Events checked and parsed after a cached head.
    LogEventsAfterHead,
    /// Bytes read from closed log parts. Nothing counts it yet: the read of closed parts comes with
    /// U-207 (K-23), which counts each read through C-47, so a zero here is no measurement.
    LogBytesClosed,
    /// Bytes of a log read or hashed before its cached length.
    LogBytesBeforeCached,
    /// Bytes read of the open log's first line, to see where it begins (the rotation probe of the warm
    /// path); a bounded identity read, not a read of the prefix.
    LogFirstLineBytes,
    Replays,
    PlanLoads,
    RecordScans,
    ReceiptScans,
    RecordFilesRead,
    ReceiptFilesRead,
    /// A stat walk of the record and receipt folders: `statecache::key::walk` counts one per walk.
    StatWalks,
    SummaryReads,
    GuardParses,
    GuardParseSteps,
    ContentHashes,
    GitCalls,
    /// A walk of the file facts of the workspace's files in force: one per look that reaches a space
    /// (`spacefiles::look_inner`).
    FileFactWalks,
}

const PLACED: [Kind; 6] = [
    Kind::LogLoads,
    Kind::LogWholeReads,
    Kind::LogEventsAfterHead,
    Kind::LogBytesClosed,
    Kind::LogBytesBeforeCached,
    Kind::LogFirstLineBytes,
];

const ALL: [Kind; 19] = [
    Kind::LogLoads,
    Kind::LogWholeReads,
    Kind::LogEventsAfterHead,
    Kind::LogBytesClosed,
    Kind::LogBytesBeforeCached,
    Kind::LogFirstLineBytes,
    Kind::Replays,
    Kind::PlanLoads,
    Kind::RecordScans,
    Kind::ReceiptScans,
    Kind::RecordFilesRead,
    Kind::ReceiptFilesRead,
    Kind::StatWalks,
    Kind::SummaryReads,
    Kind::GuardParses,
    Kind::GuardParseSteps,
    Kind::ContentHashes,
    Kind::GitCalls,
    Kind::FileFactWalks,
];

impl Kind {
    /// The name in the JSON of the stats file.
    pub fn name(self) -> &'static str {
        match self {
            Kind::LogLoads => "log_loads",
            Kind::LogWholeReads => "log_whole_reads",
            Kind::LogEventsAfterHead => "log_events_after_head",
            Kind::LogBytesClosed => "log_bytes_closed",
            Kind::LogBytesBeforeCached => "log_bytes_before_cached",
            Kind::LogFirstLineBytes => "log_first_line_bytes",
            Kind::Replays => "replays",
            Kind::PlanLoads => "plan_loads",
            Kind::RecordScans => "record_scans",
            Kind::ReceiptScans => "receipt_scans",
            Kind::RecordFilesRead => "record_files_read",
            Kind::ReceiptFilesRead => "receipt_files_read",
            Kind::StatWalks => "stat_walks",
            Kind::SummaryReads => "summary_reads",
            Kind::GuardParses => "guard_parses",
            Kind::GuardParseSteps => "guard_parse_steps",
            Kind::ContentHashes => "content_hashes",
            Kind::GitCalls => "git_calls",
            Kind::FileFactWalks => "file_fact_walks",
        }
    }

    fn placed(self) -> bool {
        PLACED.contains(&self)
    }
}

const SLOTS: usize = ALL.len() * 2;

fn slot(kind: Kind, side: Side) -> usize {
    let i = ALL.iter().position(|k| *k == kind).unwrap_or(0);
    match (side, kind.placed()) {
        (Side::Workspace, true) => ALL.len() + i,
        _ => i,
    }
}

struct Counters {
    n: [AtomicU64; SLOTS],
    holds: Mutex<Vec<u64>>,
}

impl Default for Counters {
    fn default() -> Self {
        Counters {
            n: std::array::from_fn(|_| AtomicU64::new(0)),
            holds: Mutex::new(Vec::new()),
        }
    }
}

static THREADS: Mutex<Vec<Arc<Counters>>> = Mutex::new(Vec::new());

thread_local! {
    static MINE: Arc<Counters> = {
        let c = Arc::new(Counters::default());
        if let Ok(mut t) = THREADS.lock() {
            t.push(c.clone());
        }
        c
    };
    /// The events parsed so far under the lock hold in hand, if one is open on this thread.
    static HOLD: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Count `by` of a kind that is not kept apart by place.
pub fn bump(kind: Kind, by: u64) {
    bump_at(kind, Side::Intent, by);
}

/// Count `by` of a kind for a place (the place matters for the log counters only).
pub fn bump_at(kind: Kind, side: impl Into<Side>, by: u64) {
    let side = side.into();
    MINE.with(|c| {
        c.n[slot(kind, side)].fetch_add(by, Relaxed);
    });
    if kind == Kind::LogEventsAfterHead {
        HOLD.with(|h| {
            if let Some(n) = h.get() {
                h.set(Some(n + by));
            }
        });
    }
}

/// A lock hold opens on this thread: the events parsed from now to `hold_end` count for it. The log's
/// own holds (the append section, the shared holds of a read) open one through `hold`; a hold inside a
/// hold counts for the outer one.
pub fn hold_begin() {
    HOLD.with(|h| h.set(Some(0)));
}

/// The hold closes; the events it parsed are kept in the list of holds.
pub fn hold_end() {
    if let Some(n) = HOLD.with(|h| h.take()) {
        MINE.with(|c| {
            if let Ok(mut v) = c.holds.lock() {
                v.push(n);
            }
        });
    }
}

/// `by` events were parsed here, whatever the path (a whole parse or a tail check): they count for the
/// hold open on this thread, if any, and for no other counter.
pub fn hold_parsed(by: u64) {
    HOLD.with(|h| {
        if let Some(n) = h.get() {
            h.set(Some(n + by));
        }
    });
}

/// A hold that closes when it is dropped, so a section left by an error still records its count.
pub struct HoldGuard {
    opened: bool,
}

/// Open a hold for the section that follows, unless one is open on this thread already.
pub fn hold() -> HoldGuard {
    let opened = HOLD.with(|h| h.get().is_none());
    if opened {
        hold_begin();
    }
    HoldGuard { opened }
}

impl Drop for HoldGuard {
    fn drop(&mut self) {
        if self.opened {
            hold_end();
        }
    }
}

/// This thread's count of a kind (a log kind at the intent's place).
pub fn get(kind: Kind) -> u64 {
    get_at(kind, Side::Intent)
}

/// This thread's count of a kind at a place.
pub fn get_at(kind: Kind, side: impl Into<Side>) -> u64 {
    let side = side.into();
    MINE.with(|c| c.n[slot(kind, side)].load(Relaxed))
}

/// The counts of every thread, summed, as the JSON object the stats file holds: the workspace log's
/// counters under `workspace_` names beside the intent's, and the events parsed per lock hold.
pub fn totals() -> Value {
    let all: Vec<Arc<Counters>> = THREADS.lock().map(|t| t.clone()).unwrap_or_default();
    let sum = |i: usize| -> u64 { all.iter().map(|c| c.n[i].load(Relaxed)).sum() };
    let mut m = Map::new();
    for (i, k) in ALL.iter().enumerate() {
        m.insert(k.name().to_string(), json!(sum(i)));
        if k.placed() {
            m.insert(format!("workspace_{}", k.name()), json!(sum(ALL.len() + i)));
        }
    }
    let holds: Vec<u64> = all
        .iter()
        .flat_map(|c| c.holds.lock().map(|v| v.clone()).unwrap_or_default())
        .collect();
    m.insert(
        "hold_events_parsed_max".to_string(),
        json!(holds.iter().copied().max().unwrap_or(0)),
    );
    m.insert("hold_events_parsed".to_string(), json!(holds));
    Value::Object(m)
}

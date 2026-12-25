//! The appends of a process that is about to end. The stop hook ends its process while `bf next` may
//! still run on a thread of it; before it does, it closes the appends here: one that is writing finishes,
//! and one that comes after waits until the process ends, so a log line is never cut by the end.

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

pub(crate) fn enter() -> crate::refusal::R<Writing<'static>> {
    GATE.enter(AFTER_CLOSE)
        .ok_or_else(|| crate::refusal::from_key("events.ending.closed", &[]))
}

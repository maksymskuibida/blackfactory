//! Wall time for the budget timings: how long the caller waits for a call of the engine.
//!
//! Processor time would not move with the load of the machine, but it does not see a call that waits: on a
//! lock, on git, on another process. A person and the harness wait for all of it, so the limits hold the wall
//! time. They stand well above the design's targets, a timing test runs alone and gets two retries
//! (`.config/nextest.toml`), and `budget` fails only in a release build.
//!
//! A test file includes this one by path, so `tests/common/mod.rs` does not change:
//!
//! ```ignore
//! #[path = "support/wall_time.rs"]
//! mod wall_time;
//! ```
//!
//! - `output_timed` runs a command and returns its output with the time from its start to its end.
//! - `measure` runs a closure, one at a time in a test process, and returns the time it took.
//! - `budget` prints a time and fails over its limit only in a release build.
#![allow(dead_code)]

use std::io::{self, Write};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Run `cmd` with `stdin` on its standard input and collect its output, with the time it took.
pub fn output_timed(cmd: &mut Command, stdin: &str) -> io::Result<(Output, Duration)> {
    let start = Instant::now();
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // Written from a thread of its own, so a child that answers before it has read everything never blocks.
    let input = child.stdin.take();
    let text = stdin.to_string();
    let writer = std::thread::spawn(move || {
        if let Some(mut i) = input {
            i.write_all(text.as_bytes()).ok();
        }
    });
    let out = child.wait_with_output()?;
    let took = start.elapsed();
    writer.join().ok();
    Ok((out, took))
}

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Run `f` and return its result with the time it took.
pub fn measure<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let start = Instant::now();
    let v = f();
    (v, start.elapsed())
}

pub fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// The median and the p99 of a set of times in milliseconds.
pub fn stats(v: &mut [f64]) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (
        v[v.len() / 2],
        v[((v.len() as f64 - 1.0) * 0.99).round() as usize],
    )
}

/// A budget: print the time, and fail when it is not under `limit_ms`, but only in a release build. A debug build is slower than the budget is set for, so it prints and passes.
pub fn budget(what: &str, measured_ms: f64, limit_ms: f64) {
    budget_in(!cfg!(debug_assertions), what, measured_ms, limit_ms);
}

/// `budget` with the kind of build given, so the rule itself can be tried in either kind.
pub fn budget_in(release: bool, what: &str, measured_ms: f64, limit_ms: f64) {
    let build = if release { "release" } else { "debug" };
    println!("  {what}: {measured_ms:.1} ms, limit {limit_ms:.1} ms ({build} build)");
    if release && (measured_ms >= limit_ms || measured_ms.is_nan()) {
        panic!("{what}: {measured_ms:.1} ms is over its limit of {limit_ms:.1} ms");
    }
}

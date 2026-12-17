//! Processor time for the budget timings (C-60, D-240, R-120).
//!
//! A budget timing measures processor time, user plus system, never wall time: processor time does
//! not move with the load of the machine, so a limit needs no margin for it. It does not see a wait on
//! a lock, on git or on another process; the wall-time tests of the timing profile catch those.
//!
//! A test file includes this one by path, so `tests/common/mod.rs` does not change:
//!
//! ```ignore
//! #[path = "support/cpu_time.rs"]
//! mod cpu_time;
//! ```
//!
//! - `output_cpu` runs a command and returns the processor time of the child and of every process it
//!   waited for, read from `wait4`.
//! - `measure` runs a closure that calls the engine through the fixture and returns the processor time
//!   of every child process the test process waited for meanwhile (the same `wait4` figures, summed by
//!   the kernel into `RUSAGE_CHILDREN`). Run one measure at a time in a test process: the
//!   nextest profiles run each test in its own process, and a timing test alone.
//! - `thread_cpu` is the processor time of the calling thread (`RUSAGE_THREAD`; `RUSAGE_SELF` where
//!   the system has no thread form).
//! - `budget` prints a time and fails over its limit only in a release build (R-120 acceptance 7).
#![allow(dead_code)]

use std::io::{self, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::Mutex;
use std::time::Duration;

fn timeval(t: libc::timeval) -> Duration {
    Duration::new(t.tv_sec.max(0) as u64, (t.tv_usec.max(0) as u32) * 1000)
}

fn cpu_of(ru: &libc::rusage) -> Duration {
    timeval(ru.ru_utime) + timeval(ru.ru_stime)
}

fn empty_rusage() -> libc::rusage {
    // SAFETY: `rusage` is plain numbers; all zeros is a valid value.
    unsafe { std::mem::zeroed() }
}

/// Wait for `child` with `wait4`: its exit status and its processor time, that of every process it
/// waited for included. The child is reaped here, so do not wait for it again.
pub fn child_cpu(child: &mut Child) -> io::Result<(ExitStatus, Duration)> {
    let pid = child.id() as libc::pid_t;
    let mut status: libc::c_int = 0;
    let mut ru = empty_rusage();
    loop {
        // SAFETY: both pointers are to live locals.
        let r = unsafe { libc::wait4(pid, &mut status, 0, &mut ru) };
        if r == pid {
            break;
        }
        if r < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
    }
    Ok((ExitStatus::from_raw(status), cpu_of(&ru)))
}

/// Run `cmd` with `stdin` on its standard input and collect its output; the time is the child's
/// processor time from `wait4`.
pub fn output_cpu(cmd: &mut Command, stdin: &str) -> io::Result<(Output, Duration)> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut i) = child.stdin.take() {
        i.write_all(stdin.as_bytes()).ok();
    }
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || {
        let mut b = Vec::new();
        out.read_to_end(&mut b).ok();
        b
    });
    let t_err = std::thread::spawn(move || {
        let mut b = Vec::new();
        err.read_to_end(&mut b).ok();
        b
    });
    let (status, cpu) = child_cpu(&mut child)?;
    let stdout = t_out.join().unwrap_or_default();
    let stderr = t_err.join().unwrap_or_default();
    Ok((
        Output {
            status,
            stdout,
            stderr,
        },
        cpu,
    ))
}

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn children_cpu() -> Duration {
    let mut ru = empty_rusage();
    // SAFETY: the pointer is to a live local.
    unsafe { libc::getrusage(libc::RUSAGE_CHILDREN, &mut ru) };
    cpu_of(&ru)
}

/// Run `f` and return its result with the processor time of the child processes the test process
/// waited for meanwhile: what a call of the engine through the fixture cost, its own child
/// processes included.
pub fn measure<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let before = children_cpu();
    let v = f();
    (v, children_cpu().saturating_sub(before))
}

/// The processor time of the calling thread so far. Where the system has no thread form, that of the
/// whole process.
pub fn thread_cpu() -> Duration {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let who = libc::RUSAGE_THREAD;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let who = libc::RUSAGE_SELF;
    let mut ru = empty_rusage();
    // SAFETY: the pointer is to a live local.
    unsafe { libc::getrusage(who, &mut ru) };
    cpu_of(&ru)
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

/// A budget: print the processor time, and fail when it is not under `limit_ms`, but only in a
/// release build. A debug build is slower than the budget is set for, so it prints and passes.
pub fn budget(what: &str, measured_ms: f64, limit_ms: f64) {
    budget_in(!cfg!(debug_assertions), what, measured_ms, limit_ms);
}

/// `budget` with the kind of build given, so the rule itself can be tried in either kind.
pub fn budget_in(release: bool, what: &str, measured_ms: f64, limit_ms: f64) {
    let build = if release { "release" } else { "debug" };
    println!(
        "  {what}: {measured_ms:.1} ms of processor time, limit {limit_ms:.1} ms ({build} build)"
    );
    if release && (measured_ms >= limit_ms || measured_ms.is_nan()) {
        panic!(
            "{what}: {measured_ms:.1} ms of processor time is over its limit of {limit_ms:.1} ms"
        );
    }
}

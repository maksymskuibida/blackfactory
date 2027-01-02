//! The process ancestry (component: session id): the parent of a process, the start of a
//! live process as the harness writes it in its session file (`procStart`), and whether a pid runs.
//!
//! Measured on a live session (Claude Code 2.1.331, macOS): `procStart` is the start of the process
//! as `ps -o lstart` prints it, written in UTC (`Wed Nov 25 11:21:36 2026` for a process `ps` shows
//! at `12:21:36` in a zone one hour ahead). The engine writes the system's start in the same form and
//! compares it with the runs of white space made one, so the padding of a one-digit day does not matter.

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A start of a process in seconds since the epoch, written as the harness writes `procStart`.
pub fn format_start(secs: i64) -> String {
    // SAFETY: `gmtime_r` writes only into the structure given.
    let tm = unsafe {
        let t: libc::time_t = secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::gmtime_r(&t, &mut tm).is_null() {
            return String::new();
        }
        tm
    };
    format!(
        "{} {} {:2} {:02}:{:02}:{:02} {}",
        DAYS[(tm.tm_wday as usize) % 7],
        MONTHS[(tm.tm_mon as usize) % 12],
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        tm.tm_year as i64 + 1900
    )
}

/// The runs of white space made one and the ends cut, the form two starts are compared in.
pub fn normal(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the system says of one process: its parent and its start in seconds since the epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub ppid: u32,
    pub start: i64,
}

#[cfg(target_os = "macos")]
pub fn info(pid: u32) -> Option<Info> {
    // SAFETY: `proc_pidinfo` writes at most the size given into the structure.
    unsafe {
        let mut b: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let n = libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            &mut b as *mut _ as *mut libc::c_void,
            size,
        );
        if n != size {
            return None;
        }
        Some(Info {
            ppid: b.pbi_ppid,
            start: b.pbi_start_tvsec as i64,
        })
    }
}

#[cfg(target_os = "linux")]
pub fn info(pid: u32) -> Option<Info> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name of the program may hold spaces and brackets: the fields count after the last bracket.
    let rest = &stat[stat.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    let ppid: u32 = f.get(1)?.parse().ok()?;
    let ticks: u64 = f.get(19)?.parse().ok()?;
    let btime: i64 = std::fs::read_to_string("/proc/stat")
        .ok()?
        .lines()
        .find_map(|l| l.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()?;
    // SAFETY: `sysconf` takes a name and gives a number.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64;
    Some(Info {
        ppid,
        start: btime + (ticks / hz) as i64,
    })
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn info(_pid: u32) -> Option<Info> {
    None
}

/// The parent of a process.
pub fn parent_of(pid: u32) -> Option<u32> {
    info(pid).map(|i| i.ppid)
}

/// The start of a live process in the form of the harness's `procStart`.
pub fn start_of(pid: u32) -> Option<String> {
    info(pid).map(|i| format_start(i.start))
}

/// Whether a process with the pid runs now.
pub fn is_running(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: signal 0 only asks whether the process can be signalled.
    let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Whether a file's `pid` and `procStart` name a process that runs now with that start.
pub fn matches_live(pid: u32, proc_start: &str) -> bool {
    match start_of(pid) {
        Some(s) => normal(&s) == normal(proc_start),
        None => false,
    }
}

/// The same, also for the form the harness writes on Linux: the start of the process in clock ticks since the machine
/// started, as `/proc` has it. Measured on Claude Code 2.1.358. Only the panel's reads and the advice of `bf doctor` on old
/// files take this form: no command of a person may be refused or belong to another session by it.
pub fn is_the_one(pid: u32, proc_start: &str) -> bool {
    let ticks = || Some(ticks_of(pid)? == proc_start.trim());
    matches_live(pid, proc_start) || ticks().unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn ticks_of(pid: u32) -> Option<String> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(19).map(str::to_string)
}

#[cfg(not(target_os = "linux"))]
fn ticks_of(_pid: u32) -> Option<String> {
    None
}

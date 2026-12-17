//! Processes that agents leave behind: `bf next` ends them, so none hangs until the machine stops.
//!
//! Only the calling session's own process tree is looked at: the descendants of the nearest `claude`
//! process above `bf`. Each child of that process is one job (one Bash call). A job is a leftover when
//! it is at least two minutes old, runs no `bf`, is not the call that runs this `bf`, and either
//! - it waits in an `until` or `while` loop with `sleep` for a file that no live process writes, inside
//!   the workspace, or
//! - it runs in a working copy of the intent whose agent holds no live token (the agent has reported).
//!
//! A loop whose awaited file still has a live writer is left alone, and so is every process outside the
//! workspace or under another session. Nothing here fails a command: what cannot be read is left alone.

use super::*;
use crate::strings::t;
use std::collections::{HashMap, HashSet};
use std::process::Command;

/// The youngest a job may be and still count as a leftover.
pub const MIN_AGE_SECS: u64 = 120;

/// One process of the snapshot.
#[derive(Clone, Debug)]
pub struct Proc {
    pub pid: i32,
    pub ppid: i32,
    pub pgid: i32,
    /// Seconds since it started.
    pub age: u64,
    /// The command line.
    pub args: String,
}

/// One job found left behind.
#[derive(Clone, Debug)]
pub struct Leftover {
    /// The job's first process.
    pub pid: i32,
    /// Every process of the job, the job's first process last.
    pub pids: Vec<i32>,
    /// The command, shortened.
    pub command: String,
    /// Seconds since it started.
    pub age: u64,
    /// Why it is a leftover.
    pub why: String,
    /// Whether no process of the job is alive any more.
    pub ended: bool,
}

impl Leftover {
    pub fn to_json(&self) -> Value {
        json!({
            "pid": self.pid,
            "command": self.command,
            "age_seconds": self.age,
            "why": self.why,
            "ended": self.ended,
        })
    }
}

/// `[[dd-]hh:]mm:ss` in seconds.
fn parse_etime(s: &str) -> Option<u64> {
    let (days, rest) = match s.split_once('-') {
        Some((d, r)) => (d.parse::<u64>().ok()?, r),
        None => (0, s),
    };
    let mut secs = 0u64;
    for part in rest.split(':') {
        secs = secs * 60 + part.parse::<u64>().ok()?;
    }
    Some(days * 86_400 + secs)
}

/// Every process the user can see, from `ps`. Empty when `ps` cannot be run.
pub fn snapshot() -> Vec<Proc> {
    snapshot_with("ps")
}

/// `snapshot` with the name of the listing program given, so a test can name one that is not there.
fn snapshot_with(ps: &str) -> Vec<Proc> {
    let listed = ps_snapshot(ps);
    #[cfg(target_os = "macos")]
    if listed.is_empty() {
        // Why this fallback exists: inside the engine's macOS sandbox `ps` is not allowed to run and
        // lists nothing, which would hide every leftover; the kernel is asked directly instead.
        return mac_snapshot();
    }
    listed
}

/// The processes `ps` lists.
fn ps_snapshot(ps: &str) -> Vec<Proc> {
    let Ok(o) = Command::new(ps)
        .args(["-A", "-ww", "-o", "pid=,ppid=,pgid=,etime=,args="])
        .env("LC_ALL", "C")
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let pid = it.next()?.parse().ok()?;
            let ppid = it.next()?.parse().ok()?;
            let pgid = it.next()?.parse().ok()?;
            let age = parse_etime(it.next()?)?;
            let args = it.collect::<Vec<_>>().join(" ");
            Some(Proc {
                pid,
                ppid,
                pgid,
                age,
                args,
            })
        })
        .collect()
}

/// The command line of `pid`, read from the kernel (`KERN_PROCARGS2`).
#[cfg(target_os = "macos")]
fn mac_args(pid: i32) -> Option<String> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size: libc::size_t = 0;
    let ok = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if ok != 0 || size < 4 {
        return None;
    }
    let mut buf = vec![0u8; size];
    let ok = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr() as *mut libc::c_void,
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if ok != 0 || size < 4 {
        return None;
    }
    buf.truncate(size);
    let argc = i32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]).max(0) as usize;
    let rest = &buf[4..];
    // The program's path, then the padding, then `argc` arguments.
    let start = rest.iter().position(|b| *b == 0)?;
    let rest = &rest[start..];
    let start = rest.iter().position(|b| *b != 0).unwrap_or(rest.len());
    let args: Vec<String> = rest[start..]
        .split(|b| *b == 0)
        .take(argc)
        .map(|a| String::from_utf8_lossy(a).to_string())
        .collect();
    Some(args.join(" "))
}

/// Every process the user can see, read from the kernel on macOS.
#[cfg(target_os = "macos")]
fn mac_snapshot() -> Vec<Proc> {
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 {
        return Vec::new();
    }
    let mut pids = vec![0 as libc::pid_t; count as usize + 64];
    let got = unsafe {
        libc::proc_listallpids(
            pids.as_mut_ptr() as *mut libc::c_void,
            (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int,
        )
    };
    if got <= 0 {
        return Vec::new();
    }
    pids.truncate(got as usize);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut out = Vec::new();
    for pid in pids {
        if pid <= 0 {
            continue;
        }
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let r = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTBSDINFO,
                0,
                &mut info as *mut _ as *mut libc::c_void,
                size,
            )
        };
        if r < size {
            continue;
        }
        let args = mac_args(pid).filter(|a| !a.is_empty()).unwrap_or_else(|| {
            let comm: Vec<u8> = info
                .pbi_comm
                .iter()
                .take_while(|c| **c != 0)
                .map(|c| *c as u8)
                .collect();
            String::from_utf8_lossy(&comm).to_string()
        });
        out.push(Proc {
            pid,
            ppid: info.pbi_ppid as i32,
            pgid: info.pbi_pgid as i32,
            age: now.saturating_sub(info.pbi_start_tvsec),
            args,
        });
    }
    out
}

/// The file name of a command line's program.
fn program(args: &str) -> &str {
    let first = args.split_whitespace().next().unwrap_or("");
    first.rsplit('/').next().unwrap_or(first)
}

/// `pid` and the processes above it, nearest first.
fn ancestors(by_pid: &HashMap<i32, &Proc>, pid: i32) -> Vec<i32> {
    let mut out = vec![pid];
    let mut at = pid;
    while let Some(p) = by_pid.get(&at) {
        if p.ppid <= 1 || out.contains(&p.ppid) {
            break;
        }
        out.push(p.ppid);
        at = p.ppid;
    }
    out
}

/// The session that runs `me`: the nearest `claude` process above it.
pub fn session_root(procs: &[Proc], me: i32) -> Option<i32> {
    let by_pid: HashMap<i32, &Proc> = procs.iter().map(|p| (p.pid, p)).collect();
    ancestors(&by_pid, me)
        .into_iter()
        .skip(1)
        .find(|pid| by_pid.get(pid).map(|p| program(&p.args)) == Some("claude"))
}

/// The working folder of `pid`, read from the kernel.
#[cfg(target_os = "macos")]
fn mac_cwd(pid: i32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    let got = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        )
    };
    if got < size {
        return None;
    }
    let raw: &[u8] = unsafe {
        std::slice::from_raw_parts(
            info.pvi_cdir.vip_path.as_ptr() as *const u8,
            std::mem::size_of_val(&info.pvi_cdir.vip_path),
        )
    };
    let end = raw.iter().position(|b| *b == 0)?;
    if end == 0 {
        return None;
    }
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(&raw[..end])))
}

/// The working folders of `pids`. A process whose folder cannot be read is left out.
fn cwds(pids: &[i32]) -> HashMap<i32, PathBuf> {
    let mut out = HashMap::new();
    if pids.is_empty() {
        return out;
    }
    if Path::new("/proc/self/cwd").exists() {
        for pid in pids {
            if let Ok(d) = fs::read_link(format!("/proc/{pid}/cwd")) {
                out.insert(*pid, d);
            }
        }
        return out;
    }
    // On macOS the kernel is asked directly, so no helper program is needed and a sandbox that stops
    // `lsof` does not hide a working folder; what it cannot answer is asked of `lsof` below.
    #[cfg(target_os = "macos")]
    for pid in pids {
        if let Some(d) = mac_cwd(*pid) {
            out.insert(*pid, d);
        }
    }
    let pids: Vec<i32> = pids
        .iter()
        .copied()
        .filter(|p| !out.contains_key(p))
        .collect();
    if pids.is_empty() {
        return out;
    }
    let list = pids
        .iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let Ok(o) = Command::new("lsof")
        .args(["-a", "-d", "cwd", "-F", "pn", "-p", &list])
        .output()
    else {
        return out;
    };
    let mut at = None;
    for l in String::from_utf8_lossy(&o.stdout).lines() {
        if let Some(n) = l.strip_prefix('p') {
            at = n.parse::<i32>().ok();
        } else if let (Some(n), Some(pid)) = (l.strip_prefix('n'), at) {
            out.insert(pid, PathBuf::from(n));
        }
    }
    out
}

/// Whether a file that a loop waits for was left by its writer: it exists, empty, as a plain file
/// (not a link, whose target the session may be writing), and no live process holds it open for
/// writing. A file not yet made may still be made by work that runs, so it is never abandoned.
fn abandoned(file: &Path) -> bool {
    match fs::symlink_metadata(file) {
        Ok(m) if m.is_file() && m.len() == 0 => !has_writer(file),
        _ => false,
    }
}

/// Whether a live process holds `file` open for writing.
fn has_writer(file: &Path) -> bool {
    let Ok(real) = fs::canonicalize(file) else {
        return false;
    };
    if Path::new("/proc/self/fd").exists() {
        let Ok(rd) = fs::read_dir("/proc") else {
            return false;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.parse::<i32>().is_err() {
                continue;
            }
            let Ok(fds) = fs::read_dir(e.path().join("fd")) else {
                continue;
            };
            for fd in fds.flatten() {
                if fs::read_link(fd.path()).ok().as_deref() != Some(real.as_path()) {
                    continue;
                }
                let info = fs::read_to_string(e.path().join("fdinfo").join(fd.file_name()))
                    .unwrap_or_default();
                let flags = info
                    .lines()
                    .find_map(|l| l.strip_prefix("flags:"))
                    .and_then(|f| u32::from_str_radix(f.trim(), 8).ok())
                    .unwrap_or(0);
                if flags & 3 != 0 {
                    return true;
                }
            }
        }
        return false;
    }
    let Ok(o) = Command::new("lsof")
        .args(["-F", "a", "--"])
        .arg(&real)
        .output()
    else {
        // Unreadable: count it as written, so the loop stays.
        return true;
    };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .any(|l| l == "aw" || l == "au")
}

/// The words of a command line with their quotes and trailing `;` taken off.
fn words(args: &str) -> Vec<String> {
    args.split_whitespace()
        .map(|w| {
            w.trim_matches(|c| c == '\'' || c == '"')
                .trim_end_matches(';')
                .trim_matches(|c| c == '\'' || c == '"')
                .to_string()
        })
        .collect()
}

/// Whether a command line waits in a shell loop that sleeps.
pub fn is_wait_loop(args: &str) -> bool {
    let w = words(args);
    w.iter().any(|x| x == "until" || x == "while") && w.iter().any(|x| x == "sleep")
}

/// The files a wait loop waits to appear or to fill: `until [ -s F ]` or `while [ ! -s F ]` (also
/// `-f`, `-e`, `[[` and `test`), resolved against `cwd`. A loop that waits for a file to go away, and
/// a name with a variable or a pattern in it, are not read.
pub fn awaited_files(args: &str, cwd: &Path) -> Vec<PathBuf> {
    let w = words(args);
    let mut out = Vec::new();
    for i in 1..w.len().saturating_sub(1) {
        if !matches!(w[i].as_str(), "-s" | "-f" | "-e") {
            continue;
        }
        let negated = w[i - 1] == "!" && i >= 2;
        let before = if negated { &w[i - 2] } else { &w[i - 1] };
        if !matches!(before.as_str(), "[" | "[[" | "test") {
            continue;
        }
        let keyword = w[..i]
            .iter()
            .rev()
            .find(|x| *x == "until" || *x == "while")
            .map(|x| x.as_str());
        let waits_to_appear = matches!(
            (keyword, negated),
            (Some("until"), false) | (Some("while"), true)
        );
        if !waits_to_appear {
            continue;
        }
        let name = w[i + 1].trim_end_matches(']').trim_end_matches(';');
        if name.is_empty() || name.contains(['$', '*', '?', '`', '(', ')']) {
            continue;
        }
        let path = if name.starts_with('/') {
            PathBuf::from(name)
        } else {
            cwd.join(name)
        };
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// The text of a Bash call that Claude Code wraps in `eval '...'`, or the command line, shortened.
fn shown(args: &str) -> String {
    let body = match args.split_once("eval '") {
        Some((_, rest)) => rest.split("' < /dev/null").next().unwrap_or(rest),
        None => args,
    };
    let body = body.trim();
    if body.chars().count() > 160 {
        format!("{}...", body.chars().take(160).collect::<String>())
    } else {
        body.to_string()
    }
}

/// `K-3-review` and `K-3-wave-2` belong to `K-3`; another folder name is its own ID.
fn copy_id(name: &str) -> String {
    if let Some(r) = name.strip_prefix("K-") {
        let digits = r.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            return format!("K-{}", &r[..digits]);
        }
    }
    name.to_string()
}

/// Whether a token of `id` (a key `<id>:<role>`) is live.
fn token_live(tokens: &Value, id: &str) -> bool {
    let pre = format!("{id}:");
    tokens
        .as_object()
        .map(|o| o.keys().any(|k| k.starts_with(&pre)))
        .unwrap_or(false)
}

/// The leftovers in the tree under `root`, seen from the process `me` (whose own call is never one).
pub fn find(p: &Project, procs: &[Proc], root: i32, me: i32, min_age: u64) -> Vec<Leftover> {
    let by_pid: HashMap<i32, &Proc> = procs.iter().map(|x| (x.pid, x)).collect();
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for x in procs {
        children.entry(x.ppid).or_default().push(x.pid);
    }
    let mine = ancestors(&by_pid, me);
    let my_groups: HashSet<i32> = mine
        .iter()
        .filter(|pid| **pid != root)
        .filter_map(|pid| by_pid.get(pid).map(|x| x.pgid))
        .collect();
    // Each child of the root with its descendants, children first.
    let mut jobs: Vec<(i32, Vec<i32>)> = Vec::new();
    for c in children.get(&root).cloned().unwrap_or_default() {
        let mut members = Vec::new();
        let mut stack = vec![c];
        while let Some(x) = stack.pop() {
            if members.contains(&x) {
                continue;
            }
            members.push(x);
            stack.extend(children.get(&x).cloned().unwrap_or_default());
        }
        members.reverse();
        jobs.push((c, members));
    }
    jobs.retain(|(c, members)| {
        by_pid.get(c).map(|x| x.age >= min_age).unwrap_or(false)
            && members.iter().all(|m| {
                let Some(x) = by_pid.get(m) else { return true };
                !mine.contains(m) && !my_groups.contains(&x.pgid) && program(&x.args) != "bf"
            })
    });
    if jobs.is_empty() {
        return Vec::new();
    }
    let mut asked: Vec<i32> = jobs.iter().flat_map(|(_, m)| m.clone()).collect();
    asked.push(root);
    let dirs = cwds(&asked);
    let real = |d: &Path| fs::canonicalize(d).unwrap_or_else(|_| d.to_path_buf());
    let workspace = real(&p.root);
    let work_root = real(&p.work_root());
    let work = real(&p.work_dir());
    // A session started inside a working copy owns it: its jobs there are not judged by the token.
    // A copy a worktree session made is read by its place in the main checkout.
    let in_main = |d: &Path| crate::store::layout::as_in_main(d);
    let root_in_copy = dirs.get(&root).map(|d| in_main(d).starts_with(&work_root)) != Some(false);
    let tokens = super::tokens::read_tokens(p);
    let by_token = p.policy.roles.tokens && !root_in_copy;
    let mut out = Vec::new();
    for (c, members) in jobs {
        let leader = by_pid[&c];
        let mut why = None;
        // A job in a working copy whose agent has reported.
        if by_token {
            let ids: Vec<String> = members
                .iter()
                .filter_map(|m| dirs.get(m))
                .filter_map(|d| {
                    let m = in_main(d);
                    m.strip_prefix(&work)
                        .ok()
                        .and_then(|r| r.components().next())
                        .map(|x| copy_id(&x.as_os_str().to_string_lossy()))
                })
                .collect();
            if !ids.is_empty() && ids.iter().all(|id| !token_live(&tokens, id)) {
                why = Some(t("leftovers.why.finished", &[("id", &ids[0])]));
            }
        }
        // A wait loop inside the workspace whose awaited file has no writer.
        if why.is_none() {
            for m in &members {
                let (Some(x), Some(d)) = (by_pid.get(m), dirs.get(m)) else {
                    continue;
                };
                if !d.starts_with(&workspace) || !is_wait_loop(&x.args) {
                    continue;
                }
                let files = awaited_files(&x.args, d);
                if !files.is_empty() && files.iter().all(|f| abandoned(f)) {
                    why = Some(t(
                        "leftovers.why.no_writer",
                        &[("file", &files[0].to_string_lossy())],
                    ));
                    break;
                }
            }
        }
        if let Some(why) = why {
            out.push(Leftover {
                pid: c,
                pids: members,
                command: shown(&leader.args),
                age: leader.age,
                why,
                ended: false,
            });
        }
    }
    out
}

/// Whether `pid` exists and is not a zombie, by the kernel's own answer.
#[cfg(target_os = "macos")]
fn mac_alive(pid: i32) -> bool {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let r = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        )
    };
    // SZOMB is 5.
    r >= size && info.pbi_status != 5
}

/// Which of `pids` still run. A zombie (ended, not yet collected by its parent) does not run.
fn running(pids: &[i32]) -> HashSet<i32> {
    running_with("ps", pids)
}

/// `running` with the name of the listing program given, so a test can name one that is not there.
fn running_with(ps: &str, pids: &[i32]) -> HashSet<i32> {
    let list = pids
        .iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let asked = Command::new(ps)
        .args(["-o", "pid=,stat=", "-p", &list])
        .env("LC_ALL", "C")
        .output();
    let o = match asked {
        Ok(o) if !o.stdout.is_empty() || o.status.code() == Some(1) => o,
        _ => {
            // Why this fallback exists: `ps` may not run inside the engine's sandbox, and an empty answer
            // would read as "nothing runs"; on macOS the kernel is asked directly.
            #[cfg(target_os = "macos")]
            return pids.iter().copied().filter(|p| mac_alive(*p)).collect();
            #[cfg(not(target_os = "macos"))]
            return pids.iter().copied().collect();
        }
    };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let pid = it.next()?.parse::<i32>().ok()?;
            let stat = it.next().unwrap_or("");
            (!stat.starts_with('Z')).then_some(pid)
        })
        .collect()
}

/// End each job: TERM to every process, children first, then KILL to what still runs a second later.
pub fn end(list: &mut [Leftover]) {
    let all: Vec<i32> = list.iter().flat_map(|l| l.pids.clone()).collect();
    if all.is_empty() {
        return;
    }
    let send = |pid: i32, sig: i32| {
        // SAFETY: a signal to one process number found in this session's own tree.
        unsafe { libc::kill(pid, sig) };
    };
    for pid in &all {
        send(*pid, libc::SIGTERM);
    }
    let mut left = running(&all);
    for _ in 0..10 {
        if left.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        left = running(&all);
    }
    if !left.is_empty() {
        for pid in &left {
            send(*pid, libc::SIGKILL);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        left = running(&all);
    }
    for l in list.iter_mut() {
        l.ended = l.pids.iter().all(|x| !left.contains(x));
    }
}

/// The session's root process: the nearest `claude` above this one. A test build may name it.
fn root_of(procs: &[Proc], me: i32) -> Option<i32> {
    #[cfg(feature = "test_seam")]
    if let Some(v) = std::env::var("BF_TEST_SESSION_PID")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return Some(v);
    }
    session_root(procs, me)
}

/// The youngest a job may be; a test build may lower it.
fn min_age() -> u64 {
    #[cfg(feature = "test_seam")]
    if let Some(v) = std::env::var("BF_TEST_LEFTOVER_AGE")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return v;
    }
    MIN_AGE_SECS
}

/// Find and end the leftovers of the calling session. Gives what it found, with whether each ended.
pub fn sweep(p: &Project) -> Vec<Leftover> {
    let procs = snapshot();
    let me = std::process::id() as i32;
    let Some(root) = root_of(&procs, me) else {
        return Vec::new();
    };
    let mut found = find(p, &procs, root, me, min_age());
    end(&mut found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etime_reads_every_form() {
        assert_eq!(parse_etime("05:07"), Some(307));
        assert_eq!(parse_etime("01:00:00"), Some(3600));
        assert_eq!(parse_etime("2-00:00:01"), Some(172_801));
        assert_eq!(parse_etime("x"), None);
    }

    #[test]
    fn the_awaited_file_of_a_claude_bash_loop_is_read() {
        let args = "/bin/zsh -c source s.sh && eval 'until [ -s /t/a.output ]; do sleep 5; done; cat /t/a.output' < /dev/null && pwd -P >| /tmp/x";
        assert!(is_wait_loop(args));
        assert_eq!(
            awaited_files(args, Path::new("/w")),
            vec![PathBuf::from("/t/a.output")]
        );
        assert_eq!(
            shown(args),
            "until [ -s /t/a.output ]; do sleep 5; done; cat /t/a.output"
        );
    }

    #[test]
    fn a_relative_or_negated_test_is_read_and_a_variable_is_not() {
        let args = "sh -c while [ ! -f out/done ]; do sleep 1; done";
        assert_eq!(
            awaited_files(args, Path::new("/w")),
            vec![PathBuf::from("/w/out/done")]
        );
        assert!(awaited_files("until [ -s \"$F\" ]; do sleep 1; done", Path::new("/w")).is_empty());
        assert!(awaited_files("rm -f x; until true; do sleep 1; done", Path::new("/w")).is_empty());
        assert!(awaited_files("while [ -e lock ]; do sleep 1; done", Path::new("/w")).is_empty());
        assert!(awaited_files("until [ ! -e lock ]; do sleep 1; done", Path::new("/w")).is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_kernel_reads_this_process_and_a_child() {
        let me = std::process::id() as i32;
        let here = std::env::current_dir().unwrap();
        assert_eq!(
            mac_cwd(me).map(|p| p.canonicalize().unwrap()),
            Some(here.canonicalize().unwrap())
        );
        assert!(mac_alive(me));
        let exe = std::env::current_exe().unwrap();
        let args = mac_args(me).expect("own args");
        assert_eq!(
            args.split_whitespace()
                .next()
                .map(|a| program(a).to_string()),
            exe.file_name().map(|n| n.to_string_lossy().to_string())
        );

        let tmp = std::env::temp_dir().canonicalize().unwrap();
        let mut child = Command::new("sleep")
            .arg("30")
            .current_dir(&tmp)
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        assert!(mac_alive(pid));
        assert_eq!(mac_cwd(pid).map(|p| p.canonicalize().unwrap()), Some(tmp));
        let args = mac_args(pid).expect("child args");
        assert!(args.ends_with("sleep 30"), "{args}");
        let snap = mac_snapshot();
        let mine = snap.iter().find(|p| p.pid == pid).expect("child listed");
        assert_eq!(mine.ppid, me);
        assert!(mine.args.ends_with("sleep 30"));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!mac_alive(pid));
        assert!(mac_cwd(pid).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_missing_ps_falls_back_to_the_kernel() {
        let me = std::process::id() as i32;
        let snap = snapshot_with("/nonexistent/ps-for-test");
        assert!(snap.iter().any(|p| p.pid == me));
        let live = running_with("/nonexistent/ps-for-test", &[me]);
        assert!(live.contains(&me));
        let map = cwds(&[me]);
        assert!(map.contains_key(&me));
    }

    #[test]
    fn a_copy_folder_names_its_unit_or_checkpoint() {
        assert_eq!(copy_id("U-12"), "U-12");
        assert_eq!(copy_id("K-3-review"), "K-3");
        assert_eq!(copy_id("K-3-wave-2"), "K-3");
    }
}

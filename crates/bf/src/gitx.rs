//! Git access. Reads and writes both use the `git` command; it is never called
//! from `bf guard`. The engine runs the `git` program; it does not use a Rust git library.

use crate::refusal::{err, R};
use crate::store::git_dir_of;
use crate::strings;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Out {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

/// What git runs with, from the policy (captured at `bf init`): the program, the PATH to give it, and
/// what its sandbox profile is built from.
#[derive(Clone, Default)]
struct GitCfg {
    git: String,
    path: String,
    /// The policy asks for the sandbox.
    sandbox: bool,
    /// The state folder with symlinks resolved.
    state_dir: String,
    /// The project root.
    root: String,
}

static GIT_CFG: std::sync::Mutex<Option<GitCfg>> = std::sync::Mutex::new(None);

/// The git program, the PATH to give it, and what the sandbox profile is built from: whether the
/// policy asks for the sandbox, the resolved state folder and the root. Whether the sandbox works is
/// asked only at the first git call that runs, never here.
pub fn configure(git: &str, path: &str, sandbox: bool, state_dir: &str, root: &str) {
    *GIT_CFG.lock().unwrap() = Some(GitCfg {
        git: git.to_string(),
        path: path.to_string(),
        sandbox,
        state_dir: state_dir.to_string(),
        root: root.to_string(),
    });
}

/// The profile a git call runs under, if any. Asks `sandbox::available()` (once per process) only
/// when the policy asks for the sandbox.
fn profile_of(cfg: &GitCfg) -> Option<String> {
    if cfg.sandbox && crate::sandbox::available() {
        Some(crate::sandbox::git_profile(&cfg.state_dir, &cfg.root))
    } else {
        None
    }
}

pub fn run(dir: &Path, args: &[&str], envs: &[(&str, &str)]) -> R<Out> {
    run_with(dir, args, envs, false)
}

/// A git call that may reach the network. Only the update of a main branch from its remote uses it: the
/// first step of `bf checkpoint sync` and `bf repo sync`.
pub fn run_net(dir: &Path, args: &[&str], envs: &[(&str, &str)]) -> R<Out> {
    run_with(dir, args, envs, true)
}

/// How a git call of the sync of the factory's own files differs from any other.
#[derive(Clone, Copy, Debug, Default)]
pub struct How {
    /// The call reaches the remote: the network is open, and git reads the person's own configuration and
    /// sign-in, as for a push by hand.
    pub remote: bool,
    /// The call may write the files under `factory/`.
    pub writes_factory: bool,
    /// The output is taken as it is, with the blank space at its ends.
    pub whole: bool,
}

/// A git call of the sync. A pinned git program that is not on this machine (a clone of the project on
/// another one) gives way to the `git` on the path.
pub fn run_how(dir: &Path, args: &[&str], how: How) -> R<Out> {
    run_git(dir, args, &[], Call::Sync(how))
}

/// The same with an index of the caller's own, so that the one of the repository is not touched.
pub fn run_at_index(dir: &Path, index: &Path, args: &[&str]) -> R<Out> {
    let index = index.to_string_lossy();
    let envs = [("GIT_INDEX_FILE", &*index)];
    run_git(dir, args, &envs, Call::Sync(How::default()))
}

/// A commit of this tree with no parent, which is the same on every machine: it names no person and no time of a machine.
pub fn commit_of_no_time(dir: &Path, tree: &str, message: &str) -> R<Out> {
    let (who, at) = ("bf", "946684800 +0000");
    let envs = [
        ("GIT_AUTHOR_NAME", who),
        ("GIT_AUTHOR_EMAIL", who),
        ("GIT_AUTHOR_DATE", at),
        ("GIT_COMMITTER_NAME", who),
        ("GIT_COMMITTER_EMAIL", who),
        ("GIT_COMMITTER_DATE", at),
    ];
    let args = ["commit-tree", tree, "-m", message];
    run_git(dir, &args, &envs, Call::Sync(How::default()))
}

// ---- answers kept while one piece of work reads the history ----

type Question = (std::path::PathBuf, Vec<String>, bool);

thread_local! {
    /// How many hold [`remember`], and what was answered since the last change.
    static KEPT: std::cell::RefCell<(usize, std::collections::HashMap<Question, Out>)> =
        Default::default();
}

/// While it lives, a question to git that was asked before is answered from memory. The making of the state folder
/// asks the same things of the same history again for each log and each message, and every question is a process.
/// Any other git call, and a lock that had to be waited for, forget the answers.
pub struct Remember(());

pub fn remember() -> Remember {
    KEPT.with(|k| k.borrow_mut().0 += 1);
    Remember(())
}

impl Drop for Remember {
    fn drop(&mut self) {
        KEPT.with(|k| {
            let mut k = k.borrow_mut();
            k.0 -= 1;
            if k.0 == 0 {
                k.1.clear();
            }
        });
    }
}

/// Somebody was waited for, and they or the person may have changed anything meanwhile: nothing that was answered counts.
pub fn forget_after_a_wait() {
    forget();
    SETTLED.with(|s| s.borrow_mut().clear());
}

/// Another process may have changed the repository: what was answered is asked again.
pub fn forget() {
    KEPT.with(|k| k.borrow_mut().1.clear());
}

fn answered(q: &Question) -> Option<Out> {
    KEPT.with(|k| k.borrow().1.get(q).cloned())
}

fn answer(q: Question, out: &Out) {
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        if k.0 > 0 {
            k.1.insert(q, out.clone());
        }
    });
}

// ---- answers that nothing changes while one piece of work runs ----

/// How much of the answers of [`settled`] is held at most, in bytes. What does not fit is asked again.
const SETTLED_BYTES: usize = 32 << 20;

#[derive(Default)]
struct Settled {
    holders: usize,
    /// How many of them hold the person's ignore setting too.
    of_the_setting: usize,
    bytes: usize,
    answers: std::collections::HashMap<(std::path::PathBuf, Vec<String>), Out>,
}

impl Settled {
    fn clear(&mut self) {
        self.answers.clear();
        self.bytes = 0;
    }
}

thread_local! {
    static SETTLED: std::cell::RefCell<Settled> = Default::default();
}

/// While it lives, the few questions of [`is_settled`] are asked once. Unlike [`Remember`] it keeps their answers through
/// a commit and a fetch, and it never keeps what a branch or a file of the working tree says. A wait for a lock forgets
/// them all.
pub struct Settle {
    has_setting: bool,
}

pub fn settled() -> Settle {
    hold(false)
}

/// The same with the person's own ignore setting, which they can change at any time. Hold it only while one look is taken,
/// and never over a lock, a fetch or a push: what the person ignores by then must not be sent.
pub fn settled_for_one_look() -> Settle {
    hold(true)
}

fn hold(has_setting: bool) -> Settle {
    SETTLED.with(|s| {
        let mut s = s.borrow_mut();
        s.holders += 1;
        s.of_the_setting += usize::from(has_setting);
    });
    Settle { has_setting }
}

impl Drop for Settle {
    fn drop(&mut self) {
        SETTLED.with(|s| {
            let mut s = s.borrow_mut();
            s.holders -= 1;
            s.of_the_setting -= usize::from(self.has_setting);
            if s.holders == 0 {
                s.clear();
            } else if s.of_the_setting == 0 {
                s.answers.retain(|(_, args), _| *args != IGNORE_FILE);
            }
        });
    }
}

/// The question for the person's own ignore file.
pub const IGNORE_FILE: [&str; 4] = ["config", "--path", "--get", "core.excludesFile"];

/// The questions whose answers may be held: the top of the repository, what is named by the whole id of a commit or a blob,
/// and the person's own ignore file, which only [`settled_for_one_look`] holds.
fn is_settled(args: &[&str]) -> bool {
    let is_id = |x: &str| {
        matches!(x.len(), 40 | 64) && x.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    };
    match args {
        ["rev-parse", "--show-toplevel"] => true,
        ["rev-parse", "--verify", "--quiet", name] => {
            name.strip_suffix("^{commit}").is_some_and(is_id)
        }
        ["cat-file", "blob", name] => is_id(name.split_once(':').map_or(name, |(id, _)| id)),
        _ => *args == IGNORE_FILE,
    }
}

/// Whether an answer may be kept: a "no" can turn into a "yes" when a fetch brings the object. That the person names no
/// ignore file is an answer without a word.
fn is_final(args: &[&str], out: &Out) -> bool {
    out.ok || (*args == IGNORE_FILE && out.stderr.is_empty())
}

fn settled_answer(q: &(std::path::PathBuf, Vec<String>)) -> Option<Out> {
    SETTLED.with(|s| s.borrow().answers.get(q).cloned())
}

fn settle(q: (std::path::PathBuf, Vec<String>), out: &Out) {
    SETTLED.with(|s| {
        let mut s = s.borrow_mut();
        let bytes = s.bytes + out.stdout.len();
        let is_held = match q.1 == IGNORE_FILE {
            true => s.of_the_setting > 0,
            false => s.holders > 0,
        };
        if is_held && bytes <= SETTLED_BYTES {
            s.bytes = bytes;
            s.answers.insert(q, out.clone());
        }
    });
}

/// Whether a call only reads refs, objects or settings. A call that reads the files of the working tree is not one.
fn is_a_read(args: &[&str]) -> bool {
    let mut words = args.iter().copied();
    let command = loop {
        match words.next() {
            Some("-c") => {
                words.next();
            }
            Some(w) if w.starts_with('-') => {}
            w => break w.unwrap_or_default(),
        }
    };
    match command {
        "rev-parse" | "rev-list" | "log" | "cat-file" | "ls-tree" | "show-ref" | "for-each-ref"
        | "merge-base" => true,
        "config" => args.contains(&"--get"),
        "symbolic-ref" => args.contains(&"--quiet"),
        _ => false,
    }
}

/// Who calls git: any part of the engine, with the network closed or open, or the sync.
#[derive(Clone, Copy)]
enum Call {
    Engine { net: bool },
    Sync(How),
}

/// When the calls that reach a remote have to be over, for a hook with a limit of its own.
static REMOTE_END: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

/// Whether git may ask the remote for old contents that a partial clone lacks.
static MAY_FETCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// While it lives, every git call may do that. Only the exchange of a sync holds one: it reaches the remote anyway,
/// and what it fetched comes without its contents in such a clone.
pub struct MayFetch(bool);

pub fn may_fetch() -> MayFetch {
    MayFetch(MAY_FETCH.swap(true, std::sync::atomic::Ordering::Relaxed))
}

impl Drop for MayFetch {
    fn drop(&mut self) {
        MAY_FETCH.store(self.0, std::sync::atomic::Ordering::Relaxed);
    }
}

/// While it lives, a git call that reaches a remote is ended at the time it was made with.
pub struct RemoteEnd(Option<Instant>);

pub fn end_remote_calls_at(end: Instant) -> RemoteEnd {
    let mut held = REMOTE_END.lock().unwrap_or_else(|e| e.into_inner());
    RemoteEnd(held.replace(end))
}

impl Drop for RemoteEnd {
    fn drop(&mut self) {
        *REMOTE_END.lock().unwrap_or_else(|e| e.into_inner()) = self.0;
    }
}

fn remote_end() -> Option<Instant> {
    *REMOTE_END.lock().unwrap_or_else(|e| e.into_inner())
}

/// Refuse to start on files when a hook has less than `ms` left.
pub fn time_for(ms: u64) -> R<()> {
    let needed = Duration::from_millis(ms);
    match remote_end() {
        Some(end) if end.saturating_duration_since(Instant::now()) < needed => {
            Err(crate::refusal::from_key("join.refuse.late", &[]))
        }
        _ => Ok(()),
    }
}

/// Run a command that has to be over at `end`; it is killed then, and its answer says why.
fn output_until(mut c: Command, end: Instant) -> std::io::Result<std::process::Output> {
    use std::io::Read;
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let (mut o, mut e) = (child.stdout.take(), child.stderr.take());
    // What git started may hold the pipes open longer than git lives, so nothing waits for these for ever.
    let err_tx = tx.clone();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = o.as_mut().map(|o| o.read_to_end(&mut all));
        let _ = tx.send((true, all));
    });
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = e.as_mut().map(|e| e.read_to_end(&mut all));
        let _ = err_tx.send((false, all));
    });
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let Some(status) = status else {
        return Err(std::io::Error::other(strings::t("join.turn.late", &[])));
    };
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    for _ in 0..2 {
        if let Ok((out, all)) = rx.recv_timeout(Duration::from_secs(2)) {
            *(if out { &mut stdout } else { &mut stderr }) = all;
        }
    }
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

/// The variables that would point git at another repository or index than the one the call names.
const REPO_VARS: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
];

fn run_with(dir: &Path, args: &[&str], envs: &[(&str, &str)], net: bool) -> R<Out> {
    run_git(dir, args, envs, Call::Engine { net })
}

/// Run a git call that only reads, give it `input`, and hand what it prints to `read` while it prints it, so that a
/// long answer is held nowhere whole. `read` may stop early. How git ended is not looked at.
pub fn stream(
    dir: &Path,
    args: &[&str],
    input: String,
    read: impl FnOnce(&mut dyn std::io::BufRead) -> std::io::Result<()>,
) -> R<()> {
    use std::io::Write;
    let mut c = git_command(dir, args, &[], Call::Sync(How::default()));
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = c.spawn()?;
    let given = child.stdin.take().map(|mut to| {
        std::thread::spawn(move || {
            let _ = to.write_all(input.as_bytes());
        })
    });
    let done = match child.stdout.take() {
        Some(out) => read(&mut std::io::BufReader::with_capacity(1 << 16, out)),
        None => Ok(()),
    };
    // One that was not read to its end is not waited for.
    let _ = child.kill();
    let _ = child.wait();
    if let Some(given) = given {
        let _ = given.join();
    }
    Ok(done?)
}

fn run_git(dir: &Path, args: &[&str], envs: &[(&str, &str)], call: Call) -> R<Out> {
    let plain = matches!(call, Call::Sync(how) if !how.remote && !how.writes_factory);
    let whole = matches!(call, Call::Sync(How { whole: true, .. }));
    // A question that only the history, the refs or the settings of the repository answer.
    let asked = (plain && envs.is_empty() && is_a_read(args)).then(|| {
        let args = args.iter().map(|a| a.to_string()).collect();
        (dir.to_path_buf(), args, whole)
    });
    if let Some(out) = asked.as_ref().and_then(answered) {
        return Ok(out);
    }
    if matches!(call, Call::Sync(how) if how.writes_factory) {
        // The settings can name a file of the working tree.
        SETTLED.with(|s| s.borrow_mut().clear());
    }
    let keeps = matches!(call, Call::Sync(_)) && envs.is_empty() && is_settled(args);
    let kept = keeps.then(|| {
        let args = args.iter().map(|a| a.to_string()).collect();
        (dir.to_path_buf(), args)
    });
    let out = match kept.as_ref().and_then(settled_answer) {
        Some(out) => {
            if !plain {
                // As the call itself would have done.
                forget();
            }
            out
        }
        None => {
            // Kept as it is, with the blank space at its ends, for both ways to ask.
            let out = start_git(dir, args, envs, if keeps { with_ends(call) } else { call })?;
            if let Some(kept) = kept.filter(|_| is_final(args, &out)) {
                settle(kept, &out);
            }
            out
        }
    };
    let out = match keeps && !whole {
        true => Out {
            stdout: out.stdout.trim().to_string(),
            ..out
        },
        false => out,
    };
    if let Some(asked) = asked {
        answer(asked, &out);
    }
    Ok(out)
}

/// The same call with its output taken as it is.
fn with_ends(call: Call) -> Call {
    match call {
        Call::Sync(how) => Call::Sync(How { whole: true, ..how }),
        engine => engine,
    }
}

fn start_git(dir: &Path, args: &[&str], envs: &[(&str, &str)], call: Call) -> R<Out> {
    let remote = matches!(call, Call::Sync(how) if how.remote);
    let mut c = git_command(dir, args, envs, call);
    let done = match remote_end().filter(|_| remote) {
        Some(end) => output_until(c, end),
        None => c.output(),
    };
    let o = done.map_err(|e| {
        err(strings::t(
            "sweep_core.gitx.run_git.2",
            &[("e", &e.to_string())],
        ))
    })?;
    let stdout = String::from_utf8_lossy(&o.stdout);
    let whole = matches!(call, Call::Sync(How { whole: true, .. }));
    Ok(Out {
        ok: o.status.success(),
        stdout: if whole { &stdout } else { stdout.trim() }.to_string(),
        stderr: String::from_utf8_lossy(&o.stderr).trim().to_string(),
    })
}

/// The command of a git call, ready to run.
fn git_command(dir: &Path, args: &[&str], envs: &[(&str, &str)], call: Call) -> Command {
    // What git is asked to do may change what it answers.
    if !is_a_read(args) || matches!(call, Call::Sync(how) if how.remote) {
        forget();
    }
    let cfg = GIT_CFG.lock().unwrap().clone().unwrap_or_default();
    let remote = matches!(call, Call::Sync(how) if how.remote);
    let profile = match call {
        Call::Sync(how) if how.writes_factory => {
            profile_of(&cfg).map(|_| crate::sandbox::git_write_profile(&cfg.state_dir))
        }
        _ => profile_of(&cfg),
    };
    let profile = if matches!(call, Call::Engine { net: true }) || remote {
        profile.map(|p| crate::sandbox::allow_network(&p))
    } else {
        profile
    };
    let (prog, mut path) = (cfg.git, cfg.path);
    // What signs in to a remote is found on the caller's path, as for a push by hand.
    if remote && !path.is_empty() {
        if let Ok(own) = std::env::var("PATH") {
            path = format!("{path}:{own}");
        }
    }
    let gone = matches!(call, Call::Sync(_)) && prog.contains('/') && !Path::new(&prog).is_file();
    let program = if prog.is_empty() || gone {
        "git".to_string()
    } else {
        prog
    };
    // Under the sandbox the program is named in full: `sandbox-exec` does not search a path.
    let program = if profile.is_some() && !program.contains('/') {
        path.split(':')
            .map(|d| format!("{d}/{program}"))
            .find(|c| Path::new(c).is_file())
            .unwrap_or(program)
    } else {
        program
    };
    let mut c = match &profile {
        Some(pr) => crate::sandbox::command(pr, &program),
        None => Command::new(&program),
    };
    c.arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Black Factory",
            "-c",
            "user.email=bf@localhost",
            "-c",
            "commit.gpgsign=false",
        ])
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ])
        .args(args)
        .stdin(Stdio::null());
    // A clean environment for git: the caller's GIT_DIR, GIT_WORK_TREE, GIT_INDEX_FILE and the
    // like must not decide which repository is read; the user's and the system's git config do not apply.
    for (k, _) in std::env::vars_os().filter_map(|(k, v)| k.to_str().map(|k| (k.to_string(), v))) {
        let drop = if remote {
            REPO_VARS.contains(&k.as_str())
        } else {
            k.starts_with("GIT_")
        };
        if drop {
            c.env_remove(k);
        }
    }
    if !path.is_empty() {
        c.env("PATH", &path);
    }
    c.env("GIT_TERMINAL_PROMPT", "0");
    if !remote {
        c.env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
    }
    let may_fetch = MAY_FETCH.load(std::sync::atomic::Ordering::Relaxed);
    if !remote && !may_fetch && !matches!(call, Call::Engine { net: true }) {
        // A clone that lacks old contents would fetch them on the way.
        c.env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "");
    }
    for (k, v) in envs {
        c.env(k, v);
    }
    crate::key::hide(&mut c);
    c
}

pub fn must(dir: &Path, args: &[&str]) -> R<String> {
    let o = run(dir, args, &[])?;
    if o.ok {
        Ok(o.stdout)
    } else {
        Err(err(strings::t(
            "sweep_core.gitx.must.1",
            &[
                ("v1", &args.join(" ").to_string()),
                ("stderr", &o.stderr.to_string()),
            ],
        )))
    }
}

/// The local branches of a repository with their commits, and its tags with their ids, from one call.
#[derive(Default, Clone, Debug)]
pub struct Heads {
    pub branches: std::collections::HashMap<String, String>,
    pub tags: std::collections::HashMap<String, String>,
}

impl Heads {
    /// What `rev-parse <name>` gives for a branch: a tag of the same name is taken first.
    pub fn tip(&self, branch: &str) -> Option<String> {
        self.tags
            .get(branch)
            .or_else(|| self.branches.get(branch))
            .cloned()
    }
}

/// Every local branch and tag of the repository, from one git call. Empty when git cannot read it.
pub fn heads(dir: &Path) -> Heads {
    let mut h = Heads::default();
    let Ok(o) = must(
        dir,
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/heads/",
            "refs/tags/",
        ],
    ) else {
        return h;
    };
    for l in o.lines() {
        let Some((sha, r)) = l.split_once(' ') else {
            continue;
        };
        if let Some(b) = r.strip_prefix("refs/heads/") {
            h.branches.insert(b.to_string(), sha.to_string());
        } else if let Some(t) = r.strip_prefix("refs/tags/") {
            h.tags.insert(t.to_string(), sha.to_string());
        }
    }
    h
}

pub fn branch_exists(dir: &Path, name: &str) -> bool {
    run(
        dir,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{name}"),
        ],
        &[],
    )
    .map(|o| o.ok)
    .unwrap_or(false)
}

/// The remote a repository's main branch comes from: `origin`, or the only remote there is.
pub fn remote_of(dir: &Path) -> Option<String> {
    let list = must(dir, &["remote"]).unwrap_or_default();
    let names: Vec<&str> = list
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    if names.contains(&"origin") {
        Some("origin".to_string())
    } else if names.len() == 1 {
        Some(names[0].to_string())
    } else {
        None
    }
}

pub fn is_ancestor(dir: &Path, a: &str, b: &str) -> bool {
    run(dir, &["merge-base", "--is-ancestor", a, b], &[])
        .map(|o| o.ok)
        .unwrap_or(false)
}

pub fn current_branch(dir: &Path) -> Option<String> {
    run(dir, &["symbolic-ref", "--short", "-q", "HEAD"], &[])
        .ok()
        .filter(|o| o.ok)
        .map(|o| o.stdout)
}

pub fn is_repo(dir: &Path) -> bool {
    run(dir, &["rev-parse", "--git-dir"], &[])
        .map(|o| o.ok)
        .unwrap_or(false)
}

/// The files an operating system writes by itself into a folder it shows, by name, at any
/// depth: the file manager's `.DS_Store`, the AppleDouble files (names beginning `._`) and
/// `Thumbs.db`. The one list; they are never content, never an uncommitted change, never landed.
pub const OS_JUNK_GLOBS: [&str; 3] = ["**/.DS_Store", "**/._*", "**/Thumbs.db"];

/// Git pathspecs that leave the junk out. They need no file in the repository and no setting.
pub fn junk_excludes() -> Vec<String> {
    OS_JUNK_GLOBS
        .iter()
        .map(|g| format!(":(exclude,glob){g}"))
        .collect()
}

/// `args`, then `--`, then the given leading pathspecs, then the junk exclusions.
fn with_junk(args: &[&str], lead: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    v.push("--".to_string());
    v.extend(lead.iter().map(|s| s.to_string()));
    v.extend(junk_excludes());
    v
}

fn run_owned(dir: &Path, args: &[String], envs: &[(&str, &str)]) -> R<Out> {
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    run(dir, &a, envs)
}

/// The hash of a working copy, or, for a folder that holds one working copy per repository (a
/// checkpoint over several repositories), a hash of their hashes by repository name.
pub fn workdir_hash(dir: &Path, exclude_factory: bool) -> R<String> {
    if dir.join(".git").exists() {
        return content_hash_with(dir, exclude_factory);
    }
    let mut names: Vec<String> = fs::read_dir(dir)?
        .flatten()
        .filter(|e| e.path().join(".git").exists())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    if names.is_empty() {
        return Err(err(strings::t(
            "sweep_core.gitx.workdir_hash_fresh.1",
            &[("display", &dir.display().to_string())],
        )));
    }
    let mut text = String::new();
    for n in names {
        text.push_str(&format!(
            "{n} {}\n",
            content_hash_with(&dir.join(&n), exclude_factory)?
        ));
    }
    Ok(crate::util::sha256_hex(text.as_bytes()))
}

#[cfg(feature = "test_seam")]
use std::time::SystemTime;

/// Whether git's ignore rules cover `path`, whatever the index holds.
fn ignores(top: &Path, path: &str) -> bool {
    run(top, &["check-ignore", "-q", "--no-index", path], &[]).is_ok_and(|o| o.ok)
}

fn content_hash_with(top: &Path, exclude_factory: bool) -> R<String> {
    crate::loadstats::bump(crate::loadstats::Kind::ContentHashes, 1);
    crate::loadstats::bump(crate::loadstats::Kind::GitCalls, 3);
    let gitdir = git_dir_of(top).ok_or_else(|| {
        err(strings::t(
            "sweep_core.gitx.content_hash_with.1",
            &[("display", &top.display().to_string())],
        ))
    })?;
    let tmp = gitdir.join(format!("bf-index-{}", std::process::id()));
    let real = gitdir.join("index");
    if real.is_file() {
        fs::copy(&real, &tmp)?;
        // Test seam: make the copy look newer, as a copy that does not keep times does.
        #[cfg(feature = "test_seam")]
        if std::env::var_os("BF_TEST_INDEX_COPY_FORWARD").is_some() {
            fs::OpenOptions::new()
                .write(true)
                .open(&tmp)?
                .set_modified(SystemTime::now() + std::time::Duration::from_secs(60))?;
        }
        // Git finds racy files by comparing their times with the index file's own modified time.
        // Not every platform keeps that time on copy, so set it from the real index.
        let modified = fs::metadata(&real)?.modified()?;
        fs::OpenOptions::new()
            .write(true)
            .open(&tmp)?
            .set_modified(modified)?;
    } else {
        let _ = fs::remove_file(&tmp);
    }
    let tmp_s = tmp.to_string_lossy().to_string();
    let envs = [("GIT_INDEX_FILE", tmp_s.as_str())];
    let result = (|| -> R<String> {
        let lead: &[&str] = if exclude_factory {
            &[".", ":(exclude)factory"]
        } else {
            &["."]
        };
        let mut o = run_owned(top, &with_junk(&["add", "-A"], lead), &envs)?;
        // Git refuses a pathspec that names an ignored path, the exclusion of `factory` too. A project
        // that ignores the folder needs no exclusion: what is ignored is not added, and what is tracked
        // there is taken out below.
        if !o.ok && exclude_factory && ignores(top, "factory") {
            o = run_owned(top, &with_junk(&["add", "-A"], &["."]), &envs)?;
        }
        if !o.ok {
            return Err(err(strings::t(
                "sweep_core.gitx.content_hash_with.2",
                &[("stderr", &o.stderr.to_string())],
            )));
        }
        // Tracked junk stays in the copied index: take it out of the temporary index.
        let mut rm = vec![
            "rm".to_string(),
            "-r".into(),
            // What is staged there may differ from both the disk and HEAD, and git would keep it.
            "-f".into(),
            "--cached".into(),
            "-q".into(),
            "--ignore-unmatch".into(),
            "--".into(),
        ];
        rm.extend(OS_JUNK_GLOBS.iter().map(|g| format!(":(glob){g}")));
        if exclude_factory {
            rm.push("factory".into());
            rm.push(".bf".into());
        }
        let o = run_owned(top, &rm, &envs)?;
        if !o.ok {
            return Err(err(strings::t(
                "sweep_core.gitx.content_hash_with.3",
                &[("stderr", &o.stderr.to_string())],
            )));
        }
        let o = run(top, &["write-tree"], &envs)?;
        if !o.ok {
            return Err(err(strings::t(
                "sweep_core.gitx.content_hash_with.4",
                &[("stderr", &o.stderr.to_string())],
            )));
        }
        Ok(o.stdout)
    })();
    let _ = fs::remove_file(&tmp);
    result
}

pub fn has_uncommitted(dir: &Path) -> bool {
    run_owned(dir, &with_junk(&["status", "--porcelain"], &["."]), &[])
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false)
}

#[cfg(test)]
mod remembered {
    use super::*;

    #[test]
    fn a_question_is_asked_once_until_something_may_have_changed() {
        let dir = tempfile::tempdir().unwrap();
        // git run by the test itself, which the engine does not see.
        let by_hand = |args: &[&str]| {
            let o = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
                .args(args)
                .current_dir(dir.path())
                .output()
                .unwrap();
            assert!(o.status.success(), "{args:?}");
        };
        let commit = || by_hand(&["commit", "-q", "--allow-empty", "-m", "x"]);
        let ask = || {
            run_how(dir.path(), &["rev-parse", "HEAD"], How::default())
                .unwrap()
                .stdout
        };
        by_hand(&["init", "-q"]);
        commit();
        let kept = remember();
        let first = ask();
        commit();
        assert_eq!(ask(), first, "answered from memory");
        // A call that is no question forgets the answers.
        run_how(dir.path(), &["status"], How::default()).unwrap();
        let second = ask();
        assert_ne!(second, first);
        commit();
        drop(kept);
        assert_ne!(ask(), second, "nothing is kept once the work is over");
    }

    #[test]
    fn only_a_question_that_nothing_changes_is_settled() {
        let id = "0123456789abcdef0123456789abcdef01234567";
        let of = |id: &str| format!("{id}^{{commit}}");
        assert!(is_settled(&["rev-parse", "--show-toplevel"]) && is_settled(&IGNORE_FILE));
        assert!(is_settled(&["rev-parse", "--verify", "--quiet", &of(id)]));
        assert!(is_settled(&["cat-file", "blob", id]));
        assert!(is_settled(&["cat-file", "blob", &format!("{id}:a:b")]));
        for name in ["HEAD", "refs/heads/main", &id[..39], &id.to_uppercase()] {
            assert!(!is_settled(&["cat-file", "blob", &format!("{name}:a")]));
            assert!(!is_settled(&[
                "rev-parse",
                "--verify",
                "--quiet",
                &of(name)
            ]));
        }
        assert!(!is_settled(&["rev-parse", "HEAD"]));
        assert!(!is_settled(&["config", "--get", "branch.main.remote"]));
    }

    #[test]
    fn the_ignore_setting_is_held_for_one_look_and_nothing_over_a_wait_for_a_lock() {
        let dir = tempfile::tempdir().unwrap();
        run_how(dir.path(), &["init", "-q"], How::default()).unwrap();
        let ask = |args: &[&str]| run_how(dir.path(), args, How::default()).unwrap().stdout;
        let names = |file: &str| {
            run_how(
                dir.path(),
                &["config", "core.excludesFile", file],
                How::default(),
            )
            .unwrap();
        };
        names("one");
        let work = settled();
        assert_eq!(ask(&IGNORE_FILE), "one");
        names("two");
        assert_eq!(ask(&IGNORE_FILE), "two", "a longer work does not hold it");
        let look = settled_for_one_look();
        assert_eq!(ask(&IGNORE_FILE), "two");
        names("three");
        assert_eq!(ask(&IGNORE_FILE), "two");
        drop(look);
        assert_eq!(ask(&IGNORE_FILE), "three");
        drop(work);

        let _look = settled_for_one_look();
        let lock = dir.path().join("a.lock");
        let wait = |held: std::fs::File| {
            let free = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                held.unlock().unwrap();
            });
            crate::lock::on_folder(&lock, false, None, "x").unwrap();
            free.join().unwrap();
        };
        let top = ["rev-parse", "--show-toplevel"];
        assert!(!ask(&top).is_empty() && ask(&IGNORE_FILE) == "three");
        names("four");
        let held = std::fs::File::create(&lock).unwrap();
        held.lock().unwrap();
        wait(held);
        assert!(!ask(&top).is_empty() && ask(&IGNORE_FILE) == "four");
        std::fs::rename(dir.path().join(".git"), dir.path().join("away")).unwrap();
        assert!(!ask(&top).is_empty(), "held until the next wait");
        let held = std::fs::File::create(&lock).unwrap();
        held.lock().unwrap();
        wait(held);
        assert_eq!(ask(&top), "");
    }

    #[test]
    fn a_settled_answer_stays_through_a_commit_and_a_no_does_not_stay() {
        let dir = tempfile::tempdir().unwrap();
        let ask = |args: &[&str], whole: bool| {
            let how = How {
                whole,
                ..How::default()
            };
            run_how(dir.path(), args, how).unwrap()
        };
        let top = ["rev-parse", "--show-toplevel"];
        let kept = settled();
        assert!(!ask(&top, false).ok, "no repository yet");
        ask(&["init", "-q"], false);
        let first = ask(&top, false);
        assert!(first.ok, "a no is asked again");
        let file = dir.path().join("a");
        let blob_of = |text: &str| {
            std::fs::write(&file, text).unwrap();
            ask(&["hash-object", "a"], false).stdout
        };
        let id = blob_of("\none\n\n");
        let blob = ["cat-file", "blob", id.as_str()];
        assert!(!ask(&blob, false).ok, "the object is not there yet");
        ask(&["hash-object", "-w", "a"], false);
        // Without the repository, only memory can answer.
        let hide = |from: &str, to: &str| {
            std::fs::rename(dir.path().join(from), dir.path().join(to)).unwrap()
        };
        assert_eq!(ask(&blob, false).stdout, "one");
        hide(".git", "away");
        assert_eq!(ask(&top, false).stdout, first.stdout);
        assert_eq!(ask(&blob, false).stdout, "one");
        assert_eq!(ask(&blob, true).stdout, "\none\n\n");
        // A call that writes the working tree forgets, and so does the end of the work.
        let writes = How {
            writes_factory: true,
            ..How::default()
        };
        run_how(dir.path(), &["status"], writes).unwrap();
        assert!(!ask(&blob, false).ok);
        hide("away", ".git");
        assert!(ask(&blob, false).ok);
        hide(".git", "away");
        assert!(ask(&blob, false).ok);
        drop(kept);
        assert!(!ask(&blob, false).ok);
    }
}

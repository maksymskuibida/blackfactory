//! T-8 at run time: every command that needs no network does its work on a machine that refuses it. The source itself
//! is read by `hygiene::t8_the_engine_has_no_network_code`.
//!
//! How it is denied: a test starts this test program once more, for itself alone, and that second one with everything
//! it starts (the engine, git, a hook) is kept from the network by the system.
//! - Linux on x86_64 and aarch64: a seccomp filter kills a process that asks for a socket of any family but `AF_UNIX`.
//!   It needs no right and no program, and nothing that was started can take it off.
//! - macOS: `sandbox-exec` with `(deny network*)`, which answers "not permitted".
//! - Any other system: the tests are listed as ignored, with the reason. Where the system should be able to deny it and
//!   does not, they fail.
//!
//! The remote of the project is one that git reaches by a program of the test, which leaves a mark. So a fetch that a
//! command tries and says nothing of is seen too.

use crate::common::*;
use crate::key_environment::{with_key_file, Cloud};
use bf::base::args::Args;
use bf::base::commands::{row_for, row_of, Row, ROWS};
use std::fs;
use std::net::TcpListener;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
const OTHER: &str = "0b6f1c3e-aaaa-bbbb-dddd-1234567890ab";
/// Set for the second run, which finds the network denied.
const DENIED: &str = "BF_TEST_NETWORK_IS_DENIED";
/// The port of the listener that the first run holds open.
const PORT: &str = "BF_TEST_NETWORK_PORT";
/// What the second run prints when it came to its end.
const DONE: &str = "done with the network denied";

/// The commands that are there to reach the remote. `bf watch` does it with `--remote` alone. `bf scan` is not tried
/// either: it starts a scanner that the machine may lack, and what that one reaches for is its own affair.
const NOT_TRIED: [[&str; 2]; 3] = [["repo", "sync"], ["sync", ""], ["scan", ""]];

#[cfg(target_os = "linux")]
mod deny {
    use std::io::Error;
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::Command;

    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xc000_003e;
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xc000_00b7;
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    const ARCH: u32 = 0;

    /// Where the number of the call, the machine's kind and the first argument lie in what the filter is given.
    const NR: u32 = 0;
    const KIND: u32 = 4;
    const FAMILY: u32 = 16;
    /// Numbers from here on are the calls of another kind of program on x86_64.
    const OTHER_CALLS: u32 = 0x4000_0000;

    fn step(code: u32, k: u32, jt: u8, jf: u8) -> libc::sock_filter {
        libc::sock_filter { code: code as u16, jt, jf, k }
    }

    fn filter() -> [libc::sock_filter; 11] {
        let load = libc::BPF_LD | libc::BPF_W | libc::BPF_ABS;
        let is = libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K;
        let from = libc::BPF_JMP | libc::BPF_JGE | libc::BPF_K;
        let end = libc::BPF_RET | libc::BPF_K;
        [
            step(load, KIND, 0, 0),
            step(is, ARCH, 0, 6),
            step(load, NR, 0, 0),
            step(from, OTHER_CALLS, 4, 0),
            step(is, libc::SYS_io_uring_setup as u32, 5, 0),
            step(is, libc::SYS_socket as u32, 0, 3),
            step(load, FAMILY, 0, 0),
            step(is, libc::AF_UNIX as u32, 1, 0),
            step(end, libc::SECCOMP_RET_KILL_PROCESS, 0, 0),
            step(end, libc::SECCOMP_RET_ALLOW, 0, 0),
            // A ring could open a socket past the filter. Who asks for one is told that there is none.
            step(end, libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32, 0, 0),
        ]
    }

    /// The program, in a process that has no network from its first step on.
    pub fn command(program: &Path) -> Command {
        let mut c = Command::new(program);
        let mut steps = filter();
        let set = move || {
            let prog = libc::sock_fprog { len: steps.len() as u16, filter: steps.as_mut_ptr() };
            let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
            // SAFETY: plain system calls, and `prog` and its steps live until they return.
            let done = unsafe {
                libc::setrlimit(libc::RLIMIT_CORE, &none) == 0
                    && libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
                    && libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &prog, 0, 0) == 0
            };
            match done {
                true => Ok(()),
                false => Err(Error::last_os_error()),
            }
        };
        // SAFETY: between fork and exec it makes system calls alone and allocates nothing.
        unsafe { c.pre_exec(set) };
        c
    }
}

#[cfg(not(target_os = "linux"))]
mod deny {
    use std::path::Path;
    use std::process::Command;

    /// The program under a profile without a network.
    pub fn command(program: &Path) -> Command {
        let mut c = Command::new(bf::sandbox::SANDBOX_EXEC);
        c.args(["-p", "(version 1)(allow default)(deny network*)"]).arg(program);
        c
    }
}

/// A listener of the test, which hangs up on everybody and counts them.
struct Listener {
    port: String,
    calls: Arc<AtomicUsize>,
}

impl Listener {
    fn new() -> Listener {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port().to_string();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        std::thread::spawn(move || l.incoming().for_each(|_| {
            count.fetch_add(1, SeqCst);
        }));
        Listener { port, calls }
    }

    /// How many called since this was asked last.
    fn calls(&self) -> usize {
        self.calls.swap(0, SeqCst)
    }
}

fn address(port: &str) -> String {
    format!("git://127.0.0.1:{port}/code.git")
}

/// Whether this is the second run. The variable alone is no proof: somebody may have set it, so git asks an address of
/// this machine, and the system has to be what stops it.
fn is_denied() -> bool {
    if std::env::var_os(DENIED).is_none() {
        return false;
    }
    let words = ["ls-remote", &address("1")];
    let o = Command::new("git").args(words).env("LC_ALL", "C").output().unwrap();
    let said = String::from_utf8_lossy(&o.stderr);
    let is_stopped = match cfg!(target_os = "linux") {
        true => o.status.signal() == Some(libc::SIGSYS),
        false => said.contains("not permitted"),
    };
    assert!(is_stopped, "{DENIED} is set and the network is not denied: {} {said}", o.status);
    true
}

/// Runs the test `name` of this file once more with the network denied. It has to come to its end there, and nobody may
/// have called the listener meanwhile.
fn again_without_the_network(name: &str, listener: &Listener) {
    listener.calls();
    let module = module_path!().split_once("::").unwrap().1;
    let o = deny::command(&std::env::current_exe().unwrap())
        .args(["--exact", &format!("{module}::{name}"), "--nocapture", "--test-threads=1"])
        .env(DENIED, "1")
        .env(PORT, &listener.port)
        .output()
        .unwrap_or_else(|e| panic!("this system did not deny the network, so nothing was tested: {e}"));
    let said = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).to_string();
    println!("{said}");
    assert!(o.status.success() && said.contains(DONE), "{said}");
    assert_eq!(listener.calls(), 0, "the network was there: {said}");
}

/// A workspace with a code repository whose remote is the listener, and the update of it.
fn updates_the_code(port: &str) -> Out {
    let fx = Fx::workspace(&["api"]);
    git(&fx.repo_dir("api"), &["remote", "add", "origin", &address(port)]);
    fx.bf(&["repo", "sync"])
}

/// What the other test rests on: the denial is real, for git and for what the engine starts, and it is the denial that
/// stops them.
#[test]
#[cfg_attr(
    not(any(target_os = "macos", all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))),
    ignore = "this test knows no way to deny the network on this system"
)]
fn a_command_that_fetches_reaches_nothing_when_the_network_is_denied() {
    let ask = |port: &str| {
        let words = ["ls-remote", &address(port)];
        Command::new("git").args(words).output().unwrap()
    };
    if is_denied() {
        let port = std::env::var(PORT).unwrap();
        assert!(!ask(&port).status.success());
        let o = updates_the_code(&port);
        assert!(o.code != 0 || o.all().contains("api"), "{}", o.all());
        println!("{DONE}: {} {}", o.code, o.all());
        return;
    }
    let listener = Listener::new();
    ask(&listener.port);
    assert_ne!(listener.calls(), 0, "git reaches the listener while the network is there");
    let o = updates_the_code(&listener.port);
    assert_ne!(listener.calls(), 0, "and so does `bf repo sync`: {}", o.all());
    again_without_the_network("a_command_that_fetches_reaches_nothing_when_the_network_is_denied", &listener);
}

#[test]
#[cfg_attr(
    not(any(target_os = "macos", all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))),
    ignore = "this test knows no way to deny the network on this system"
)]
fn every_command_that_needs_no_network_works_when_it_is_denied() {
    if !is_denied() {
        let listener = Listener::new();
        again_without_the_network("every_command_that_needs_no_network_works_when_it_is_denied", &listener);
        return;
    }
    let c = in_a_project();
    let ws = in_a_workspace();
    let done = [c.done.take(), ws.done.take()].concat();
    let ran: Vec<&Row> = done.iter().map(|words| row_for(&Args::parse(words))).collect();
    let has = |rows: &[&Row], r: &Row| rows.iter().any(|x| std::ptr::eq(*x, r));
    let not_tried = NOT_TRIED.map(|words| row_of(&words));
    let left = ROWS.iter().filter(|r| !r.is_gone && !has(&ran, r) && !has(&not_tried, r));
    let left: Vec<String> = left.map(|r| format!("{} {:?}", r.word, r.subs)).collect();
    assert!(left.is_empty(), "no call of these forms worked here, so nobody knows that they need no network: {left:#?}");
    println!("{DONE}: {} commands", done.len());
}

/// Gives the repository a remote that git reaches by a program of the test. It leaves a mark.
fn with_a_marked_remote(fx: &Fx, repo: &Path) {
    git(repo, &["remote", "add", "origin", "ssh://git@code.invalid/code.git"]);
    let program = format!("echo set out >> '{}'; false", mark_of(fx).display());
    git(repo, &["config", "core.sshCommand", &program]);
}

fn mark_of(fx: &Fx) -> PathBuf {
    fx.state_base.parent().unwrap().join("set-out-for-the-remote")
}

/// The commands of an intent from its design to its end, and then those that the journey leaves out.
fn in_a_project() -> Cloud {
    let c = with_key_file(Fx::light_intent());
    let root = c.fx.root.clone();
    with_a_marked_remote(&c.fx, &root);
    c.journey();
    for args in [
        &[][..], &["help"], &["version"], &["cloud", "setup"], &["progress"], &["waiting"], &["log"], &["log", "rotate"],
        &["log", "--verify", "--all"], &["intent", "list"], &["space", "list"], &["policy"], &["harness", "check"],
        &["record", "list"], &["job", "list"], &["rule", "propose", "--level", "factory", "--text", "Be brief.", "--why", "x"],
    ] {
        c.bf(args);
    }
    for args in [
        &["verify", "show"][..], &["gate", "list"], &["hooks", "list"], &["duty", "list"], &["check", "list"],
        &["check", "security", "clean", "--saw", "All of it."], &["watch", "--wake", "time", "--minutes", "0"],
        &["pulse"], &["cleanup"], &["cleanup", "list"], &["ledger"], &["glossary"], &["absent"], &["absent", "status"], &["page", "list"],
        &["audit"],
    ] {
        c.bf(&[args, &["--intent", "first"]].concat());
    }
    c.bf(&["judge", "mode", "strict", "--intent", "first"]);
    let design = c.fx.project().records_dir().join("design.md");
    let text = fs::read_to_string(&design).unwrap();
    fs::write(&design, text.replace("one second", "four seconds")).unwrap();
    c.bf(&["change", "file", "N-1", "--undo", "Go back.", "--redo-cost", "An hour.", "--intent", "first"]);
    // A session that worked on an intent changes no file of a space, so this one is new.
    let words = "Please use the space docs.";
    let transcript = c.fx.transcript_root().join("transcript.jsonl");
    let said = serde_json::json!({"session_id": OTHER, "transcript_path": transcript, "cwd": c.fx.root,
        "hook_event_name": "UserPromptSubmit", "prompt": words});
    let env = [("CLAUDE_CODE_SESSION_ID", OTHER), ("BF_TEST_UNTIED", "1")];
    for args in [&["human-turn"][..], &["space", "use", "docs", "--quote", words], &["space", "edit"],
        &["space", "edit", "diff"]] {
        let o = c.with_env(args, &said.to_string(), &env);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    }
    // These words have no form of their own beside the ones above, and the engine says so.
    for args in [
        &["verdict"][..], &["rule"], &["hooks"], &["pulse", "x"], &["repo"], &["head"], &["absent", "on"],
        &["page"],
    ] {
        let o = c.fx.bf(&[args, &["--intent", "first"]].concat());
        assert!(matches!(o.code, 1 | 2), "{args:?}: {} {}", o.code, o.all());
        c.done.borrow_mut().push(args.iter().map(|w| w.to_string()).collect());
    }
    assert!(!mark_of(&c.fx).exists(), "a command set out for the remote: {:?}", c.done.borrow());
    c
}

fn in_a_workspace() -> Cloud {
    let c = with_key_file(Fx::workspace(&["api", "app"]).light());
    with_a_marked_remote(&c.fx, &c.fx.repo_dir("api"));
    c.bf(&["repo", "list"]);
    fs::create_dir(c.fx.root.join("../more")).unwrap();
    git(&c.fx.root.join("../more"), &["init", "-q", "-b", "main"]);
    git(&c.fx.root.join("../more"), &["commit", "-q", "--allow-empty", "-m", "init"]);
    c.bf(&["repo", "add", "more", "../more"]);
    let log = c.fx.project().log_path();
    c.human("a first word");
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, text.replace("a first word", "another word")).unwrap();
    // What is wrong with the log is said first, and the human's words come after that.
    for code in [2, 0] {
        c.human("Take the log.");
        let args = ["head", "accept", "--quote", "Take the log"];
        let o = c.with_env(&args, "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
        assert_eq!(o.code, code, "{}", o.all());
    }
    assert!(!mark_of(&c.fx).exists(), "a command set out for the remote: {:?}", c.done.borrow());
    // The mark is real: the command that fetches leaves it.
    c.fx.bf(&["repo", "sync"]);
    assert!(mark_of(&c.fx).exists(), "`bf repo sync` leaves the mark");
    c
}

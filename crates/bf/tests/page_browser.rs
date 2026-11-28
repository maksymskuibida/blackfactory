//! C-32, D-72, T-12, TH-9: the shared page runner through its broker. Every case sets `BF_PAGES_DIR` to a fresh folder of
//! mode 0700 of its own (for a child process too), so no case touches the broker the rest of the pages suite uses.

mod common;
use common::browser::*;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn sample() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views/samples");
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("json"))
        .collect();
    v.sort();
    v.remove(0)
}

/// A scratch folder with a broker folder `b` of mode 0700 in it, short enough for the socket path.
struct Folder {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
}

fn folder() -> Folder {
    let tmp = tempfile::Builder::new()
        .prefix("bf-pb-")
        .tempdir_in("/tmp")
        .unwrap();
    let dir = tmp.path().join("b");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    Folder { _tmp: tmp, dir }
}

fn one_run() -> PageRun {
    let r = run_sample(&sample(), Size::Phone, Scheme::Light, "return 1;");
    assert_eq!(r.result, 1);
    r
}

fn pid_of(dir: &Path, name: &str) -> i32 {
    fs::read_to_string(dir.join(name))
        .unwrap_or_else(|e| panic!("{name} of {}: {e}", dir.display()))
        .trim()
        .parse()
        .unwrap()
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Wait up to 20 seconds for `cond`; panics with `what` when it never holds.
fn within_20s(what: &str, cond: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !cond() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn nothing_left(dir: &Path, broker: i32, chrome: i32) {
    within_20s("a broker or Chrome process, a sock or a profile is left", || {
        !alive(broker) && !alive(chrome) && !dir.join("sock").exists() && !dir.join("profile").exists()
    });
}

fn state(dir: &Path) -> Value {
    let t = fs::read_to_string(dir.join("state.json"))
        .unwrap_or_else(|e| panic!("state.json of {}: {e}", dir.display()));
    serde_json::from_str(&t).unwrap()
}

/// The child process of the two-process case: the test runs itself again with this exact name.
#[test]
fn the_child_makes_four_runs() {
    if std::env::var_os("BF_PB_CHILD").is_none() {
        return;
    }
    for _ in 0..4 {
        one_run();
    }
}

#[test]
fn eight_runs_from_two_processes_make_one_chrome_start() {
    let f = folder();
    let exe = std::env::current_exe().unwrap();
    let mut kids: Vec<_> = (0..2)
        .map(|_| {
            Command::new(&exe)
                .args(["page_browser::the_child_makes_four_runs", "--exact", "--nocapture"])
                .env("BF_PAGES_DIR", &f.dir)
                .env("BF_PB_CHILD", "1")
                .spawn()
                .unwrap()
        })
        .collect();
    for k in &mut kids {
        assert!(k.wait().unwrap().success(), "a child process failed");
    }
    let broker = pid_of(&f.dir, "broker.pid");
    let chrome = pid_of(&f.dir, "chrome.pid");
    let s = state(&f.dir);
    assert_eq!(s["chrome_starts"], 1, "{s}");
    assert!(s["runs"].as_u64().unwrap() >= 8, "{s}");
    unsafe { libc::kill(broker, libc::SIGTERM) };
    nothing_left(&f.dir, broker, chrome);
}

#[test]
fn after_one_run_the_idle_exit_leaves_nothing() {
    let f = folder();
    std::env::set_var("BF_PAGES_DIR", &f.dir);
    let r = one_run();
    assert!(!r.browser_kind.is_empty());
    let broker = pid_of(&f.dir, "broker.pid");
    let chrome = pid_of(&f.dir, "chrome.pid");
    nothing_left(&f.dir, broker, chrome);
}

#[test]
fn after_sigterm_nothing_is_left() {
    let f = folder();
    std::env::set_var("BF_PAGES_DIR", &f.dir);
    one_run();
    let broker = pid_of(&f.dir, "broker.pid");
    let chrome = pid_of(&f.dir, "chrome.pid");
    unsafe { libc::kill(broker, libc::SIGTERM) };
    nothing_left(&f.dir, broker, chrome);
}

#[test]
fn after_sigkill_no_process_lives_and_the_next_run_clears_the_files() {
    let f = folder();
    std::env::set_var("BF_PAGES_DIR", &f.dir);
    one_run();
    let broker = pid_of(&f.dir, "broker.pid");
    let chrome = pid_of(&f.dir, "chrome.pid");
    unsafe { libc::kill(broker, libc::SIGKILL) };
    within_20s("a broker or Chrome process lives after SIGKILL", || {
        !alive(broker) && !alive(chrome)
    });
    assert!(f.dir.join("sock").exists(), "the sock should be left");
    assert!(f.dir.join("profile").exists(), "the profile should be left");
    fs::write(f.dir.join("profile/left-over"), "x").unwrap();
    one_run();
    assert!(
        !f.dir.join("profile/left-over").exists(),
        "the next run left the old profile"
    );
    let broker2 = pid_of(&f.dir, "broker.pid");
    let chrome2 = pid_of(&f.dir, "chrome.pid");
    assert_ne!(broker, broker2);
    nothing_left(&f.dir, broker2, chrome2);
}

#[test]
fn a_stale_sock_with_no_broker_is_recovered() {
    let f = folder();
    std::env::set_var("BF_PAGES_DIR", &f.dir);
    drop(std::os::unix::net::UnixListener::bind(f.dir.join("sock")).unwrap());
    assert!(f.dir.join("sock").exists());
    one_run();
    let broker = pid_of(&f.dir, "broker.pid");
    unsafe { libc::kill(broker, libc::SIGTERM) };
    within_20s("the broker is still alive", || !alive(broker));
}

#[test]
fn a_folder_of_the_wrong_mode_fails_naming_it() {
    let f = folder();
    fs::set_permissions(&f.dir, fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("BF_PAGES_DIR", &f.dir);
    let why = broker_dir().unwrap_err();
    assert!(why.contains(&*f.dir.to_string_lossy()), "{why}");
    assert!(why.contains("755"), "{why}");
    let r = std::panic::catch_unwind(|| run_sample(&sample(), Size::Phone, Scheme::Light, ""));
    assert!(r.is_err(), "a run in a folder of the wrong mode should fail");
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        let q = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &q);
        } else {
            fs::copy(&p, &q).unwrap();
        }
    }
}

#[test]
fn a_changed_browser_js_or_browser_gives_a_new_broker_folder_name() {
    let tmp = tempfile::TempDir::new().unwrap();
    let js = tmp.path().join("browser.js");
    fs::write(&js, "one").unwrap();
    let root = tmp.path();
    let a = Path::new("/x/chrome-headless-shell");
    let k1 = broker_key(root, &js, a);
    assert_eq!(k1.len(), 16);
    assert_eq!(k1, broker_key(root, &js, a));
    assert_ne!(k1, broker_key(&root.join("other"), &js, a));
    assert_ne!(k1, broker_key(root, &js, Path::new("/y/chrome-headless-shell")));
    fs::write(&js, "two").unwrap();
    assert_ne!(k1, broker_key(root, &js, a));
}

#[test]
fn a_changed_template_file_gives_a_new_joined_page_key() {
    let views = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views");
    let tmp = tempfile::TempDir::new().unwrap();
    let v = tmp.path().join("views");
    for d in ["templates", "tokens", "contract/strings", "dev"] {
        copy_dir(&views.join(d), &v.join(d));
    }
    let k1 = joined_key(&v);
    assert_eq!(k1, joined_key(&v), "the key is stable");
    let shell = v.join("templates/shell.html");
    let text = fs::read_to_string(&shell).unwrap();
    fs::write(&shell, format!("{text}\n<!-- changed -->")).unwrap();
    let k2 = joined_key(&v);
    assert_ne!(k1, k2);
    fs::write(&shell, text).unwrap();
    assert_eq!(k1, joined_key(&v));
}

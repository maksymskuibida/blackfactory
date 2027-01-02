//! The session's id from the harness's own file, the
//! fallback and its refusals, the session's file and its ties, the context in every output.
//!
//! Every test runs the engine as a child of this test process, with a fixture home that holds the
//! harness's folder (`BF_TEST_ACCOUNT_HOME`, `HOME` and the harness's config variable moved), so no
//! test reads or writes the developer's own session folder or state folder.

use crate::common;
#[path = "support/wall_time.rs"]
mod wall_time;
use bf::session::id::{self, Folder, IdRefusal, Vars};
use bf::session::proc;
use bf::session::files;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A fixture home with the harness's session folder.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        let h = Home {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(h.sessions()).unwrap();
        h
    }
    fn sessions(&self) -> PathBuf {
        self.dir.path().join(".claude/sessions")
    }
    /// A file of a live process: this test process, or any pid and start given.
    fn put(&self, pid: u32, start: &str, id: &str) {
        let body = serde_json::json!({"pid": pid, "sessionId": id, "procStart": start});
        fs::write(
            self.sessions().join(format!("{pid}.json")),
            body.to_string(),
        )
        .unwrap();
    }
    fn put_me(&self, id: &str) {
        let pid = std::process::id();
        self.put(pid, &proc::start_of(pid).unwrap(), id);
    }
}

/// Run the engine as a child of this process with the fixture home and the variables given.
fn run(fx: &Fx, home: &Home, args: &[&str], vars: &[(&str, &str)]) -> Out {
    run_at(&fx.root, &fx.state_base, home, args, vars)
}

fn run_at(
    root: &Path,
    state_base: &Path,
    home: &Home,
    args: &[&str],
    vars: &[(&str, &str)],
) -> Out {
    let mut c = Command::new(bin());
    c.env("BF_STATE_HOME", state_base)
        .env("BF_TEST_ACCOUNT_HOME", home.dir.path())
        .env("HOME", state_base.join("moved-home"))
        .env("CLAUDE_CONFIG_DIR", state_base.join("moved-config"))
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("BF_SESSION");
    for (k, v) in vars {
        c.env(k, v);
    }
    let o = c
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).to_string(),
        stderr: String::from_utf8_lossy(&o.stderr).to_string(),
    }
}



// ---- the id rule and the process's start -----------------------------------------------------------

#[test]
fn the_id_rule_is_letters_digits_and_dashes_of_at_most_64() {
    assert!(id::valid_id("0b6f1c3e-aaaa-bbbb-cccc-1234567890ab"));
    assert!(id::valid_id(&"a".repeat(64)));
    for bad in ["", "a/b", "a.b", "../x", "a b", "a_b", &"a".repeat(65)] {
        assert!(!id::valid_id(bad), "{bad:?}");
    }
}

#[test]
fn the_start_is_written_as_the_harness_writes_it_in_utc() {
    // `ps` in UTC gives the form of `procStart` (confirmed on a live session of the harness).
    let pid = std::process::id();
    let o = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .env("TZ", "UTC")
        .output();
    // `ps` may not run in the sandbox of the checks; the comparison is made where it does.
    if let Ok(o) = o {
        let ps = String::from_utf8_lossy(&o.stdout).to_string();
        if !ps.trim().is_empty() {
            assert_eq!(
                proc::normal(&proc::start_of(pid).unwrap()),
                proc::normal(&ps)
            );
            assert!(proc::matches_live(pid, &ps));
        }
    }
    assert!(!proc::matches_live(pid, "Mon Jan  1 00:00:00 2001"));
    assert_eq!(
        proc::normal(&proc::format_start(0)),
        "Thu Jan 1 00:00:00 1970"
    );
    assert!(proc::parent_of(pid).is_some());
}

// ---- the walk --------------------------------------------------------------------------------------

/// The start of this process in clock ticks, as the harness writes it on Linux.
#[cfg(target_os = "linux")]
fn my_ticks() -> String {
    let stat = fs::read_to_string("/proc/self/stat").unwrap();
    let rest = &stat[stat.rfind(')').unwrap() + 1..];
    rest.split_whitespace().nth(19).unwrap().to_string()
}

/// The harness runs the panel's reads with no variable of the session, and they find it all the same. Every other command
/// looks where it looked in 0.1.9, so its answer is the same with such a file as with none.
#[cfg(target_os = "linux")]
#[test]
fn a_start_in_clock_ticks_names_the_session_to_the_panels_reads_alone() {
    let (pid, ticks) = (std::process::id(), my_ticks());
    let (fx, home) = (Fx::new(), Home::new());
    let has_file = |id: &str| files::read(&fx.project(), id).unwrap().is_some();
    let plain = ["status", "next", "waiting", "progress", "ledger", "doctor", "job list", "gate open design"];
    let answers = || {
        let one = |line: &&str| {
            let o = run(&fx, &home, &line.split(' ').collect::<Vec<_>>(), &[]);
            (o.code, o.stdout, o.stderr)
        };
        plain.iter().map(one).collect::<Vec<_>>()
    };
    let without = answers();
    home.put(pid, &format!("{ticks}1"), "sess-gone");
    run(&fx, &home, &["status", "--json", "--panel"], &[]);
    assert!(!has_file("sess-gone"), "another process that had this number before");
    home.put(pid, &ticks, "sess-ticks");
    for (line, (now, before)) in plain.iter().zip(answers().iter().zip(&without)) {
        assert_eq!(now, before, "{line}");
    }
    assert!(!has_file("sess-ticks"));
    let o = run(&fx, &home, &["status", "--json", "--panel"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(has_file("sess-ticks"));
}

/// The harness gives a command its id in a variable, and the file of its process can name another: a shell that runs on in
/// the background after `/clear` or `/branch` keeps the old id, and a start hook after `--continue` has the new one before
/// the file does. The variable counts, for the panel's reads too. Measured on Claude Code 2.1.358.
#[cfg(target_os = "linux")]
#[test]
fn a_start_in_clock_ticks_refuses_no_command_that_has_a_variable() {
    for variable in ["CLAUDE_CODE_SESSION_ID", "BF_SESSION"] {
        for args in [&["next"][..], &["status", "--json", "--panel"]] {
            let (fx, home) = (Fx::new(), Home::new());
            home.put(std::process::id(), &my_ticks(), "sess-after-clear");
            let o = run(&fx, &home, args, &[(variable, "sess-before-clear")]);
            assert_eq!(o.code, 0, "{variable}: {}", o.all());
            let has_file = |id: &str| files::read(&fx.project(), id).unwrap().is_some();
            assert!(has_file("sess-before-clear"), "it belongs to the session that started it");
            assert!(!has_file("sess-after-clear"));
        }
    }
}

// ---- the fallback ----------------------------------------------------------------------------------

#[test]
fn the_walk_is_bounded_and_resolves_from_the_library() {
    let home = Home::new();
    home.put_me("sess-lib");
    // The library resolves through the account's home; the test build answers with the fixture home
    // only from a child, so here the folder is the real one, and the call must never panic or hang.
    let r = id::resolve(&Vars::default());
    let _ = r.refusal;
    const { assert!(id::MAX_STEPS == 64 && id::MAX_FILES == 1000 && id::MAX_FILE == 64 * 1024) };
    assert!(matches!(
        id::open_folder(),
        Folder::NoHome | Folder::Absent | Folder::Sound { .. } | Folder::Unsound { .. }
    ));
    assert!(IdRefusal::VarsDiffer.spared() && !IdRefusal::Form.spared());
}

/// The walk and the scan of an empty folder are fast. The test names the timing family so the
/// default suite leaves it out.
#[test]
fn timing_session_walk_is_short_for_a_command() {
    let fx = Fx::new();
    let home = Home::new();
    home.put_me("sess-time");
    let (o, t0) = wall_time::measure(|| run(&fx, &home, &["--version"], &[]));
    assert!(o.code == 0);
    let (o, with_walk) = wall_time::measure(|| run(&fx, &home, &["doctor", "--json"], &[]));
    assert_eq!(o.code, 0, "{}", o.all());
    wall_time::budget(
        &format!("the walk and the scan, against {t0:?} for a version"),
        wall_time::ms(with_walk),
        wall_time::ms(t0) + 1500.0,
    );
}

// ---- the session's file and the ties ---------------------------------------------------------------




// ---- the context in every output -------------------------------------------------------------------


// ---- the context line first in every output that prints data -------------------------------

// ---- the state folder -----------------------------------------------------------



// ---- the two switching commands from a working copy -----------------------------------

#[test]
fn a_new_session_file_records_when_the_session_first_met_the_engine() {
    let fx = Fx::new();
    let p = fx.project();
    let t0 = bf::util::now_secs();
    let f = bf::session::marks::settle_new(&p, "sess-fs").unwrap();
    assert!(f.first_seen >= t0 && f.first_seen <= bf::util::now_secs());
    // Later calls and later writes keep the first time.
    let again = bf::session::marks::settle_new(&p, "sess-fs").unwrap();
    assert_eq!(again.first_seen, f.first_seen);
    files::update(&p, "sess-fs", |f| {
        f.unknown_counted = true;
        Ok(())
    })
    .unwrap();
    assert_eq!(
        files::read(&p, "sess-fs").unwrap().unwrap().first_seen,
        f.first_seen
    );
    // A session that has no file yet gets the time from an update too.
    files::update(&p, "sess-fs2", |_| Ok(())).unwrap();
    let g = files::read(&p, "sess-fs2").unwrap();
    assert!(g.unwrap().first_seen >= t0);
}

#[test]
fn a_session_file_of_an_older_build_has_no_first_time_and_keeps_none() {
    let fx = Fx::new();
    let p = fx.project();
    let path = files::path(&p, "sess-old").unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, r#"{"space":null,"intent":null,"conductor":false,"transcripts":{},"saved_at":5}"#).unwrap();
    assert_eq!(files::read(&p, "sess-old").unwrap().unwrap().first_seen, 0);
    files::update(&p, "sess-old", |f| {
        f.unknown_counted = true;
        Ok(())
    })
    .unwrap();
    assert_eq!(files::read(&p, "sess-old").unwrap().unwrap().first_seen, 0);
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("first_seen"), "{text}");
}

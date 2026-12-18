//! `bf next` ends the processes that agents of the calling session left behind: a wait loop whose file
//! no live process writes, and a job in a working copy whose agent has reported. A loop whose writer is
//! alive, a job of an agent that still works, and a loop outside the workspace are left alone.

mod common;
use common::*;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// A shell running `script` in `dir`, in a process group of its own as a Bash call of a session is.
fn job(dir: &Path, script: &str) -> Child {
    let c = Command::new("sh")
        .arg("-c")
        .arg(script)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    c
}

/// Whether the child has ended (and is reaped).
fn gone(c: &mut Child) -> bool {
    for _ in 0..200 {
        if c.try_wait().unwrap().is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn stop(mut c: Child) {
    let _ = c.kill();
    let _ = c.wait();
}

/// `bf next --json` with this test process as the session and no minimum age.
fn next(fx: &Fx) -> serde_json::Value {
    let me = std::process::id().to_string();
    let o = fx.bf_env(
        &fx.root,
        &["next", "--json"],
        "",
        &[("BF_TEST_SESSION_PID", &me), ("BF_TEST_LEFTOVER_AGE", "0")],
    );
    o.json()
}

fn ended_pids(v: &serde_json::Value) -> Vec<i64> {
    v["leftovers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|l| l["ended"] == true)
        .filter_map(|l| l["pid"].as_i64())
        .collect()
}

#[test]
fn a_wait_loop_whose_file_has_no_writer_is_ended() {
    let fx = Fx::tiny_run();
    // The writer made the file and ended without writing to it.
    fs::write(fx.root.join("waited.output"), "").unwrap();
    let mut lp = job(&fx.root, "until [ -s waited.output ]; do sleep 1; done");
    let v = next(&fx);
    assert!(
        ended_pids(&v).contains(&(lp.id() as i64)),
        "{}",
        serde_json::to_string_pretty(&v).unwrap()
    );
    assert!(gone(&mut lp));
}

#[test]
fn a_wait_loop_whose_writer_is_alive_is_left_alone() {
    let fx = Fx::tiny_run();
    let writer = job(&fx.root, "sleep 60 > waited.output");
    let mut lp = job(&fx.root, "until [ -s waited.output ]; do sleep 1; done");
    let v = next(&fx);
    assert!(v["leftovers"].is_null(), "{v}");
    assert!(lp.try_wait().unwrap().is_none(), "the loop was ended");
    stop(lp);
    stop(writer);
}

#[test]
fn a_wait_loop_for_a_file_not_yet_made_or_one_going_away_is_left_alone() {
    let fx = Fx::tiny_run();
    fs::write(fx.root.join("lock"), "").unwrap();
    let mut a = job(&fx.root, "until [ -s not-yet.output ]; do sleep 1; done");
    let mut b = job(&fx.root, "while [ -e lock ]; do sleep 1; done");
    let v = next(&fx);
    assert!(v["leftovers"].is_null(), "{v}");
    assert!(a.try_wait().unwrap().is_none(), "the first loop was ended");
    assert!(b.try_wait().unwrap().is_none(), "the second loop was ended");
    stop(a);
    stop(b);
}

#[test]
fn a_wait_loop_outside_the_workspace_is_left_alone() {
    let fx = Fx::tiny_run();
    let away = tempfile::tempdir().unwrap();
    fs::write(away.path().join("waited.output"), "").unwrap();
    let mut lp = job(away.path(), "until [ -s waited.output ]; do sleep 1; done");
    let v = next(&fx);
    assert!(v["leftovers"].is_null(), "{v}");
    assert!(lp.try_wait().unwrap().is_none(), "the loop was ended");
    stop(lp);
}

#[test]
fn a_job_in_a_copy_is_ended_only_once_its_agent_has_reported() {
    let fx = Fx::tiny_run();
    let o = fx.must(&["unit", "start", "U-1", "--json"]);
    let wc = std::path::PathBuf::from(o.json()["working_copy"].as_str().unwrap());
    let mut p = fx.project();
    p.policy.roles.tokens = true;
    let me = std::process::id() as i32;
    let mut watch = job(&wc, "sleep 60");

    // The builder of U-1 holds a live token: its job stays.
    fs::create_dir_all(p.tokens_path().parent().unwrap()).unwrap();
    fs::write(p.tokens_path(), r#"{"U-1:builder":"abc"}"#).unwrap();
    let procs = bf::run::leftovers::snapshot();
    let found = bf::run::leftovers::find(&p, &procs, me, me, 0);
    assert!(found.iter().all(|l| l.pid != watch.id() as i32), "{found:?}");

    // The builder has reported: the job is a leftover and is ended.
    fs::write(p.tokens_path(), "{}").unwrap();
    let procs = bf::run::leftovers::snapshot();
    let mut found = bf::run::leftovers::find(&p, &procs, me, me, 0);
    found.retain(|l| l.pid == watch.id() as i32);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].why.contains("U-1"), "{found:?}");
    bf::run::leftovers::end(&mut found);
    assert!(found[0].ended);
    assert!(gone(&mut watch));
}

#[test]
fn a_young_job_is_never_a_leftover() {
    let fx = Fx::tiny_run();
    let p = fx.project();
    let me = std::process::id() as i32;
    let lp = job(&fx.root, "until [ -s waited.output ]; do sleep 1; done");
    let procs = bf::run::leftovers::snapshot();
    let found = bf::run::leftovers::find(&p, &procs, me, me, bf::run::leftovers::MIN_AGE_SECS);
    assert!(found.iter().all(|l| l.pid != lp.id() as i32), "{found:?}");
    stop(lp);
}

#[test]
fn the_session_is_the_nearest_claude_process_above() {
    let procs = vec![
        bf::run::leftovers::Proc {
            pid: 10,
            ppid: 1,
            pgid: 10,
            age: 9,
            args: "/Applications/Claude.app/Contents/MacOS/claude --resume".into(),
        },
        bf::run::leftovers::Proc {
            pid: 20,
            ppid: 10,
            pgid: 20,
            age: 5,
            args: "/bin/zsh -c eval 'bf next'".into(),
        },
        bf::run::leftovers::Proc {
            pid: 30,
            ppid: 20,
            pgid: 20,
            age: 1,
            args: "/usr/local/bin/bf next".into(),
        },
    ];
    assert_eq!(bf::run::leftovers::session_root(&procs, 30), Some(10));
    assert_eq!(bf::run::leftovers::session_root(&procs[1..], 30), None);
}

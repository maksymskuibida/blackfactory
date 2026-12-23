//! The release artifact `BF_RELEASE_ARTIFACT` names ignores every test knob (D-243, TH-32): no
//! hold and no stats file, though every knob is set. Outside CI with no artifact it checks nothing and
//! says so; in CI a missing artifact fails. A self-check runs the same commands on the test build,
//! which does write the stats file, so the release run proves something.

use crate::common;
use common::*;
use serde_json::json;
use std::path::Path;
use std::process::{Command, Stdio};

struct Ran {
    code: i32,
    stdout: String,
    stderr: String,
}

/// The commands the knobs are tried on: a read of the project, the stop hook and the look at a space's files.
const COMMANDS: [&[&str]; 3] = [&["status", "--json"], &["hook", "stop"], &["doctor"]];

/// Run `exe` in the fixture with the knobs of D-243 set, the stop hook's payload on its standard input.
fn run_with_knobs(exe: &Path, fx: &Fx, args: &[&str], stats: &Path) -> Ran {
    use std::io::Write;
    let mut child = hermetic(Command::new(exe))
        .args(args)
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_HOLD_AT", "look.stamps")
        .env("BF_TEST_LOAD_STATS", stats)
        .env("BF_TEST_NOW", "1")
        .env("BF_TEST_HOOK_BUDGET_SPENT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let payload = json!({"session_id": "s1", "cwd": fx.root.to_string_lossy()}).to_string();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.as_bytes())
        .ok();
    let o = child.wait_with_output().unwrap();
    Ran {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).to_string(),
        stderr: String::from_utf8_lossy(&o.stderr).to_string(),
    }
}

#[test]
fn the_test_build_writes_the_stats_file_the_knob_names() {
    if !cfg!(feature = "test_seam") {
        return;
    }
    let fx = Fx::new();
    let out = tempfile::tempdir().unwrap();
    let stats = out.path().join("stats.json");
    let o = run_with_knobs(Path::new(bin()), &fx, COMMANDS[0], &stats);
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    assert!(stats.exists(), "the test build wrote no stats file");
}

#[test]
fn the_release_artifact_ignores_every_knob() {
    let Some(path) = std::env::var_os("BF_RELEASE_ARTIFACT") else {
        assert!(
            std::env::var_os("CI").is_none(),
            "CI gave no BF_RELEASE_ARTIFACT: the release test would check nothing"
        );
        eprintln!("no BF_RELEASE_ARTIFACT and no CI: no release artifact to test");
        return;
    };
    let exe = Path::new(&path);
    for args in COMMANDS {
        let fx = Fx::new();
        let out = tempfile::tempdir().unwrap();
        let stats = out.path().join("stats.json");
        let o = run_with_knobs(exe, &fx, args, &stats);
        assert_eq!(o.code, 0, "bf {args:?}: {}{}", o.stdout, o.stderr);
        assert!(!stats.exists(), "the release build wrote a stats file");
        assert!(
            !o.stderr.contains("look.stamps"),
            "the release build holds at a point: {}",
            o.stderr
        );
        assert!(
            !out.path().join("acct.json").exists(),
            "the release build wrote an account stats file"
        );
    }
}

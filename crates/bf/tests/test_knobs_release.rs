//! The release artifact `BF_RELEASE_ARTIFACT` names ignores every test knob (D-243, TH-32): no crash
//! at a named point, no hold, no stats file, the real stop deadline. Outside CI with no artifact it
//! checks nothing and says so; in CI a missing artifact fails. A self-check runs the same commands on
//! the test build, which does crash, hold and write the stats file, so the release run proves something.

mod common;
use common::*;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Ran {
    code: i32,
    stdout: String,
    stderr: String,
}

/// Run `exe` in the fixture with the knobs of D-243 all set, its standard input closed at once (a hold
/// point ends there).
fn run_with_knobs(
    exe: &Path,
    fx: &Fx,
    args: &[&str],
    stdin: &str,
    crash: &str,
    hold: &str,
    stats: &Path,
) -> Ran {
    use std::io::Write;
    let mut child = hermetic(Command::new(exe))
        .args(["--space", fx.project().space(), "--intent", fx.project().intent()])
        .args(args)
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_CRASH_AT", crash)
        .env("BF_HOLD_AT", hold)
        .env("BF_TEST_STOP_DEADLINE_MS", "1")
        .env("BF_TEST_STOP_NEXT_DELAY_MS", "300")
        .env("BF_TEST_CACHE_WRITTEN_AT", "0")
        .env("BF_TEST_LOAD_STATS", stats)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).ok();
    let o = child.wait_with_output().unwrap();
    Ran {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).to_string(),
        stderr: String::from_utf8_lossy(&o.stderr).to_string(),
    }
}

fn say(fx: &Fx, session: &str, text: &str) {
    let payload = json!({
        "session_id": session,
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

/// How far a fixture is taken before the command that reaches a point.
#[derive(Clone, Copy)]
enum Stage {
    /// Nothing started: `unit start` is the command.
    Fresh,
    /// The unit started and its check run: `report built` is the command.
    Started,
    /// The unit built and reviewed: `unit land` is the command.
    Reviewed,
}

/// Every point D-243 names: where it is, the stage of the fixture and the command that reaches it.
const POINTS: [(&str, Stage); 6] = [
    ("checkpoint-branch-before-worktree", Stage::Fresh),
    ("unit-start-after-git", Stage::Fresh),
    ("report-after-event", Stage::Started),
    ("land-before-lock", Stage::Reviewed),
    ("land-detached", Stage::Reviewed),
    ("land-after-merge", Stage::Reviewed),
];

fn command(stage: Stage) -> &'static [&'static str] {
    match stage {
        Stage::Fresh => &["unit", "start", "U-1", "--json"],
        Stage::Started => &["report", "U-1", "--result", "built"],
        Stage::Reviewed => &["unit", "land", "U-1", "--json"],
    }
}

/// A fresh fixture taken to `stage` by the test build, with no knob set.
fn fixture_at(stage: Stage) -> Fx {
    let fx = Fx::tiny_run();
    // The fixture ties its session to the intent on the first command of the test build.
    fx.must(&["status", "--json"]);
    if matches!(stage, Stage::Fresh) {
        return fx;
    }
    let o = fx.must(&["unit", "start", "U-1", "--json"]);
    let wc = PathBuf::from(o.json()["working_copy"].as_str().unwrap());
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/hello.txt"), "hi\n").unwrap();
    fx.must_in(
        &wc,
        &[
            "evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/hello.txt",
        ],
    );
    if matches!(stage, Stage::Reviewed) {
        fx.must(&["report", "U-1", "--result", "built"]);
        fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    }
    fx
}

/// Run the command that reaches `point` on a fresh fixture with `BF_CRASH_AT` and `BF_HOLD_AT` both naming it.
fn at_point(exe: &Path, point: &str, stage: Stage) -> (Ran, PathBuf, tempfile::TempDir) {
    let fx = fixture_at(stage);
    let out = tempfile::tempdir().unwrap();
    let stats = out.path().join("stats.json");
    let o = run_with_knobs(exe, &fx, command(stage), "", point, point, &stats);
    (o, stats, out)
}

const HELD: &str = "is held open";

/// The stop hook of `exe` on a human-absent fixture whose `bf next` has something to say, with the
/// stop deadline knob at 1 ms and `bf next` delayed by the next-delay knob.
fn stop_answer(exe: &Path) -> (Ran, serde_json::Value, PathBuf, tempfile::TempDir) {
    let out = tempfile::tempdir().unwrap();
    let stats = out.path().join("stats.json");
    let fx = Fx::tiny_run();
    fx.must(&["status", "--json"]);
    say(&fx, "s1", "/factory:human-absent");
    let payload = json!({"session_id": "s1", "cwd": fx.root.to_string_lossy()}).to_string();
    let o = run_with_knobs(exe, &fx, &["hook", "stop"], &payload, "none", "none", &stats);
    let v = serde_json::from_str(o.stdout.trim()).unwrap_or_default();
    (o, v, stats, out)
}

fn names_its_step(v: &serde_json::Value) -> bool {
    v["reason"].as_str().unwrap_or("").contains("start-unit")
}

// Self-checks: the same commands on the test build, which does crash, hold and write the stats file,
// so that each assertion of the release run is one that can fail.

fn the_test_build_crashes_at(point: &str, stage: Stage) {
    let (o, _stats, _out) = at_point(Path::new(bin()), point, stage);
    assert_eq!(o.code, 137, "the test build must crash at {point}: {}{}", o.stdout, o.stderr);
}

#[test]
fn the_test_build_crashes_at_checkpoint_branch_before_worktree() {
    the_test_build_crashes_at("checkpoint-branch-before-worktree", Stage::Fresh);
}

#[test]
fn the_test_build_crashes_at_unit_start_after_git() {
    the_test_build_crashes_at("unit-start-after-git", Stage::Fresh);
}

#[test]
fn the_test_build_crashes_at_report_after_event() {
    the_test_build_crashes_at("report-after-event", Stage::Started);
}

#[test]
fn the_test_build_crashes_at_land_detached() {
    the_test_build_crashes_at("land-detached", Stage::Reviewed);
}

#[test]
fn the_test_build_crashes_at_land_after_merge() {
    the_test_build_crashes_at("land-after-merge", Stage::Reviewed);
}

#[test]
fn the_test_build_holds_at_land_before_lock() {
    let (o, _stats, _out) = at_point(Path::new(bin()), "land-before-lock", Stage::Reviewed);
    assert!(o.stderr.contains(HELD), "no hold line: {}{}", o.stdout, o.stderr);
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
}

#[test]
fn the_test_build_writes_its_stats_file() {
    let fx = Fx::tiny_run();
    fx.must(&["status", "--json"]);
    let out = tempfile::tempdir().unwrap();
    let stats = out.path().join("stats.json");
    let o = run_with_knobs(
        Path::new(bin()),
        &fx,
        &["status", "--json"],
        "",
        "none",
        "none",
        &stats,
    );
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert!(stats.exists(), "the test build writes its stats file");
}

#[test]
fn the_test_build_stops_at_its_knob_deadline_without_naming_a_step() {
    let (o, v, _stats, _out) = stop_answer(Path::new(bin()));
    assert_eq!(v["decision"], "block", "{}{}", o.stdout, o.stderr);
    assert!(
        !names_its_step(&v),
        "the test build must answer late at 1 ms: {v}"
    );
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
    for (point, stage) in POINTS {
        let (o, stats, out) = at_point(exe, point, stage);
        // The commands that reach these points belong to the old flow, which the release build no
        // longer has: it answers them with one sentence and exit 2, and never reaches the point.
        // Either way it must not crash, hold or write a stats file.
        let gone =
            o.code == 2 && format!("{}{}", o.stdout, o.stderr).contains("this command is gone");
        assert!(
            o.code == 0 || gone,
            "crashed or failed at {point}: {}{}",
            o.stdout,
            o.stderr
        );
        assert!(!o.stderr.contains(HELD), "held at {point}: {}", o.stderr);
        assert!(!stats.exists(), "the release build wrote a stats file at {point}");
        assert!(
            !out.path().join("acct.json").exists(),
            "the release build wrote an account stats file at {point}"
        );
    }
    // The stop hook's real deadline: `bf next` finishes in time, so the stop answers with its step
    // though the knob asks for 1 ms.
    let (o, v, stats, _out) = stop_answer(exe);
    assert_eq!(v["decision"], "block", "{}{}", o.stdout, o.stderr);
    assert!(names_its_step(&v), "the stop must name its step: {v}");
    assert!(!stats.exists(), "the release build wrote a stats file");
}

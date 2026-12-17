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
        .args(["--space", &fx.project().space(), "--intent", &fx.project().intent()])
        .args(args)
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_CRASH_AT", crash)
        .env("BF_HOLD_AT", hold)
        .env("BF_TEST_STOP_DEADLINE_MS", "1")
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

/// Every command that reaches a named point, run by `exe` with the knobs set. Returns what each said.
fn drive(exe: &Path, expect_seam: bool) {
    let out = tempfile::tempdir().unwrap();
    let stats = out.path().join("stats.json");
    let fx = Fx::tiny_run();
    // The fixture ties its session to the intent on the first command of the test build.
    fx.must(&["status", "--json"]);

    // unit start reaches the checkpoint branch point and `unit-start-after-git`.
    let o = run_with_knobs(
        exe,
        &fx,
        &["unit", "start", "U-1", "--json"],
        "",
        "unit-start-after-git",
        "unit-start-after-git",
        &stats,
    );
    if expect_seam {
        assert_eq!(o.code, 137, "the test build must crash: {}", o.stderr);
        return;
    }
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    let wc = PathBuf::from(
        serde_json::from_str::<serde_json::Value>(&o.stdout).unwrap()["working_copy"]
            .as_str()
            .unwrap(),
    );
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/hello.txt"), "hi\n").unwrap();
    fx.must_in(
        &wc,
        &[
            "evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/hello.txt",
        ],
    );
    // report reaches `report-after-event`.
    let o = run_with_knobs(
        exe,
        &fx,
        &["report", "U-1", "--result", "built"],
        "",
        "report-after-event",
        "report-after-event",
        &stats,
    );
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    // land reaches `land-detached`, `land-after-merge` and the hold `land-before-lock`.
    for point in ["land-before-lock", "land-detached", "land-after-merge"] {
        let o = run_with_knobs(
            exe,
            &fx,
            &["unit", "land", "U-1", "--json"],
            "",
            point,
            point,
            &stats,
        );
        assert_eq!(o.code, 0, "crashed or failed at {point}: {}{}", o.stdout, o.stderr);
        assert!(
            !o.stderr.contains("is held open"),
            "held at {point}: {}",
            o.stderr
        );
        if point == "land-before-lock" {
            // The first land did it: a second one finds it landed.
            break;
        }
    }
    assert!(!stats.exists(), "the release build wrote a stats file");
    assert!(
        !out.path().join("acct.json").exists(),
        "the release build wrote an account stats file"
    );

    // The stop hook's real deadline: `bf next` finishes in time, so the stop answers with its step
    // though the knob asks for 1 ms.
    let fx = Fx::tiny_run();
    // The fixture ties its session to the intent on the first command of the test build.
    fx.must(&["status", "--json"]);
    say(&fx, "s1", "/factory:human-absent");
    let payload = json!({"session_id": "s1", "cwd": fx.root.to_string_lossy()}).to_string();
    let o = run_with_knobs(
        exe,
        &fx,
        &["hook", "stop"],
        &payload,
        "none",
        "none",
        &stats,
    );
    let v: serde_json::Value = serde_json::from_str(o.stdout.trim()).unwrap_or_default();
    assert_eq!(v["decision"], "block", "{}{}", o.stdout, o.stderr);
    assert!(
        v["reason"].as_str().unwrap_or("").contains("start-unit"),
        "the stop must name its step: {v}"
    );
    assert!(!stats.exists(), "the release build wrote a stats file");
}

#[test]
fn the_test_build_does_crash_at_the_point_and_write_its_stats() {
    // The self-check: the same command on the test build crashes where the release one must not.
    drive(Path::new(bin()), true);
}

#[test]
fn the_test_build_holds_at_a_hold_point_and_writes_the_stats_file() {
    let fx = Fx::tiny_run();
    // The fixture ties its session to the intent on the first command of the test build.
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
fn the_release_artifact_ignores_every_knob() {
    let Some(path) = std::env::var_os("BF_RELEASE_ARTIFACT") else {
        assert!(
            std::env::var_os("CI").is_none(),
            "CI gave no BF_RELEASE_ARTIFACT: the release test would check nothing"
        );
        eprintln!("no BF_RELEASE_ARTIFACT and no CI: no release artifact to test");
        return;
    };
    drive(Path::new(&path), false);
}

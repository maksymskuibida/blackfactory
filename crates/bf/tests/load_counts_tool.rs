//! R-111 acceptances 5 to 7, D-211: the load-counts tool. The tests run `tools/load-counts/run.sh` in
//! its `--dry-run` mode and check the steps and the temporary paths it prints. The one ignored test,
//! `write_large_fixture`, is a step of the script: it writes the large fixture to `BF_FIXTURE_OUT`.

#[path = "support/large_fixture.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use support::*;

fn tool_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/load-counts")
}

fn run(args: &[&str]) -> Output {
    Command::new("sh")
        .arg(tool_dir().join("run.sh"))
        .args(args)
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

/// A step of the script: writes the large fixture, the moved form, to the folder `BF_FIXTURE_OUT` names.
#[test]
#[ignore = "a step of tools/load-counts/run.sh, which sets BF_FIXTURE_OUT"]
fn write_large_fixture() {
    let out = PathBuf::from(std::env::var_os("BF_FIXTURE_OUT").expect("BF_FIXTURE_OUT is not set"));
    std::fs::create_dir_all(&out).unwrap();
    write_to(&out, Form::Moved);
}

#[test]
fn a_dry_run_on_a_base_prints_every_step_and_the_temporary_paths() {
    let o = run(&["--dry-run", "--base", "9d9d763"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let t = text(&o);
    let at = |needle: &str| {
        t.find(needle)
            .unwrap_or_else(|| panic!("no `{needle}` in:\n{t}"))
    };
    let order = [
        "git clone --local",
        "git checkout --quiet --detach 9d9d763",
        "counters-9d9d763.patch",
        "--features test_seam",
        "BF_FIXTURE_OUT=",
        "--ignored --exact load_counts_tool::write_large_fixture",
        "git init",
        "print one table",
        "remove the temporary folder",
    ];
    let mut last = 0;
    for n in order {
        let i = at(n);
        assert!(i >= last, "`{n}` is out of order in:\n{t}");
        last = i;
    }
    for name in [
        "status",
        "next",
        "brief",
        "progress",
        "hook-human-turn",
        "hook-stop",
        "hook-idle",
        "guard-bash",
        "guard-write",
    ] {
        assert!(
            t.contains(&format!("{name}: copy ")),
            "{name} missing:\n{t}"
        );
    }
    assert!(t.contains("BF_TEST_LOAD_STATS") || t.contains("stats-status-cold.json"));
    // Every temporary path is under one `bf-load-counts` folder, the engine clone included.
    for line in t.lines().filter(|l| l.contains("git clone")) {
        assert!(line.contains("bf-load-counts."), "{line}");
        assert!(line.contains("/engine"), "{line}");
    }
    assert!(t.contains("dry run: nothing was run"));
}

#[test]
fn a_dry_run_makes_no_temporary_folder() {
    let tmp = tempfile::TempDir::new().unwrap();
    let o = Command::new("sh")
        .arg(tool_dir().join("run.sh"))
        .args(["--dry-run", "--base", "60515a6"])
        .env("TMPDIR", tmp.path())
        .output()
        .unwrap();
    assert!(o.status.success());
    assert!(text(&o).contains("counters-60515a6.patch"));
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn here_applies_no_patch_and_builds_in_the_working_copy() {
    let o = run(&["--dry-run", "--here"]);
    assert!(o.status.success());
    let t = text(&o);
    assert!(!t.contains(".patch"), "{t}");
    assert!(!t.contains("git clone"), "{t}");
    assert!(t.contains("cargo build --package bf"), "{t}");
}

#[test]
fn a_base_without_a_patch_and_a_bad_call_are_refused() {
    let o = run(&["--dry-run", "--base", "deadbee"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("no counters patch"));
    assert_eq!(run(&[]).status.code(), Some(2));
    assert_eq!(run(&["--bogus"]).status.code(), Some(2));
}

#[test]
fn both_patches_exist() {
    for c in ["9d9d763", "60515a6"] {
        let p = tool_dir().join(format!("counters-{c}.patch"));
        let s = std::fs::read_to_string(&p).unwrap();
        assert!(s.contains("crates/bf/src/loadstats.rs"), "{c}");
    }
}

//! The release artifact `BF_RELEASE_ARTIFACT` names ignores every test knob (D-243, TH-32): no crash
//! at a named point, no stats file, the real stop deadline. Outside CI with no artifact it checks
//! nothing and says so; in CI a missing artifact fails.

mod common;
use common::*;
use std::process::Command;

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
    let fx = Fx::tiny_project();
    let out = tempfile::tempdir().unwrap();
    let stats = out.path().join("stats.json");
    let acct = out.path().join("acct.json");
    for point in [
        "land-detached",
        "land-after-merge",
        "report-after-event",
        "unit-start-after-git",
        "checkpoint-branch-before-worktree",
    ] {
        let o = hermetic(Command::new(&path))
            .args(["status", "--json"])
            .current_dir(&fx.root)
            .env("BF_CRASH_AT", point)
            .env("BF_HOLD_AT", point)
            .env("BF_TEST_STOP_DEADLINE_MS", "1")
            .env("BF_TEST_CACHE_WRITTEN_AT", "0")
            .env("BF_TEST_LOAD_STATS", &stats)
            .env("BF_TEST_ACCOUNT_STATS", &acct)
            .output()
            .unwrap();
        assert_ne!(o.status.code(), Some(137), "crashed at {point}");
    }
    assert!(!stats.exists(), "the release build wrote a stats file");
    assert!(!acct.exists(), "the release build wrote an account stats file");
}

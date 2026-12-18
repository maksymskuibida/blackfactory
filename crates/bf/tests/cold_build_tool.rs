//! The cold-build tool (U-203, D-233): its dry run names the steps and the paths and builds nothing.

use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&Path]) -> std::process::Output {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Command::new("bash")
        .arg(root.join("tools/cold-build/run.sh"))
        .args(args)
        .output()
        .expect("run.sh runs")
}

/// The dry run with `--work-dir` set to a temporary folder the test creates.
fn dry_run() -> String {
    let base = std::env::temp_dir().join(format!(
        "cold-build-test-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let work = base.join(".bf/work");
    std::fs::create_dir_all(&work).unwrap();
    let out = run(&[Path::new("--dry-run"), Path::new("--work-dir"), &work]);
    std::fs::remove_dir_all(&base).ok();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_run_with_no_work_folder_exits_2_with_a_message_before_any_build() {
    let missing = std::env::temp_dir().join(format!("cold-build-none-{}", std::process::id()));
    let out = run(&[Path::new("--dry-run"), Path::new("--work-dir"), &missing]);
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("no work folder found"), "{err}");
    assert!(out.stdout.is_empty());
}

#[test]
fn the_dry_run_prints_the_steps_in_order() {
    let text = dry_run();
    let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("missing {s}: {text}"));
    assert!(at("step clone:") < at("step debug-build:"));
    assert!(at("step debug-build:") < at("step release-build:"));
    assert!(at("step release-build:") < at("step noop-rebuild:"));
    assert!(text.contains("git clone --local"));
    assert!(text.contains("nextest archive --release"));
    assert!(text.contains("/usr/bin/time -l"));
}

#[test]
fn the_dry_run_names_the_paths_the_commit_and_the_toolchain() {
    let text = dry_run();
    assert!(text.contains("commit: "));
    assert!(text.contains("clone: "));
    assert!(text.contains(".bf/work"));
    assert!(text.contains("pinned toolchain: 1."));
    assert!(text.contains("toolchain in use: "));
    assert!(text.contains("load now: "));
    assert!(text.contains("cleanup: rm -rf "));
}

#[test]
fn the_dry_run_names_a_work_folder_that_exists_and_archives_outside_the_clone() {
    let text = dry_run();
    let line = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .unwrap_or_else(|| panic!("missing {key}: {text}"))
            .trim()
            .to_string()
    };
    let work = line("work-dir volume: ");
    // The folder existed while the script ran: a missing one makes it exit 2 (the test above).
    assert!(work.ends_with(".bf/work"), "{work}");
    let clone = line("clone: ");
    let archives = line("archives: ");
    let archives = archives.split(' ').next().unwrap();
    assert_ne!(clone, archives);
    assert!(text.contains(&format!("--archive-file {archives}/debug.tar.zst")));
    assert!(!text.contains(&format!("--archive-file {clone}/")));
}

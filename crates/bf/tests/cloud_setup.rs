//! `bf cloud setup` prints a script and does nothing else. It needs no project.

use std::process::Command;

fn bf(dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_bf"))
        .args(args)
        .current_dir(dir)
        .env("HOME", dir)
        .env("BF_STATE_HOME", dir.join("state"))
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).to_string(),
        String::from_utf8_lossy(&o.stderr).to_string(),
    )
}

fn entries(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

#[test]
fn the_script_is_printed_bare_outside_any_project_and_nothing_is_written() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (code, out, err) = bf(tmp.path(), &["cloud", "setup"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("#!/bin/sh\n"), "{out}");
    assert!(out.ends_with("bf --version\n"), "{out}");
    assert_eq!(entries(tmp.path()), 0, "the command wrote a file");
    // The script is a script the shell can read.
    let file = tmp.path().join("setup.sh");
    std::fs::write(&file, &out).unwrap();
    let sh = Command::new("sh").arg("-n").arg(&file).output().unwrap();
    assert!(sh.status.success(), "{}", String::from_utf8_lossy(&sh.stderr));
}

#[test]
fn from_source_prints_the_script_that_builds() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (code, out, err) = bf(tmp.path(), &["cloud", "setup", "--from-source"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("#!/bin/sh\n"), "{out}");
    assert!(out.contains("cargo build --release --locked -p bf"), "{out}");
    assert_eq!(entries(tmp.path()), 0, "the command wrote a file");
}

#[test]
fn the_group_has_one_command() {
    let tmp = tempfile::TempDir::new().unwrap();
    for args in [&["cloud"][..], &["cloud", "up"], &["cloud", "setup", "now"]] {
        let (code, out, err) = bf(tmp.path(), args);
        assert_eq!(code, 2, "{args:?} {out} {err}");
        assert!(format!("{out}{err}").contains("bf cloud setup"));
    }
}

/// The release workflow gives the two files of a release the names the script asks for.
#[test]
fn the_release_workflow_publishes_what_the_script_fetches() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../.github/workflows/release.yml"
    );
    let text = std::fs::read_to_string(path).unwrap();
    let target = bf::cloud::PROGRAM.strip_prefix("bf-").unwrap();
    for part in [target, "apple-darwin", bf::cloud::SUMS, "tags:"] {
        assert!(text.contains(part), "the workflow lacks `{part}`");
    }
}

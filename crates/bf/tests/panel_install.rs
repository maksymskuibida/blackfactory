//! `install.sh` copies no panel into a project, because the panel is a plugin, and prints the line that installs it.
//! It writes nothing outside the project. What it does with the copy of an earlier version is in `harness_update.rs`.

use crate::common;
use common::*;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A copy of what `install.sh` reads, taken once: `harness/claude`. Nothing of a test reads the live folders after the copy.
struct Harness {
    _tmp: tempfile::TempDir,
    root: PathBuf,
}

impl Harness {
    fn new() -> Harness {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap().join("copy");
        let live = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        fs::create_dir_all(root.join("harness")).unwrap();
        let st = Command::new("cp")
            .arg("-R")
            .arg(live.join("harness/claude"))
            .arg(root.join("harness/claude"))
            .status()
            .unwrap();
        assert!(st.success());
        Harness { _tmp: tmp, root }
    }

    fn script(&self) -> PathBuf {
        self.root.join("harness/claude/install.sh")
    }
}

fn install(h: &Harness, args: &[&str], dir: &Path) -> Out {
    let state = dir.parent().unwrap().join("state-home");
    let o = Command::new("bash")
        .arg(h.script())
        .args(args)
        .arg(dir)
        .env("BF_STATE_HOME", state)
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env(
            "BF_INSTALL_BIN",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/standin_bf_release.sh"
            ),
        )
        .output()
        .unwrap();
    Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).to_string(),
        stderr: String::from_utf8_lossy(&o.stderr).to_string(),
    }
}

/// A new git repository in a temporary folder, inside a parent that holds nothing else.
fn project() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::TempDir::new().unwrap();
    let p = fs::canonicalize(tmp.path()).unwrap().join("proj");
    fs::create_dir_all(&p).unwrap();
    git(&p, &["init", "-q", "-b", "main"]);
    (tmp, p)
}

fn panel_dir(root: &Path) -> PathBuf {
    root.join(".claude/skills/factory-panel")
}

fn files_below(dir: &Path) -> Vec<String> {
    fn walk(d: &Path, base: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, base, out);
            } else {
                out.push(p.strip_prefix(base).unwrap().to_string_lossy().to_string());
            }
        }
    }
    let mut v = vec![];
    walk(dir, dir, &mut v);
    v.sort();
    v
}

#[test]
fn no_panel_is_copied_and_the_line_that_installs_it_is_printed_once() {
    let h = Harness::new();
    let (_tmp, p) = project();
    let repository = env!("CARGO_PKG_REPOSITORY");
    let of_github = repository.strip_prefix("https://github.com/").unwrap();
    let line = format!("claude plugin install factory-panel --marketplace {of_github}");
    for _ in 0..2 {
        let o = install(&h, &[], &p);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(!panel_dir(&p).exists(), "{}", o.all());
        assert_eq!(o.stdout.matches(&line).count(), 1, "{}", o.all());
        assert!(!o.all().contains("skills/factory-panel"), "{}", o.all());
    }
}

#[test]
fn nothing_outside_the_project_is_written() {
    let h = Harness::new();
    let (tmp, p) = project();
    let before = files_below(&p.parent().unwrap().join("."))
        .into_iter()
        .filter(|f| !f.starts_with("proj/"))
        .collect::<Vec<_>>();
    let o = install(&h, &[], &p);
    assert_eq!(o.code, 0, "{}", o.all());
    let after = files_below(tmp.path())
        .into_iter()
        .filter(|f| !f.starts_with("proj/"))
        .collect::<Vec<_>>();
    assert_eq!(before, after);
}

#[test]
fn a_linked_panel_folder_stays_and_nothing_behind_it_is_touched() {
    let h = Harness::new();
    let (tmp, p) = project();
    let elsewhere = tmp.path().join("elsewhere");
    fs::create_dir_all(elsewhere.join("hooks")).unwrap();
    fs::write(elsewhere.join("hooks/hooks.json"), "{}\n").unwrap();
    fs::create_dir_all(p.join(".claude/skills")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, panel_dir(&p)).unwrap();
    let o = install(&h, &[], &p);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.stdout.matches("the whole folder stays").count(), 1, "{}", o.all());
    assert!(panel_dir(&p).is_symlink());
    assert_eq!(files_below(&elsewhere), ["hooks/hooks.json"]);
}

#[test]
fn the_script_each_test_runs_lies_under_its_temporary_folder() {
    let h = Harness::new();
    assert!(h.script().starts_with(&h.root));
    assert!(h
        .script()
        .starts_with(h._tmp.path().canonicalize().unwrap()));
    assert!(!h.script().starts_with(env!("CARGO_MANIFEST_DIR")));
}


#[test]
fn the_map_hook_is_a_stub_and_the_projects_own_hooks_stay() {
    let h = Harness::new();
    let (_tmp, p) = project();
    fs::create_dir_all(p.join(".claude")).unwrap();
    fs::write(
        p.join(".claude/settings.json"),
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo mine"}]}]}}"#,
    )
    .unwrap();
    let o = install(&h, &[], &p);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(p.join(".claude/hooks/map-stale.sh").is_file());
    let o2 = install(&h, &[], &p);
    assert_eq!(o2.code, 0, "{}", o2.all());
    assert!(o2.stdout.contains("unchanged  .claude/hooks/map-stale.sh"), "{}", o2.all());
    let v: Value = serde_json::from_str(&fs::read_to_string(p.join(".claude/settings.json")).unwrap()).unwrap();
    let cmds: Vec<String> = v["hooks"]["Stop"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|e| e["hooks"].as_array().unwrap().iter())
        .map(|x| x["command"].as_str().unwrap().to_string())
        .collect();
    assert!(cmds.contains(&"echo mine".to_string()), "{cmds:?}");
    // The engine no longer asks for the map hook: the stub only answers sessions that still hold the old entry.
    assert_eq!(cmds.iter().filter(|c| c.contains("map-stale.sh")).count(), 0, "{cmds:?}");
    assert_eq!(cmds.iter().filter(|c| c.as_str() == "bf hook stop").count(), 1, "{cmds:?}");
}

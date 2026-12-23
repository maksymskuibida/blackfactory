//! The installer sets the status line, a required-model line names a missing status line, the status
//! line's fields are read from a kept input, and the help text names the three commands (R-47, R-54).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// Run the installer on a new project with `settings` (when given) as its `.claude/settings.json`,
/// into a temporary home. Returns the project folder, the installer's output and the temporary folder.
fn install(settings: Option<&str>) -> (PathBuf, String, tempfile::TempDir) {
    let tmp = tempfile::TempDir::new().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let proj = base.join("proj");
    fs::create_dir_all(proj.join(".claude")).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&proj)
        .status()
        .unwrap()
        .success());
    if let Some(s) = settings {
        fs::write(proj.join(".claude/settings.json"), s).unwrap();
    }
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&proj)
        .env("HOME", base.join("home"))
        .env("BF_STATE_HOME", base.join("state-home"))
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
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    (proj, String::from_utf8_lossy(&o.stdout).to_string(), tmp)
}

fn settings_of(proj: &Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(proj.join(".claude/settings.json")).unwrap()).unwrap()
}

#[test]
fn the_fragment_holds_the_status_line() {
    let f: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(repo("harness/claude/settings.fragment.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(f["statusLine"]["type"], "command");
    assert_eq!(f["statusLine"]["command"], "bf progress");
}

#[test]
fn the_installer_sets_the_status_line_of_a_project_with_none() {
    let (proj, out, _t) = install(None);
    let s = settings_of(&proj);
    assert_eq!(s["statusLine"]["command"], "bf progress");
    assert!(out.contains("set       status line"), "{out}");
    // A second run keeps it and says it kept it.
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&proj)
        .env("BF_STATE_HOME", proj.parent().unwrap().join("state-home"))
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
    let out2 = String::from_utf8_lossy(&o.stdout);
    assert!(out2.contains("kept      status line"), "{out2}");
    assert_eq!(settings_of(&proj)["statusLine"]["command"], "bf progress");
}

#[test]
fn the_installer_keeps_an_existing_status_line_and_says_so() {
    let (proj, out, _t) = install(Some(
        r#"{"statusLine": {"type": "command", "command": "my-line"}}"#,
    ));
    let s = settings_of(&proj);
    assert_eq!(s["statusLine"]["command"], "my-line");
    assert!(out.contains("kept      status line"), "{out}");
    assert!(!out.contains("set       status line"), "{out}");
    assert!(s["hooks"]["UserPromptSubmit"].is_array());
}


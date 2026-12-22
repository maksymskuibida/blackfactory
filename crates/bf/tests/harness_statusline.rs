//! The installer sets the status line, a required-model line names a missing status line, the status
//! line's fields are read from a kept input, and the help text names the three commands (R-47, R-54).

mod common;
use common::*;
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

#[test]
fn a_status_line_input_of_a_session_reaches_the_state_after_the_installer() {
    let (proj, _out, _t) = install(None);
    let cmd = settings_of(&proj)["statusLine"]["command"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(cmd, "bf progress");
    let fx = Fx::new();
    let input = fs::read_to_string(repo("crates/bf/tests/fixtures/statusline_input.json")).unwrap();
    // The command of the settings is `bf progress`: run it with the input on stdin.
    let args: Vec<&str> = cmd.split_whitespace().skip(1).collect();
    fx.bf_stdin(&fx.root, &args, &input);
    let state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(fx.root.join(".bf/session-state.json")).unwrap())
            .unwrap();
    let s = &state["0b6f1c3e-aaaa-bbbb-cccc-1234567890ab"];
    assert_eq!(s["share"], 20.0);
    assert_eq!(s["model_id"], "claude-opus-5-5");
    assert_eq!(s["model_name"], "Opus 5.5");
    assert_eq!(s["effort"], "high");
}

#[test]
fn a_required_model_line_with_no_status_line_names_it_and_the_step() {
    let fx = Fx::new();
    let o = fx.human("Required model: Opus 5.5 High\nstart");
    let j: serde_json::Value = serde_json::from_str(o.stdout.trim()).expect(&o.stdout);
    assert_eq!(j["decision"], "block");
    let r = j["reason"].as_str().unwrap();
    assert!(r.contains("status line"), "{r}");
    assert!(r.contains("install.sh"), "{r}");
    assert!(r.contains("bf progress"), "{r}");
    assert!(r.contains("start"), "{r}");
}

#[test]
fn the_refusal_repeats_a_message_of_several_lines_with_its_line_breaks() {
    let fx = Fx::new();
    let msg = "first line\n\nsecond\nthird";
    let o = fx.human(&format!("Required model: Opus 5.5 High\n{msg}"));
    let j: serde_json::Value = serde_json::from_str(o.stdout.trim()).expect(&o.stdout);
    let r = j["reason"].as_str().unwrap();
    assert!(r.ends_with(msg), "{r:?}");
}

#[test]
fn the_kept_input_gives_the_model_the_share_and_the_effort() {
    let fx = Fx::new();
    let input = fs::read_to_string(repo("crates/bf/tests/fixtures/statusline_input.json")).unwrap();
    fx.bf_stdin(&fx.root, &["progress"], &input);
    assert_eq!(fx.human("Required model: Opus 5.5 High\nwork").stdout, "");
}

#[test]
fn the_help_text_names_scan_preset_and_uiux_coverage() {
    let fx = Fx::new();
    let h = fx.must(&["--help"]).stdout;
    for needle in [
        "`bf scan secrets|licences` runs a scan",
        "`bf preset list|fill` lists the legal presets",
        "`bf uiux coverage <check>` prints the state of every step",
    ] {
        assert!(h.contains(needle), "{needle}\n{h}");
    }
}

#[test]
fn the_engine_document_and_the_harness_name_the_three_commands() {
    // The conductor's skill and lawyer.md no longer name them: the engine document and the settings
    // fragment (the forms the guard allows) hold all three, and each kind's skill names the ones it uses.
    for file in ["docs/engine.md", "harness/claude/settings.fragment.json"] {
        let t = fs::read_to_string(repo(file)).unwrap();
        for n in ["bf preset", "bf scan", "bf uiux coverage"] {
            assert!(t.contains(n), "{file} should contain `{n}`");
        }
    }
    for (file, n) in [
        (
            "harness/claude/skills/verify-uiux/SKILL.md",
            "bf uiux coverage",
        ),
        (
            "harness/claude/skills/legal-design/SKILL.md",
            "fill the preset for it",
        ),
    ] {
        let t = fs::read_to_string(repo(file)).unwrap();
        assert!(t.contains(n), "{file} should contain `{n}`");
    }
    for file in ["docs/first-run.md", "harness/claude/README.md"] {
        let t = fs::read_to_string(repo(file)).unwrap();
        assert!(t.contains("status line"), "{file}");
    }
}

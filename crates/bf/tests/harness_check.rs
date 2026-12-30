//! `bf harness check`: the project's `.claude` folder against the set this engine ships. The check reads and
//! says; it changes nothing and exits 0 whether the harness is current or not.
//!
//! The installed side is made by the shipped installer, run on a fresh temporary project with its home and
//! state folders in the same temporary tree, as the installer tests do.

use crate::common;

use common::Fx;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const STAND_IN_BF: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/standin_bf_release.sh"
);

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn project() -> Fx {
    let fx = Fx::new_real();
    if !fx.root.join(".git").exists() {
        assert!(Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&fx.root)
            .status()
            .unwrap()
            .success());
    }
    fx
}

fn install(fx: &Fx) {
    install_at(fx, &fx.root);
}

fn install_at(fx: &Fx, dir: &Path) {
    install_with(fx, dir, &[]);
}

/// The same with the human's yes to replace what was changed by hand.
fn install_replacing(fx: &Fx, dir: &Path) {
    install_with(fx, dir, &common::replacing(&dir.join(".claude")));
}

fn install_with(fx: &Fx, dir: &Path, answer: &[String]) {
    let home = fx.state_base.parent().unwrap().join("install-home");
    fs::create_dir_all(&home).unwrap();
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .args(answer)
        .arg(dir)
        .env("HOME", &home)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", STAND_IN_BF)
        .output()
        .unwrap();
    assert_eq!(
        o.status.code(),
        Some(0),
        "the installer failed: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

fn check(fx: &Fx) -> Value {
    fx.must(&["harness", "check", "--json"]).json()
}

fn names(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_project_with_nothing_installed_is_missing_everything() {
    let fx = project();
    let v = check(&fx);
    assert_eq!(v["current"], false);
    let total = v["files_checked"].as_u64().unwrap() as usize;
    assert!(total > 50, "the shipped set is listed: {total}");
    let missing = names(&v, "missing");
    assert_eq!(missing.len(), total);
    assert!(missing.contains(&"agents/judge.md".to_string()));
    assert!(missing.contains(&"skills/factory/SKILL.md".to_string()));
    assert_eq!(v["settings_readable"], false);
    assert!(!v["hooks_missing"].as_array().unwrap().is_empty());
    assert!(!v["allow_missing"].as_array().unwrap().is_empty());
    let text = fx.must(&["harness", "check"]).stdout;
    assert!(text.contains("not current"), "{text}");
    assert!(text.contains("Missing: agents/judge.md"), "{text}");
    assert!(!fx.root.join(".claude").exists(), "the check wrote nothing");
}

#[test]
fn a_project_the_installer_filled_is_current() {
    let fx = project();
    install(&fx);
    let v = check(&fx);
    assert_eq!(v["current"], true, "{v}");
    for key in ["missing", "differs", "retired_present", "allow_missing"] {
        assert!(v[key].as_array().unwrap().is_empty(), "{key}: {v}");
    }
    assert_eq!(v["status_line_missing"], false);
    let text = fx.must(&["harness", "check"]).stdout;
    assert!(text.contains("is current"), "{text}");
}

#[test]
fn an_edited_installed_file_differs() {
    let fx = project();
    install(&fx);
    let file = fx.root.join(".claude/agents/judge.md");
    let mut text = fs::read_to_string(&file).unwrap();
    text.push_str("\nAn edit of the project.\n");
    fs::write(&file, text).unwrap();
    let v = check(&fx);
    assert_eq!(v["current"], false);
    assert_eq!(names(&v, "differs"), vec!["agents/judge.md"]);
    assert!(names(&v, "missing").is_empty());
    let text = fx.must(&["harness", "check"]).stdout;
    assert!(
        text.contains("Differs from the shipped file: agents/judge.md"),
        "{text}"
    );
}

/// The model and the effort of a role are the human's, so a file that differs in those lines of its head is current.
#[test]
fn an_agent_file_with_another_model_and_effort_is_current() {
    let fx = project();
    install(&fx);
    let file = fx.root.join(".claude/agents/judge.md");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replacen("model: opus\n", "model: sonnet\neffort: low\n", 1)).unwrap();
    let v = check(&fx);
    assert_eq!(v["current"], true, "{v}");
    // Another line of the head is the role's own.
    fs::write(&file, text.replacen("tools: ", "tools: Write, ", 1)).unwrap();
    assert_eq!(names(&check(&fx), "differs"), vec!["agents/judge.md"]);
}

#[test]
fn a_file_of_an_older_harness_is_named_as_one_to_remove() {
    let fx = project();
    install(&fx);
    let old = fx.root.join(".claude/agents/builder.md");
    fs::write(&old, "an old role file").unwrap();
    common::list_as_written(&fx.root.join(".claude"), &["agents/builder.md".into()]);
    let v = check(&fx);
    assert_eq!(v["current"], false);
    assert_eq!(names(&v, "retired_present"), vec!["agents/builder.md"]);
    assert!(old.exists(), "the check removed nothing");
    let text = fx.must(&["harness", "check"]).stdout;
    assert!(
        text.contains("must be gone: agents/builder.md"),
        "{text}"
    );
}

#[test]
fn a_missing_hook_in_the_settings_is_named() {
    let fx = project();
    install(&fx);
    fs::write(fx.root.join(".claude/settings.json"), "{}").unwrap();
    let v = check(&fx);
    assert_eq!(v["current"], false);
    assert_eq!(v["settings_readable"], true);
    assert!(!v["hooks_missing"].as_array().unwrap().is_empty());
    assert_eq!(v["status_line_missing"], true);
}

#[test]
fn another_subcommand_is_refused_with_the_four_parts() {
    let fx = project();
    let o = fx.refused(&["harness", "update"]);
    assert!(o.stderr.contains("bf harness check"), "{}", o.stderr);
    fx.refused(&["harness"]);
}

/// What `bf hook start` prints in a project whose `.claude` holds these files.
fn start_says(files: &[(&str, &str)]) -> String {
    let fx = Fx::new().light();
    for (rel, text) in files {
        let path = fx.root.join(".claude").join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let payload = serde_json::json!({"cwd": fx.root, "session_id": "sess-1"}).to_string();
    fx.bf_env(
        &fx.root,
        &["hook", "start"],
        &payload,
        &[("BF_TEST_OLD_FLOW", "0")],
    )
    .stdout
}

#[test]
fn a_harness_from_before_the_list_is_told_at_the_start_when_it_is_out_of_date() {
    let hooked = r#"{"hooks":{"SessionStart":[{"hooks":[{"command":"bf hook start"}]}]}}"#;
    for name in ["settings.json", "settings.local.json"] {
        let said = start_says(&[(name, hooked)]);
        assert!(said.contains("out of date"), "{name}: {said}");
    }
    let own = r#"{"hooks":{"SessionStart":[{"hooks":[{"command":"my-tool start"}]}]}}"#;
    let said = start_says(&[("settings.json", own), ("agents/mine.md", "my own\n")]);
    assert!(!said.contains("out of date"), "{said}");
    // A file of the project's own at a path of an earlier flow says nothing of a harness.
    let said = start_says(&[("agents/designer.md", "my own designer\n")]);
    assert!(!said.contains("out of date"), "{said}");
}

#[test]
fn a_file_of_your_own_with_the_name_of_an_old_one_does_not_make_the_harness_old() {
    let fx = project();
    install(&fx);
    fs::write(fx.root.join(".claude/agents/designer.md"), "my own designer\n").unwrap();
    let v = check(&fx);
    assert!(names(&v, "retired_present").is_empty(), "{v}");
    assert_eq!(v["current"], true, "{v}");
}

/// Sets the time limit of the hook for the end of a turn in the installed settings.
fn set_stop_limit(fx: &Fx, limit: u64) {
    let path = fx.root.join(".claude/settings.json");
    let mut s: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    s["hooks"]["Stop"][0]["hooks"][0]["timeout"] = limit.into();
    fs::write(path, s.to_string()).unwrap();
}

fn stop_limit(fx: &Fx) -> u64 {
    let text = fs::read_to_string(fx.root.join(".claude/settings.json")).unwrap();
    let s: Value = serde_json::from_str(&text).unwrap();
    s["hooks"]["Stop"][0]["hooks"][0]["timeout"].as_u64().unwrap()
}

#[test]
fn a_hook_with_a_shorter_time_limit_is_named_and_the_installer_raises_it() {
    let fx = project();
    install(&fx);
    let wanted = stop_limit(&fx);
    set_stop_limit(&fx, 30);
    let v = check(&fx);
    assert_eq!(v["current"], false, "{v}");
    assert_eq!(v["hooks_short_limit"][0]["limit"], 30, "{v}");
    assert_eq!(v["hooks_short_limit"][0]["wanted"], wanted, "{v}");
    assert!(v["hooks_missing"].as_array().unwrap().is_empty(), "{v}");
    let text = fx.must(&["harness", "check"]).stdout;
    assert!(text.contains("is 30 s and must be at least"), "{text}");
    // Somebody set the shorter one, so it stays until the human says so.
    install(&fx);
    assert_eq!(stop_limit(&fx), 30);
    install_replacing(&fx, &fx.root);
    assert_eq!(stop_limit(&fx), wanted);
    assert_eq!(check(&fx)["current"], true);
    // A longer limit is the person's choice.
    set_stop_limit(&fx, wanted * 2);
    assert_eq!(check(&fx)["current"], true);
    install(&fx);
    assert_eq!(stop_limit(&fx), wanted * 2);
}

const OLD_HOOKS: &str =
    r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"bf hook start"}]}]}}"#;

/// A project with an old harness in its commit, a linked worktree made of that commit at `at`, and the new
/// harness installed in the main checkout alone.
fn worktree_with_the_old_harness(fx: &Fx, at: &str) -> PathBuf {
    let claude = fx.root.join(".claude");
    fs::create_dir_all(claude.join("skills/factory")).unwrap();
    fs::write(claude.join("settings.json"), OLD_HOOKS).unwrap();
    fs::write(claude.join("skills/factory/SKILL.md"), "the old skill\n").unwrap();
    fx.commit_all("the old harness");
    common::git(&fx.root, &["worktree", "add", "-q", at, "-b", "side"]);
    install_replacing(fx, &fx.root);
    fs::canonicalize(fx.root.join(at)).unwrap()
}

/// What the hook at the start of a session says to a session in `dir`.
fn start_in(fx: &Fx, dir: &Path) -> String {
    let payload = serde_json::json!({"cwd": dir, "session_id": "sess-1"}).to_string();
    fx.bf_env(dir, &["hook", "start"], &payload, &[("BF_TEST_OLD_FLOW", "0")])
        .stdout
}

#[test]
fn a_linked_worktree_is_checked_by_its_own_folder() {
    for at in [".claude/worktrees/w1", "../side"] {
        let fx = project();
        let wt = worktree_with_the_old_harness(&fx, at);
        let shown = wt.to_string_lossy().to_string();
        assert_eq!(check(&fx)["current"], true);
        // Also from a folder below the worktree's top.
        for dir in [wt.clone(), wt.join(".claude/skills")] {
            let v = fx.must_in(&dir, &["harness", "check", "--json"]).json();
            assert_eq!(v["current"], false, "{v}");
            assert_eq!(v["folder"], shown.as_str());
            assert!(names(&v, "missing").contains(&"agents/migrator.md".to_string()));
            assert_eq!(names(&v, "differs"), vec!["skills/factory/SKILL.md"]);
            assert!(!v["hooks_missing"].as_array().unwrap().is_empty());
        }
        let text = fx.must_in(&wt, &["harness", "check"]).stdout;
        let command = format!("install.sh --update --engine \"$(command -v bf)\" {shown}`");
        assert!(text.contains(&command), "{text}");
        let said = start_in(&fx, &wt);
        assert!(said.contains(&format!("{shown} is out of date")), "{said}");
        assert!(!start_in(&fx, &fx.root).contains("out of date"));
        // The step the check names brings the worktree up to date and says nothing of the main checkout.
        install_replacing(&fx, &wt);
        let v = fx.must_in(&wt, &["harness", "check", "--json"]).json();
        assert_eq!(v["current"], true, "{v}");
        assert!(!start_in(&fx, &wt).contains("out of date"));
        fs::remove_file(fx.root.join(".claude/agents/migrator.md")).unwrap();
        assert_eq!(names(&check(&fx), "missing"), vec!["agents/migrator.md"]);
        let v = fx.must_in(&wt, &["harness", "check", "--json"]).json();
        assert_eq!(v["current"], true, "{v}");
    }
}

/// A branch from before the project became a workspace, and one that git tracks no `factory/` on, have no
/// workspace file. The worktree is still the project's own copy, for the check and for the installer.
#[test]
fn a_worktree_without_the_workspace_file_is_checked_and_installed() {
    let fx = project();
    fs::write(fx.root.join(".git/info/exclude"), "/factory/\n").unwrap();
    common::git(&fx.root, &["rm", "-rq", "--cached", "--ignore-unmatch", "factory"]);
    let wt = worktree_with_the_old_harness(&fx, ".claude/worktrees/w1");
    assert!(!wt.join("factory").exists());
    fs::write(fx.root.join("factory/workspace.toml"), "").unwrap();
    let v = fx.must_in(&wt, &["harness", "check", "--json"]).json();
    assert_eq!(v["current"], false, "{v}");
    assert_eq!(v["folder"], wt.to_string_lossy().as_ref());
    install_replacing(&fx, &wt);
    let v = fx.must_in(&wt, &["harness", "check", "--json"]).json();
    assert_eq!(v["current"], true, "{v}");
}

/// A worktree of a code repository is no copy of the workspace: the workspace's harness is the one checked.
#[test]
fn a_worktree_of_a_code_repository_is_checked_by_the_workspace() {
    let fx = Fx::workspace_real(&["app"]);
    let repo = fx.repo_dir("app");
    let wt = fx.root.join("code/wt");
    common::git(&repo, &["worktree", "add", "-q", &wt.to_string_lossy(), "-b", "side"]);
    let v = fx.must_in(&wt, &["harness", "check", "--json"]).json();
    assert_eq!(v["folder"], fx.root.to_string_lossy().as_ref());
}

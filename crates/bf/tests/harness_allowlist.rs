//! The harness ships narrow allow rules for routine factory commands, the installer merges them into a
//! project's settings without removing anything, and no rule opens a shell, the network or a human decision.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn fragment_allow() -> Vec<String> {
    let f: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(repo("harness/claude/settings.fragment.json")).unwrap(),
    )
    .unwrap();
    f["permissions"]["allow"]
        .as_array()
        .expect("the fragment has permissions.allow")
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

/// The command inside `Bash(...)`, or None for a rule of another tool.
fn bash_command(rule: &str) -> Option<&str> {
    rule.strip_prefix("Bash(")?.strip_suffix(')')
}

#[test]
fn the_fragment_allows_the_routine_factory_commands() {
    let allow = fragment_allow();
    for want in [
        "Bash(bf status *)",
        "Bash(bf progress *)",
        "Bash(bf gate list *)",
        "Bash(bf verdict give *)",
        "Bash(bf check list *)",
        "Bash(bf verify run *)",
        "Bash(bf cleanup add *)",
        "Bash(git status *)",
        "Bash(git diff *)",
        "Bash(cargo nextest run *)",
    ] {
        assert!(allow.iter().any(|r| r == want), "missing allow rule {want}");
    }
    // The one prompt that shows the command of a check before it is registered.
    assert!(!allow.iter().any(|r| r.contains("bf check add") || r.contains("bf check *")));
}

/// The forms of `bf intent`, `bf repo`, `bf judge` and `bf audit` that only read run without a question. A rule that ends with
/// a star takes every option, so none of its form may write, and the engine refuses each that the form does not take.
#[test]
fn the_reading_forms_are_allowed_and_take_no_option_that_writes() {
    use bf::base::forms::FORMS;
    let allow = fragment_allow();
    let has = |rule: &str| allow.iter().any(|r| r == rule);
    for (call, reads) in [
        ("intent list", &["all", "all-spaces"][..]),
        ("repo list", &[]),
        ("audit", &[]),
    ] {
        assert!(has(&format!("Bash(bf {call} *)")), "{call}");
        let form = FORMS.iter().find(|f| f.call() == call).unwrap();
        assert_eq!((form.options, form.unlisted), (reads, &[][..]), "{call}");
    }
    // With a mode, or with a quote, it sets one.
    assert!(has("Bash(bf judge mode)") && has("Bash(bf judge mode --json)"));
    for rule in &allow {
        for word in ["bf judge mode *", "bf judge *", "bf intent *", "bf intent use", "bf intent new", "bf repo *", "bf repo add", "bf repo sync"] {
            assert!(!rule.contains(word), "{rule}");
        }
    }
}

#[test]
fn no_allow_rule_is_broad_or_takes_a_human_decision() {
    let allow = fragment_allow();
    assert!(!allow.is_empty());
    let mut seen = std::collections::HashSet::new();
    for rule in &allow {
        assert!(seen.insert(rule), "duplicate allow rule {rule}");
        let cmd = bash_command(rule).unwrap_or_else(|| panic!("not a narrow Bash rule: {rule}"));
        let words: Vec<&str> = cmd.split_whitespace().collect();
        // A program and at least one fixed word before any wildcard.
        assert!(words.len() >= 2, "too broad: {rule}");
        assert!(
            !words[0].contains('*') && !words[1].contains('*'),
            "wildcard in the program or subcommand: {rule}"
        );
        assert!(
            !cmd.contains(':'),
            "legacy prefix form, use a trailing space and star: {rule}"
        );
        // Only the engine, read-only git and the Rust toolchain.
        assert!(
            ["bf", "git", "cargo", "rustfmt"].contains(&words[0]),
            "program not on the list: {rule}"
        );
        if words[0] == "git" {
            assert!(
                [
                    "status",
                    "diff",
                    "log",
                    "show",
                    "rev-parse",
                    "ls-files",
                    "merge-base",
                    "blame",
                    "branch"
                ]
                .contains(&words[1]),
                "git subcommand that is not read-only: {rule}"
            );
            if words[1] == "branch" {
                assert_eq!(cmd, "git branch --show-current", "{rule}");
            }
        }
        if words[0] == "cargo" {
            assert!(
                ["build", "check", "test", "nextest", "fmt", "clippy"].contains(&words[1]),
                "cargo subcommand not on the list: {rule}"
            );
            if words[1] == "fmt" {
                assert_eq!(
                    words.get(2),
                    Some(&"--check"),
                    "cargo fmt writes files: {rule}"
                );
            }
        }
        if words[0] == "rustfmt" {
            assert_eq!(words[1], "--check", "rustfmt writes files: {rule}");
        }
        if words[0] == "bf" {
            let sub = words[1..].join(" ");
            for human in [
                "gate approve",
                "gate reject",
                "gate skip",
                "amend approve",
                "unit release",
                "policy accept",
                "head accept",
                "test-mode",
                "checks set",
                "roles lift",
                "checkpoint sync",
                "review finding",
                "review release",
                "mockup settle",
                "human-turn",
                "hook",
                "guard",
                "init",
                "clean",
                "run",
            ] {
                assert!(
                    sub != human && !sub.starts_with(&format!("{human} ")),
                    "a human or hook command is allowed: {rule}"
                );
            }
        }
        for bad in [".bf", "factory/", "policy.toml", "&&", ";", "|", "$(", "`"] {
            assert!(!cmd.contains(bad), "allow rule names {bad}: {rule}");
        }
    }
}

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

fn allow_of(proj: &Path) -> Vec<String> {
    let s: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(proj.join(".claude/settings.json")).unwrap())
            .unwrap();
    s["permissions"]["allow"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_installer_adds_the_allow_rules_and_keeps_the_project_s_own() {
    let (proj, _out, _t) = install(Some(
        r#"{"permissions": {"allow": ["Bash(make lint)"], "deny": []}}"#,
    ));
    let allow = allow_of(&proj);
    assert_eq!(
        allow[0], "Bash(make lint)",
        "the project's own rule is kept first"
    );
    for rule in fragment_allow() {
        assert_eq!(
            allow.iter().filter(|r| **r == rule).count(),
            1,
            "{rule} installed once"
        );
    }
    // A second run adds nothing.
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&proj)
        .env("HOME", proj.parent().unwrap().join("home"))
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
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(allow_of(&proj), allow);
}

#[test]
fn the_installer_refuses_an_allow_list_that_is_not_a_list() {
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
    fs::write(
        proj.join(".claude/settings.json"),
        r#"{"permissions": {"allow": "Bash(*)"}}"#,
    )
    .unwrap();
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
    assert!(!o.status.success());
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("'permissions.allow'"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

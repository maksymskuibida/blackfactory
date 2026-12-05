//! The harness's side of the human-absent flag (R-72, R-73, R-74, D-93): the command file, its install,
//! the skill's reference file, the judge's role file and the documents. Each test reads the shipped text.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn read(rel: &str) -> String {
    fs::read_to_string(repo(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn the_command_file_is_shipped_in_both_forms_and_the_model_cannot_start_it() {
    for rel in [
        "harness/claude/commands/factory/human-absent.md",
        "harness/claude/commands/human-absent.md",
    ] {
        let t = read(rel);
        let head: Vec<&str> = t.lines().take(4).collect();
        assert_eq!(head[0], "---", "{rel}");
        assert!(t.contains("disable-model-invocation: true"), "{rel}");
        let body: Vec<&str> = t
            .split("---")
            .nth(2)
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect();
        assert_eq!(body.len(), 1, "{rel} holds one line");
    }
    assert_eq!(
        read("harness/claude/commands/factory/human-absent.md"),
        read("harness/claude/commands/human-absent.md")
    );
}

#[test]
fn the_adapter_lists_both_names() {
    let a = read("harness/claude/adapter.toml");
    assert!(a.contains(r#"absent_commands = ["/factory:human-absent", "/human-absent"]"#));
}

#[test]
fn the_installer_writes_the_command_in_both_places_and_names_it() {
    let tmp = tempfile::TempDir::new().unwrap();
    let proj = fs::canonicalize(tmp.path()).unwrap().join("proj");
    fs::create_dir_all(&proj).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&proj)
        .status()
        .unwrap()
        .success());
    let o = Command::new("bash")
        .arg(repo("harness/claude/install.sh"))
        .arg(&proj)
        .env("BF_STATE_HOME", tmp.path().join("state-home"))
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
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("/factory:human-absent"), "{out}");
    for rel in [
        ".claude/commands/factory/human-absent.md",
        ".claude/commands/human-absent.md",
    ] {
        let t = fs::read_to_string(proj.join(rel)).unwrap();
        assert!(t.contains("disable-model-invocation: true"), "{rel}");
    }
}

#[test]
fn the_skill_names_every_directive_and_command_the_checkpoint_adds() {
    let skill = read("harness/claude/skills/factory/SKILL.md");
    assert!(skill.contains("`absent.md`"));
    let t = read("harness/claude/skills/factory/absent.md");
    for needle in [
        "bf absent status",
        "bf next",
        "bf ask",
        "--repair",
        "--from-design",
        "withdraw-repair",
        "bf amend withdraw",
        "bf record remove",
        "judge-block",
        "bf unit unblock",
        "bf amend seen",
        "stay absent",
        "`yes`",
        "next-step box",
    ] {
        assert!(t.contains(needle), "absent.md lacks `{needle}`");
    }
}

#[test]
fn no_skill_file_or_role_file_is_over_two_hundred_lines() {
    for rel in [
        "harness/claude/skills/factory/SKILL.md",
        "harness/claude/skills/factory/absent.md",
        "harness/claude/agents/repair-judge.md",
    ] {
        assert!(read(rel).lines().count() <= 200, "{rel}");
    }
}

#[test]
fn the_judge_role_file_has_its_absent_section_above_the_worker_rules() {
    let t = read("harness/claude/agents/repair-judge.md");
    let a = t.find("## Mode `absent`").expect("the section");
    let w = t.find("## Worker rules").expect("worker rules");
    assert!(a < w);
    assert!(t.contains("No script reads a title or a text"));
    assert!(t.contains("`ask`"));
}

#[test]
fn the_documents_describe_the_flag() {
    let e = read("docs/engine.md");
    for needle in [
        "bf absent status",
        "bf record remove",
        "`judge_turns`",
        "`judge_scope_percent`",
        "withdraw-repair",
    ] {
        assert!(e.contains(needle), "engine.md lacks {needle}");
    }
    let u = read("docs/using.md");
    for needle in ["/factory:human-absent", "bf absent status", "stay absent"] {
        assert!(u.contains(needle), "using.md lacks {needle}");
    }
}

#[test]
fn the_skill_says_what_to_do_on_judge_findings_and_the_role_file_holds_its_findings_section() {
    let t = read("harness/claude/skills/factory/absent.md");
    for needle in [
        "`judge-findings`",
        "a subagent of type `repair-judge`",
        "Never start a second judge for the same findings",
        "--seen-judged",
    ] {
        assert!(t.contains(needle), "absent.md lacks {needle}");
    }
    let r = read("harness/claude/agents/repair-judge.md");
    let f = r.find("## Findings").expect("the findings section");
    let w = r.find("## Worker rules").expect("worker rules");
    assert!(f < w);
    for needle in [
        "--judge --list",
        "`accept`",
        "`keep`",
        "--judge --file -",
        "When unsure",
    ] {
        assert!(r[f..w].contains(needle), "findings section lacks {needle}");
    }
    assert!(r.lines().count() <= 200);
}

#[test]
fn the_documents_describe_the_judges_accept_of_findings() {
    let e = read("docs/engine.md");
    for needle in [
        "`judge-findings`",
        "`finding.judge.seen`",
        "`judged_unseen`",
        "`--seen-judged`",
    ] {
        assert!(e.contains(needle), "engine.md lacks {needle}");
    }
    let u = read("docs/using.md");
    assert!(u.contains("never accepts a high or critical finding"));
}

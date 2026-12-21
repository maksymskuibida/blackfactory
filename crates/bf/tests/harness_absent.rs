//! The harness's side of the human-absent flag (R-72, R-73, R-74, D-93): the command file, its install,
//! the skill's reference file, the judge's role file and skill and the documents. Each test reads the shipped text.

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
        "judge-block",
        "bf unit unblock",
        "bf amend seen",
        "I'm here",
        "Ask nothing",
        "next-step box",
    ] {
        assert!(t.contains(needle), "absent.md lacks `{needle}`");
    }
    // `amendments.md` holds the removal of a checkpoint record that was put by mistake.
    let amendments = read("harness/claude/skills/factory/amendments.md");
    assert!(amendments.contains("bf record remove"));
}

#[test]
fn no_skill_file_or_role_file_is_over_two_hundred_lines() {
    for rel in [
        "harness/claude/skills/factory/SKILL.md",
        "harness/claude/skills/factory/absent.md",
        "harness/claude/agents/judge.md",
        "harness/claude/skills/judge-verdict/SKILL.md",
    ] {
        assert!(read(rel).lines().count() <= 200, "{rel}");
    }
}

#[test]
fn the_judge_skill_holds_the_absent_mode_and_the_role_file_keeps_its_worker_rules_last() {
    // The role file says the kind of judging comes from the claim; the mode `absent` is in the skill.
    let role = read("harness/claude/agents/judge.md");
    assert!(role.contains("## Worker rules"));
    assert!(!role.contains("## Mode `absent`"));
    let t = read("harness/claude/skills/judge-verdict/SKILL.md");
    assert!(t.contains("in the mode `absent`"));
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
    for needle in ["/factory:human-absent", "bf absent status", "I'm here"] {
        assert!(u.contains(needle), "using.md lacks {needle}");
    }
}

#[test]
fn the_skill_says_what_to_do_on_judge_findings_and_the_judge_skill_holds_its_findings_step() {
    let t = read("harness/claude/skills/factory/absent.md");
    for needle in [
        "`judge-findings`",
        "Never start a second judge for the same findings",
        "--seen-judged",
        "Starting the judge is mandatory",
    ] {
        assert!(t.contains(needle), "absent.md lacks {needle}");
    }
    // The conductor starts the judge the directive names, as the four-file harness's `judge` role.
    assert!(t.contains("start the judge the directive names"));
    let r = read("harness/claude/skills/judge-verdict/SKILL.md");
    let f = r.find("4. Findings judge").expect("the findings step");
    let w = r.find("5. Release judge").expect("the release step");
    assert!(f < w);
    for needle in ["`accept`", "`fix`", "`keep`"] {
        assert!(r[f..w].contains(needle), "findings step lacks {needle}");
    }
    assert!(r.contains("--judge --list"));
    assert!(r.contains("--file - --token <token> --model <model>"));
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

//! The conductor's skill, the implementer's role file and the build skill and the engine document say how the repair judge and a
//! checkpoint fix's requests for files work (R-69, R-70, R-71, D-90). Each test reads the shipped text.

use std::fs;
use std::path::{Path, PathBuf};

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn read(rel: &str) -> String {
    fs::read_to_string(repo(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn skill_all() -> String {
    let dir = repo("harness/claude/skills/factory");
    let mut names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    names.sort();
    names
        .iter()
        .map(|p| fs::read_to_string(p).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

fn has(text: &str, what: &str, needles: &[&str]) {
    for n in needles {
        assert!(text.contains(n), "{what} should contain `{n}`");
    }
}

#[test]
fn the_skill_says_when_to_start_the_judge() {
    has(
        &skill_all(),
        "the skill",
        &[
            "`judge-repair`",
            "the type the directive's `agent` field names",
            "without stopping and without asking",
            "--from-design",
            "ends with no verdict taken",
            "Never start a second judge for that repair",
            "bf amend seen",
            "X-104, X-105 and X-106",
            "X-114, X-115 and X-116",
            "X-119, X-120 and X-121",
            "`tests`, `full_suite`, `heavy` or PL-1",
        ],
    );
}

/// The directive's `agent` field names the type to start (`judge` with the four files, `repair-judge` with
/// the old harness), so no file of the skill names the old agent type as a type. The bare name stays: the
/// table of kinds in `roles.md` lists it.
#[test]
fn the_skill_names_no_agent_type_repair_judge() {
    let all = skill_all();
    for old in ["type repair-judge", "type `repair-judge`"] {
        assert!(!all.contains(old), "the skill should not contain `{old}`");
    }
}

#[test]
fn the_skill_says_what_to_run_on_a_checkpoint_fix() {
    has(
        &skill_all(),
        "the skill",
        &[
            "bf checkpoint fix <K> --open",
            "a fix builder may change a file outside the lists, and its reviewer is shown that file",
            "--accept low",
        ],
    );
}

#[test]
fn the_builder_changes_files_of_a_checkpoint_fix_and_says_why() {
    has(
        &read("harness/claude/agents/implementer.md"),
        "implementer.md",
        &["a file outside the list needs its reason in your report"],
    );
    has(
        &read("harness/claude/skills/build-unit/SKILL.md"),
        "build-unit",
        &[
            "each file outside the unit's list with its reason",
            "The result `gap` is only for the fix of a checkpoint",
        ],
    );
    has(
        &read("harness/claude/skills/factory/checkpoint.md"),
        "checkpoint.md",
        &["its builder may write any unprotected file in the checkpoint's copy"],
    );
}

#[test]
fn the_engine_document_describes_the_judge_and_the_fix_path() {
    has(
        &read("docs/engine.md"),
        "engine.md",
        &[
            "**The judged plan repair (D-90).**",
            "`judge_scope_percent`",
            "`judge_chain_waves`",
            "amend.judge.failed",
            "repair_judge",
            "trusts it and cannot check it",
            "bf amend seen",
            "**The checkpoint fix's path in R-70.**",
            "saves its work",
        ],
    );
}

#[test]
fn the_touched_skill_files_stay_under_the_line_target() {
    for rel in [
        "harness/claude/skills/factory/SKILL.md",
        "harness/claude/skills/factory/checkpoint.md",
        "harness/claude/skills/factory/repair.md",
        "harness/claude/agents/implementer.md",
        "harness/claude/skills/build-unit/SKILL.md",
    ] {
        let n = read(rel).lines().count();
        assert!(n <= 200, "{rel} has {n} lines");
    }
}

//! The conductor's release of a blocked unit and the automatic sync are told in the shipped
//! documents. Each test reads the text and checks the lines the unit promises.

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

fn has(text: &str, what: &str, needles: &[&str]) {
    for n in needles {
        assert!(text.contains(n), "{what} should contain `{n}`");
    }
}

#[test]
fn build_loop_has_judge_block_with_its_three_commands() {
    let t = read("harness/claude/skills/factory/build-loop.md");
    has(
        &t,
        "build-loop.md",
        &[
            "`judge-block`",
            "bf unit unblock <U> --why",
            "bf unit unblock <U> --wait --why",
            "bf unit unblock <U> --human --why",
            "when in doubt choose `--wait`",
            "sync_conflicts",
            "two conductor releases",
        ],
    );
}

#[test]
fn skill_holds_the_approved_unblock_sentence() {
    // The conductor's skill now says it in rule 6: the release stays the human's, the unblock is the conductor's.
    let t = read("harness/claude/skills/factory/SKILL.md");
    has(
        &t,
        "SKILL.md",
        &[
            "`bf unit release`",
            "`bf unit unblock <U> --why \"...\"` is your own judgment, at most twice for a unit.",
        ],
    );
}

#[test]
fn build_loop_no_longer_runs_a_sync_before_a_worker() {
    let t = read("harness/claude/skills/factory/build-loop.md");
    assert!(
        !t.contains("run `bf unit sync <U>`"),
        "the old sync step must be gone"
    );
}

#[test]
fn builder_states_its_reason_and_keeps_to_the_brief_files() {
    // The blocked note moved from builder.md to the build-unit skill. The rule on conflicted files is
    // told in the brief the engine writes for a merge in progress (autosync.brief.conflicts.body).
    let skill = read("harness/claude/skills/build-unit/SKILL.md");
    has(
        &skill,
        "build-unit/SKILL.md",
        &[
            "it carries `--note` with what holds the unit and what would end the hold, in plain words, for a reader who has not seen your session",
            "`bf report <unit> --result blocked --token <token>`",
        ],
    );
    let role = read("harness/claude/agents/implementer.md");
    has(
        &role,
        "implementer.md",
        &[
            "Keep to the files the brief says you may touch; a file outside the list needs its reason in your report",
            "`bf roles claim --token <token>`",
        ],
    );
    let conflicts = bf::strings::t("autosync.brief.conflicts.body", &[]);
    has(
        &conflicts,
        "autosync.brief.conflicts.body",
        &[
            "Resolve the marks inside each file as part of the build or the fix",
            "change nothing else for the merge",
            "Your report finishes the merge once no mark is left",
        ],
    );
}

#[test]
fn engine_doc_describes_unblock_and_the_automatic_sync() {
    let t = read("docs/engine.md");
    has(
        &t,
        "docs/engine.md",
        &[
            "bf unit unblock <U> --why",
            "the judgment (`fixed`, `wait` or `human`)",
            "`unit.unblock`",
            "The bound of two releases is counted since the latest act of the human",
            "The count of two starts again at the human's `bf unit release`",
            "an amendment approved by the judge never resets it",
            "After two releases of the unit, plain `--why` and `--wait` are refused, and `--human` is still accepted",
            "for `--wait` and `--human` given together",
            "a report with an empty note is not the conductor's to judge",
            "A release keeps the round and attempt counts",
            "whose hook payload names an agent type",
            "goes to the conductor's `judge-block` when it carries a reason",
            "The automatic sync",
            "`unit.sync`",
            "The conflict of the command `bf unit sync` and the conflict of a landing take the same outcome",
        ],
    );
}

#[test]
fn skill_files_stay_within_200_lines() {
    for rel in [
        "harness/claude/skills/factory/SKILL.md",
        "harness/claude/skills/factory/build-loop.md",
        "harness/claude/skills/build-unit/SKILL.md",
        "harness/claude/agents/implementer.md",
    ] {
        assert!(read(rel).lines().count() <= 200, "{rel} is over 200 lines");
    }
}

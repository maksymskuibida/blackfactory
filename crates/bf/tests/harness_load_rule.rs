//! A busy machine is a warning only (D-110, D-111): the role files and the conductor's skill never say to skip
//! a check for load. Each test reads the shipped text.

use std::fs;
use std::path::{Path, PathBuf};

fn read(rel: &str) -> String {
    let p: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

const FILES: [&str; 9] = [
    "harness/claude/agents/verifier.md",
    "harness/claude/agents/reviewer.md",
    "harness/claude/agents/implementer.md",
    "harness/claude/skills/factory/checkpoint.md",
    "harness/claude/skills/factory/build-loop.md",
    "harness/claude/skills/verify-checks/SKILL.md",
    "harness/claude/skills/verify-uiux/SKILL.md",
    "harness/claude/skills/build-unit/SKILL.md",
    "harness/claude/skills/bf-commands/SKILL.md",
];
const BF_COMMANDS: &str = "harness/claude/skills/bf-commands/SKILL.md";
const BUILD_UNIT: &str = "harness/claude/skills/build-unit/SKILL.md";

#[test]
fn no_file_skips_a_check_for_load() {
    for f in FILES {
        let t = read(f);
        assert!(!t.contains("do not run it"), "{f} says do not run it");
        for l in t.lines().filter(|l| l.contains("busy machine")) {
            assert!(
                !l.contains("bf evidence unreachable"),
                "{f} marks a check unreachable for load"
            );
        }
    }
}

#[test]
fn the_role_files_hold_the_rule() {
    // The load rule stands once, in `bf-commands`, which every kind loads (D-249); the three agent files
    // hold none of it. The build skill keeps only the builder's timing clauses (below).
    let t = read(BF_COMMANDS);
    for s in [
        "The load of the machine is a warning only; it is never a reason to skip a check",
        "with the human-absent flag on, end your turn without running it",
        "No sleep, poll or retry loop in either case",
    ] {
        assert!(t.contains(s), "{BF_COMMANDS} lacks: {s}");
    }
    for f in &FILES[..3] {
        let a = read(f);
        assert!(
            !a.contains("load of the machine"),
            "{f} holds the load rule"
        );
    }
    // The verify-checks skill keeps only what the verifier alone needs, and points to `bf-commands` (F-811).
    let skill = read("harness/claude/skills/verify-checks/SKILL.md");
    for s in [
        "A check runs when its turn comes, whatever the load of the machine",
        "neither failed nor unreachable",
    ] {
        assert!(skill.contains(s), "verify-checks lacks: {s}");
    }
    for s in ["The load of the machine is a warning only", "two cuts in a row"] {
        assert!(!skill.contains(s), "verify-checks still holds: {s}");
    }
    let build = read(BUILD_UNIT);
    assert!(build.contains("A timing failure under load is read against the load the receipt shows"));
    assert!(build.contains("Never run a timing test"));
}

#[test]
fn the_builder_formats_before_it_reports() {
    assert!(read(BUILD_UNIT).contains("run the project's formatter on the files you changed"));
}

#[test]
fn the_skill_files_hold_the_rule() {
    for f in &FILES[3..5] {
        let t = read(f);
        for s in [
            "never tells a worker to skip a check for load",
            "run again, open a checkpoint fix, or, once that fix was turned down or waits for the human, accept the check with `bf checkpoint check <K> --accept`",
            "instead of running a third time",
        ] {
            assert!(t.contains(s), "{f} lacks: {s}");
        }
    }
    assert!(read("harness/claude/skills/factory/amendments.md")
        .contains("Never ask a designer to measure, build or test"));
}

#[test]
fn the_uiux_verifier_holds_the_rule() {
    // The UI/UX verifier is a kind of the verifier role: the role file holds the load paragraph, and its
    // skill holds the one-line rule for a step it cannot drive.
    for f in [
        "harness/claude/agents/verifier.md",
        "harness/claude/skills/verify-uiux/SKILL.md",
    ] {
        let t = read(f);
        assert!(!t.contains("do not run it"), "{f} says do not run it");
        for l in t.lines().filter(|l| l.contains("busy machine")) {
            assert!(
                !l.contains("bf evidence unreachable"),
                "{f} marks a check unreachable for load"
            );
        }
    }
    let shared = read(BF_COMMANDS);
    for s in [
        "The load of the machine is a warning only",
        "with the human-absent flag on, end your turn without running it",
        "No sleep, poll or retry loop in either case",
    ] {
        assert!(shared.contains(s), "bf-commands lacks: {s}");
    }
    assert!(read("harness/claude/skills/verify-uiux/SKILL.md")
        .contains("The load of the machine is a warning only and never a reason to skip a step."));
}

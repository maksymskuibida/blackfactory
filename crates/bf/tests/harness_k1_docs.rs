//! The conductor's instructions, the engine document, the records document and the engine's help
//! say what the first checkpoint's code does. Each test reads the shipped text and checks the lines
//! the unit promises.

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

#[test]
fn the_harness_text_stays_under_the_line_target() {
    for rel in [
        "harness/claude/skills/factory/SKILL.md",
        "harness/claude/agents/implementer.md",
        "harness/claude/agents/reviewer.md",
        "harness/claude/agents/verifier.md",
        "harness/claude/agents/judge.md",
    ] {
        let n = read(rel).lines().count();
        assert!(n <= 200, "{rel} has {n} lines");
    }
}


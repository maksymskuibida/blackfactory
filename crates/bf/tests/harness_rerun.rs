//! The conductor's skill says how to pass on the human's request that a check run again (`--person-asked`),
//! that accepted findings give the receipt, and that one message accepting several findings is one call.
//! Each test reads the shipped text.

use std::fs;
use std::path::{Path, PathBuf};

fn read(rel: &str) -> String {
    let p: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

const SKILL: &str = "harness/claude/skills/factory/checkpoint.md";

#[test]
fn the_skill_names_the_person_asked_command() {
    let t = read(SKILL);
    for s in [
        "when the human asks for any check to run again",
        "`bf checkpoint check <K> --rerun <X-ids> --person-asked --quote \"<their words>\"`",
        "and follow `bf next`",
        "never argue, never count the requests",
    ] {
        assert!(t.contains(s), "{SKILL} lacks: {s}");
    }
}

#[test]
fn the_skill_says_accepted_findings_give_the_receipt_and_one_message_is_one_call() {
    let t = read(SKILL);
    for s in [
        "Findings the human accepted or declined give the check its receipt",
        "One message that accepts several findings is one `bf checkpoint finding <K> --accept <ids> --quote \"<their words>\"` call naming all of them, ids and `low` together",
    ] {
        assert!(t.contains(s), "{SKILL} lacks: {s}");
    }
}

#[test]
fn the_skill_asks_for_the_reason_before_an_accept_and_starts_the_uiux_verifier_at_the_first_screens() {
    let t = read(SKILL);
    for s in [
        "ask the human for the reason or the follow-up of the accept",
        "Never write one for them",
        "Start the UI/UX verifier from the first built checkpoint that has screens, not the last",
        "from the app's real start",
        "an accessibility result for each screen",
    ] {
        assert!(t.contains(s), "{SKILL} lacks: {s}");
    }
}

#[test]
fn the_skill_stays_within_its_line_budget() {
    assert!(read(SKILL).lines().count() <= 200);
}

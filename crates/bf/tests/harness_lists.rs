//! The role and skill files treat a unit's list of files as a recommendation (D-115, D-117): no
//! request for files, no scope review, no `bf unit scope`; the reviewer may ask for a security audit
//! and reads the builder's report as a claim to verify.

use std::fs;
use std::path::{Path, PathBuf};

fn read(rel: &str) -> String {
    let p: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

const IMPLEMENTER: &str = "harness/claude/agents/implementer.md";
const BUILD_UNIT: &str = "harness/claude/skills/build-unit/SKILL.md";
const REVIEWER: &str = "harness/claude/agents/reviewer.md";
const REVIEW_UNIT: &str = "harness/claude/skills/review-unit/SKILL.md";
const LOOP: &str = "harness/claude/skills/factory/build-loop.md";
const AUDITOR: &str = "harness/claude/skills/audit-security/SKILL.md";

fn has(rel: &str, wants: &[&str]) {
    let t = read(rel);
    for w in wants {
        assert!(t.contains(w), "{rel} lacks: {w}");
    }
}

#[test]
fn none_of_the_four_files_holds_the_removed_request() {
    for rel in [
        IMPLEMENTER,
        BUILD_UNIT,
        REVIEWER,
        REVIEW_UNIT,
        LOOP,
        AUDITOR,
    ] {
        let t = read(rel);
        for bad in ["--need-files", "review-scope", "bf unit scope"] {
            assert!(!t.contains(bad), "{rel} still holds {bad}");
        }
    }
}

#[test]
fn the_builder_changes_another_file_and_says_why() {
    // builder.md is gone: the role file and the build skill hold the reason; the recommendation and the
    // missing request for files stand in the brief the engine writes (run.brief.rule.list_recommended).
    has(
        IMPLEMENTER,
        &["a file outside the list needs its reason in your report"],
    );
    has(
        BUILD_UNIT,
        &[
            "each file outside the unit's list with its reason",
            "The result `gap` is only for the fix of a checkpoint",
        ],
    );
    let rule = read("crates/bf/strings/en/brief_rules.toml");
    assert!(rule.contains("The list of files is a recommendation"));
    assert!(rule.contains("There is no request for files"));
}

#[test]
fn the_reviewer_may_ask_for_an_audit_and_reads_the_report_as_a_claim() {
    // The rule that a reviewer may fail a review for a file outside the list, and names it, is told in
    // the section of the reviewer's brief that shows the change outside the list (outside.intro.reviewer).
    has(
        REVIEWER,
        &["You review cold. You have not seen the writer's session"],
    );
    has(
        REVIEW_UNIT,
        &[
            "`asks = \"security\"`",
            "end the turn with no report",
            "A claim in the builder's report is a reason to look, never evidence",
            "you name each claim you could not verify",
        ],
    );
    let outside = bf::strings::t("outside.intro.reviewer", &[]);
    for w in [
        "For each one, judge whether the job needs it",
        "File a finding for a change the job does not need",
    ] {
        assert!(outside.contains(w), "outside.intro.reviewer lacks: {w}");
    }
}

#[test]
fn the_may_not_line_allows_the_report_and_forbids_a_transcript() {
    let t = read(REVIEWER);
    assert!(!t.contains("Read the builder's notes or any session transcript"));
    for w in [
        "as the brief prints it is a claim to verify",
        "Read a session transcript, a note of the writer that is not in the brief",
    ] {
        assert!(t.contains(w), "reviewer.md lacks: {w}");
    }
}

#[test]
fn the_skill_starts_a_security_audit_and_never_asks_for_a_grant() {
    has(
        LOOP,
        &[
            "security-audit",
            "Start a security-auditor agent",
            "never asks for a grant of files",
            "suggests an amendment that sets the order and the lists",
            "a list changes only by an amendment",
        ],
    );
}

#[test]
fn the_auditor_files_findings_and_reports_built() {
    // The report form (`--result built --role security-auditor`) is now the brief's: the skill says only
    // to file each finding with `bf record put finding` and hand in the report with `bf report`.
    let t = read(AUDITOR);
    assert!(t.contains(
        "File each finding with `bf record put finding`, then hand in the report with `bf report`."
    ));
    assert!(!t.contains("--result findings"));
}

#[test]
fn a_builders_brief_holds_the_new_rule_and_no_request() {
    let t = read("crates/bf/strings/en/brief_rules.toml");
    assert!(t.contains("The list of files is a recommendation"));
    assert!(t.contains("give the reason in your report"));
    assert!(!t.contains("--need-files"));
}

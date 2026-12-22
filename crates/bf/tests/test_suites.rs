//! The default and extended suites: the test runner's settings leave the timing tests out of the
//! default suite and run them, each alone, in the extended suite; role files carry the busy-machine rule.

use std::fs;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn settings() -> String {
    fs::read_to_string(repo().join(".config/nextest.toml")).unwrap()
}

/// The text of one profile section, up to the next top-level profile header.
fn profile(text: &str, name: &str) -> String {
    let head = format!("[profile.{name}]");
    let start = text
        .find(&head)
        .unwrap_or_else(|| panic!("no profile {name}"));
    let rest = &text[start + head.len()..];
    let end = rest.find("\n[profile.").unwrap_or(rest.len());
    let body = &rest[..end];
    // Keep the overrides of the profile too: they start with `[[profile.<name>.overrides]]`.
    body.to_string()
}

fn filter_of(section: &str) -> String {
    section
        .lines()
        .find(|l| l.trim_start().starts_with("default-filter"))
        .unwrap_or_else(|| panic!("no default-filter in:\n{section}"))
        .to_string()
}

const KINDS: [&str; 3] = [
    "^timing::",
    "timing_",
    "controls::the_sandbox_costs_a_little_and_the_policy_can_switch_it_off",
];

#[test]
fn the_default_and_ci_profiles_leave_out_every_kind_of_timing_test() {
    let text = settings();
    for p in ["default", "ci"] {
        let f = filter_of(&profile(&text, p));
        assert!(f.contains("not ("), "{p} must exclude: {f}");
        for k in KINDS {
            assert!(f.contains(k), "{p} does not leave out {k}: {f}");
        }
    }
}

#[test]
fn the_extended_profile_runs_everything_and_each_timing_test_alone() {
    let text = settings();
    let ext = profile(&text, "extended");
    assert!(
        filter_of(&ext).contains("all()"),
        "extended runs every test"
    );
    assert!(
        !filter_of(&ext).contains("not ("),
        "extended must not leave tests out"
    );
    assert!(
        ext.contains("threads-required = \"num-test-threads\""),
        "a timing test must take every thread slot"
    );
    let overrides = ext
        .split("[[profile.extended.overrides]]")
        .nth(1)
        .expect("extended has an override for the timing tests");
    for k in KINDS {
        assert!(overrides.contains(k), "the override misses {k}");
    }
}

#[test]
fn the_timing_profile_holds_only_the_timing_tests_each_alone_and_retried() {
    let t = profile(&settings(), "timing");
    assert!(KINDS.iter().all(|k| filter_of(&t).contains(k)) && !filter_of(&t).contains("not ("));
    assert!(t.contains("threads-required = \"num-test-threads\"") && t.contains("retries = 2"));
}

#[test]
fn every_role_file_that_runs_checks_has_the_busy_machine_rule() {
    let dir = repo().join("harness/claude/agents");
    let mut seen = 0;
    for e in fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let text = fs::read_to_string(&p).unwrap();
        if text.contains("bf evidence") {
            seen += 1;
            let name = p.display();
            assert!(
                text.contains("start no background command that waits in a loop"),
                "{name} does not forbid waiting"
            );
            // The rule on a busy machine stands once in `bf-commands` (D-249), never in an agent file.
            assert!(
                !text.contains("load of the machine"),
                "{name} holds the rule on a busy machine"
            );
        }
    }
    assert!(seen >= 1, "expected the verifier to name the engine");
    let shared =
        fs::read_to_string(repo().join("harness/claude/skills/bf-commands/SKILL.md")).unwrap();
    assert!(
        shared.contains("The load of the machine is a warning only"),
        "bf-commands lacks the rule on a busy machine"
    );
    assert!(
        shared.contains("No sleep, poll or retry loop"),
        "bf-commands does not forbid waiting on the load"
    );
}

fn role(name: &str) -> String {
    fs::read_to_string(repo().join(format!("harness/claude/agents/{name}.md"))).unwrap()
}

/// The sync's builder reads the rule in the engine's own report text of the sync, since no agent
/// file holds a kind-specific rule any more.
#[test]
fn the_sync_report_text_has_the_rule_for_a_sync_builder() {
    let text = fs::read_to_string(repo().join("crates/bf/strings/en/sweep_core.toml")).unwrap();
    for want in [
        "run only the tests you change",
        "the engine runs the sync's checks when you report",
    ] {
        assert!(text.contains(want), "the sync's report text lacks: {want}");
    }
}

#[test]
fn the_reviewers_role_file_has_the_rule_for_the_review_of_a_sync() {
    let text = fs::read_to_string(repo().join("harness/claude/skills/review-unit/SKILL.md")).unwrap();
    assert!(
        !role("reviewer").contains("Reviewing a sync"),
        "the reviewer's agent file holds no kind's rule"
    );
    for want in [
        "Reviewing a sync: list its checks and the content they ran on",
        "bf evidence verify --checkpoint <K>",
        "confirm they are the brief's sync checks and pass on the current content",
        "a sync check missing or failing is a finding",
    ] {
        assert!(
            text.contains(want),
            "the review skill lacks: {want}"
        );
    }
}

#[test]
fn the_engine_document_names_the_checks_a_sync_runs_and_the_wave_and_unit_check_commands() {
    let text = fs::read_to_string(repo().join("docs/engine.md")).unwrap();
    for want in [
        "The sync's checks are the command checks every unit of the checkpoint is held to",
        "does not run the checkpoint's own checks in a sync",
        "bf checkpoint wave-check <K>",
        "bf checks wave question|propose|set|state",
        "bf checks unit question|propose|set|state",
        "[unit_checks]",
        "unit_checks_reason",
        "own_checks_reason",
    ] {
        assert!(text.contains(want), "docs/engine.md lacks: {want}");
    }
}

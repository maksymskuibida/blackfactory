//! The conductor's instructions, the engine document, the records document and the engine's help
//! say what the first checkpoint's code does. Each test reads the shipped text and checks the lines
//! the unit promises.

mod common;
use common::*;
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

/// Every markdown file of the factory skill, joined.
fn skill_all() -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/skills/factory");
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
fn the_skill_names_each_new_demand() {
    // The conductor's skill now holds the routing and the roles table; the stage methods moved to the
    // kind skills (design-idea, design-plan) that the briefs list.
    let skill = skill_all();
    has(
        &skill,
        "the skill",
        &[
            "while `design-uiux-verification` is on, the UI/UX verifier judges the screens",
            "--outcome met",
            "--token",
            "before `bf plan check`",
            "`bf roles list`",
            "| implementer | builder, designer, uiux-designer, fix-designer, knowledge-writer, security-expert, lawyer, rule-proposer |",
            "| reviewer | reviewer, design-reviewer, security-auditor, legal-auditor |",
            "| verifier | verifier, uiux-verifier |",
            "| judge | repair-judge, findings-judge, release-judge |",
            "bf amend withdraw <A-n> --reason",
            "it works in the main checkout",
        ],
    );
    assert!(
        !skill.contains("withdraws the earlier one"),
        "the skill still states the replaced rule"
    );
    has(
        &read("harness/claude/skills/design-idea/SKILL.md"),
        "design-idea",
        &["a product with no market says so in one sentence"],
    );
    has(
        &read("harness/claude/skills/design-plan/SKILL.md"),
        "design-plan",
        &["needs its own record with `named`, listed by the last checkpoint"],
    );
}

#[test]
fn the_documents_state_the_corrected_rules() {
    has(
        &read("docs/engine.md"),
        "engine.md",
        &["can file findings only while a unit is in review, until a later unit changes that"],
    );
    has(
        &read("docs/using.md"),
        "using.md",
        &["Stopping a run needs every required check proven or switched off"],
    );
}

#[test]
fn the_skill_forbids_the_conductor_to_use_a_token() {
    let skill = skill_all();
    has(
        &skill,
        "the skill",
        &[
            "You only pass each token to the agent of its kind",
            "Never settle a check, attach an outcome, file a review or file a report with a token, in any role's name",
            "relaying its own result and findings unchanged",
            "The engine cannot tell you from a worker here, so this rule rests on you alone",
        ],
    );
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

#[test]
fn the_engine_document_describes_the_refusals_and_the_limit() {
    let doc = read("docs/engine.md");
    has(
        &doc,
        "engine.md",
        &[
            "**`run stop` is refused**",
            "It also refuses while the check settings are undecided",
            "a threat is a designed part",
            "a marked legal finding is not acknowledged",
            "opening the `ui` gate while the design-stage UI/UX verification",
            "bf roles list",
            "bf roles token design <role>",
            "**The design subject.**",
            "bf brief design --role <role>",
            "`factory/checks.json`",
            "A token tells roles apart and does not keep the conductor out",
        ],
    );
}

#[test]
fn the_records_document_matches_the_schema() {
    let doc = read("docs/records.md");
    has(
        &doc,
        "records.md",
        &[
            "| `named` |",
            "| threat | `protects` | string | **Required.**",
            "| threat | `attack` | string or list of strings | **Required.**",
            "| threat | `mitigation` | string or list of strings | **Required.**",
            "`unit.role-report`",
            "`tokens.reset`",
            "`checkpoint.sync.open`",
            "`evidence.outcome`",
            "`factory/checks.json`",
        ],
    );
}

#[test]
fn the_help_lists_the_checks_and_roles_commands() {
    let fx = Fx::new();
    let out = fx.bf(&["--help"]);
    let all = out.all();
    has(
        &all,
        "the help",
        &[
            "checks list|state|propose|set",
            "roles list|show|token",
            "withdraw",
        ],
    );
}

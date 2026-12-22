//! The UI/UX designer's skill, `design-uiux`, limits the agent to the screens and journeys its brief names,
//! names the contract and the guides, and keeps judging away from it. The agent file that loads it is the
//! implementer's, which holds the tools.

use std::fs;
use std::path::Path;

const FILE: &str = "harness/claude/skills/design-uiux/SKILL.md";
const AGENT: &str = "harness/claude/agents/implementer.md";

fn read(rel: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn text() -> String {
    read(FILE)
}

fn has(text: &str, needles: &[&str]) {
    for n in needles {
        assert!(text.contains(n), "{FILE} should contain `{n}`");
    }
}

#[test]
fn the_skill_has_its_name_and_the_implementer_its_tools() {
    let t = text();
    assert!(t.starts_with("---\nname: design-uiux\n"));
    has(&t, &["description:"]);
    let agent = read(AGENT);
    assert!(agent.starts_with("---\nname: implementer\n"));
    assert!(agent.contains("model: opus") && agent.contains("tools:"));
}

#[test]
fn the_skill_limits_the_agent_to_the_named_screens_and_journeys() {
    has(
        &text(),
        &[
            "Draft only the screens and journeys the brief names",
            "for the ui stage, or for the UI/UX stage of an amendment",
            "Draft only what the brief names, and nothing else",
            "the record IDs of the set that are yours",
        ],
    );
}

#[test]
fn the_skill_names_the_contract_the_guides_and_the_states() {
    has(
        &text(),
        &[
            "the contract you design against",
            "the UI/UX guides of the harness",
            "empty, loading, error and filled",
            "its driver decision as the default driver guide says",
        ],
    );
}

#[test]
fn the_skill_never_judges() {
    has(
        &text(),
        &[
            "Do not judge your own screens. The UI/UX verifier judges them",
            "You attach no receipt",
        ],
    );
}

#[test]
fn the_skill_stays_short() {
    assert!(text().lines().count() < 100);
}

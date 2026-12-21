//! The design skills of the designer kinds: every design stage with what to draft and how its coverage is
//! shown, the split into stage designers and its limits, and the reconciling. The designer's role file is
//! gone (the implementer file claims a kind and reads the skill its brief lists), so each sentence is read
//! in the stage skill that now holds it.

use std::fs;
use std::path::Path;

fn skill(name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read_to_string(root.join(format!("harness/claude/skills/{name}/SKILL.md")))
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn has(name: &str, needles: &[&str]) {
    let text = skill(name);
    for n in needles {
        assert!(text.contains(n), "{name}/SKILL.md should contain `{n}`");
    }
}

/// Each stage says what to draft and how its coverage is shown.
#[test]
fn the_stage_skills_name_every_stage_with_its_drafts_and_coverage() {
    has(
        "design-requirements",
        &[
            "acceptance lines that a check can prove",
            "Draft journeys only for a product with a screen",
            "coverage: the requirements and journeys in the set, or one decision that the requirements are not affected",
        ],
    );
    has(
        "design-uiux",
        &[
            "Give every screen its states: empty, loading, error and filled",
            "Cover the stage in one of two ways: the records you drafted, or, when the brief says the stage is not affected, a decision record that says so and why",
        ],
    );
    has(
        "design-architecture",
        &[
            "name the options you rejected and why",
            "A target has a number and says how it is measured",
            "coverage: the components, decisions and threats in the set, or one decision that architecture and threats are not affected",
        ],
    );
    has("threat-model", &["`protects`", "`attack`", "`mitigation`"]);
    has(
        "legal-design",
        &[
            "Draft legal records only for the markets the markets record names",
            "The markets record, when the brief asks for one, with its `markets` part",
        ],
    );
    has(
        "design-plan",
        &[
            "Draft units of at most 8 points that own disjoint files",
            "Draft each check with its exact command and the IDs it proves",
            "checkpoints with what each proves",
            "The reviewer measures",
            "coverage: the units, checks and checkpoints in the set, or one decision that the plan is not affected",
        ],
    );
    has(
        "design-amendment",
        &[
            "Draft only IDs of the set",
            "A stage you do not touch needs nothing, because the engine writes that it is not affected",
            "coverage for every stage: the records in the set, or one decision that the stage is not affected",
        ],
    );
}

/// The split, who the stage designers are, and its limits. The agreement review part holds the limit of
/// one stage per ID; the other engine-side limit of a split (at most one stage designer per stage) has
/// no sentence in a skill any more: the engine refuses it.
#[test]
fn the_skills_carry_the_split_and_its_limits() {
    has(
        "design-amendment",
        &[
            "when you are the general designer with stages to hand out, the split with `bf review split`",
            "A stage designer reports with `--stage <stage>`",
        ],
    );
    has(
        "legal-design",
        &["At an amendment stage draft only the IDs the stage brief names and never split"],
    );
    has(
        "threat-model",
        &["At an amendment stage draft only the threat IDs the stage brief names, never split"],
    );
    has(
        "design-uiux",
        &["Draft only what the brief names, and nothing else"],
    );
    let agreement = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../harness/claude/skills/review-design/agreement.md"),
    )
    .unwrap();
    assert!(agreement
        .contains("Each ID of the split lies in one stage only, and every ID of the set was given to a stage."));
    let roles = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/skills/factory/roles.md"),
    )
    .unwrap();
    assert!(roles.contains(
        "| implementer | builder, designer, uiux-designer, fix-designer, knowledge-writer, security-expert, lawyer, rule-proposer |"
    ));
}

/// The reconciling, and the line target of the harness text, per file.
#[test]
fn the_amendment_skill_carries_the_reconciling_and_the_text_stays_short() {
    has(
        "design-amendment",
        &[
            "read all stage drafts together when they are in",
            "Make the links agree",
            "Add the missing decision or record yourself and fix a contradiction in the record that is wrong",
            "Then report the amendment designed",
        ],
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for rel in [
        "harness/claude/skills/factory/SKILL.md",
        "harness/claude/agents/implementer.md",
        "harness/claude/agents/reviewer.md",
        "harness/claude/agents/verifier.md",
        "harness/claude/agents/judge.md",
        "harness/claude/skills/design-amendment/SKILL.md",
        "harness/claude/skills/design-architecture/SKILL.md",
        "harness/claude/skills/design-plan/SKILL.md",
    ] {
        let n = fs::read_to_string(root.join(rel)).unwrap().lines().count();
        assert!(n <= 200, "{rel} has {n} lines");
    }
}

//! The documents and the designer instruction say what the page run adds: the new record fields,
//! who does the mockup work, Other on every choice question and the designer's layers proposal.

use std::fs;
use std::path::Path;

fn read(rel: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn has(text: &str, what: &str, needles: &[&str]) {
    for n in needles {
        assert!(text.contains(n), "{what} should contain `{n}`");
    }
}

/// The text of the paragraph that holds `needle`.
fn paragraph<'a>(text: &'a str, needle: &str) -> &'a str {
    text.split("\n\n")
        .find(|p| p.contains(needle))
        .unwrap_or_else(|| panic!("no paragraph with `{needle}`"))
}

/// True when the text names a record by its ID: one to three capital letters, a hyphen and digits,
/// such as `R-15`, `D-34` or `TH-6`.
fn names_a_record_id(text: &str) -> Option<String> {
    let text = text.replace("SHA-256", "the hash");
    let b: Vec<char> = text.chars().collect();
    for i in 0..b.len() {
        if i > 0 && b[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        let letters = b[i..].iter().take_while(|c| c.is_ascii_uppercase()).count();
        if !(1..=3).contains(&letters) {
            continue;
        }
        let j = i + letters;
        if b.get(j) == Some(&'-') && b.get(j + 1).is_some_and(|c| c.is_ascii_digit()) {
            let digits = b[j + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            return Some(b[i..j + 1 + digits].iter().collect());
        }
    }
    None
}

#[test]
fn records_md_lists_the_new_fields() {
    let t = read("docs/records.md");
    has(
        &t,
        "records.md",
        &[
            "| component | `layer` |",
            "the preset `interface`, `application`, `domain`, `infrastructure`",
            "| decision | `layers` |",
            "| threat | `attack` | string or list of strings |",
            "| threat | `mitigation` | string or list of strings |",
            "| threat | `not_covered` |",
            "| screen | `states` |",
            "| `pin` | table |",
        ],
    );
}

#[test]
fn records_md_says_who_writes_states_and_pins() {
    let t = read("docs/records.md");
    let p = paragraph(&t, "The UI/UX designer writes the `states`");
    has(
        p,
        "the who-writes paragraph",
        &[
            "each state with the `artboard` path that draws it",
            "The verifiers of the ui and design reviews write a `pin` on each finding that is about a place on the mockup or a phrase in a record",
            "The conductor attaches the canvas snapshot with `bf mockup attach`",
        ],
    );
}

#[test]
fn engine_md_documents_the_mockup_attach_and_the_conductors_step() {
    let t = read("docs/engine.md");
    has(
        &t,
        "engine.md",
        &[
            "**`bf mockup attach <file> --canvas <link>`**",
            "`bf mockup check`",
        ],
    );
    let p = paragraph(&t, "**Who does the mockup work.**");
    has(
        p,
        "the mockup work paragraph",
        &[
            "the conductor reads `project/canvas.json` with the Artifact tool",
            "runs `bf mockup attach <file> --canvas <link>`",
            "Before it opens a ui gate whose screens carry states",
            "the conductor attaches nothing, asks the human in chat and waits",
            "only the human's own words settle the mockup check",
        ],
    );
}

#[test]
fn every_choice_question_takes_other_in_the_documents_and_the_asking_file() {
    let engine = read("docs/engine.md");
    let records = read("docs/records.md");
    let asking = read("harness/claude/skills/factory/asking.md");
    // The engine document and the records document hold the Other sentence and the refusal of `other`
    // set to `false`. The conductor's asking file no longer repeats them: it tells how the Other answer
    // is offered and recorded, and that is asserted in its place.
    let passages = [
        paragraph(&engine, "**Every choice question takes an Other answer.**"),
        records
            .lines()
            .find(|l| l.starts_with("| `other` |"))
            .expect("the other row"),
    ];
    for p in passages {
        assert!(
            p.contains("Every choice question takes an Other answer")
                || p.contains("every choice question takes an Other answer"),
            "a passage lacks the Other sentence: {p}"
        );
        assert!(
            p.contains("`bf ask` refuses a question that holds") && p.contains("false`"),
            "a passage lacks the refusal of `other` set to `false`: {p}"
        );
    }
    for needle in [
        "always offering \"or your own answer\" besides the options",
        "{\"choice\": \"other\", \"other\": \"<text>\"}",
        "Other words are the answer and carry no note",
    ] {
        assert!(asking.contains(needle), "asking.md lacks: {needle}");
    }
    for rel in ["docs/engine.md", "docs/records.md"] {
        assert!(
            !read(rel).contains("other: false"),
            "{rel} has an `other: false` example"
        );
    }
    // The Other example carries no note.
    assert!(!engine.contains(r#""other": "<the human's own answer>", "note""#));
    assert!(!asking.contains(r#""other": "<text>", "note""#));
}

#[test]
fn the_architecture_skill_holds_the_layers_instruction_and_stays_short() {
    // The layers instruction moved from the designer's role file to the architecture skill (design-architecture).
    let t = read("harness/claude/skills/design-architecture/SKILL.md");
    has(
        &t,
        "design-architecture/SKILL.md",
        &[
            "propose the project's layers in one decision with `layers`, the layer names in order",
            "Each has one `layer` from the list",
            "With no such decision the components use `interface`, `application`, `domain` and `infrastructure`",
        ],
    );
    for rel in [
        "harness/claude/skills/design-architecture/SKILL.md",
        "harness/claude/skills/factory/asking.md",
    ] {
        assert!(
            read(rel).lines().count() <= 200,
            "{rel} has more than 200 lines"
        );
    }
}

#[test]
fn the_new_passages_name_no_record_id_of_this_run() {
    let engine = read("docs/engine.md");
    let records = read("docs/records.md");
    let parts = [
        paragraph(&engine, "**Who does the mockup work.**"),
        paragraph(&engine, "**Every choice question takes an Other answer.**"),
        paragraph(&engine, "**`bf mockup attach <file> --canvas <link>`**"),
        paragraph(&records, "The UI/UX designer writes the `states`"),
    ];
    for p in parts {
        assert_eq!(
            names_a_record_id(p),
            None,
            "a passage names a record ID: {p}"
        );
    }
    for rel in [
        "harness/claude/skills/factory/asking.md",
        "harness/claude/skills/design-architecture/SKILL.md",
        "harness/claude/agents/implementer.md",
    ] {
        assert_eq!(
            names_a_record_id(&read(rel)),
            None,
            "{rel} names a record ID"
        );
    }
    let row = records
        .lines()
        .find(|l| l.starts_with("| `other` |"))
        .expect("the other row");
    assert_eq!(names_a_record_id(row), None);
}

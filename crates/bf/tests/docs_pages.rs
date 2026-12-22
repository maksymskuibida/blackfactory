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

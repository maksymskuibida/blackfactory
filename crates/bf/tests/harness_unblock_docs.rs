//! The conductor's release of a blocked unit and the automatic sync are told in the shipped
//! documents. Each test reads the text and checks the lines the unit promises.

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

fn has(text: &str, what: &str, needles: &[&str]) {
    for n in needles {
        assert!(text.contains(n), "{what} should contain `{n}`");
    }
}

#[test]
fn engine_doc_describes_unblock_and_the_automatic_sync() {
    let t = read("docs/engine.md");
    has(
        &t,
        "docs/engine.md",
        &[
            "bf unit unblock <U> --why",
            "the judgment (`fixed`, `wait` or `human`)",
            "`unit.unblock`",
            "The bound of two releases is counted since the latest act of the human",
            "The count of two starts again at the human's `bf unit release`",
            "an amendment approved by the judge never resets it",
            "After two releases of the unit, plain `--why` and `--wait` are refused, and `--human` is still accepted",
            "for `--wait` and `--human` given together",
            "a report with an empty note is not the conductor's to judge",
            "A release keeps the round and attempt counts",
            "whose hook payload names an agent type",
            "goes to the conductor's `judge-block` when it carries a reason",
            "The automatic sync",
            "`unit.sync`",
            "The conflict of the command `bf unit sync` and the conflict of a landing take the same outcome",
        ],
    );
}

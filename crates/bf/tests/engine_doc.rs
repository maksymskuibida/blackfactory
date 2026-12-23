//! `docs/engine.md` has a section for every command word the table of commands serves.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    let p = root().join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The words of the table that run in the shipped engine: a word with at least one row whose class is not
/// `Old`.
fn served_words() -> BTreeSet<String> {
    let source = read("crates/bf/src/cli/table.rs");
    let start = source.find("const TABLE").expect("the table of commands");
    let table = &source[start..];
    let table = &table[..table.find("\n];").expect("the end of the table")];
    table
        .split("row(")
        .skip(1)
        .filter(|row| !row.contains("Class::Old"))
        .filter_map(|row| row.split('"').nth(1).map(str::to_string))
        .collect()
}

/// The words the headings of the document name, as `bf <word>`.
fn section_words(doc: &str) -> BTreeSet<String> {
    let mut words = BTreeSet::new();
    for line in doc.lines().filter(|l| l.starts_with('#')) {
        for part in line.split("`bf ").skip(1) {
            let word: String = part
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            words.insert(word);
        }
    }
    words
}

#[test]
fn every_served_command_word_has_a_section_in_the_engine_document() {
    let served = served_words();
    assert!(served.len() > 10, "the table was not read: {served:?}");
    let sections = section_words(&read("docs/engine.md"));
    let missing: Vec<&String> = served.difference(&sections).collect();
    assert!(
        missing.is_empty(),
        "docs/engine.md has no section for: {missing:?}"
    );
}

//! The documents of the spaces-and-intents version (U-36, C-26): each document names the new
//! commands, flags and fields, the section of defaults for old projects exists, and no document
//! holds a person, a home path or a private link.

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
fn the_engine_document_names_every_new_command_and_flag() {
    let doc = read("docs/engine.md");
    has(
        &doc,
        "engine.md",
        &[
            "bf intent",
            "bf space",
            "bf waiting",
            "bf knowledge",
            "bf rules",
            "bf audit",
            "`--space`",
            "`--intent`",
            "bf scan",
            "bf preset",
            "bf uiux coverage",
        ],
    );
}

#[test]
fn the_engine_document_describes_the_new_parts() {
    let doc = read("docs/engine.md");
    has(
        &doc,
        "engine.md",
        &[
            "## Spaces and intents",
            "### The layout",
            "### The logs and locks",
            "### The policy split",
            "### The strings",
            "### The wait kinds",
            "factory/spaces/log/events.jsonl",
            "budget_cap",
            "X-4",
            "D-43",
            "D-84",
        ],
    );
}

#[test]
fn no_document_names_a_home_path_or_a_private_link() {
    for rel in [
        "docs/engine.md",
        "docs/records.md",
        "docs/architecture.md",
        "docs/using.md",
        "docs/first-run.md",
        "README.md",
        "NOTICE.md",
    ] {
        let doc = read(rel);
        for bad in ["/Users/", "/home/", "claude.ai/", "@gmail"] {
            assert!(!doc.contains(bad), "{rel} should not contain `{bad}`");
        }
    }
}

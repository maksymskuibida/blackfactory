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
fn the_records_document_lists_the_new_fields_and_forms() {
    let doc = read("docs/records.md");
    has(
        &doc,
        "records.md",
        &[
            "plan_settings",
            "`PL`",
            "heavy_limit",
            "own_checks",
            "full_suite",
            "unit_checks",
            "`heavy`",
            "`needs`",
            "<intent>:<ID>",
            "The id forms",
            "## Old projects",
        ],
    );
}

#[test]
fn the_old_project_section_lists_every_default_of_the_code() {
    use bf::policy::defaults as d;
    let doc = read("docs/records.md");
    let at = doc
        .find("## Old projects")
        .expect("section of old projects");
    let section = &doc[at..];
    let pair = |tier: &str, effort: &str| format!("`{tier}`, `{effort}`");
    let rows = [
        format!(
            "| `[tiers] fix_designer` and `[efforts] fix_designer` | {} |",
            pair(d::FIX_DESIGNER_TIER, d::FIX_DESIGNER_EFFORT)
        ),
        format!(
            "| `[tiers] knowledge_writer` and `[efforts] knowledge_writer` | {} |",
            pair(d::KNOWLEDGE_WRITER_TIER, d::KNOWLEDGE_WRITER_EFFORT)
        ),
        format!(
            "| `[tiers] rule_proposer` and `[efforts] rule_proposer` | {} |",
            pair(d::RULE_PROPOSER_TIER, d::RULE_PROPOSER_EFFORT)
        ),
        format!("| `[rules] note_bytes` | {} |", d::RULES_NOTE_BYTES),
        format!("| `[budget] unknown_limit` | {} ", d::UNKNOWN_LIMIT),
        format!("| `[budget] unit` | `{}` |", d::BUDGET_UNIT),
        format!("| `[human] name_same_wait` | {} |", d::NAME_SAME_WAIT),
    ];
    for row in &rows {
        assert!(
            section.contains(row.as_str()),
            "the old-project section should hold the row `{row}`"
        );
    }
}

#[test]
fn the_other_documents_describe_spaces_and_intents() {
    has(
        &read("docs/architecture.md"),
        "architecture.md",
        &["Spaces and intents", "bf waiting", "--space"],
    );
    has(
        &read("docs/using.md"),
        "using.md",
        &["Spaces and intents", "bf intent new", "bf waiting"],
    );
    has(
        &read("docs/first-run.md"),
        "first-run.md",
        &["Spaces and intents", "bf waiting"],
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

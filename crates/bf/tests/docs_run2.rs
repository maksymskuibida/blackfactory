//! The documents of the spaces-and-intents version: each document names the new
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

/// The part of a document from a heading to the next heading of the same or a higher level.
fn part<'a>(doc: &'a str, heading: &str) -> &'a str {
    let start = doc.find(heading).unwrap_or_else(|| panic!("no part `{heading}`"));
    let body = &doc[start + heading.len()..];
    let level = heading.trim().chars().take_while(|c| *c == '#').count();
    let end = (1..=level)
        .filter_map(|n| body.find(&format!("\n{} ", "#".repeat(n))))
        .min()
        .unwrap_or(body.len());
    &body[..end]
}

#[test]
fn the_log_part_of_the_records_document_names_every_kind_of_the_registry() {
    let doc = read("docs/records.md");
    let log = part(&doc, "\n## The log\n");
    let missing: Vec<&str> = bf::events::kinds::KINDS
        .iter()
        .map(|k| k.name)
        .filter(|name| !log.contains(&format!("`{name}`")))
        .collect();
    assert!(missing.is_empty(), "docs/records.md leaves out {missing:?}");
}

#[test]
fn the_steps_for_a_cloud_machine_install_the_program_and_the_harness() {
    let using = read("docs/using.md");
    let steps = part(&using, "\n### A cloud machine with the key\n");
    for named in ["`bf cloud setup`", "git ignores `.claude/`", "harness/claude/install.sh"] {
        assert!(steps.contains(named), "docs/using.md leaves out {named}");
    }
    let first = read("docs/first-run.md");
    assert!(part(&first, "\n## Cloud sessions\n").contains("`bf cloud setup`"));
}

#[test]
fn the_documents_name_every_setting_of_the_absent_flag_and_the_transcript() {
    let doc = read("docs/engine.md");
    for named in ["`enabled = false` under `[absent]`", "`transcript_match`", "`\"strict\"`", "--public true|false"] {
        assert!(doc.contains(named), "docs/engine.md leaves out {named}");
    }
}

/// A person without Rust finds the released program by the names that a release has, and the installer that builds nothing.
#[test]
fn the_guides_say_how_to_install_the_released_program() {
    let release = read(".github/workflows/release.yml");
    for (guide, heading) in [("docs/using.md", "\n## 2. Install the engine\n"), ("docs/first-run.md", "\n## Install it\n")] {
        let doc = read(guide);
        let steps = part(&doc, heading);
        for file in ["bf-x86_64-unknown-linux-gnu", "bf-aarch64-apple-darwin", "SHA256SUMS"] {
            assert!(steps.contains(file) && release.contains(file), "{guide}: {file}");
        }
        for words in ["/releases/download/v$version/", "sha256sum -c", "--engine \"$(command -v bf)\"", "cargo build --release"] {
            assert!(steps.contains(words), "{guide} leaves out {words}");
        }
        assert!(doc.contains("whatever the variable `HOME` says") || doc.contains("not the variable `HOME`"), "{guide}");
    }
    assert!(read("README.md").contains("install.sh --engine"));
    let using = read("docs/using.md");
    assert!(using.contains("it is refused before the first intent is started"));
    let panel = read("docs/first-run.md");
    let panel = part(&panel, "\n## Install the panel\n");
    let manifest: serde_json::Value = serde_json::from_str(&read("harness/claude/panel/.claude-plugin/plugin.json")).unwrap();
    for option in manifest["userConfig"].as_object().unwrap().keys() {
        assert!(panel.contains(&format!("`{option}`")), "the guide leaves out the option {option}");
    }
    // What the guide says of the hooks of the panel.
    let hooks = read("harness/claude/panel/hooks/register.tsx");
    for event in ["tool.", "prompt."] {
        assert!(!hooks.contains(&format!("on('{event}")), "the panel has a hook on {event}");
    }
}

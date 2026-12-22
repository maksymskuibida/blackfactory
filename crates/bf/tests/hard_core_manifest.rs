//! The list of the tests that must survive the switch to the light flow (`tests/hard_core.txt`).
//!
//! These tests guard the human's word, the replay check, the tokens, the receipts and the part of the guard that
//! keeps the engine's own log, state and keys closed. A listed test is never dropped in silence: this test fails
//! when a listed test is missing, renamed or ignored, when a row has no known status, when a retired row does not
//! say why, and when a row is listed twice. A row may leave the list only by being retired with a reason.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const STATUSES: &[&str] = &[
    "kept",
    "needs-gate-commands",
    "needs-verify-commands",
    "needs-guard-shrink",
    "ported",
    "retired",
];

const REASONS: &[&str] = &[
    "ported as (",
    "feature removed",
    "rule dropped by the design (",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The names of the live tests of one file: a function that follows a `#[test]` attribute and is not ignored.
fn live_tests(path: &Path) -> HashSet<String> {
    let mut found = HashSet::new();
    let Ok(text) = fs::read_to_string(path) else {
        return found;
    };
    let mut pending = false;
    for line in text.lines() {
        let s = line.trim();
        if s.starts_with("#[test]") {
            pending = true;
        } else if pending && s.starts_with("#[ignore") {
            pending = false;
        } else if pending {
            let rest = s.strip_prefix("pub ").unwrap_or(s);
            if let Some(rest) = rest.strip_prefix("fn ") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                found.insert(name);
                pending = false;
            }
        }
    }
    found
}

/// Whether the named test exists and is live: `module::test` is a file of `tests/`, `src/<file>::test` a
/// unit test of the engine.
fn exists(name: &str) -> bool {
    let Some((place, test)) = name.rsplit_once("::") else {
        return false;
    };
    let path = if place.starts_with("src/") {
        root().join(place)
    } else {
        root().join("tests").join(format!("{place}.rs"))
    };
    live_tests(&path).contains(test)
}

struct Row {
    old: String,
    status: String,
    note: String,
}

fn rows() -> Vec<Row> {
    let text = fs::read_to_string(root().join("tests/hard_core.txt")).expect("tests/hard_core.txt");
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let parts: Vec<&str> = l.splitn(3, " -> ").collect();
            assert_eq!(parts.len(), 3, "a row has three parts: {l}");
            Row {
                old: parts[0].trim().to_string(),
                status: parts[1].trim().to_string(),
                note: parts[2].trim().to_string(),
            }
        })
        .collect()
}

#[test]
fn every_row_has_a_known_status_and_no_test_is_listed_twice() {
    let mut seen = HashSet::new();
    for r in rows() {
        assert!(
            STATUSES.contains(&r.status.as_str()),
            "{}: unknown status {}",
            r.old,
            r.status
        );
        assert!(seen.insert(r.old.clone()), "{} is listed twice", r.old);
        assert!(!r.note.is_empty(), "{}: the third part is empty", r.old);
    }
}

#[test]
fn a_retired_row_says_why() {
    for r in rows().iter().filter(|r| r.status == "retired") {
        assert!(
            REASONS.iter().any(|x| r.note.starts_with(x)),
            "{} is retired with no reason; start the third part with one of {:?}",
            r.old,
            REASONS
        );
    }
}

#[test]
fn a_listed_test_that_is_not_retired_exists_and_is_not_ignored() {
    let missing: Vec<String> = rows()
        .iter()
        .filter(|r| r.status != "retired" && r.status != "ported")
        .filter(|r| !exists(&r.old))
        .map(|r| r.old.clone())
        .collect();
    assert!(
        missing.is_empty(),
        "these listed tests are missing, renamed or ignored; retire the row with a reason or restore the test: {missing:#?}"
    );
}

#[test]
fn a_ported_row_names_a_new_test_that_exists_and_is_not_ignored() {
    for r in rows().iter().filter(|r| r.status == "ported") {
        assert!(
            exists(&r.note),
            "{} is ported, but its new test {} is missing or ignored",
            r.old,
            r.note
        );
    }
}

#[test]
fn the_checker_reads_a_test_and_an_ignored_test_apart() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("t.rs");
    fs::write(
        &f,
        "#[test]\nfn live_one() {}\n\n#[test]\n#[ignore]\nfn ignored_one() {}\n\nfn not_a_test() {}\n",
    )
    .unwrap();
    let live = live_tests(&f);
    assert!(live.contains("live_one"));
    assert!(!live.contains("ignored_one"));
    assert!(!live.contains("not_a_test"));
}

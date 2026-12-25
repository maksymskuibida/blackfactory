//! The list of the tests that must survive the switch to the light flow (`tests/hard_core.txt`).
//!
//! These tests guard the human's word, the replay check, the tokens, the receipts and the part of the guard that
//! keeps the engine's own log, state and keys closed. A listed test is never dropped in silence: this test fails
//! when a listed test is missing, renamed or ignored, when a row has no known status, when a retired row does not
//! say why, and when a row is listed twice. No row leaves the list.
//!
//! A row with a `needs-` status is a test that is still to be written: its old test went away with the old flow,
//! and its name and the old text in the history say what the new test has to prove.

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

/// The rows the list had when the names were written down. The number only grows.
const NAMES_AT_LEAST: usize = 812;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The names of the live tests of one file: a function that follows a `#[test]` attribute and is not ignored.
fn live_tests(path: &Path) -> HashSet<String> {
    let mut found = HashSet::new();
    let Ok(text) = fs::read_to_string(path) else {
        return found;
    };
    // The attributes of a function stand above it in any order.
    let (mut test, mut ignored) = (false, false);
    for line in text.lines() {
        let s = line.trim();
        if s.starts_with("#[test]") {
            test = true;
        } else if s.starts_with("#[ignore") {
            ignored = true;
        } else if let Some(rest) = s.strip_prefix("pub ").unwrap_or(s).strip_prefix("fn ") {
            if test && !ignored {
                found.insert(
                    rest.chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect(),
                );
            }
            (test, ignored) = (false, false);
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
        assert!(
            !exists(&r.old),
            "{} is retired, and the test of that name is live",
            r.old
        );
    }
}

/// The names of tests a note gives: words of the form `module::test` or `src/<file>.rs::test`.
fn named_in(note: &str) -> Vec<String> {
    note.split(|c: char| !(c.is_ascii_alphanumeric() || "_/.:".contains(c)))
        .map(|w| w.trim_matches(['.', ':']))
        .filter(|w| w.contains("::"))
        .map(str::to_string)
        .collect()
}

#[test]
fn a_test_that_a_retired_row_names_exists_and_a_row_that_says_ported_names_one() {
    for r in rows().iter().filter(|r| r.status == "retired") {
        let named = named_in(&r.note);
        assert!(
            !named.is_empty() || !r.note.contains("ported as"),
            "{}: the row says ported and names no test",
            r.old
        );
        for n in named {
            assert!(exists(&n), "{}: the test {n} is missing or ignored", r.old);
        }
    }
}

/// `tests/hard_core_names.txt` holds the old name of every row, one on a line and sorted. A row that is taken
/// off the list is still named there.
#[test]
fn no_row_left_the_list() {
    let text = fs::read_to_string(root().join("tests/hard_core_names.txt")).unwrap();
    let names: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    assert!(names.len() >= NAMES_AT_LEAST, "{} names", names.len());
    let listed: HashSet<String> = rows().into_iter().map(|r| r.old).collect();
    let gone: Vec<&&str> = names.iter().filter(|n| !listed.contains(**n)).collect();
    assert!(gone.is_empty(), "rows that left the list: {gone:#?}");
    let named: HashSet<&str> = names.iter().copied().collect();
    let new: Vec<&String> = listed
        .iter()
        .filter(|n| !named.contains(n.as_str()))
        .collect();
    assert!(new.is_empty(), "add these rows to the names: {new:#?}");
}

#[test]
fn a_kept_test_exists_and_is_not_ignored() {
    let missing: Vec<String> = rows()
        .iter()
        .filter(|r| r.status == "kept")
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
        let name = r.note.split(" (").next().unwrap_or("");
        assert!(
            exists(name),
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
        "#[test]\nfn live_one() {}\n\n#[test]\n#[ignore]\nfn ignored_one() {}\n\n#[ignore = \"slow\"]\n#[test]\nfn ignored_above() {}\n\nfn not_a_test() {}\n",
    )
    .unwrap();
    let live = live_tests(&f);
    assert!(live.contains("live_one"));
    assert!(!live.contains("ignored_one"));
    assert!(!live.contains("ignored_above"));
    assert!(!live.contains("not_a_test"));
}

//! C-36, D-71: the browser rule that the `landing` and `pages` profiles of `.config/nextest.toml` select by.
//! A test file of `tests/` is a browser test file when its name begins with `page_` and it is not one of the five
//! scans that start no Chrome. This test keeps the rule true of the files: every file that starts a browser
//! (calls `run_sample` or `find_chrome` of `common::browser`, or passes `views/dev/browser.js` to a command) is a
//! browser test file, and every `page_` file that starts none is one of the five scans. It starts no browser.
//! `tools/nextest_profiles.py` proves the other half: what nextest itself selects.

use std::fs;
use std::path::Path;

/// The five `page_` files that start no Chrome.
const SCANS: [&str; 5] = [
    "page_accessibility",
    "page_build",
    "page_copy_scan",
    "page_outside_scan",
    "page_secret_scan",
];

/// Files the test leaves out: this file, and `scan_waits.rs`. Both name the words below only to look for them, so
/// reading them as callers of the runner would be wrong.
const LEFT_OUT: [&str; 2] = ["test_profiles", "scan_waits"];

/// The browser rule by file stem.
fn is_browser_file(stem: &str) -> bool {
    stem.starts_with("page_") && !SCANS.contains(&stem)
}

/// Whether the text of a test file starts a browser.
fn starts_browser(text: &str) -> bool {
    text.contains("run_sample") || text.contains("find_chrome") || text.contains("views/dev/browser.js")
}

/// The failures for a listing of `(stem, text)` files; the empty list means the rule holds.
fn problems(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (stem, text) in files {
        if LEFT_OUT.contains(&stem.as_str()) {
            continue;
        }
        let starts = starts_browser(text);
        if starts && !is_browser_file(stem) {
            found.push(format!(
                "{stem}.rs starts a browser but is not a browser test file: name it page_<kind>"
            ));
        }
        if stem.starts_with("page_") && !starts && !SCANS.contains(&stem.as_str()) {
            found.push(format!(
                "{stem}.rs starts no browser but is named page_: rename it, or add it to the five scans"
            ));
        }
    }
    found
}

fn listing() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut files: Vec<(String, String)> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| {
            let path = e.unwrap().path();
            if path.extension().and_then(|x| x.to_str()) != Some("rs") {
                return None;
            }
            let stem = path.file_stem()?.to_str()?.to_string();
            Some((stem, fs::read_to_string(&path).unwrap()))
        })
        .collect();
    files.sort();
    files
}

#[test]
fn browser_files_and_scans_follow_the_name_rule() {
    let files = listing();
    assert!(
        files.iter().any(|(s, _)| is_browser_file(s)),
        "no browser test file found"
    );
    let found = problems(&files);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn every_assertion_can_fail() {
    let browser = "let r = run_sample(..);".to_string();
    // A good listing passes.
    let good = vec![
        ("page_map".to_string(), browser.clone()),
        ("page_build".to_string(), "no browser here".to_string()),
        ("flow".to_string(), "nothing".to_string()),
    ];
    assert!(problems(&good).is_empty());
    // A runner caller not named page_.
    let mut wrong = good.clone();
    wrong.push(("flow_pages".to_string(), "find_chrome()".to_string()));
    assert_eq!(problems(&wrong).len(), 1);
    // A path to browser.js passed to a command, in a file not named page_.
    let mut wrong = good.clone();
    wrong.push(("other".to_string(), "arg(\"views/dev/browser.js\")".to_string()));
    assert_eq!(problems(&wrong).len(), 1);
    // A scan that starts a browser.
    let mut wrong = good.clone();
    wrong.push(("page_copy_scan".to_string(), browser.clone()));
    assert_eq!(problems(&wrong).len(), 1);
    // A page_ file that starts no browser and is not one of the five.
    let mut wrong = good.clone();
    wrong.push(("page_extra".to_string(), "just text".to_string()));
    assert_eq!(problems(&wrong).len(), 1);
}

/// The profiles of `.config/nextest.toml` and what each is for; the file must hold exactly these.
const PROFILES: [&str; 6] = ["default", "landing", "pages", "ci", "extended", "timing"];

#[test]
fn the_nextest_file_lists_exactly_the_known_profiles() {
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/nextest.toml")).unwrap();
    let mut seen: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("[profile.")?.strip_suffix(']'))
        .filter(|n| !n.contains('.'))
        .collect();
    seen.sort();
    let mut want = PROFILES.to_vec();
    want.sort();
    assert_eq!(seen, want);
}

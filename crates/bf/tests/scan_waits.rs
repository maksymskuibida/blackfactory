//! R-37, D-71, D-72: no page test script waits a fixed time for the page. In every browser test file (a file of
//! `tests/` whose name begins with `page_`, other than the five scans that start no Chrome) every `setTimeout(` has the
//! literal delay `0` and there is no `setInterval(`; a script waits only through `raf()` and `until(cond, ms)`.
//! The one place that replaces `setTimeout` on purpose, the fake clock of `page_gate.rs`, is on the allow list by its
//! text. `views/dev/browser.js` is not read: its settle is the runner's own and only adds time.

use std::fs;
use std::path::Path;

/// The five `page_` files that start no Chrome (D-71).
const SCANS: [&str; 5] = [
    "page_accessibility",
    "page_build",
    "page_copy_scan",
    "page_outside_scan",
    "page_secret_scan",
];

/// A place the scan lets by: the file stem, a text the line holds, and the reason. Never a line number.
const ALLOWED: [(&str, &str, &str); 2] = [
    (
        "page_gate",
        "window.setTimeout = (f, ms) =>",
        "the fake clock of the status line test replaces setTimeout on purpose",
    ),
    (
        "page_gate",
        "window.setTimeout = real.st",
        "the fake clock puts the real setTimeout back",
    ),
];

fn is_browser_file(stem: &str) -> bool {
    stem.starts_with("page_") && !SCANS.contains(&stem)
}

/// The top-level arguments of the call whose `(` is at byte `open`, or `None` when it never closes.
fn args_of(text: &str, open: usize) -> Option<Vec<String>> {
    let b = text.as_bytes();
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    let mut i = open + 1;
    while i < b.len() {
        let c = b[i] as char;
        match c {
            '\'' | '"' | '`' => {
                cur.push(c);
                i += 1;
                while i < b.len() && b[i] as char != c {
                    if b[i] == b'\\' && i + 1 < b.len() {
                        cur.push(b[i] as char);
                        i += 1;
                    }
                    cur.push(b[i] as char);
                    i += 1;
                }
                if i < b.len() {
                    cur.push(c);
                }
            }
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' | '}' => {
                if depth == 0 {
                    args.push(cur.trim().to_string());
                    return Some(args);
                }
                depth -= 1;
                cur.push(c);
            }
            ',' if depth == 0 => {
                args.push(cur.trim().to_string());
                cur = String::new();
            }
            _ => cur.push(c),
        }
        i += 1;
    }
    None
}

/// The text of the line that holds byte `at`, and its 1-based number.
fn line_at(text: &str, at: usize) -> (usize, &str) {
    let n = text[..at].matches('\n').count() + 1;
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    (n, &text[start..end])
}

/// Every fixed wait of a listing of `(stem, text)` browser test files, named by file and line.
fn problems(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (stem, text) in files {
        let mut hits: Vec<(usize, String)> = Vec::new();
        for (at, _) in text.match_indices("setTimeout") {
            let after = at + "setTimeout".len();
            let rest = &text[after..];
            let trimmed = rest.trim_start();
            if trimmed.starts_with('(') {
                let open = after + (rest.len() - trimmed.len());
                let delay = args_of(text, open).and_then(|a| a.get(1).cloned());
                if delay.as_deref() != Some("0") {
                    hits.push((
                        at,
                        format!(
                            "setTimeout with the delay {}: wait with raf() or until(cond, ms)",
                            delay.as_deref().unwrap_or("(none)")
                        ),
                    ));
                }
            } else if trimmed.starts_with('=') && !trimmed.starts_with("==") {
                hits.push((at, "setTimeout is replaced".to_string()));
            }
        }
        for (at, _) in text.match_indices("setInterval") {
            if text[at + "setInterval".len()..].trim_start().starts_with('(') {
                hits.push((at, "setInterval: wait with raf() or until(cond, ms)".to_string()));
            }
        }
        hits.sort();
        for (at, why) in hits {
            let (n, line) = line_at(text, at);
            if ALLOWED
                .iter()
                .any(|(f, t, _reason)| f == stem && line.contains(t))
            {
                continue;
            }
            found.push(format!("{stem}.rs:{n}: {why}"));
        }
    }
    found
}

fn browser_files() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut v = Vec::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("rs") {
            continue;
        }
        let stem = p.file_stem().unwrap().to_string_lossy().to_string();
        if is_browser_file(&stem) {
            v.push((stem, fs::read_to_string(&p).unwrap()));
        }
    }
    v.sort();
    v
}

fn one(stem: &str, text: &str) -> Vec<String> {
    problems(&[(stem.to_string(), text.to_string())])
}

#[test]
fn no_browser_test_file_waits_a_fixed_time() {
    let files = browser_files();
    assert!(files.len() >= 10, "found only {} browser test files", files.len());
    let found = problems(&files);
    assert!(
        found.is_empty(),
        "fixed waits in page test scripts:\n{}",
        found.join("\n")
    );
}

#[test]
fn a_made_up_wait_helper_fails_naming_file_and_line() {
    let text = "let a = 1;\nconst wait = ms => new Promise(r => setTimeout(r, ms));\n";
    let found = one("page_made_up", text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("page_made_up.rs:2:"), "{found:?}");
}

#[test]
fn a_literal_zero_delay_in_a_stand_in_passes() {
    let text = "function notify(p) { setTimeout(function () { subs.forEach(function (s) { s.f(); }); }, 0); }\nwindow.setTimeout(() => { throw new Error('x'); }, 0);\n";
    assert_eq!(one("page_made_up", text), Vec::<String>::new());
}

#[test]
fn a_delay_that_is_not_the_literal_zero_and_an_interval_fail() {
    assert_eq!(one("page_made_up", "setTimeout(f, ms || 0);").len(), 1);
    assert_eq!(one("page_made_up", "setTimeout(f, 30);").len(), 1);
    assert_eq!(one("page_made_up", "setTimeout(f);").len(), 1);
    assert_eq!(one("page_made_up", "setInterval(f, 0);").len(), 1);
}

#[test]
fn a_space_or_a_line_break_before_the_bracket_does_not_hide_a_wait() {
    assert_eq!(one("page_made_up", "setTimeout (r, 50);").len(), 1);
    assert_eq!(one("page_made_up", "setTimeout\n(r, 50);").len(), 1);
    assert_eq!(one("page_made_up", "setInterval (f, 0);").len(), 1);
    assert_eq!(one("page_made_up", "setInterval\n(f, 0);").len(), 1);
    assert_eq!(one("page_made_up", "window.setTimeout\n= (f, ms) => 1;").len(), 1);
    assert_eq!(one("page_made_up", "setTimeout (f, 0);"), Vec::<String>::new());
}

#[test]
fn the_fake_clock_of_the_gate_is_allowed_by_its_text_and_nothing_else_is() {
    let clock = "const real = { st: window.setTimeout };\nwindow.setTimeout = (f, ms) => { return 1; };\nwindow.setTimeout = real.st;\n";
    assert_eq!(one("page_gate", clock), Vec::<String>::new());
    assert_eq!(one("page_other", clock).len(), 2);
    assert_eq!(
        one("page_gate", "setTimeout(r, 50);").len(),
        1,
        "a real fixed wait in the gate file still fails"
    );
}

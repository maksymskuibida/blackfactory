//! The macOS tests are shared between jobs: each test goes to one part, and the parts take about as long.

use serde_json::json;
use std::fs;
use std::path::Path;
use std::process::Command;

fn parts(args: &[&str]) -> String {
    let o = Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/ci/parts.py"))
        .args(args)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn the_parts_hold_every_test_once_and_take_about_as_long() {
    let tmp = tempfile::tempdir().unwrap();
    let at = |n: &str| tmp.path().join(n).to_str().unwrap().to_string();
    let case = |is_in: bool| json!({"filter-match": {"status": if is_in { "matches" } else { "mismatch" }}});
    let list = json!({"rust-suites": {
        "bf::all": {"testcases": {"slow::a": case(true), "slow::b": case(true), "quick::a": case(true), "timing::a": case(false),
            "a_new_one::a": case(true), "middle::a": case(true)}},
        "bf": {"testcases": {"quick::unit::a": case(true), "alone": case(true)}}}});
    fs::write(at("list"), list.to_string()).unwrap();
    fs::write(at("times"), "# seconds\nslow 10\nquick 1\nmiddle 13\n").unwrap();
    let filter = |part: usize, of: usize| {
        parts(&[
            "filter",
            &at("list"),
            &at("times"),
            &part.to_string(),
            &of.to_string(),
        ])
    };
    // One part: 20 for `slow`, 13 for `middle`, 8 each for the two that no time names, 2 for `quick`.
    assert_eq!(filter(1, 1), "test(/^(a_new_one|alone|quick)(::|$)/) | test(/^(middle::a|slow::a|slow::b)$/)\n");
    // Of every number of parts, each test that is listed is in exactly one, and no part is longer than a fair share
    // and the longest single thing in it.
    let tests = ["slow::a", "slow::b", "quick::a", "quick::unit::a", "a_new_one::a", "middle::a", "alone"];
    let takes = [10, 10, 1, 1, 8, 13, 8];
    for of in 1..=8 {
        let all: Vec<String> = (1..=of).map(|part| filter(part, of)).collect();
        let is_in = |filter: &str, test: &str| {
            let of_kind = |end: &str| filter.split(" | ").find_map(|f| f.trim().strip_prefix("test(/^(")?.strip_suffix(end));
            let has = |names: Option<&str>, name: &str| names.is_some_and(|n| n.split('|').any(|n| n == name));
            has(of_kind(")$/)"), test) || has(of_kind(")(::|$)/)"), test.split("::").next().unwrap())
        };
        for test in tests {
            assert_eq!(all.iter().filter(|f| is_in(f, test)).count(), 1, "{test} of {of}: {all:?}");
        }
        for f in &all {
            let long: i32 = tests.iter().zip(takes).filter(|(t, _)| is_in(f, t)).map(|(_, s)| s).sum();
            assert!(long <= 51 / of as i32 + 13, "{long} of {of}: {f}");
        }
    }
    assert_eq!(filter(8, 8), "none()\n");
    let report = "<testsuites><testsuite name=\"bf::all\"><testcase name=\"slow::a\" time=\"4.0\"/><testcase name=\"slow::b\" time=\"2.0\"/></testsuite></testsuites>";
    fs::write(at("report"), report).unwrap();
    assert!(parts(&["times", &at("report")]).ends_with("\nslow 3.000\n"));
    assert_eq!(
        parts(&["slowest", &at("report")]),
        "     4.0 s  slow::a\n     2.0 s  slow::b\n"
    );
}

#[test]
fn the_sync_tests_are_dealt_one_by_one_and_spread_first() {
    let tmp = tempfile::tempdir().unwrap();
    let at = |n: &str| tmp.path().join(n).to_str().unwrap().to_string();
    let matches = json!({"filter-match": {"status": "matches"}});
    let sync: Vec<String> = (0..10).map(|n| format!("sync_{}::t{n}", if n < 7 { "one" } else { "two" })).collect();
    let mut cases: serde_json::Map<_, _> = sync.iter().map(|t| (t.clone(), matches.clone())).collect();
    cases.insert("big::a".to_string(), matches.clone());
    fs::write(at("list"), json!({"rust-suites": {"bf::all": {"testcases": cases}}}).to_string()).unwrap();
    // One test of `big` takes longer than all the others, so by the times alone its part would get no other.
    fs::write(at("times"), "big 100\nsync_one 1\nsync_two 1\n").unwrap();
    let mut seen = Vec::new();
    for part in 1..=5 {
        let filter = parts(&["filter", &at("list"), &at("times"), &part.to_string(), "5"]);
        let here: Vec<&String> = sync
            .iter()
            .filter(|t| filter.split(" | ").any(|f| f.trim().trim_start_matches("test(/^(").trim_end_matches(")$/)").split('|').any(|n| n == *t)))
            .collect();
        assert_eq!(here.len(), 2, "{filter}");
        seen.extend(here);
    }
    seen.sort();
    assert_eq!(seen, sync.iter().collect::<Vec<_>>());
}

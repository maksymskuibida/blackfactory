//! The failing tests a run names, and the command that runs only them.

use bf::failing::{failing_tests, rerun_command};

fn names(out: &str) -> Vec<String> {
    failing_tests(out).into_iter().map(|(n, _)| n).collect()
}

fn list(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn failing_names_xctest_on_macos_names_class_and_method() {
    let out = "/p/Tests/LintTests.swift:56: error: -[L10nLintTests.LintTests testWrapped] : XCTAssertFalse failed\nTest Case '-[L10nLintTests.LintTests testWrapped]' failed (0.064 seconds).\nTest Case '-[L10nLintTests.LintTests testFine]' passed (0.001 seconds).\n";
    let found = failing_tests(out);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "L10nLintTests.LintTests/testWrapped");
    assert!(found[0].1.contains("XCTAssertFalse failed"), "{}", found[0].1);
}

#[test]
fn failing_names_xctest_on_linux_and_swift_testing_are_read() {
    assert_eq!(names("Test Case 'LintTests.testWrapped' failed (0.1 seconds)\n"), ["LintTests/testWrapped"]);
    assert_eq!(names("\u{2718} Test checksOrder() failed after 0.002 seconds with 1 issue.\n"), ["checksOrder()"]);
}

#[test]
fn failing_names_cargo_output_is_still_read_once_per_test() {
    let out = "        FAIL [   0.011s] bf mod_a::first\n        FAIL [   0.011s] bf mod_a::first\ntest mod_b::second ... FAILED\n";
    assert_eq!(names(out), ["mod_a::first", "mod_b::second"]);
}

#[test]
fn failing_names_output_with_no_known_format_names_none() {
    assert!(names("error: could not compile `x`\nFAIL: no process-started line\n").is_empty());
}

#[test]
fn rerun_command_cargo_keeps_the_flags_and_drops_old_filters() {
    let got = rerun_command("cargo nextest run --no-fail-fast -p bf -E test(a) old_filter -- --skip x", &list(&["m::a", "m::b"]));
    assert_eq!(got.as_deref(), Some("cargo nextest run --no-fail-fast -p bf m::a m::b -- --exact"));
    let got = rerun_command("cargo +nightly test --test all", &list(&["m::a"]));
    assert_eq!(got.as_deref(), Some("cargo +nightly test --test all m::a -- --exact"));
}

#[test]
fn rerun_command_swift_gives_one_filter_per_test() {
    let got = rerun_command("swift test --disable-sandbox --filter Old", &list(&["A.B/testC", "checks()"]));
    assert_eq!(got.as_deref(), Some("swift test --disable-sandbox --filter A.B/testC --filter 'checks()'"));
    assert_eq!(rerun_command("swift test", &list(&["a display name"])), None);
}

#[test]
fn rerun_command_quotes_a_name_with_spaces_and_refuses_what_it_cannot_narrow() {
    let got = rerun_command("cargo test --doc", &list(&["src/lib.rs - f (line 3)"]));
    assert_eq!(got.as_deref(), Some("cargo test --doc 'src/lib.rs - f (line 3)' -- --exact"));
    assert_eq!(rerun_command("sh -c swift test && swift run x", &list(&["a/b"])), None);
    assert_eq!(rerun_command("cargo build", &list(&["a"])), None);
    assert_eq!(rerun_command("cargo test", &[]), None);
}

//! The failing tests a run names, and the command that runs only them.

use bf::failing::failing_tests;

fn names(out: &str) -> Vec<String> {
    failing_tests(out).into_iter().map(|(n, _)| n).collect()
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
fn failing_names_the_swift_testing_run_summary_is_no_test() {
    let out = "\u{2718} Test checksOrder() failed after 0.002 seconds with 1 issue.\n\u{2718} Test run with 5 tests failed after 0.01 seconds with 2 issues.\n";
    assert_eq!(names(out), ["checksOrder()"]);
}


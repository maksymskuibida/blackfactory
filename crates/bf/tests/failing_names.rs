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

fn words(c: &str) -> Vec<String> {
    c.split_whitespace().map(String::from).collect()
}

#[test]
fn failing_names_the_swift_testing_run_summary_is_no_test() {
    let out = "\u{2718} Test checksOrder() failed after 0.002 seconds with 1 issue.\n\u{2718} Test run with 5 tests failed after 0.01 seconds with 2 issues.\n";
    assert_eq!(names(out), ["checksOrder()"]);
}

#[test]
fn rerun_command_cargo_puts_every_name_after_the_dashes() {
    let got = rerun_command(&words("cargo test --test all"), &list(&["m::a", "m::b"]));
    assert_eq!(got.as_deref(), Some("cargo test --test all -- --exact m::a m::b"));
    let got = rerun_command(&words("cargo nextest run --no-fail-fast -p bf -E test(a) old -- --skip x"), &list(&["m::a"]));
    assert_eq!(got.as_deref(), Some("cargo nextest run --no-fail-fast -p bf -- --exact m::a"));
}

#[test]
fn rerun_command_keeps_what_the_test_program_was_given() {
    let got = rerun_command(&words("cargo test -- --ignored --test-threads 1 --skip x other"), &list(&["m::a"]));
    assert_eq!(got.as_deref(), Some("cargo test -- --ignored --test-threads 1 --exact m::a"));
}

#[test]
fn rerun_command_a_flag_that_takes_a_value_keeps_it_and_loses_no_name() {
    let got = rerun_command(&words("cargo nextest run -P ci --status-level all"), &list(&["m::a"]));
    assert_eq!(got.as_deref(), Some("cargo nextest run -P ci --status-level all -- --exact m::a"));
    let argv = ["cargo", "test", "--features", "a b"].map(String::from);
    assert_eq!(rerun_command(&argv, &list(&["m::a"])).as_deref(), Some("cargo test --features 'a b' -- --exact m::a"));
}

#[test]
fn rerun_command_swift_gives_one_escaped_filter_per_test() {
    let got = rerun_command(&words("swift test --disable-sandbox --filter Old"), &list(&["A.B/testC", "checks(x:)"]));
    assert_eq!(got.as_deref(), Some("swift test --disable-sandbox --filter 'A\\.B/testC' --filter 'checks\\(x:\\)'"));
    assert_eq!(rerun_command(&words("swift test"), &list(&["a display name"])), None);
}

#[test]
fn rerun_command_quotes_a_name_with_spaces_and_refuses_what_it_cannot_narrow() {
    let got = rerun_command(&words("cargo test --doc"), &list(&["src/lib.rs - f (line 3)"]));
    assert_eq!(got.as_deref(), Some("cargo test --doc -- --exact 'src/lib.rs - f (line 3)'"));
    assert_eq!(rerun_command(&words("sh -c swift test && swift run x"), &list(&["a/b"])), None);
    assert_eq!(rerun_command(&words("cargo build"), &list(&["a"])), None);
    assert_eq!(rerun_command(&words("cargo test"), &[]), None);
}

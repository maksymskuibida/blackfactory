//! Probe p1 of the K-22 review, kept whole as text and judged by the clock scan as a planted case: the scan
//! must name both of its tests. (A real test file with these tests would be named by the real scan.)

use crate::clock_scan::{clock_problems, Kind, Src};

/// The review's probe p1, kept whole as text (stored in the intent's evidence, K-22-review-1): two default
/// tests decided by a wall clock under 20 s, one through an alias of `Instant`, one through a `match`. As a
/// file of `tests/` the real scan would name them, so the scan reads the text as a planted case instead.
const PROBE_P1: &str = r####"//! Probe of the clock scan (K-22 review): two default-suite tests whose pass is decided by a wall clock
//! under 20 s, written so that no clock word stands in the condition the scan reads.

use std::time::{Duration, Instant as Clock};

/// The clock read through an alias of `Instant`: the condition holds no clock word.
#[test]
fn probe_an_aliased_clock_decides_a_default_test() {
    let t = Clock::now();
    let x: u64 = (0..1000u64).sum();
    assert!(x > 0);
    assert!(Clock::now() - t < Duration::from_millis(500), "slow");
}

/// The clock read in a `match`, which the scan does not take for a condition.
#[test]
fn probe_a_match_on_elapsed_decides_a_default_test() {
    let t = std::time::Instant::now();
    match t.elapsed() < Duration::from_millis(500) {
        true => {}
        false => panic!("slow"),
    }
}
"####;

#[test]
fn the_stored_probe_p1_is_named_by_the_scan_for_both_of_its_tests() {
    let p = clock_problems(&[Src::new(
        "tests/probe_clock_scan.rs",
        PROBE_P1,
        Kind::TestFile,
    )]);
    assert_eq!(p.len(), 2, "{p:?}");
    for f in [
        "probe_an_aliased_clock_decides_a_default_test",
        "probe_a_match_on_elapsed_decides_a_default_test",
    ] {
        assert!(p.iter().any(|l| l.contains(f)), "{f}: {p:?}");
    }
    assert!(
        p.iter().all(|l| l.contains("tests/probe_clock_scan.rs")),
        "{p:?}"
    );
}

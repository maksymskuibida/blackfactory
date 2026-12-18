//! Probe p2 of the K-22 review, kept whole as text and judged by the processor-time scan as a planted case: the
//! scan must name it. (A real test file with this budget call would be named by the real scan.)

use crate::cpu_scan::{reader_problems, Src};

/// The review's probe p2, kept whole as text (stored in the intent's evidence, K-22-review-1): a budget fed by
/// the closure's result of `measure`, a wall reading made in a helper.
const PROBE_P2: &str = r####"//! Probe of the processor-time scan (K-22 review): a budget fed by the first value `measure` returns,
//! which is whatever its closure returns, here a wall-clock reading made in a helper.

#[path = "support/cpu_time.rs"]
mod cpu_time;

fn wall_of(f: impl FnOnce()) -> std::time::Duration {
    let t = std::time::Instant::now();
    f();
    t.elapsed()
}

#[test]
fn timing_probe_a_wall_reading_passed_through_measure() {
    let (wall, _cpu) = cpu_time::measure(|| wall_of(|| std::thread::sleep(std::time::Duration::from_millis(5))));
    cpu_time::budget("probe wall through measure", cpu_time::ms(wall), 1000.0);
}
"####;

#[test]
fn the_stored_probe_p2_is_named_by_the_scan_as_the_closures_result_of_measure() {
    let p = reader_problems(&[Src::new("tests/probe_cpu_scan.rs", PROBE_P2, false)]);
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].contains("tests/probe_cpu_scan.rs"), "{p:?}");
    assert!(
        p[0].contains("closure's result of `measure`") && p[0].contains("not its processor time"),
        "{p:?}"
    );
}

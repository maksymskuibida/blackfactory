//! A summary that a read built is kept by the renewals after it.

use crate::common;
use bf::events::Place;
use bf::loadstats::{get, Kind};
use bf::statecache::Cx;
use bf::store::Project;
use common::*;
use serde_json::json;

fn cost(p: &Project, n: usize) {
    let items = (0..n)
        .map(|i| ("cost.recorded".to_string(), json!({"n": i})))
        .collect();
    bf::context::record::append_many_at(p, Place::Intent, items).unwrap();
}

// ---- summaries that were not trusted, and renewals ----

/// A summary that was not trusted is built and stored by the read itself; its file key then changes, and
/// the renewals after it keep it all the same, with no read to hide that beforehand.
#[test]
fn a_summary_built_and_stored_by_the_read_is_kept_by_the_renewals_that_follow() {
    let two = TwoIntents::new();
    let (mine, other) = (
        two.project("default", "alpha"),
        two.project("default", "beta"),
    );
    cost(&other, 2);
    let mut cx = Cx::new(&mine);
    let _ = cx.state().unwrap();
    let reads = get(Kind::SummaryReads);
    let first = bf::standing::summary::of(&cx, "default", "beta").unwrap();
    cx.renew().unwrap();
    cx.renew().unwrap();
    let again = bf::standing::summary::of(&cx, "default", "beta").unwrap();
    assert_eq!(
        get(Kind::SummaryReads) - reads,
        1,
        "read once over two renewals"
    );
    assert_eq!(first.head_count, again.head_count);
    // A write meanwhile is still seen.
    cost(&other, 1);
    cx.renew().unwrap();
    let after = bf::standing::summary::of(&cx, "default", "beta").unwrap();
    assert_eq!(get(Kind::SummaryReads) - reads, 2);
    assert_eq!(after.head_count, first.head_count + 1);
}


/// An old project keeps its first intent flat, with no summary file. Its summary is kept while nothing was
/// written, and read again when only that intent wrote.
#[test]
fn a_flat_first_intents_summary_is_read_again_after_a_renewal_when_only_it_wrote() {
    let fx = Fx::light_intent();
    let flat = fx.project();
    assert!(flat.layout.flat_exists, "the fixture is a flat project");
    let (space, first) = (flat.space().to_string(), flat.intent().to_string());
    let mine = flat.clone().with_intent(&space, "beta").unwrap();
    let mut cx = Cx::new(&mine);
    let reads = get(Kind::SummaryReads);
    let before = bf::standing::summary::of(&cx, &space, &first).unwrap();
    cx.renew().unwrap();
    cx.renew().unwrap();
    bf::standing::summary::of(&cx, &space, &first).unwrap();
    assert_eq!(get(Kind::SummaryReads) - reads, 1, "nothing written, kept");
    // Only the flat intent writes: its log moves, and this context's heads do not.
    cost(&flat, 1);
    cx.renew().unwrap();
    let after = bf::standing::summary::of(&cx, &space, &first).unwrap();
    assert_eq!(after.head_count, before.head_count + 1);
}

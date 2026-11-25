//! The coverage page data of the view split (U-1): the page builds as before and keeps the contract.

mod common;
use common::*;

#[test]
fn the_coverage_page_builds_and_keeps_the_contract() {
    let fx = Fx::tiny_project();
    let v = fx.must(&["view", "coverage", "--json"]).json();
    assert_contract("coverage", &v);
    assert_eq!(v["kind"], "coverage");
}

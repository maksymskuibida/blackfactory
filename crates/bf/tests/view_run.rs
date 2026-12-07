//! The run page data of the view split (U-1): the page builds as before and keeps the contract.

mod common;
use common::*;

#[test]
fn the_run_page_builds_and_keeps_the_contract() {
    let fx = Fx::tiny_run();
    let v = fx.must(&["view", "run", "--json"]).json();
    assert_contract("run", &v);
    assert_eq!(v["kind"], "run");
}

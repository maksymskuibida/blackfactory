//! The checkpoint page data of the view split (U-1): the page builds as before and keeps the contract.

mod common;
use common::*;

#[test]
fn the_checkpoint_page_builds_and_keeps_the_contract() {
    let fx = Fx::tiny_project();
    let v = fx.must(&["view", "checkpoint", "K-1", "--json"]).json();
    assert_contract("checkpoint", &v);
    assert_eq!(v["kind"], "checkpoint");
    assert_eq!(v["id"], "K-1");
}

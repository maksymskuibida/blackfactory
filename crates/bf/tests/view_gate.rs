//! The gate page of the view split (U-1): the page builds as before through the gate module.

mod common;
use common::*;

#[test]
fn the_idea_gate_page_builds_and_keeps_the_contract() {
    let fx = Fx::tiny_project();
    let v = fx.must(&["view", "gate", "idea", "--json"]).json();
    assert_contract("gate", &v);
    assert_eq!(v["kind"], "gate");
}

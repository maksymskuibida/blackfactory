//! The ui gate page of the view split (U-1): the gate module calls the stage file and the page data
//! stays as before.

mod common;
use common::*;

#[test]
fn the_ui_gate_page_builds_and_keeps_the_contract() {
    let fx = Fx::tiny_project();
    let v = fx.must(&["view", "gate", "ui", "--json"]).json();
    assert_contract("gate", &v);
    assert_eq!(v["kind"], "gate");
    assert_eq!(v["id"], "ui-draft");
}

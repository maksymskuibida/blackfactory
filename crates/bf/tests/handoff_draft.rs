//! FU-5: a handoff changed by an amendment the human has not approved is a draft and has no force, so the
//! brief of the unit it joins names it as a draft and gives no contract from it.

mod common;
use common::Fx;
use std::fs;

fn brief_text(fx: &Fx, unit: &str) -> String {
    let v = fx.must(&["brief", unit, "--role", "builder", "--json"]).json();
    fs::read_to_string(v["path"].as_str().unwrap()).unwrap()
}

#[test]
fn a_draft_handoff_gives_no_contract_in_the_brief() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    let md = brief_text(&fx, "U-2");
    assert!(md.contains("Same tone as the greeting."), "{md}");
    fx.must(&["amend", "open", "H-1"]);
    let f = fx.root.join("h1.toml");
    fs::write(
        &f,
        "id=\"H-1\"\nkind=\"handoff\"\nfrom=\"U-1\"\nto=\"U-2\"\nthing=\"the greeting wording\"\ncontract=\"A new tone.\"\n",
    )
    .unwrap();
    fx.must(&["record", "put", "handoff", "--file", f.to_str().unwrap(), "--replace"]);
    let md = brief_text(&fx, "U-2");
    assert!(!md.contains("A new tone."), "{md}");
    assert!(!md.contains("Same tone as the greeting."), "{md}");
    assert!(
        md.contains("H-1: changed by A-1, which the human has not approved; the draft does not count"),
        "{md}"
    );
    // The sender's brief says the same.
    let md = brief_text(&fx, "U-1");
    assert!(md.contains("H-1: changed by A-1"), "{md}");
}

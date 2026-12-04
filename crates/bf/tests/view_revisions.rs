//! The revision list of a gate page: each revision of the document with its number, oldest first, and the note the
//! human sent the round before back with, so the page can list the revisions and colour each change by the one
//! that made it.

mod common;
use common::*;
use std::fs;

#[test]
fn a_gate_page_lists_each_revision_with_the_note_it_answers() {
    let fx = Fx::new();
    fx.tiny();
    fs::write(fx.root.join("factory/idea.md"), "# A greeting service\n\nSay hello.\n").unwrap();
    fx.must(&["gate", "open", "idea"]);
    let r1 = fx.must(&["view", "gate", "idea-r1", "--json"]).json();
    assert_eq!(r1["page"]["revisions"], serde_json::json!([{"n": 1}]), "{}", r1["page"]);
    fx.human("not yet, add a farewell");
    fx.must(&["gate", "reject", "idea", "--quote", "not yet, add a farewell", "--note", "Add a farewell."]);
    fs::write(fx.root.join("factory/idea.md"), "# A greeting service\n\nSay hello and goodbye.\n").unwrap();
    fx.must(&["gate", "open", "idea"]);
    let r2 = fx.must(&["view", "gate", "idea-r2", "--json"]).json();
    assert_contract("gate round 2", &r2);
    assert_eq!(
        r2["page"]["revisions"],
        serde_json::json!([{"n": 1}, {"n": 2, "note": "Add a farewell."}]),
        "{}",
        r2["page"]
    );
    // The first round's page lists only what it had then.
    let again = fx.must(&["view", "gate", "idea-r1", "--json"]).json();
    assert_eq!(again["page"]["revisions"], serde_json::json!([{"n": 1}]));
}

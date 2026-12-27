//! `bf glossary`: what every id stands for, and the sentences that name an id with its title.

use crate::common;
use common::*;
use serde_json::Value;
use std::fs;

const RECORD: &str = "# Design\n\n## Rules\n\n### J-1 The start\n\n- N-1 | promise | The history is kept for a week.\n- total | promise | The total stands first.\n- Q-1 | question | Which colour?\n";

fn write(fx: &Fx, text: &str) {
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), text).unwrap();
}

fn decide(fx: &Fx) {
    let what = "Bookings are kept for a year";
    let args = ["decision", "add", "--important", "--what", what, "--why", "It is cheaper."];
    let more = ["--undo", "Put it back.", "--redo-cost", "A day."];
    fx.must(&[&args[..], &more[..]].concat());
}

fn ids(fx: &Fx) -> Value {
    let v = fx.must(&["glossary", "--json"]).json();
    assert_eq!(v["contract"], "glossary/1", "{v}");
    v["ids"].clone()
}

#[test]
fn every_kind_of_id_has_its_kind_and_title() {
    let fx = Fx::light_intent();
    write(&fx, RECORD);
    decide(&fx);
    fx.must(&["cleanup", "add", "other", "a scratch copy", "--why", "A trial."]);
    fs::write(
        fx.project().layout.intent_git().join("ledger.md"),
        "# Stands\n\n## Now\n\n- L-1 | task | Pick a name.\n- N-1 | task | Another sentence.\n",
    )
    .unwrap();
    let ids = ids(&fx);
    for (id, kind, label, title) in [
        ("D-1", "decision", "Decision", "Bookings are kept for a year"),
        ("N-1", "promise", "Promise", "The history is kept for a week."),
        ("Q-1", "question", "Question", "Which colour?"),
        ("J-1", "group", "Group", "The start"),
        ("L-1", "task", "Task", "Pick a name."),
    ] {
        let of = &ids[id];
        assert_eq!(of["kind"], kind, "{id}: {ids}");
        assert_eq!(of["label"], label, "{id}: {ids}");
        assert_eq!(of["title"], title, "{id}: {ids}");
    }
    assert_eq!(ids["C-1"]["label"], "Cleanup entry", "{ids}");
    assert!(ids["C-1"]["title"].as_str().unwrap().contains("a scratch copy"), "{ids}");
    assert_eq!(ids["total"]["title"], "The total stands first.", "{ids}");
    let said = fx.must(&["glossary"]).stdout;
    assert!(said.contains("Decision D-1: Bookings are kept for a year"), "{said}");
}

#[test]
fn a_promise_that_is_gone_keeps_its_title_and_its_change_has_it_too() {
    let fx = Fx::light_intent();
    write(&fx, RECORD);
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/p"]);
    assert_eq!(fx.human("The gate plan is approved.").code, 0);
    fx.must(&["word", "--quote", "The gate plan is approved.", "--gate", "plan"]);
    write(&fx, &RECORD.replace("for a week", "for a year"));
    let next = fx.must(&["next"]).stdout;
    assert!(next.contains("N-1 (The history is kept for a week)"), "{next}");
    assert!(!next.contains("for a year"), "no text comes before the human by the way: {next}");
    write(&fx, "# Design\n\n## Rules\n\n- N-2 | promise | Another one.\n");
    let ids = ids(&fx);
    assert_eq!(ids["N-1"]["title"], "The history is kept for a week.", "{ids}");
    assert_eq!(ids["plan"]["label"], "Gate", "{ids}");
    assert_eq!(ids["chg-N-1"]["label"], "Change", "{ids}");
    assert_eq!(ids["chg-N-1"]["title"], "The history is kept for a week.", "{ids}");
    let next = fx.must(&["next"]).stdout;
    let line = "N-1 (The history is kept for a week) is a change";
    assert!(next.contains(line), "{next}");
}

#[test]
fn what_waits_is_named_with_its_title_and_the_panel_gets_the_glossary() {
    let fx = Fx::light_intent();
    decide(&fx);
    let line = "D-1 (Bookings are kept for a year) is on the open list and waits for you.";
    assert!(fx.must(&["waiting"]).stdout.contains(line));
    let v = fx.must(&["ledger", "--json"]).json();
    assert_eq!(v["engine"]["glossary"]["ids"]["D-1"]["label"], "Decision", "{v}");
    let pulse = fx.must(&["pulse"]).stdout;
    assert!(pulse.contains("D-1 (Bookings are kept for a year)"), "{pulse}");
}

#[test]
fn an_intent_with_nothing_in_it_knows_no_id() {
    let fx = Fx::light_intent();
    assert!(fx.must(&["glossary"]).stdout.contains("No id is known yet."));
}

#[test]
fn the_page_of_a_gate_holds_what_every_id_on_it_stands_for() {
    let fx = Fx::light_intent();
    let text = RECORD.replace("Which colour?", "Which colour, after D-1 and N-9?");
    write(&fx, &(text.clone() + "- N-9 | promise | It goes away.\n"));
    decide(&fx);
    let saw = "the login takes any password";
    let said = fx.must(&["check", "security", "open", "--saw", saw, "--json"]).json();
    let id = bf::facts::security::id_of(&said);
    let args = ["--important", "--what", "Another one", "--why", "x", "--undo", "x", "--redo-cost", "x"];
    fx.must(&[&["decision", "add"][..], &args[..]].concat());
    fx.must(&["cleanup", "add", "other", "a scratch copy", "--why", "A trial."]);
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/p"]);
    assert_eq!(fx.human("The gate plan is approved.").code, 0);
    fx.must(&["word", "--quote", "The gate plan is approved.", "--gate", "plan"]);
    fx.must(&["judge", "mode", "strict"]);
    // One promise says something else now, and one is gone while a text still names it.
    write(&fx, &text.replace("for a week", "for a year").replace("Which colour,", &format!("Which colour, see {id},")));
    let o = fx.must(&["gate", "open", "later", "--kind", "look", "--json"]).json();
    let page: Value =
        serde_json::from_str(&fs::read_to_string(o["data_json"].as_str().unwrap()).unwrap()).unwrap();
    let names = &page["glossary"]["ids"];
    assert_eq!(page["glossary"]["contract"], "glossary/1");
    for (id, label, title) in [
        // The page shows the text of now, so its own item is told by it.
        ("N-1", "Promise", "The history is kept for a year."),
        ("N-9", "Promise", "It goes away."),
        ("D-1", "Decision", "Bookings are kept for a year"),
        ("J-1", "Group", "The start"),
        (&id, "Security finding", saw),
    ] {
        assert_eq!(names[id]["label"], label, "{id}: {names}");
        assert_eq!(names[id]["title"], title, "{id}: {names}");
    }
    let mut shown = Vec::new();
    for s in page["sections"].as_array().unwrap() {
        for g in s["groups"].as_array().unwrap() {
            shown.extend(g["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_string()));
        }
    }
    assert!(shown.len() > 4, "{shown:?}");
    assert!(shown.iter().all(|id| names[id]["title"].is_string()), "{shown:?}: {names}");
    assert!(names.get("C-1").is_none(), "what the page does not name is left out: {names}");
}

#[test]
fn a_proposed_rule_is_told_by_its_words_and_a_hook_entry_by_its_text() {
    let fx = Fx::light_intent();
    let rule = "Every page has one heading.";
    fx.must(&["rule", "propose", "--level", "factory", "--text", rule, "--why", "It helps."]);
    fx.must(&["hooks", "add", "stop", "--reminder", "Look at RP-1 once more."]);
    write(&fx, "# Design\n\n## Rules\n\n- N-1 | promise | The entry H-1 stays, and so does RP-1.\n- total | promise | The total.\n");
    let o = fx.must(&["gate", "open", "plan", "--kind", "design", "--json"]).json();
    let page: Value =
        serde_json::from_str(&fs::read_to_string(o["data_json"].as_str().unwrap()).unwrap()).unwrap();
    let panel = fx.must(&["ledger", "--json"]).json()["engine"]["glossary"].clone();
    for names in [&page["glossary"]["ids"], &panel["ids"], &ids(&fx)] {
        assert_eq!(names["RP-1"]["title"], rule, "{names}");
        assert_eq!(names["RP-1"]["label"], "Proposed rule", "{names}");
        assert_eq!(names["H-1"]["title"], "Look at RP-1 once more.", "{names}");
        // The page knows the gate that it is of, also at its first opening.
        assert_eq!(names["plan"]["label"], "Gate", "{names}");
    }
    let waits = fx.must(&["waiting"]).stdout;
    assert!(waits.contains("RP-1 (Every page has one heading)"), "{waits}");
}

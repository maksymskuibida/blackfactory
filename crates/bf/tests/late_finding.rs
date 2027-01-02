//! A security finding that came after the page of the final gate was opened holds the human's yes back while it is open,
//! because they could not see it.

use crate::common::*;
use crate::verify_final::{approve, records, verified};
use serde_json::{json, Value};
use std::fs;

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n- N-2 | promise | It prints.\n";
const PASS: &str = "- N-1 | pass | It loads.\n  steps: Opened it.\n- N-2 | pass | It prints.\n  steps: Printed it.\n";
const YES: [&str; 5] = ["gate", "approve", "done", "--quote", "it is done"];

/// An intent whose final gate can open.
fn near() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    fs::write(fx.root.join("label.txt"), "Buy").unwrap();
    fx.commit_all("label");
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, PASS);
    fx
}

fn open(fx: &Fx) {
    fx.must(&["gate", "open", "done", "--kind", "final"]);
    fx.must(&["page", "set", "gate-done", "https://example.com/pages/done"]);
}

fn finds(fx: &Fx, saw: &str) -> String {
    let said = fx.must(&["check", "security", "open", "--saw", saw]).stdout;
    said[said.find("S-").unwrap()..][..8].to_string()
}

fn finished(fx: &Fx) -> bool {
    fx.must(&["status", "--json"]).json()["finished"] == true
}

fn words(fx: &Fx) -> usize {
    let log = bf::events::load_log(&fx.project()).unwrap().events;
    log.iter().filter(|e| e["kind"] == "word.recorded").count()
}

#[test]
fn a_finding_after_the_opening_holds_the_yes_back_until_each_is_mended_or_set_aside() {
    let fx = near();
    open(&fx);
    let (one, two) = (finds(&fx, "A token stands in the log."), finds(&fx, "The {id} is not checked."));
    fx.human("Yes, it is done.");
    let before = words(&fx);
    let said = fx.refused(&YES).all();
    for part in [
        [&one, ", \"A token stands in the log.\""].concat(),
        [&two, ", \"The {id} is not checked.\""].concat(),
        "bf check security clean".into(),
        ["bf check security aside ", &one].concat(),
    ] {
        assert!(said.contains(&part), "{part}: {said}");
    }
    assert!(words(&fx) == before && !finished(&fx));
    fx.must(&["check", "security", "aside", &one, "--why", "It can wait."]);
    let said = fx.refused(&YES).all();
    assert!(said.contains(&two) && !said.contains(&one), "{said}");
    fx.must(&["check", "security", "fixed", &two, "--why", "The key was replaced."]);
    fx.must(&YES);
    assert!(finished(&fx));
}

#[test]
fn a_finding_that_the_page_showed_or_that_a_clean_pass_closed_holds_nothing_back() {
    let fx = near();
    finds(&fx, "A token stands in the log.");
    open(&fx);
    fx.human("Yes, it is done.");
    fx.must(&YES);
    assert!(finished(&fx));
    let fx = near();
    open(&fx);
    finds(&fx, "A token stands in the log.");
    fx.must(&["check", "security", "clean", "--saw", "The login."]);
    fx.human("Yes, it is done.");
    fx.must(&YES);
    assert!(finished(&fx));
}

#[test]
fn a_word_that_approves_nothing_is_recorded_as_ever() {
    let fx = near();
    open(&fx);
    finds(&fx, "A token stands in the log.");
    fs::write(fx.root.join("label.txt"), "Order").unwrap();
    fx.commit_all("more");
    fx.human("Yes, it is done.");
    let answer = fx.must(&[&YES[..], &["--json"]].concat()).json();
    assert!(answer["outdated"].as_str().unwrap().contains("the files are not the ones"), "{answer}");
}

/// The file of a machine without the key comes by a sync, and its clock says nothing of when it came.
#[test]
fn a_finding_without_a_seal_that_came_after_the_opening_holds_the_yes_back() {
    let fx = near();
    let p = fx.project();
    open(&fx);
    let content = json!({"repos": [{"repo": p.repos[0].name, "commit": "c", "files_hash": "h"}]});
    let line: Value = json!({"name": "security", "result": "failed", "saw": "A token stands in the log.",
        "ms": 1000, "by": "", "content": content});
    bf::standing::own::write(&p, "s-2", "check.remote", line).unwrap();
    fx.human("Yes, it is done.");
    assert!(fx.refused(&YES).all().contains("A token stands in the log."));
}

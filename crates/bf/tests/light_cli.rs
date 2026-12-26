//! The command lines of the one flow's promises and gates, run as the harness runs them.

use crate::common;
use common::*;
use std::fs;

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n- N-2 | promise | Nothing is shown in English.\n";

fn project() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), DESIGN).unwrap();
    fx
}

fn ok(fx: &Fx, args: &[&str]) -> String {
    let o = fx.bf(args);
    assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    o.stdout
}

fn refused(fx: &Fx, args: &[&str]) -> String {
    let o = fx.bf(args);
    assert_eq!(o.code, 2, "{args:?}: {}", o.all());
    o.all()
}

fn json_of(fx: &Fx, args: &[&str]) -> serde_json::Value {
    let mut all = args.to_vec();
    all.push("--json");
    serde_json::from_str(&ok(fx, &all)).unwrap()
}

#[test]
fn a_gate_is_opened_linked_and_approved_from_the_command_line() {
    let fx = project();
    let note = ["decision", "add", "--note", "--what", "A helper.", "--why", "Shorter."];
    assert!(ok(&fx, &note).contains("D-1"));
    ok(&fx, &["gate", "open", "plan", "--kind", "design"]);
    ok(&fx, &["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    assert_eq!(fx.human("Yes, I approve the plan except N-2.").code, 0);
    // There is no yes to a part of a page.
    refused(&fx, &["gate", "approve", "plan", "--except", "N-2", "--quote", "I approve the plan"]);
    assert_eq!(json_of(&fx, &["gate", "show", "plan"])["state"], "turned_down");
    assert_eq!(fx.human("Yes, I approve the plan.").code, 0);
    let done = json_of(&fx, &["gate", "approve", "plan", "--quote", "I approve the plan"]);
    assert_eq!(done["acts"][0]["act"], "approve_gate");
    let shown = json_of(&fx, &["gate", "show", "plan"]);
    assert_eq!(shown["approved"], true, "{shown}");
    assert!(ok(&fx, &["gate", "list"]).contains("plan"));
}

#[test]
fn one_word_from_the_command_line_holds_every_act_and_the_flags_reach_it() {
    let fx = project();
    let important = [
        "decision", "add", "--important", "--what", "One table.", "--why", "Less code.", "--undo",
        "Split it.", "--redo-cost", "An hour.",
    ];
    assert!(ok(&fx, &important).contains("D-1"));
    ok(&fx, &["gate", "open", "plan", "--kind", "design"]);
    ok(&fx, &["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    assert_eq!(fx.human("Yes, I approve the plan. Seen. I am away.").code, 0);
    let words = ["word", "--quote", "Yes, I approve the plan", "--gate", "plan", "--seen", "--absent"];
    let done = json_of(&fx, &words);
    assert_eq!(done["acts"].as_array().unwrap().len(), 3, "{done}");
    assert_eq!(fx.human("Redo D-1.").code, 0);
    json_of(&fx, &["word", "--quote", "Redo D-1", "--redo", "D-1"]);
    // The redo is recorded once, and only for an entry whose redo was asked.
    refused(&fx, &["decision", "redone", "D-9"]);
    ok(&fx, &["decision", "redone", "D-1"]);
    refused(&fx, &["decision", "redone", "D-1"]);
}

#[test]
fn the_judge_mode_loosens_only_with_the_humans_quoted_word() {
    let fx = project();
    ok(&fx, &["judge", "mode", "strict"]);
    let no = refused(&fx, &["judge", "mode", "normal"]);
    assert!(no.contains("judge mode normal --quote"), "{no}");
    assert_eq!(fx.human("Yes, the judge may be less strict.").code, 0);
    ok(
        &fx,
        &["judge", "mode", "normal", "--quote", "the judge may be less strict"],
    );
    assert!(ok(&fx, &["judge", "mode"]).contains("normal"));
    refused(&fx, &["judge", "mode", "loose"]);
}

#[test]
fn a_decision_says_whether_it_is_important_or_a_note() {
    let fx = project();
    refused(&fx, &["decision", "add", "--what", "w", "--why", "y"]);
    refused(
        &fx,
        &["decision", "add", "--note", "--important", "--what", "w", "--why", "y"],
    );
}

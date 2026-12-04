//! K-11 findings r6.1 and r6.2: the recheck under the log's lock refuses an event that cites a turn
//! already used, whether the mark is a `message.used` of the registry, an earlier decision of the
//! same log, or the abort of a review round.

mod common;
use bf::events;
use common::*;
use serde_json::json;

fn approved_plan() -> (Fx, u64) {
    let fx = Fx::tiny_project();
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    let p = fx.project();
    let st = events::replay(&p).unwrap();
    let turn = st.turns.iter().find(|t| t.used).expect("a used turn").seq;
    (fx, turn)
}

#[test]
fn a_second_decision_on_a_turn_an_earlier_decision_used_is_refused_at_the_append() {
    let (fx, turn) = approved_plan();
    let p = fx.project();
    let before = events::replay(&p).unwrap();
    let n = std::fs::read_to_string(p.log_path()).map(|s| s.lines().count()).unwrap_or(0);
    let e = events::append(
        &p,
        "gate.skip",
        json!({"gate_kind": "ui", "turn": turn, "quote": "I approve the plan."}),
    );
    assert!(e.is_err(), "the second decision on the same words was written");
    let after = events::replay(&p).unwrap();
    assert!(after.ignored.len() <= before.ignored.len(), "an ignored event was written");
    let m = std::fs::read_to_string(p.log_path()).map(|s| s.lines().count()).unwrap_or(0);
    assert_eq!(n, m, "the log grew");
}

#[test]
fn an_abort_citing_a_used_turn_is_refused_at_the_append() {
    let (fx, turn) = approved_plan();
    let p = fx.project();
    let e = events::append(
        &p,
        "checkpoint.review.done",
        json!({"checkpoint": "K-1", "round": 1, "content": "c", "result": "void", "findings": [],
               "aborted_by_human": true, "turn": turn, "quote": "I approve the plan."}),
    );
    assert!(e.is_err(), "the abort on a used turn was written");
}

#[test]
fn a_review_done_that_is_no_abort_cites_no_turn_and_is_taken() {
    let (fx, _) = approved_plan();
    let p = fx.project();
    events::append(
        &p,
        "checkpoint.review.done",
        json!({"checkpoint": "K-1", "round": 1, "content": "c", "result": "void", "findings": []}),
    )
    .unwrap();
}

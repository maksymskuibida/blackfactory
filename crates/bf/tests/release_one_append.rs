//! K-11 finding r7.1: the review release is one decision, so its fix opening and its release are written in
//! one append and the recheck under the log's lock takes or refuses both.

mod common;
use bf::events;
use common::*;
use serde_json::json;

#[test]
fn a_release_citing_a_used_turn_leaves_neither_its_fix_opening_nor_itself_in_the_log() {
    let fx = Fx::tiny_project();
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    let p = fx.project();
    let st = events::replay(&p).unwrap();
    let turn = st.turns.iter().find(|t| t.used).expect("a used turn").seq;
    let lines = |p: &bf::store::Project| {
        std::fs::read_to_string(p.log_path()).map(|s| s.lines().count()).unwrap_or(0)
    };
    let n = lines(&p);
    let e = events::append_many(
        &p,
        vec![
            (
                "checkpoint.fix.open".to_string(),
                json!({"checkpoint": "K-1", "source": "review", "opened_by": "release", "findings": [],
                       "finding_ids": [], "human": null, "confirm": true}),
            ),
            (
                "checkpoint.review.release".to_string(),
                json!({"checkpoint": "K-1", "after_round": 1, "turn": turn, "quote": "I approve the plan."}),
            ),
        ],
    );
    assert!(e.is_err(), "the release on a used turn was written");
    assert_eq!(n, lines(&p), "the fix opening stayed in the log");
}

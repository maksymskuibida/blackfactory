//! An abort whose quote is not in its turn ends no round: `ckreview::rounds` and the replay agree (K-11 f1.1).

mod common;
use common::*;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

/// One unit lands, the review round of K-1 opens, an amendment reopens the unit and the unit is built and
/// reviewed again. Landing then waits for the round.
fn deadlocked() -> Fx {
    let fx = Fx::new();
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"true\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\",\"X-3\"]\n"),
    ] {
        let r = fx.put(k, t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
    fx.must(&[
        "checks", "propose", "checkpoint-review=on",
        "idea-review=off:the test does not exercise it", "requirements-review=off:the test does not exercise it",
        "architecture-review=off:the test does not exercise it", "plan-review=off:the test does not exercise it",
        "--scope", "default",
    ]);
    fx.human("Yes, the checkpoint review is on.");
    fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    build_and_review(&fx, true);
    fx.must(&["unit", "land", "U-1"]);
    // The review round opens (its reviewer never reports).
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    // An amendment reopens the unit.
    let p = fx.project();
    bf::events::append(&p, "amend.open", json!({"amend": "A-1", "ids": ["R-1"], "impact": null, "impact_ids": ["U-1"]})).unwrap();
    bf::events::append(&p, "amend.narrow", json!({"amend": "A-1", "keep": ["U-1"], "waive": [], "reasons": {}})).unwrap();
    fx.human("Yes, approve the amendment.");
    let turn = bf::events::replay(&p).unwrap().turns.last().unwrap().seq;
    bf::events::append(
        &p,
        "amend.approve",
        json!({"amend": "A-1", "turn": turn, "quote": "approve the amendment", "reopen_units": ["U-1"],
               "reopen_checkpoints": [], "reopen_checks": [], "receipt_floor": 0, "renamed": []}),
    )
    .unwrap();
    build_and_review(&fx, false);
    fx
}

fn build_and_review(fx: &Fx, start: bool) {
    // Landing removes the unit's working copy, so a reopened unit is started again for a fresh one.
    let wc = PathBuf::from(fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"].as_str().unwrap());
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/a.txt"), if start { "from the unit\n" } else { "amended\n" }).unwrap();
    fx.must_in(&wc, &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt"]);
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
}

#[test]
fn an_abort_the_replay_ignores_leaves_the_round_open_in_both_readers() {
    let fx = deadlocked();
    let p = fx.project();
    let open = || {
        let r = bf::ckreview::rounds(&fx.project(), "K-1").unwrap();
        assert!(!r.is_empty(), "a round is open");
        r.last().unwrap().result.clone()
    };
    assert_eq!(open(), None);
    fx.human("Yes, end the review round.");
    let turn = bf::events::replay(&p).unwrap().turns.last().unwrap().seq;
    let round = bf::ckreview::rounds(&p, "K-1").unwrap().last().unwrap().round;
    bf::events::append(
        &p,
        "checkpoint.review.done",
        json!({"checkpoint": "K-1", "round": round, "result": "void", "findings": [],
               "aborted_by_human": true, "turn": turn, "quote": "words that are not in the turn"}),
    )
    .unwrap();
    let st = bf::events::replay(&p).unwrap();
    assert!(st.ignored.iter().any(|x| x.contains("aborted")), "{:?}", st.ignored);
    assert!(!st.ck_round_done.iter().any(|(c, _, _)| c == "K-1"), "{:?}", st.ck_round_done);
    assert_eq!(open(), None, "rounds() keeps the round open as the replay does");
}

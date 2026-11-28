//! U-9: each checkpoint's state is the first of the seven ordered rules of R-33 that holds on the run
//! log, and `current` is the first checkpoint in flight, else the first planned, else the last (D-46).

use bf::events::{replay_log, CkFixOpen, Closed, Log, State, SyncOpen, UnitSt};
use bf::plan::{map, Plan};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn unit(id: &str, k: &str, deps: &[&str]) -> Value {
    json!({"id": id, "kind": "unit", "checkpoint": k, "depends_on": deps})
}

/// K-1 holds U-1 and U-2 (U-2 after U-1), K-2 holds U-3, K-3 holds U-4.
fn plan() -> Plan {
    Plan {
        units: vec![
            unit("U-1", "K-1", &[]),
            unit("U-2", "K-1", &["U-1"]),
            unit("U-3", "K-2", &["K-1"]),
            unit("U-4", "K-3", &["K-2"]),
        ],
        handoffs: vec![],
        checkpoints: ["K-1", "K-2", "K-3"]
            .iter()
            .map(|k| json!({"id": k, "kind": "checkpoint"}))
            .collect(),
        checks: vec![],
        settings: None,
        approved_before_tests_rule: false,
        new_units: HashSet::new(),
        new_checks: HashSet::new(),
        designed: vec![],
        wave: HashMap::new(),
        problems: vec![],
        notes: vec![],
        bad: vec![],
    }
}

fn set(st: &mut State, u: &str, state: &str) {
    st.units.insert(
        u.to_string(),
        UnitSt {
            state: state.to_string(),
            ..Default::default()
        },
    );
}

fn close(st: &mut State, k: &str) {
    st.closed.insert(k.to_string(), Closed::default());
}

fn state_of(st: &State, k: &str) -> &'static str {
    map::checkpoint_state(&plan(), st, k)
}

fn fix(k: &str, phase: &str) -> CkFixOpen {
    CkFixOpen {
        checkpoint: k.to_string(),
        phase: phase.to_string(),
        ..Default::default()
    }
}

fn sync(k: &str, phase: &str) -> SyncOpen {
    SyncOpen {
        checkpoint: k.to_string(),
        phase: phase.to_string(),
        ..Default::default()
    }
}

#[test]
fn the_waves_inside_a_checkpoint() {
    let m = map::model(&plan(), &State::default());
    assert_eq!(m.unit("U-1").unwrap().wave, 1);
    assert_eq!(m.unit("U-2").unwrap().wave, 2);
    assert_eq!(m.unit("U-3").unwrap().wave, 1);
    assert_eq!(m.checkpoint("K-1").unwrap().waves, 2);
    assert_eq!(m.checkpoint("K-1").unwrap().units, vec!["U-1", "U-2"]);
}

#[test]
fn one_state_per_rule() {
    let st = State::default();
    assert_eq!(state_of(&st, "K-1"), "planned");

    let mut st = State::default();
    set(&mut st, "U-1", "running");
    assert_eq!(state_of(&st, "K-1"), "building");

    let mut st = State::default();
    set(&mut st, "U-1", "landed");
    set(&mut st, "U-2", "landed");
    assert_eq!(state_of(&st, "K-1"), "verification");

    let mut st = State::default();
    st.ck_review_open.insert("K-1".into(), 1);
    assert_eq!(state_of(&st, "K-1"), "review");

    let st = State {
        ck_fix: Some(fix("K-1", "fix")),
        ..Default::default()
    };
    assert_eq!(state_of(&st, "K-1"), "fixing");

    let st = State {
        sync_open: Some(sync("K-1", "resolve")),
        ..Default::default()
    };
    assert_eq!(state_of(&st, "K-1"), "fixing");

    let mut st = State::default();
    st.ck_review_parked.insert("K-1".into());
    assert_eq!(state_of(&st, "K-1"), "parked");

    let mut st = State::default();
    close(&mut st, "K-1");
    assert_eq!(state_of(&st, "K-1"), "landed");
}

#[test]
fn the_first_rule_that_holds_gives_the_state() {
    // Parked beats an open review round.
    let mut st = State::default();
    st.ck_review_open.insert("K-1".into(), 2);
    st.ck_review_parked.insert("K-1".into());
    assert_eq!(state_of(&st, "K-1"), "parked");
    // A parked fix and a parked sync are parked, an open one is fixing.
    let st = State {
        ck_fix: Some(fix("K-1", "parked")),
        ..Default::default()
    };
    assert_eq!(state_of(&st, "K-1"), "parked");
    let st = State {
        sync_open: Some(sync("K-1", "parked")),
        ..Default::default()
    };
    assert_eq!(state_of(&st, "K-1"), "parked");
    // A fix opened while a review round is open is fixing.
    let mut st = State::default();
    st.ck_review_open.insert("K-1".into(), 1);
    st.ck_fix = Some(fix("K-1", "review"));
    assert_eq!(state_of(&st, "K-1"), "fixing");
    // A fix opened before every unit has landed is fixing.
    let mut st = State::default();
    set(&mut st, "U-1", "landed");
    set(&mut st, "U-2", "running");
    st.ck_fix = Some(fix("K-1", "fix"));
    assert_eq!(state_of(&st, "K-1"), "fixing");
    // Closed beats everything; a review round beats landed units.
    let mut st = State::default();
    set(&mut st, "U-1", "landed");
    set(&mut st, "U-2", "landed");
    st.ck_review_open.insert("K-1".into(), 1);
    assert_eq!(state_of(&st, "K-1"), "review");
    st.ck_review_parked.insert("K-1".into());
    close(&mut st, "K-1");
    assert_eq!(state_of(&st, "K-1"), "landed");
    // Another checkpoint's fix or sync does not touch this one.
    let st = State {
        ck_fix: Some(fix("K-2", "fix")),
        sync_open: Some(sync("K-2", "resolve")),
        ..Default::default()
    };
    assert_eq!(state_of(&st, "K-1"), "planned");
}

fn current(st: &State) -> Option<String> {
    map::model(&plan(), st).current
}

#[test]
fn the_current_checkpoint() {
    // K-1 landed, K-2 building, K-3 planned.
    let mut st = State::default();
    close(&mut st, "K-1");
    set(&mut st, "U-3", "running");
    assert_eq!(current(&st).as_deref(), Some("K-2"));
    // K-2 and K-3 both building: the first.
    set(&mut st, "U-4", "running");
    assert_eq!(current(&st).as_deref(), Some("K-2"));
    // None in flight, K-2 and K-3 planned.
    let mut st = State::default();
    close(&mut st, "K-1");
    assert_eq!(current(&st).as_deref(), Some("K-2"));
    // Every checkpoint landed: the last.
    for k in ["K-2", "K-3"] {
        close(&mut st, k);
    }
    assert_eq!(current(&st).as_deref(), Some("K-3"));
    // Nothing started: the first planned.
    assert_eq!(current(&State::default()).as_deref(), Some("K-1"));
    // A checkpoint in review counts as in flight.
    let mut st = State::default();
    st.ck_review_open.insert("K-2".into(), 1);
    assert_eq!(current(&st).as_deref(), Some("K-2"));
}

#[test]
fn a_plan_with_no_checkpoint_has_no_current() {
    let mut pl = plan();
    pl.checkpoints.clear();
    pl.units.clear();
    assert_eq!(map::model(&pl, &State::default()).current, None);
}

// The review rounds the states read are replayed from run logs, not set by hand.

fn log(events: Vec<Value>) -> Log {
    let events = events
        .into_iter()
        .enumerate()
        .map(|(i, mut e)| {
            e["seq"] = json!(i as u64 + 1);
            e["at"] = json!("2026-01-01T00:00:00Z");
            e
        })
        .collect();
    Log {
        events,
        chain_ok: true,
        chain_error: None,
        head_error: None,
        last_hash: String::new(),
        valid_len: 0,
        file_len: 0,
    }
}

fn turn(text: &str) -> Value {
    json!({"kind": "human.turn", "text": text})
}

fn open(round: u32) -> Value {
    json!({"kind": "checkpoint.review.open", "checkpoint": "K-1", "round": round})
}

fn done(round: u32, parked: bool) -> Value {
    json!({"kind": "checkpoint.review.done", "checkpoint": "K-1", "round": round, "result": "findings",
        "parked": parked, "findings": [{"severity": "medium", "title": "One"}]})
}

fn replayed(events: Vec<Value>) -> &'static str {
    map::checkpoint_state(&plan(), &replay_log(&log(events)), "K-1")
}

fn settle(turn_seq: u64) -> Value {
    json!({"kind": "checkpoint.finding.settle", "checkpoint": "K-1", "turn": turn_seq,
        "quote": "accept it", "fate": "accepted", "ids": [{"round": 1, "index": 1}]})
}

fn pick(turn_seq: u64) -> Value {
    json!({"kind": "checkpoint.fix.open", "checkpoint": "K-1", "source": "review", "opened_by": "pick",
        "human": {"turn": turn_seq, "quote": "fix it"}, "finding_ids": [{"round": 1, "index": 1}],
        "findings": [{"severity": "medium", "title": "One"}]})
}

#[test]
fn a_replayed_open_review_round_is_review_and_a_reported_one_is_not() {
    assert_eq!(replayed(vec![open(1)]), "review");
    assert_eq!(replayed(vec![open(1), done(1, false)]), "planned");
}

#[test]
fn a_replayed_parked_round_is_parked_even_while_another_is_open() {
    assert_eq!(replayed(vec![open(1), done(1, true)]), "parked");
    assert_eq!(replayed(vec![open(1), done(1, true), open(2)]), "parked");
}

#[test]
fn a_replayed_void_round_is_not_parked() {
    let void = json!({"kind": "checkpoint.review.done", "checkpoint": "K-1", "round": 1,
        "result": "void", "parked": false});
    assert_eq!(replayed(vec![open(1), void]), "planned");
}

#[test]
fn a_replayed_unparked_report_ends_an_earlier_park() {
    assert_eq!(
        replayed(vec![open(1), done(1, true), open(2), done(2, false)]),
        "planned"
    );
}

#[test]
fn a_release_ends_the_park() {
    let release = json!({"kind": "checkpoint.review.release", "checkpoint": "K-1", "turn": 3,
        "quote": "release it", "after_round": 1});
    let st = replay_log(&log(vec![open(1), done(1, true), turn("Please release it."), release]));
    assert_eq!(map::checkpoint_state(&plan(), &st, "K-1"), "planned");
}

#[test]
fn settling_every_blocking_finding_ends_the_park() {
    let ev = vec![open(1), done(1, true), turn("Yes, accept it."), settle(3)];
    let st = replay_log(&log(ev));
    assert!(st.ignored.is_empty(), "{:?}", st.ignored);
    assert_eq!(map::checkpoint_state(&plan(), &st, "K-1"), "planned");
}

#[test]
fn a_fix_the_human_picked_is_fixing_not_parked() {
    let ev = vec![open(1), done(1, true), turn("Yes, fix it."), pick(3)];
    let st = replay_log(&log(ev));
    assert!(st.ignored.is_empty(), "{:?}", st.ignored);
    assert_eq!(map::checkpoint_state(&plan(), &st, "K-1"), "fixing");
}

#[test]
fn an_aborted_pick_fix_leaves_the_checkpoint_parked_again() {
    let abort = json!({"kind": "checkpoint.fix.abort", "checkpoint": "K-1"});
    let ev = vec![open(1), done(1, true), turn("Yes, fix it."), pick(3), abort];
    let st = replay_log(&log(ev));
    assert_eq!(map::checkpoint_state(&plan(), &st, "K-1"), "parked");
}

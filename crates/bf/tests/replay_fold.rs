//! C-49, D-228: the replay is a fold over events that a tail extends, and the derived passes run from the
//! folded state and the workspace state. A fold over the whole log equals a fold of the head part, kept
//! and read back, extended by the tail, on the large fixture cut at several points; and `human_elsewhere`
//! gives the answer of the text pass of the engine before this change.

mod common;
use common::*;

#[path = "support/large_fixture.rs"]
mod support;

use bf::events::{self, Fold, Place, Words};
use serde_json::{json, Value};
use std::fs;
use support::*;

fn words() -> Words {
    let h = bf::store::HumanPol::default();
    Words {
        approve: h.approval_words,
        refuse: h.refusal_words,
    }
}

fn events_of(path: &std::path::Path) -> Vec<Value> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// The fields that are hash sets or hash maps: serialised in hash order, so equal states list their
/// entries in any order. Each such list is sorted before two states are compared.
const HASHED: [&str; 6] = [
    "ck_human_filed",
    "ck_human_seqs",
    "ck_abort_ignored",
    "ck_unconfirming",
    "ck_round_source",
    "ck_levels",
];

fn canon(mut v: Value) -> Value {
    for key in HASHED {
        if let Some(list) = v.get_mut(key).and_then(|l| l.as_array_mut()) {
            list.sort_by_key(|e| e.to_string());
        }
    }
    v
}

fn state_value(st: bf::events::State) -> Value {
    canon(serde_json::to_value(st).unwrap())
}

fn whole(events: &[Value]) -> Value {
    let mut f = Fold::new(&words());
    f.extend(events).unwrap();
    state_value(f.into_state())
}

/// The head folded, written out and read back as a part would be, then extended by the tail.
fn cut_at(events: &[Value], cut: usize) -> Value {
    let mut head = Fold::new(&words());
    head.extend(&events[..cut]).unwrap();
    let kept = serde_json::to_string(&head).unwrap();
    let mut back: Fold = serde_json::from_str(&kept).unwrap();
    back.extend(&events[cut..]).unwrap();
    state_value(back.into_state())
}

#[test]
fn a_fold_of_the_head_extended_by_the_tail_equals_the_fold_of_the_whole() {
    let (_t, w) = temp(Form::default());
    let events = events_of(&w.first_log(Form::Moved));
    assert!(events.len() > 1000);
    let all = whole(&events);
    let n = events.len();
    let mut cuts = vec![0, 1, n / 7, n / 3, n / 2, 2 * n / 3, n - 2, n - 1, n];
    // Every place after an event that reads the one after it: the fold keeps what it needs there.
    cuts.extend(
        events
            .iter()
            .enumerate()
            .filter(|(_, e)| e["kind"] == "checkpoint.fix.open")
            .map(|(i, _)| i + 1)
            .take(6),
    );
    for cut in cuts {
        assert_eq!(cut_at(&events, cut), all, "cut at {cut} of {n}");
    }
}

#[test]
fn a_fold_extended_one_event_at_a_time_equals_the_fold_of_the_whole() {
    let (_t, w) = temp(Form::default());
    let events = events_of(&w.first_log(Form::Moved));
    let events = &events[..400];
    let all = whole(events);
    let mut f = Fold::new(&words());
    for ev in events {
        f.extend(std::slice::from_ref(ev)).unwrap();
    }
    assert_eq!(state_value(f.into_state()), all);
}

fn ev(seq: u64, kind: &str, fields: Value) -> Value {
    let mut e = json!({"seq": seq, "prev": "", "at": "2026-01-01T00:00:00Z", "kind": kind});
    for (k, v) in fields.as_object().unwrap() {
        e[k] = v.clone();
    }
    e
}

/// A fix opened on the human's release: it is judged by the event after it.
fn release_log() -> Vec<Value> {
    vec![
        ev(1, "human.turn", json!({"text": "yes, release it"})),
        ev(
            2,
            "checkpoint.fix.open",
            json!({"checkpoint": "K-1", "source": "review", "findings": [], "finding_ids": [],
                "opened_by": "release"}),
        ),
        ev(
            3,
            "checkpoint.review.release",
            json!({"checkpoint": "K-1", "after_round": 0, "turn": 1, "quote": "release it"}),
        ),
    ]
}

#[test]
fn a_fix_opened_by_a_release_is_judged_by_the_event_after_it_whatever_the_cut() {
    let log = release_log();
    let all = whole(&log);
    // The whole log accepts the fix; the head alone, which has no event after the fix, refuses it.
    assert!(all["ck_fix"].is_object(), "the fix is accepted: {all}");
    assert!(all["ignored"].as_array().unwrap().is_empty());
    let head_only = whole(&log[..2]);
    assert!(head_only["ck_fix"].is_null());
    assert!(!head_only["ignored"].as_array().unwrap().is_empty());
    for cut in 0..=log.len() {
        assert_eq!(cut_at(&log, cut), all, "cut at {cut}");
    }
    // Without the state kept before the fix, the fold cut right after it keeps the refusal: the
    // snapshot of the fold is what takes the fix again when the event after it comes.
    let mut head = Fold::new(&words());
    head.extend(&log[..2]).unwrap();
    let mut kept = serde_json::to_value(&head).unwrap();
    assert!(kept["pre_last"].is_object(), "the fold keeps the state before the fix");
    kept["pre_last"] = Value::Null;
    let mut back: Fold = serde_json::from_value(kept).unwrap();
    back.extend(&log[2..]).unwrap();
    assert_ne!(state_value(back.into_state()), all);
}

/// A log with real fields: turns, gates, runs, units with costs of awkward digits, review rounds with
/// levels, ignored aborts and human findings, so that the sets, the maps and the lists of the state fill.
fn rich_log() -> Vec<Value> {
    let mut v: Vec<Value> = Vec::new();
    let mut put = |kind: &str, fields: Value| {
        let seq = v.len() as u64 + 1;
        v.push(ev(seq, kind, fields));
    };
    put("human.turn", json!({"text": "please build the parser"}));
    for (u, r, c) in [("U-1", "r1", "c1"), ("U-2", "r2", "c2")] {
        put(
            "unit.start",
            json!({"unit": u, "repo": r, "base_commit": c, "checkpoint": "K-1",
                "checkpoint_commit": format!("k-{c}"), "main_base": format!("m-{c}")}),
        );
    }
    put("human.turn", json!({"text": "the parser drops tokens, fix the parser"}));
    put("human.turn", json!({"text": "also the lexer is slow, fix the lexer"}));
    put("unit.report", json!({"unit": "U-1", "to": "review", "result": "built", "cost": 0.1}));
    put(
        "unit.report",
        json!({"unit": "U-2", "to": "review", "result": "built", "cost": 0.30000000000000004}),
    );
    put("unit.report", json!({"unit": "U-1", "to": "review", "result": "built"}));
    put(
        "cost.recorded",
        json!({"unit": "U-1", "delta": 1234.5678901234567, "hand": 1e-7, "was_unknown": true}),
    );
    put("branch.tip", json!({"repo": "r1", "id": "U-1", "commit": "t1"}));
    for (round, source, severities) in [
        (1, "audit-sec", vec!["high", "low"]),
        (2, "audit-perf", vec!["medium"]),
        (5, "audit-docs", vec!["critical", "medium", "low"]),
    ] {
        put(
            "checkpoint.review.open",
            json!({"checkpoint": "K-1", "round": round, "source": source}),
        );
        let findings: Vec<Value> = severities
            .iter()
            .map(|s| json!({"severity": s, "text": format!("{s} in {source}")}))
            .collect();
        put(
            "checkpoint.review.done",
            json!({"checkpoint": "K-1", "round": round, "source": source, "result": "findings",
                "findings": findings}),
        );
    }
    // An end by words that no recorded message holds: ignored, and its seq is kept.
    for (round, turn) in [(9, 998), (8, 999), (7, 997)] {
        put(
            "checkpoint.review.done",
            json!({"checkpoint": "K-1", "round": round, "result": "clean", "aborted_by_human": true,
                "turn": turn, "quote": "stop"}),
        );
    }
    // The two messages of the human after the first unit started.
    let (first, second) = (4, 5);
    for (round, turn, quote) in [(3, first, "fix the parser"), (4, second, "fix the lexer")] {
        put(
            "checkpoint.finding.human",
            json!({"checkpoint": "K-1", "round": round, "turn": turn, "quotes": [quote],
                "findings": [{"by": "human", "turn": turn, "action": quote, "severity": "high"}]}),
        );
    }
    drop(put);
    let n = v.len() as u64;
    v.push(ev(n + 1, "human.turn", json!({"text": "yes, release it"})));
    v.push(ev(
        n + 2,
        "checkpoint.fix.open",
        json!({"checkpoint": "K-1", "source": "review", "findings": [], "finding_ids": [],
            "opened_by": "release"}),
    ));
    v.push(ev(
        n + 3,
        "checkpoint.review.release",
        json!({"checkpoint": "K-1", "after_round": 0, "turn": n + 1, "quote": "release it"}),
    ));
    v.push(ev(n + 4, "run.start", json!({"run": "R-1"})));
    v.push(ev(n + 5, "gate.open", json!({"gate": "G-1", "gate_kind": "plan", "round": 1})));
    v.push(ev(n + 6, "gate.open", json!({"gate": "G-2", "gate_kind": "plan", "round": 2})));
    v
}

#[test]
fn a_fold_over_events_with_real_fields_is_cut_anywhere_and_fills_the_tables() {
    let log = rich_log();
    let all = whole(&log);
    for key in ["turns", "gates", "units", "tips", "ck_round_source", "ck_levels"] {
        let n = match &all[key] {
            Value::Array(l) => l.len(),
            Value::Object(o) => o.len(),
            _ => 0,
        };
        assert!(n >= 2, "{key} holds {n} entries: {all}");
    }
    for key in ["ck_human_filed", "ck_human_seqs", "ck_abort_ignored"] {
        assert!(all[key].as_array().unwrap().len() >= 2, "{key}: {all}");
    }
    assert!(all["ck_fix"].is_object(), "the fix is accepted: {}", all["ignored"]);
    assert!(all["cost"].as_f64().unwrap() > 1234.0);
    for cut in 0..=log.len() {
        assert_eq!(cut_at(&log, cut), all, "cut at {cut}");
    }
}

#[test]
fn a_cost_is_the_same_number_after_the_text_round_trip() {
    let log = rich_log();
    let mut f = Fold::new(&words());
    f.extend(&log).unwrap();
    let cost = f.state().cost;
    assert!(cost > 1234.0);
    let back: Fold = serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
    assert_eq!(back.state().cost.to_bits(), cost.to_bits());
    // Digits that a parser without a correct rounding gets wrong in the last place.
    for x in [0.1_f64 + 0.2, 1234.5678901234567, 5e-324, 1.7976931348623157e308, 2.2250738585072014e-308] {
        let t = serde_json::to_string(&x).unwrap();
        assert_eq!(serde_json::from_str::<f64>(&t).unwrap().to_bits(), x.to_bits(), "{t}");
    }
    // A decimal text with more digits than a shortest form keeps: read as the nearest number.
    let long = "0.30000000000000004440892098500626161694526672363281250001";
    assert_eq!(
        serde_json::from_str::<f64>(long).unwrap().to_bits(),
        long.parse::<f64>().unwrap().to_bits()
    );
}

/// The text pass of the engine before this change, over the workspace log's text.
fn text_pass(text: &str, space: &str, intent: &str) -> bool {
    let events: Vec<Value> = text
        .lines()
        .filter(|l| l.contains("human.turn") || l.contains("intent.created"))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    let Some(from) = events.iter().rev().find_map(|ev| {
        (ev["kind"] == "intent.created"
            && ev["space"].as_str() == Some(space)
            && ev["intent"].as_str() == Some(intent)
            && ev["log"] == "workspace")
            .then(|| ev["turn"].as_u64())
            .flatten()
    }) else {
        return false;
    };
    events.iter().any(|ev| {
        matches!(
            ev["kind"].as_str(),
            Some("human.turn") | Some("human.turn.rejected")
        ) && ev["seq"].as_u64().is_some_and(|n| n >= from)
    })
}

fn put(p: &bf::store::Project, kind: &str, data: Value) {
    events::append_many_at(p, Place::Workspace, vec![(kind.to_string(), data)]).unwrap();
}

fn workspace_text(p: &bf::store::Project) -> String {
    fs::read_to_string(p.workspace_log_path()).unwrap_or_default()
}

fn same_answer(p: &bf::store::Project, cases: &[(&str, &str)]) {
    let text = workspace_text(p);
    let ws = events::workspace::replay_log(&events::load_workspace_log(p).unwrap());
    for (space, intent) in cases {
        assert_eq!(
            ws.human_elsewhere(space, intent),
            text_pass(&text, space, intent),
            "{space}/{intent}"
        );
    }
}

#[test]
fn the_workspace_state_gives_the_answer_of_the_text_pass() {
    let fx = Fx::new();
    let p = fx.project();
    let cases = [("default", "a"), ("default", "b"), ("s2", "a"), ("x", "y")];
    same_answer(&p, &cases);
    // An intent made on words of the workspace log, no later message: nothing elsewhere.
    put(&p, "human.turn", json!({"text": "make it"}));
    put(
        &p,
        "intent.created",
        json!({"space": "default", "intent": "a", "log": "workspace", "turn": 1}),
    );
    // Created from a turn that is not the last message.
    put(
        &p,
        "intent.created",
        json!({"space": "default", "intent": "b", "log": "workspace", "turn": 3}),
    );
    // An intent that names no turn, one whose log is its own, and another space's.
    put(
        &p,
        "intent.created",
        json!({"space": "s2", "intent": "a", "log": "workspace"}),
    );
    put(
        &p,
        "intent.created",
        json!({"space": "x", "intent": "y", "log": "intent", "turn": 1}),
    );
    same_answer(&p, &cases);
    // A message after the creation of one of them.
    put(&p, "human.turn.rejected", json!({"text": "again"}));
    same_answer(&p, &cases);
    put(&p, "human.turn", json!({"text": "and more"}));
    put(
        &p,
        "intent.created",
        json!({"space": "default", "intent": "b", "log": "workspace", "turn": 99}),
    );
    same_answer(&p, &cases);
    let text = workspace_text(&p);
    assert!(text_pass(&text, "default", "a"));
    assert!(!text_pass(&text, "default", "b"));
}

/// The answer of `events::replay` for the project's own intent, whose log holds work and no message of
/// the human, against the text pass over the workspace log.
fn replayed_answer(p: &bf::store::Project) -> bool {
    let got = events::replay(p).unwrap();
    assert!(
        got.work_events > 0 && got.human_events == 0,
        "work {} human {}",
        got.work_events,
        got.human_events
    );
    let want = text_pass(&workspace_text(p), p.space(), p.intent());
    assert_eq!(got.human_elsewhere, want, "{}/{}", p.space(), p.intent());
    want
}

#[test]
fn replay_answers_human_elsewhere_from_the_workspace_state_as_the_text_pass_does() {
    let fx = Fx::new();
    // An intent beside the first, whose log no hook of the session wrote a message to.
    let mut p = bf::store::Project::discover_in(&fx.root, "default", "second").unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    let (space, intent) = (p.space().to_string(), p.intent().to_string());
    assert!(!intent.is_empty());

    assert_ne!(p.workspace_log_path(), p.log_path());
    let created = |i: &str, turn: u64| {
        json!({"space": space, "intent": i, "log": "workspace", "turn": turn})
    };
    events::append_many_at(
        &p,
        Place::Intent,
        vec![("unit.start".to_string(), json!({"unit": "U-1"}))],
    )
    .unwrap();
    // No workspace log at all.
    assert!(!replayed_answer(&p));
    put(&p, "human.turn", json!({"text": "make it"}));
    // Another intent was made from the turn and a later message exists: not this one's business.
    put(&p, "intent.created", created("other", 1));
    assert!(!replayed_answer(&p));
    // This intent is made on that message: the message is from its creation onwards.
    put(&p, "intent.created", created(&intent, 1));
    assert!(replayed_answer(&p));
    // Its creation names a turn after every message: nothing elsewhere. A memo is written first, so the
    // tail after its cached length is what answers.
    put(&p, "intent.created", created(&intent, 50));
    events::replay_workspace(&p).unwrap();
    let memo = p.state_dir().join("workspace.replay");
    assert!(memo.is_file());
    let before = fs::read(&memo).unwrap();
    assert!(!replayed_answer(&p));
    put(&p, "human.turn.rejected", json!({"text": "no"}));
    put(&p, "intent.created", created("later", 2));
    // The turn of the new message is below 50, so it still says nothing; then a message above it.
    assert!(!replayed_answer(&p));
    assert_eq!(fs::read(&memo).unwrap(), before, "the pass writes no memo");
    for _ in 0..50 {
        put(&p, "human.turn", json!({"text": "more"}));
    }
    assert!(replayed_answer(&p));
    assert_eq!(fs::read(&memo).unwrap(), before, "the pass writes no memo");
}

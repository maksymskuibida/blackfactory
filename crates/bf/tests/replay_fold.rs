//! C-49, D-228: the replay is a fold over events that a tail extends. A fold over the whole log equals a fold
//! of the head part, kept and read back, extended by the tail, wherever the log is cut: the state cache keeps
//! the head part and folds in what the log holds after it.

use bf::events::Words;
use bf::state::fold::Fold;
use serde_json::{json, Value};

fn words() -> Words {
    let h = bf::store::HumanPol::default();
    h.words()
}

fn state_value(f: &Fold) -> Value {
    serde_json::to_value(f.state()).unwrap()
}

fn whole(events: &[Value]) -> Value {
    let mut f = Fold::new(&words());
    f.extend(events);
    state_value(&f)
}

/// The head folded, written out and read back as the cache keeps it, then extended by the tail.
fn cut_at(events: &[Value], cut: usize) -> Value {
    let mut head = Fold::new(&words());
    head.extend(&events[..cut]);
    let kept = serde_json::to_string(&head).unwrap();
    let mut back: Fold = serde_json::from_str(&kept).unwrap();
    back.extend(&events[cut..]);
    state_value(&back)
}

/// A log that fills every field of the state, with events the state ignores or does not know at its end.
fn log() -> Vec<Value> {
    let mut rows = vec![("intent.begun".to_string(), json!({"format": 1}))];
    rows.extend(crate::common::lines_that_fill_the_state(1));
    rows.push(("absent.release".into(), json!({"session": "nobody", "turn": 99})));
    rows.push(("no.such.kind".into(), json!({"x": 1})));
    rows.into_iter()
        .enumerate()
        .map(|(i, (kind, fields))| {
            let mut e = json!({"seq": i as u64 + 1, "prev": "", "at": "2026-01-01T00:00:00Z", "kind": kind});
            for (k, x) in fields.as_object().unwrap() {
                e[k] = x.clone();
            }
            e
        })
        .collect()
}

/// A field that is empty in the whole fold would pass any comparison, so none is, but for the errors of a chain
/// that a list of events has not and for what is read from another log.
#[test]
fn the_log_of_these_tests_fills_every_field_of_the_state() {
    let empty = crate::common::empty_fields(&whole(&log()));
    assert_eq!(empty, NOT_OF_THE_FOLD, "{:#}", whole(&log()));
}

const NOT_OF_THE_FOLD: [&str; 4] = ["chain_error", "chain_ok", "head_error", "human_elsewhere"];

#[test]
fn a_fold_of_the_head_extended_by_the_tail_equals_the_fold_of_the_whole_wherever_it_is_cut() {
    let log = log();
    let all = whole(&log);
    for cut in 0..=log.len() {
        assert_eq!(cut_at(&log, cut), all, "cut at {cut}");
    }
}

#[test]
fn a_fold_extended_one_event_at_a_time_equals_the_fold_of_the_whole() {
    let log = log();
    let mut f = Fold::new(&words());
    for ev in &log {
        f.extend(std::slice::from_ref(ev));
    }
    assert_eq!(state_value(&f), whole(&log));
}

//! Probe of the K-23 review: a process killed after it wrote its lines and before it moved the head
//! leaves the log one event ahead of the head, which the base path accepts and heals at the next append.
//! An append through the command's context must do the same, not refuse for good.

mod common;
use bf::events::{self, Item, Place};
use bf::statecache::Cx;
use common::*;
use serde_json::json;

#[test]
fn k23_probe_an_append_through_the_context_heals_a_log_one_event_ahead_of_its_head() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    events::append_many_at(&p, Place::Intent, vec![("cost.recorded".into(), json!({"n": 0}))])
        .unwrap();
    let before = events::read_head_at(&p, Place::Intent).unwrap();
    events::append_many_at(&p, Place::Intent, vec![("cost.recorded".into(), json!({"n": 1}))])
        .unwrap();
    // The kill: the line is in the log, the head is where it was before the append.
    events::write_head_at(&p, Place::Intent, &before).unwrap();
    let whole = events::load_whole(&p, Place::Intent).unwrap();
    assert!(whole.chain_ok && whole.head_error.is_none(), "the base reads this log as sound");
    let mut cx = Cx::new(&p);
    let got = cx.append(vec![Item::new("cost.recorded", json!({"n": 2}))]);
    assert!(got.is_ok(), "the context's append refuses: {:?}", got.err().map(|e| e.to_string()));
}

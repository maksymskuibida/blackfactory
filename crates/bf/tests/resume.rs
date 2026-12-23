//! T-2: a run killed between steps leaves consistent state, and a landed unit is never redone.

use crate::common;
use common::*;
use std::fs;
use std::io::Write;


#[test]
fn t2_a_torn_last_line_in_the_log_is_ignored_and_healed() {
    // A real init: the test counts the first events of the log.
    let fx = Fx::with_checks_real();
    fx.human("first");
    let log = fx.root.join("factory/log/events.jsonl");
    let mut f = fs::OpenOptions::new().append(true).open(&log).unwrap();
    f.write_all(b"{\"seq\":99,\"kind\":\"human.tu").unwrap(); // killed mid-write: no newline
    drop(f);
    fx.must(&["log", "--verify"]);
    fx.human("second");
    let text = fs::read_to_string(&log).unwrap();
    assert!(!text.contains("human.tu\""), "{text}");
    // The fixture stands in for the human's words that tie the speaking session by writing its file, with
    // no `session.switched` event, since the engine writes none with no message (D-51): the line that
    // begins the intent, init, first turn, absent.session, second turn.
    assert_eq!(text.lines().count(), 5);
    assert_eq!(
        text.matches("\"kind\":\"session.switched\"").count(),
        0,
        "{text}"
    );
    fx.must(&["log", "--verify"]);
}


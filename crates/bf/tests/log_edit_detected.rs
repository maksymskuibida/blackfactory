//! An edited line of the log is detected.

use crate::common;
use common::*;
use std::fs;

#[test]
fn t2_editing_the_log_is_detected() {
    let fx = Fx::new();
    fx.human("first");
    fx.human("second");
    fx.must(&["log", "--verify"]);
    let log = fx.root.join("factory/log/events.jsonl");
    let t = fs::read_to_string(&log).unwrap().replace("first", "FIRST");
    fs::write(&log, t).unwrap();
    let o = fx.bf(&["log", "--verify"]);
    assert_eq!(o.code, 2);
    let o = fx.refused(&["gate", "open", "idea"]);
    assert!(o.stderr.contains("hash chain"), "{}", o.stderr);
}

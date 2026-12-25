//! The log of an intent of the one flow: its first line says its format, and the lines after it chain
//! and verify as before.

use crate::common;
use common::*;

#[test]
fn the_first_line_of_an_intent_log_is_intent_begun() {
    let fx = Fx::light_intent();
    let lines = fx.intent_log_lines();
    assert!(lines.len() >= 2, "the log holds the first line and the word: {lines:?}");
    assert_eq!(lines[0]["kind"], "intent.begun");
    assert_eq!(lines[0]["format"], 1);
    assert_eq!(lines[0]["seq"], 1);
    assert_eq!(lines[1]["kind"], "human.turn");
}

#[test]
fn it_is_written_once_whatever_comes_after() {
    let fx = Fx::light_intent();
    fx.human("a second word");
    let begun = fx
        .intent_log_lines()
        .iter()
        .filter(|l| l["kind"] == "intent.begun")
        .count();
    assert_eq!(begun, 1);
}

#[test]
fn the_log_with_that_first_line_verifies() {
    let fx = Fx::light_intent();
    let o = fx.bf(&["log", "--verify"]);
    assert_eq!(o.code, 0, "{}", o.all());
}


//! A log that is shorter than its recorded head: lines the engine wrote are gone from the file, as in the
//! middle of a rebase of the state that was killed. The engine writes nothing onto it, the human's messages
//! wait, and everything goes on once the file is put back.

use crate::common;
use bf::flowcmd::events::decision_added;
use bf::flowcmd::gather::append;
use bf::statecache::Cx;
use common::*;
use std::fs;

const DECIDE: [&str; 7] = ["decision", "add", "--note", "--what", "A helper.", "--why", "Shorter."];

/// A log with a few decisions in it, its whole text, and the file cut after `keep` lines.
fn cut(keep: usize) -> (Fx, String) {
    let fx = Fx::light_intent();
    for _ in 0..3 {
        fx.must(&DECIDE);
    }
    let log = fx.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    assert!(whole.lines().count() > keep);
    let short: String = whole.split_inclusive('\n').take(keep).collect();
    fs::write(&log, short).unwrap();
    (fx, whole)
}

fn text(fx: &Fx) -> String {
    fs::read_to_string(fx.project().log_path()).unwrap()
}

#[test]
fn nothing_is_appended_to_a_log_that_is_shorter_than_its_head() {
    let (fx, _) = cut(2);
    let before = text(&fx);
    let o = fx.refused(&DECIDE);
    assert_four_parts(&o.stderr);
    let line = decision_added("D-9", false, "One.", "Why.", "", "", "s1");
    // Through the context a command holds, and through the plain append the hooks use.
    let cx = append(&mut Cx::new(&fx.project()), vec![("decision.added".into(), line.clone())]);
    assert!(cx.is_err());
    let direct = bf::context::record::append(&fx.project(), "decision.added", line);
    let why = direct.expect_err("the append was taken").to_string();
    // The copy comes before the step that writes over the file.
    let copy = why.find("keep a copy of the file outside the repository first").expect(&why);
    assert!(copy < why.find("git rebase --abort").expect(&why), "{why}");
    assert_eq!(text(&fx), before);
}

#[test]
fn a_message_waits_until_the_log_is_put_back_and_keeps_its_words() {
    let (fx, whole) = cut(2);
    let before = text(&fx);
    let o = fx.human("Remember this while the log is short.");
    assert_eq!(o.code, 0, "the hook never fails for it: {}", o.all());
    assert_eq!(text(&fx), before);
    fs::write(fx.project().log_path(), &whole).unwrap();
    fx.must(&DECIDE);
    let now = text(&fx);
    assert!(now.starts_with(&whole), "a line that was there is gone");
    assert_eq!(now.matches("Remember this while the log is short.").count(), 1);
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
}

#[test]
fn the_human_can_take_the_shorter_log_with_words_that_waited() {
    let (fx, _) = cut(2);
    fx.refused(&["status"]);
    fx.human("Yes, take the log.");
    fx.refused(&["head", "accept", "--quote", "words nobody typed"]);
    fx.must(&["head", "accept", "--quote", "take the log"]);
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
    fx.must(&DECIDE);
}

#[test]
fn words_that_accept_nothing_leave_the_messages_where_they_wait() {
    let (fx, whole) = cut(2);
    let before = text(&fx);
    fx.human("Is the shorter log fine?");
    fx.human("And keep this in mind.");
    for quote in ["Is the shorter log fine?", "words nobody typed"] {
        fx.refused(&["head", "accept", "--quote", quote]);
        assert_eq!(text(&fx), before, "{quote}");
    }
    // The file comes back, and both messages are written after its last line.
    fs::write(fx.project().log_path(), &whole).unwrap();
    fx.must(&DECIDE);
    let now = text(&fx);
    assert!(now.starts_with(&whole));
    for words in ["Is the shorter log fine?", "And keep this in mind."] {
        assert_eq!(now.matches(words).count(), 1, "{words}");
    }
}

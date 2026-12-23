//! The one flow reads the absent flag the prompt hook sets and releases: the status shows it, and in the turn
//! whose words end it the checklist says to show the open list first.

use crate::common;
use common::*;

const REMINDER: &str = "The human is back. Show them the open list first.";

fn ok(fx: &Fx, args: &[&str]) -> String {
    let o = fx.bf(args);
    assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    o.stdout
}

fn away(fx: &Fx) -> bool {
    let v: serde_json::Value = serde_json::from_str(&ok(fx, &["status", "--json"])).unwrap();
    v["absent"].as_bool().unwrap()
}

fn say(fx: &Fx, text: &str) {
    let o = fx.human(text);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn the_flag_the_hook_moves_reaches_the_status_and_the_checklist() {
    let fx = Fx::light_intent();
    ok(
        &fx,
        &[
            "decision", "add", "--important", "--what", "One table.", "--why", "Less code.",
            "--undo", "Split it.", "--redo-cost", "An hour.",
        ],
    );
    assert!(!away(&fx));
    say(&fx, "/factory:human-absent");
    assert!(away(&fx));
    assert!(!ok(&fx, &["next"]).contains(REMINDER));
    let back = fx.human("I'm here.");
    assert!(!away(&fx));
    assert!(back.stdout.contains("Show the list first"), "{}", back.all());
    // The hook handed the reminder over, so the checklist does not say it again.
    assert!(!ok(&fx, &["next"]).contains(REMINDER));
    say(&fx, "Carry on with the plan.");
    assert!(!ok(&fx, &["next"]).contains(REMINDER));
}

/// A session on a machine without the key files its decision in a file of its own, and no line of the log holds it.
#[test]
fn the_typed_return_hands_over_the_reminder_when_only_a_line_without_a_seal_is_open() {
    let fx = Fx::light_intent();
    say(&fx, "/factory:human-absent");
    let dir = fx.project().layout.intent_git().join("from");
    std::fs::create_dir_all(&dir).unwrap();
    let line = serde_json::json!({
        "v": 1, "act": "decision.added", "at": "2026-01-01T00:00:00Z", "who": "s1", "machine": "m1",
        "data": {"important": true, "what": "One table.", "why": "Less code."},
    });
    std::fs::write(dir.join("s1.m1.jsonl"), format!("{line}\n")).unwrap();
    let back = fx.human("I'm here.");
    assert!(!away(&fx));
    assert!(back.stdout.contains("Show the list first"), "{}", back.all());
    // It is given once.
    assert!(!ok(&fx, &["next"]).contains(REMINDER));
    let later = fx.human("I'm here.");
    assert!(!later.stdout.contains("Show the list first"), "{}", later.all());
}

#[test]
fn no_reminder_when_the_open_list_is_empty() {
    let fx = Fx::light_intent();
    say(&fx, "/factory:human-absent");
    say(&fx, "I'm here.");
    assert!(!away(&fx));
    assert!(!ok(&fx, &["next"]).contains(REMINDER));
}

fn flag_of_the_status_command(fx: &Fx) -> bool {
    let v: serde_json::Value =
        serde_json::from_str(&ok(fx, &["absent", "status", "--json"])).unwrap();
    v["on"].as_bool().unwrap()
}

#[test]
fn a_word_and_the_typed_command_move_one_flag() {
    let fx = Fx::light_intent();
    // Set by a word, ended by the typed release words.
    say(&fx, "I am leaving for the day.");
    ok(&fx, &["word", "--quote", "leaving for the day", "--absent"]);
    assert!(away(&fx));
    assert!(flag_of_the_status_command(&fx));
    say(&fx, "I'm here.");
    assert!(!away(&fx));
    assert!(!flag_of_the_status_command(&fx));
    // Set by the typed command, ended by a word.
    say(&fx, "/factory:human-absent");
    assert!(away(&fx));
    say(&fx, "Stop treating me as gone.");
    ok(&fx, &["word", "--quote", "as gone", "--back"]);
    assert!(!away(&fx));
    assert!(!flag_of_the_status_command(&fx));
}

/// A message that nothing used and that was written before the flag was set is about something else.
#[test]
fn words_from_before_the_human_went_away_do_not_end_the_flag() {
    let fx = Fx::light_intent();
    let back = ["word", "--quote", "Looks fine", "--back"];
    say(&fx, "Looks fine.");
    say(&fx, "/factory:human-absent");
    assert_eq!(fx.bf(&back).code, 2);
    assert!(away(&fx) && flag_of_the_status_command(&fx));
    // The typed command again keeps the flag, and words from before it do not end it either.
    say(&fx, "Carry on.");
    say(&fx, "/factory:human-absent");
    assert_eq!(fx.bf(&["word", "--quote", "Carry on", "--back"]).code, 2);
    assert!(away(&fx) && flag_of_the_status_command(&fx));
    say(&fx, "You can stop waiting.");
    ok(&fx, &["word", "--quote", "stop waiting", "--back"]);
    assert!(!away(&fx) && !flag_of_the_status_command(&fx));
    // Nor does an older message send the human away again.
    assert_eq!(fx.bf(&["word", "--quote", "Looks fine", "--absent"]).code, 2);
    assert!(!away(&fx) && !flag_of_the_status_command(&fx));
}

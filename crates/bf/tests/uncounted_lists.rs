//! Words that rest on a list which did not count as shown are refused, and the refusal says why the last one did not, what to
//! run, and that it takes a new message.

use crate::common::{assert_four_parts, Out};
use crate::rule_files::{rules, Rules};
use crate::shared_ids::{approved, arrives, prints, removes, shows};
use bf::flow::decide::decide;
use bf::flowcmd::events::list_shown;
use bf::flowcmd::gather::{append, gather_any, Want};
use bf::flowcmd::listing::shown_of;
use bf::statecache::Cx;
use serde_json::json;

const YES: &str = "Yes, approve the change P-2.";
const SEEN: &str = "I have seen the list.";
const LAST: &str = "The last list that held this did not count, because ";

/// Each way in which a list does not count, with the part of the sentence that says it.
const WAYS: [(&str, &str); 4] = [
    ("no guard", "the engine could not tell who ran the command"),
    ("an agent", "an agent printed it"),
    ("somebody else", "somebody else ran the same command"),
    ("a started session", "its session stands under another one"),
];

fn lists(r: &Rules, way: &str) {
    match way {
        "no guard" => drop(r.fx.must(&["next"])),
        "an agent" => drop(r.fx.in_harness("r-1", &["next"])),
        "somebody else" => {
            r.fx.call_under_way("r-1", &["next"], " && cargo nextest run");
            r.fx.in_harness("", &["next"]);
        }
        _ => {
            arrives(r, "started", "Task (from the session that started this one):\n\nBuild it.");
            prints(r, "started");
        }
    }
    let lines = r.fx.intent_log_lines();
    assert!(!lines.iter().any(|l| l["kind"] == "list.shown"), "{way}");
}

fn refused(o: &Out, says: &[&str]) {
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    for part in says {
        assert!(o.stderr.contains(part), "{part}: {}", o.all());
    }
}

/// The same words as before, with no new message.
fn again(r: &Rules, text: &str, acts: &[&str]) -> Out {
    r.fx.bf(&[&["word", "--quote", text], acts].concat())
}

/// A list in the main session that counts. It stands in a line of its own, beside which nobody runs the same.
fn counts(r: &Rules) {
    r.fx.shows(&["status"]);
    shows(r);
}

#[test]
fn a_yes_to_a_change_after_a_list_that_did_not_count_says_why_and_what_works() {
    for (way, why) in WAYS {
        let r = approved();
        removes(&r, "P-2");
        lists(&r, way);
        let o = r.word(YES, &["--change", "P-2"]);
        refused(&o, &[&[LAST, why].concat(), "`bf next`", "A message from before that list stays refused."]);
        // What it says to run, and then the same message once more.
        counts(&r);
        refused(&again(&r, YES, &["--change", "P-2"]), &["only after the human wrote that message", "It takes a new message"]);
        let o = r.word("Yes, I approve the change P-2.", &["--change", "P-2"]);
        assert_eq!(o.code, 0, "{way}: {}", o.all());
    }
}

#[test]
fn the_list_as_seen_after_one_that_did_not_count_says_the_same() {
    for (way, why) in WAYS {
        let r = rules();
        r.fx.must(&["decision", "add", "--important", "--what", "Blue.", "--why", "w", "--undo", "u", "--redo-cost", "c"]);
        lists(&r, way);
        refused(&r.word(SEEN, &["--seen"]), &[&[LAST, why].concat(), "`bf next`", "It takes a new message"]);
        counts(&r);
        refused(&again(&r, SEEN, &["--seen"]), &["It takes a new message"]);
        let o = r.word("Now I have seen the list.", &["--seen"]);
        assert_eq!(o.code, 0, "{way}: {}", o.all());
    }
}

/// The sentence is about what stands there now, and a refusal without such a list has none.
#[test]
fn nothing_is_said_of_a_list_that_did_not_hold_it() {
    let r = approved();
    removes(&r, "P-2");
    let o = r.word(YES, &["--change", "P-2"]);
    assert!(o.code == 2 && !o.stderr.contains(LAST), "{}", o.all());
    r.fx.must(&["next"]);
    removes(&r, "N-1");
    let o = r.word("Yes, approve the change N-1.", &["--change", "N-1"]);
    assert!(o.code == 2 && !o.stderr.contains(LAST), "{}", o.all());
}

/// The line of a list says whether the human had typed in its session. One of an engine up to 0.1.11 does not, and such an engine writes
/// no line when the human's own session prints a change that another one had listed, so a yes that it takes stays one.
#[test]
fn a_yes_to_a_change_takes_a_list_of_another_session_unless_its_line_says_that_nobody_typed_there() {
    for (way, counts) in [("nobody", false), ("typed", true), ("older", true)] {
        let r = approved();
        removes(&r, "P-2");
        if way == "typed" {
            arrives(&r, "another", "Show me what is open.");
        }
        match way {
            "older" => {
                let st = decide(&gather_any(&mut Cx::new(&r.fx.project()), Want::default()).unwrap().input());
                let mut line = list_shown(&[shown_of(&st.open_changes[0])], &[], &[]);
                line["session"] = json!("another");
                append(&mut Cx::new(&r.fx.project()), vec![("list.shown".to_string(), line)]).unwrap();
            }
            _ => {
                prints(&r, "another");
                prints(&r, "another");
            }
        }
        let count = || r.fx.intent_log_lines().into_iter().filter(|l| l["kind"] == "list.shown").count();
        assert_eq!(count(), 1, "{way}");
        let o = r.word(YES, &["--change", "P-2"]);
        assert_eq!(o.code, if counts { 0 } else { 2 }, "{way}: {}", o.all());
        if !counts {
            refused(&o, &["no list that the human read", "`bf next`", &[LAST, "the human had typed nothing in its session"].concat()]);
            shows(&r);
            shows(&r);
            assert_eq!(count(), 2, "a list that was read is written down, and once");
            refused(&again(&r, YES, &["--change", "P-2"]), &["A message from before that list stays refused."]);
            let o = r.word("Yes, I approve the change P-2.", &["--change", "P-2"]);
            assert_eq!(o.code, 0, "{}", o.all());
        }
    }
}

/// A note of an older list says nothing once a newer one wrote its line.
#[test]
fn a_newer_list_outdates_what_was_said_of_an_older_one() {
    // One that counts: the same words are older than it, and nothing is said of the list before.
    let r = rules();
    r.fx.must(&["decision", "add", "--important", "--what", "Blue.", "--why", "w", "--undo", "u", "--redo-cost", "c"]);
    lists(&r, "no guard");
    refused(&r.word(SEEN, &["--seen"]), &[LAST]);
    counts(&r);
    let o = again(&r, SEEN, &["--seen"]);
    assert!(o.code == 2 && !o.stderr.contains(LAST), "{}", o.all());
    // One of a session without the human, for a change and for the list as seen.
    let r = approved();
    removes(&r, "P-2");
    r.fx.must(&["decision", "add", "--important", "--what", "Blue.", "--why", "w", "--undo", "u", "--redo-cost", "c"]);
    lists(&r, "no guard");
    prints(&r, "another");
    let why = [LAST, "the human had typed nothing in its session"].concat();
    refused(&r.word(YES, &["--change", "P-2"]), &[&why]);
    refused(&r.word(SEEN, &["--seen"]), &[&why]);
    // And the other way round: the last one is the one that nobody could place.
    r.fx.must(&["next"]);
    refused(&r.word("Yes, take the change P-2.", &["--change", "P-2"]), &[&[LAST, "the engine could not tell"].concat()]);
}

//! An old line of an intent's log is edited in place, after the engine kept the folded state of the sound log in the
//! state folder. The kept state still fits the end of the log, and it never answers for the log: every command that
//! needs the log refuses and writes nothing, and the hooks read the log as it lies.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;

const FIRST: &str = "a first word";

/// An intent with some lines, and the state of its sound log kept in the state folder.
fn kept() -> Fx {
    let fx = Fx::light_intent();
    fx.must(&[
        "decision",
        "add",
        "--note",
        "--what",
        "One table.",
        "--why",
        "Less code.",
    ]);
    fx.must(&["decision", "list"]);
    let mut cx = bf::statecache::Cx::new(&fx.project());
    cx.state().unwrap();
    let dir = bf::statecache::cache_dir(&fx.project());
    assert!(fs::read_dir(dir).unwrap().count() > 0, "no state is kept");
    fx
}

/// Change a text of the log for one of the same length.
fn edit(fx: &Fx, from: &str, to: &str) {
    assert_eq!(from.len(), to.len());
    let path = fx.project().log_path();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(from), "{text}");
    fs::write(&path, text.replacen(from, to, 1)).unwrap();
}

fn log_bytes(fx: &Fx) -> Vec<u8> {
    fs::read(fx.project().log_path()).unwrap()
}

#[test]
fn every_command_that_needs_the_log_refuses_an_edited_old_line() {
    let fx = kept();
    let note = ["--note", "--what", "Two tables.", "--why", "More room."];
    let add: Vec<&str> = ["decision", "add"].into_iter().chain(note).collect();
    let calls: Vec<Vec<&str>> = vec![
        vec!["gate", "approve", "plan", "--quote", FIRST],
        vec!["gate", "open", "plan", "--kind", "design"],
        vec!["gate", "list"],
        vec!["gate", "show", "plan"],
        add,
        vec!["decision", "list"],
        vec!["decision", "redone", "D-1"],
        vec!["word", "--quote", FIRST, "--seen"],
        vec!["verdict", "ask"],
        vec!["verdict", "give", "--token", "x", "--file", "-"],
        vec![
            "change",
            "file",
            "N-1",
            "--undo",
            "Back.",
            "--redo-cost",
            "An hour.",
        ],
        vec!["judge", "mode"],
        vec!["judge", "mode", "off", "--quote", FIRST],
        vec!["status"],
        vec!["next"],
        vec!["waiting"],
        vec!["cleanup", "list"],
        vec!["absent", "status"],
        vec!["page", "list"],
        vec!["page", "set", "plan", "https://example.com/pages/x"],
        vec!["audit"],
    ];
    edit(&fx, FIRST, "a worse word");
    let before = log_bytes(&fx);
    // Twice: what the first command read and kept must not serve the second.
    for call in calls.iter().chain(calls.iter()) {
        let o = fx.bf(call);
        assert_eq!(o.code, 2, "{call:?} did not refuse: {}", o.all());
        assert!(o.all().contains("log"), "{call:?}: {}", o.all());
        assert!(log_bytes(&fx) == before, "{call:?} wrote to a broken log");
    }
}

#[test]
fn a_context_judges_the_whole_read_and_not_what_was_kept() {
    let fx = kept();
    edit(&fx, FIRST, "a worse word");
    let mut cx = bf::statecache::Cx::new(&fx.project());
    // The kept state fits the end of the log, so the plain ask is answered from it.
    assert!(cx.state().unwrap().chain_ok);
    assert!(!cx.state_now().unwrap().chain_ok, "the edit went unseen");
    // Nothing brings the kept state back for this context.
    assert!(!cx.state().unwrap().chain_ok);
    cx.renew().unwrap();
    assert!(
        !cx.state().unwrap().chain_ok,
        "a renewal took the kept state again"
    );
    assert!(!cx.state_now().unwrap().chain_ok);
}

#[test]
fn the_check_before_a_command_never_takes_the_kept_state() {
    let fx = kept();
    let whole = || bf::statecache::Cx::new(&fx.project());
    assert!(whole().require_whole().is_ok());
    // A context that answered from the kept state before the check.
    let mut asked = whole();
    asked.state().unwrap();
    edit(&fx, FIRST, "a worse word");
    for (what, mut cx) in [("fresh", whole()), ("asked before", asked)] {
        for _ in 0..2 {
            assert!(cx.require_whole().is_err(), "{what}: the edit went unseen");
            assert!(!cx.state().unwrap().chain_ok, "{what}: the kept state came back");
            cx.renew().unwrap();
        }
    }
    // The broken log is kept nowhere: taken back, the line is sound again.
    edit(&fx, "a worse word", FIRST);
    assert!(whole().require_whole().is_ok());
}

fn flag_in_the_table(fx: &Fx) -> bool {
    let table: Value =
        serde_json::from_str(&fs::read_to_string(fx.project().guard_path()).unwrap()).unwrap();
    let sections = table["sections"].as_array().unwrap();
    sections.iter().any(|s| s["absent"]["on"] == json!(true))
}

#[test]
fn a_return_after_an_edited_line_leaves_no_flag_in_the_guard_table() {
    let fx = kept();
    fx.human("/factory:human-absent");
    assert!(flag_in_the_table(&fx));
    bf::statecache::Cx::new(&fx.project()).state().unwrap();
    edit(&fx, FIRST, "a worse word");
    fx.human("I'm here");
    assert!(
        !flag_in_the_table(&fx),
        "the table was made from the kept state"
    );
}

/// What the hooks say and leave behind after `damage`, with the kept state in its place or taken away: the answers, the
/// kinds of the lines of the log, and the flag in the guard table.
fn heard_after(damage: (&str, &str), with_kept: bool) -> (Vec<String>, Vec<String>, bool) {
    let fx = kept();
    fx.must(&["hooks", "add", "stop", "--reminder", "Read the ledger."]);
    fx.must(&[
        "decision", "add", "--important", "--what", "Two.", "--why", "Room.", "--undo", "Merge.",
        "--redo-cost", "An hour.",
    ]);
    fx.human("/factory:human-absent");
    bf::statecache::Cx::new(&fx.project()).state().unwrap();
    edit(&fx, damage.0, damage.1);
    if !with_kept {
        fs::remove_dir_all(bf::statecache::cache_dir(&fx.project())).unwrap();
    }
    let mut said = vec![fx.human("Go on.").all(), fx.human("I'm here").all()];
    for event in ["prompt", "stop"] {
        let payload = json!({"session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab",
            "cwd": fx.root.to_string_lossy(), "prompt": "Go on."});
        said.push(fx.bf_stdin(&fx.root, &["hook", event], &payload.to_string()).all());
    }
    let lines = String::from_utf8(log_bytes(&fx)).unwrap();
    let kinds = lines
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap()["kind"].to_string())
        .collect();
    let root = fx.root.to_string_lossy().to_string();
    let said = said.iter().map(|s| s.replace(&root, "ROOT")).collect();
    (said, kinds, flag_in_the_table(&fx))
}

#[test]
fn the_hooks_answer_a_damaged_log_the_same_with_and_without_a_kept_state() {
    for damage in [
        (FIRST, "a worse word"),
        ("\"absent.set\"", "\"absent.sat\""),
        ("One table.", "Six table."),
    ] {
        assert_eq!(heard_after(damage, true), heard_after(damage, false), "{damage:?}");
    }
}

/// The intents of the guard table that `list` names.
fn in_the_table(fx: &Fx, list: &str) -> Vec<String> {
    let text = fs::read_to_string(fx.project().guard_path()).unwrap();
    let table: Value = serde_json::from_str(&text).unwrap();
    let rows = table[list].as_array().unwrap().iter();
    rows.map(|r| r["intent"].as_str().unwrap().to_string()).collect()
}

/// The command on the human's words.
fn on_words(fx: &Fx, args: &[&str], words: &str) -> Out {
    let o = fx.human(words);
    assert_eq!(o.code, 0, "{}", o.all());
    let call: Vec<&str> = args.iter().copied().chain(["--quote", words]).collect();
    let env = [("BF_SESSION", "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab")];
    fx.bf_env(&fx.root, &call, "", &env)
}

fn decide_on_words(fx: &Fx, args: &[&str], words: &str) {
    let o = on_words(fx, args, words);
    assert_eq!(o.code, 0, "{args:?}: {}", o.all());
}

/// The state kept of the workspace log hides the edited line from the first look. The command is a "no" all the same, and
/// neither the log nor what the guard table says of the intents changes. The log is whole again afterwards.
fn refused_with_an_edited_line(fx: &Fx, args: &[&str], words: &str) {
    let path = fx.project().workspace_log_path();
    let text = fs::read_to_string(&path).unwrap();
    let old = "Make an intent called beta.";
    let (from, to) = match text.contains(old) {
        true => (old, "Make an intent called zeta."),
        false => ("\"beta\"", "\"zeta\""),
    };
    // The line that made the intent keeps its name: only its words change.
    let edited = text.replacen(from, to, 1);
    assert_ne!(edited, text);
    let lists = || ["intents", "sections"].map(|list| in_the_table(fx, list));
    let before = lists();
    fs::write(&path, &edited).unwrap();
    let o = on_words(fx, args, words);
    assert_eq!(o.code, 2, "{args:?}: {}", o.all());
    assert_eq!(fs::read_to_string(&path).unwrap(), edited, "{args:?} wrote to a broken log");
    assert_eq!(lists(), before, "{args:?}");
    // A table made anew while the line is broken has the intents as they stand now.
    fx.project().write_guard().unwrap();
    assert_eq!(lists(), before, "{args:?}: a table made anew");
    fs::write(&path, &text).unwrap();
}

#[test]
fn the_guard_table_has_the_intents_of_a_damaged_workspace_log_as_it_stands_now() {
    let fx = Fx::light_intent();
    let make = ["intent", "new", "beta", "--do-not-make-current"];
    decide_on_words(&fx, &make, "Make an intent called beta.");
    // Creating it moved the session, and the words that follow are said in the first intent.
    decide_on_words(&fx, &["intent", "use", "first"], "Go to the intent first.");
    let has_beta = |list: &str| in_the_table(&fx, list).contains(&"beta".to_string());

    let (archive, words) = (["intent", "archive", "beta"], "Archive the intent beta.");
    refused_with_an_edited_line(&fx, &archive, words);
    for list in ["intents", "sections"] {
        assert!(has_beta(list), "{list}: beta is gone with no line");
    }
    decide_on_words(&fx, &archive, words);
    for list in ["intents", "sections"] {
        assert!(!has_beta(list), "{list}: the archived intent stayed");
    }

    let (unarchive, words) = (["intent", "unarchive", "beta"], "Unarchive the intent beta.");
    refused_with_an_edited_line(&fx, &unarchive, words);
    for list in ["intents", "sections"] {
        assert!(!has_beta(list), "{list}: beta is back with no line");
    }
    decide_on_words(&fx, &unarchive, words);
    for list in ["intents", "sections"] {
        assert!(has_beta(list), "{list}: the unarchived intent is missing");
    }
}

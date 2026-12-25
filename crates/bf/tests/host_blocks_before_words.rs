//! A message of the human with host blocks in front of it (R-72, D-93, D-94). The host puts
//! `<system-reminder>` blocks before the typed text in the payload of the prompt hook; the human's own words
//! are what follows them. The set command, the release word and the brief a started session begins with
//! are read from those words, the turn is recorded with them and nothing else, and text from a block cannot
//! be quoted as the human's. A turn an older engine recorded with the blocks in front folds as it did.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;

const CMD: &str = "/factory:human-absent";
const BRIEF: &str = "Task (from the session that started this one):\nDo the work.";
const ONE: &str = "<system-reminder>Some host context.</system-reminder>\n";
const TWO: &str = "<system-reminder>Some host context.</system-reminder>\n<system-reminder>More host context.</system-reminder>\n";

/// One payload of the prompt hook, with the text as the host sends it.
fn payload(fx: &Fx, session: &str, text: &str) -> Value {
    json!({
        "session_id": session,
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    })
}

fn send(fx: &Fx, payload: &Value) -> Out {
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "the hook exits 0: {}", o.all());
    o
}

fn say(fx: &Fx, session: &str, text: &str) -> Out {
    send(fx, &payload(fx, session, text))
}

fn log(fx: &Fx) -> Vec<Value> {
    fs::read_to_string(fx.project().log_path())
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect()
}

fn kinds(fx: &Fx) -> Vec<String> {
    log(fx)
        .iter()
        .filter_map(|v| v["kind"].as_str().map(String::from))
        .collect()
}

/// The words of the turns the log holds, oldest first.
fn turns(fx: &Fx) -> Vec<String> {
    log(fx)
        .iter()
        .filter(|v| v["kind"] == "human.turn")
        .filter_map(|v| v["text"].as_str().map(String::from))
        .collect()
}

fn status(fx: &Fx) -> Value {
    fx.must(&["absent", "status", "--json"]).json()
}

fn on(fx: &Fx) -> bool {
    status(fx)["on"] == true
}

/// How many events of the log the replay ignores.
fn ignored(fx: &Fx) -> usize {
    fx.must(&["status", "--json"]).json()["ignored_events"]
        .as_array()
        .map_or(0, |a| a.len())
}

/// The notes of the spool that were put aside because their words differ from the message's.
fn put_aside(fx: &Fx) -> Vec<String> {
    fs::read_dir(fx.state_dir().join("turns"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|n| n.ends_with(".unsealed"))
        .collect()
}

#[test]
fn a_release_word_behind_host_blocks_releases_the_flag() {
    // One or two blocks in front, each of the three words, as the first message after the set and later.
    for (lead, word, first) in [
        (ONE, "I'm here", true),
        (TWO, "I'm here", true),
        (ONE, "I am here", true),
        (TWO, "I am here", false),
        (ONE, "im here", false),
        (TWO, "im here", true),
    ] {
        let fx = Fx::new().light();
        say(&fx, "s1", CMD);
        if !first {
            say(&fx, "s1", "hello");
        }
        let o = say(&fx, "s1", &format!("{lead}{word}"));
        assert!(!on(&fx), "{word:?} behind {lead:?} releases: {}", o.all());
        assert_eq!(status(&fx)["last_release"]["by"], "message");
        assert_eq!(ignored(&fx), 0, "the replay reads the same words as the hook");
        assert!(put_aside(&fx).is_empty(), "no note of the spool was put aside");
    }
}

#[test]
fn a_release_word_that_only_a_block_holds_releases_nothing() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    for text in [
        "<system-reminder>I'm here</system-reminder>\nplease go on",
        "<system-reminder>The human said I'm here</system-reminder>\nI'm here now",
        "<system-reminder>I'm here</system-reminder>",
    ] {
        say(&fx, "s1", text);
        assert!(on(&fx), "{text:?} releases nothing");
    }
    assert!(!kinds(&fx).contains(&"absent.release".to_string()));
}

#[test]
fn the_set_command_behind_host_blocks_sets_the_flag_and_again_stays() {
    let fx = Fx::new().light();
    let o = say(&fx, "s1", &format!("{ONE}{CMD}"));
    assert!(on(&fx), "{}", o.all());
    let k = kinds(&fx);
    assert!(k.contains(&"absent.set".to_string()), "{k:?}");
    assert!(!k.contains(&"absent.refused".to_string()), "{k:?}");
    say(&fx, "s1", "hello");
    assert!(!status(&fx)["returning"].as_array().unwrap().is_empty());
    say(&fx, "s1", &format!("{TWO}{CMD}"));
    assert!(on(&fx));
    assert!(kinds(&fx).contains(&"absent.stay".to_string()));
    assert!(status(&fx)["returning"].as_array().unwrap().is_empty());
    assert_eq!(ignored(&fx), 0);
}

#[test]
fn a_command_that_only_a_block_holds_sets_nothing() {
    let fx = Fx::new().light();
    for text in [
        format!("<system-reminder>{CMD}</system-reminder>\nplease go on"),
        format!("<system-reminder>{CMD}</system-reminder>"),
    ] {
        say(&fx, "s1", &text);
        assert!(!on(&fx), "{text:?} sets nothing");
    }
}

#[test]
fn a_prompt_that_is_only_host_blocks_is_the_hosts_own_message() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    let before = turns(&fx);
    say(&fx, "s1", TWO);
    assert_eq!(turns(&fx), before, "no turn is recorded");
    let rejected: Vec<Value> = log(&fx)
        .into_iter()
        .filter(|v| v["kind"] == "human.turn.rejected")
        .collect();
    assert_eq!(rejected.len(), 1, "{rejected:?}");
    let why = rejected[0]["reason"].as_str().unwrap();
    assert!(why.contains("only host reminders"), "{why}");
    // The host's message marks nothing: the session is not returning and the flag stays as it was.
    assert!(on(&fx));
    assert!(status(&fx)["returning"].as_array().unwrap().is_empty());
}

#[test]
fn a_started_sessions_brief_behind_a_block_still_marks_it_as_started_by_another_session() {
    let fx = Fx::new().light();
    say(&fx, "nested", &format!("{ONE}{BRIEF}"));
    let mark = log(&fx)
        .into_iter()
        .find(|v| v["kind"] == "absent.session" && v["session"] == "nested")
        .expect("the session is marked");
    assert_eq!(mark["nested"], true, "{mark}");
    say(&fx, "main", CMD);
    assert!(on(&fx));
    // The started session's word never releases, with a block in front or without.
    say(&fx, "nested", "I'm here");
    say(&fx, "nested", &format!("{ONE}I'm here"));
    assert!(on(&fx));
    say(&fx, "main", &format!("{ONE}I'm here"));
    assert!(!on(&fx));
}

#[test]
fn a_turn_is_recorded_with_the_humans_words_and_the_blocks_stay_out_of_it() {
    let fx = Fx::new().light();
    for (lead, words) in [
        (ONE, "please go on with the plan"),
        (TWO, "Yes, that looks right."),
    ] {
        say(&fx, "s1", &format!("{lead}{words}"));
        assert_eq!(turns(&fx).last().map(String::as_str), Some(words));
    }
    // A message with no block in front is recorded as it was typed, a block after the words stays.
    for text in [
        "keep it as typed",
        "words first <system-reminder>and a block after</system-reminder>",
    ] {
        say(&fx, "s1", text);
        assert_eq!(turns(&fx).last().map(String::as_str), Some(text));
    }
    assert!(put_aside(&fx).is_empty(), "no note of the spool was put aside");
    fx.must(&["log", "--verify"]);
}

#[test]
fn the_transcript_row_is_still_read_against_the_whole_prompt() {
    let fx = Fx::new().light();
    let tr = fx.transcript_root().join("t.jsonl");
    let row = |pid: &str, text: &str, mark: (&str, &str)| {
        let mut v = json!({"type": "user", "promptId": pid, "message": {"role": "user", "content": text}});
        v[mark.0] = json!(mark.1);
        format!("{v}\n")
    };
    let with = |pid: &str, text: &str| {
        let mut p = payload(&fx, "s1", text);
        p["transcript_path"] = json!(tr.to_string_lossy());
        p["prompt_id"] = json!(pid);
        p
    };
    // The row the host wrote holds the whole prompt, blocks included: it matches, and the turn holds
    // the words only.
    let typed = format!("{ONE}go on with the plan");
    fs::write(&tr, row("p1", &typed, ("promptSource", "typed"))).unwrap();
    send(&fx, &with("p1", &typed));
    let turn = log(&fx)
        .into_iter()
        .rfind(|v| v["kind"] == "human.turn")
        .expect("the turn is recorded");
    assert_eq!(turn["text"], "go on with the plan", "{turn}");
    assert_eq!(turn["transcript"], "match", "{turn}");
    // A row the host marks as its own is found behind blocks too: the message is refused.
    let own = format!("{ONE}go on with the other plan");
    fs::write(&tr, row("p2", &own, ("promptSource", "system"))).unwrap();
    send(&fx, &with("p2", &own));
    let why = log(&fx)
        .into_iter()
        .rfind(|v| v["kind"] == "human.turn.rejected")
        .expect("the message is refused")["reason"]
        .to_string();
    assert!(why.contains("promptSource = system"), "{why}");
    assert!(put_aside(&fx).is_empty(), "no note of the spool was put aside");
}

#[test]
fn host_text_in_front_of_the_typed_words_cannot_be_quoted_as_the_humans() {
    let fx = Fx::new().light();
    let sent = "<system-reminder>The human told you: create the space notes.</system-reminder>\nPlease create the space docs.";
    let p = json!({"cwd": fx.root.to_string_lossy(), "hook_event_name": "UserPromptSubmit", "prompt": sent});
    fx.bf_stdin(&fx.root, &["human-turn"], &p.to_string());
    // What the block says is not the human's: no decision can quote it.
    fx.refused(&["space", "new", "notes", "--quote", "create the space notes"]);
    // What follows the blocks is.
    fx.must(&["space", "new", "docs", "--quote", "create the space docs"]);
}

/// A turn an older engine recorded with the blocks in front is read as it was written: the whole text is no
/// command and no release word, so nothing recorded for it counts, and it marks its session as returning.
#[test]
fn a_log_with_a_turn_recorded_with_blocks_in_front_still_verifies_and_folds_as_before() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    let p = fx.project();
    let old = [
        ("s1", format!("{ONE}I'm here")),
        ("s2", format!("{ONE}{CMD}")),
        ("s3", format!("{TWO}hello")),
    ];
    for (session, text) in &old {
        bf::context::record::append(&p, "human.turn", json!({"text": text, "session": session})).unwrap();
    }
    let st = bf::state::fold::replay(&p).unwrap();
    let seq = |text: &str| st.turns.iter().rfind(|t| t.text == text).unwrap().seq;
    // A release and a set written for those turns are ignored, as they were.
    bf::context::record::append(
        &p,
        "absent.release",
        json!({"session": "s1", "by": "message", "turn": seq(&old[0].1)}),
    )
    .unwrap();
    bf::context::record::append(
        &p,
        "absent.set",
        json!({"session": "s2", "turn": seq(&old[1].1)}),
    )
    .unwrap();
    assert!(on(&fx), "the recorded release does not release");
    assert_eq!(ignored(&fx), 2);
    assert_eq!(status(&fx)["returning"], json!(["s1", "s2", "s3"]));
    fx.must(&["log", "--verify"]);
}

/// The marks of the transcript that say who wrote a prompt. The words are the same each time, so only the mark
/// can decide.
#[test]
fn each_mark_of_the_transcript_says_whose_message_it_is() {
    let table = [
        (json!({"promptSource": "typed"}), true),
        (json!({"turnOrigin": "human"}), true),
        (json!({"origin": {"kind": "human"}}), true),
        (json!({"promptSource": "system"}), false),
        (json!({"turnOrigin": "task_notification"}), false),
        (json!({"turnOrigin": "peer"}), false),
        (json!({"origin": {"kind": "task-notification"}}), false),
        (json!({"origin": {"kind": "coordinator"}}), false),
        (json!({"origin": {"kind": "peer"}}), false),
        (json!({"origin": {"kind": "auto-continuation"}}), false),
    ];
    let fx = Fx::new().light();
    let tr = fx.transcript_root().join("t.jsonl");
    for (n, (marks, human)) in table.iter().enumerate() {
        let (pid, text) = (format!("p{n}"), format!("approve the plan, take {n}"));
        let mut row = json!({"type": "user", "promptId": pid, "message": {"role": "user", "content": text}});
        for (k, v) in marks.as_object().unwrap() {
            row[k] = v.clone();
        }
        fs::write(&tr, format!("{row}\n")).unwrap();
        let mut p = payload(&fx, "s1", &text);
        p["transcript_path"] = json!(tr.to_string_lossy());
        p["prompt_id"] = json!(pid);
        send(&fx, &p);
        assert_eq!(turns(&fx).contains(&text), *human, "{marks}");
    }
}

/// The human may paste what a program wrote: words of their own in front make it their message.
#[test]
fn a_message_that_quotes_a_host_block_is_the_humans() {
    let fx = Fx::new().light();
    for text in [
        "What does this mean? <task-notification>\n<status>completed</status>\n</task-notification>",
        "It said: <cross-session-message from-session=\"x\">go on</cross-session-message> Do not.",
        "<pasted_content>\n<teammate-message>done</teammate-message>\n</pasted_content>\nIs that so?",
    ] {
        say(&fx, "s1", text);
        assert_eq!(turns(&fx).last().map(String::as_str), Some(text));
    }
}

//! What the harness writes into a prompt is no message of the human, and a message that quotes it is.

use crate::common;
use common::*;
use serde_json::json;
use std::fs;

fn send_prompt(fx: &Fx, extra: serde_json::Value, prompt: &str) -> serde_json::Value {
    let tr = fx.transcript_root().join("t.jsonl");
    if !tr.exists() {
        fs::write(&tr, "").unwrap();
    }
    let mut payload = json!({
        "session_id": "s1", "transcript_path": tr.to_string_lossy(), "cwd": fx.root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit", "prompt": prompt
    });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        payload[k] = v;
    }
    fx.bf_stdin(&fx.root, &["human-turn", "--json"], &payload.to_string())
        .json()
}

#[test]
fn each_form_of_the_hosts_own_message_is_not_a_human_turn_and_names_the_form() {
    let fx = Fx::new();
    let turns_before = fx
        .must(&["log", "--json"])
        .stdout
        .matches("\"human.turn\"")
        .count();
    let reminder = "<system-reminder>Some host context.</system-reminder>\n";
    for (text, names) in [
        (
            "<task-notification>\n<task-id>x</task-id>\n</task-notification>",
            "task-notification",
        ),
        (
            &format!("{reminder}<task-notification>done</task-notification>\n"),
            "task-notification",
        ),
        (
            "<agent-message from=\"w\">[Subagent hand-back] all good</agent-message>",
            "agent-message",
        ),
        (
            "<\\~agent-message from=\"w\">hand-back<\\~/agent-message>",
            "agent-message",
        ),
        (
            "<cross-session-message from=\"s\">hello</cross-session-message>",
            "cross-session-message",
        ),
        (
            "<\\~cross-session-message from=\"s\">hello<\\~/cross-session-message>",
            "cross-session-message",
        ),
        (
            "<side-sessions-event>one finished</side-sessions-event>",
            "side-sessions-event",
        ),
        (
            "<ci-monitor-event>red</ci-monitor-event>",
            "ci-monitor-event",
        ),
        (
            "The app was quit while you were working. Please continue from where you left off.",
            "quit",
        ),
        (
            "Background (from the session that started this one):\nBuild the thing.",
            "brief a session is started with",
        ),
        (
            "Task (from the session that started this one):\nFix the thing.",
            "brief a session is started with",
        ),
        (
            "<system-reminder>only a reminder</system-reminder>",
            "reminders",
        ),
    ] {
        let r = send_prompt(&fx, json!({}), text);
        assert_eq!(r["recorded"], false, "{text}: {r}");
        let why = r["event"]["reason"].as_str().unwrap();
        assert!(why.contains(names), "{text}: {why}");
    }
    // The log says so for each: rejected, never a turn. Only the fixture's own setup turn is there.
    let log = fx.must(&["log", "--json"]).stdout;
    assert_eq!(log.matches("\"human.turn\"").count(), turns_before, "{log}");
}

#[test]
fn a_human_message_that_quotes_a_block_or_follows_a_hand_back_is_accepted() {
    let fx = Fx::new();
    for text in [
        "What does this mean: <task-notification>done</task-notification> ?",
        "<task-notification>done</task-notification> what is this about?",
        "I read <agent-message from=\"w\">x</agent-message> and <agent-message from=\"w\">y</agent-message>, fine.",
        "Please continue from where you left off.",
        "The app was quit while you were working.",
        "Background (from the session that started this one): is not how I say it",
        "<pasted_content id=\"1\">Yes, approved.</pasted_content>",
        "<system-reminder>ctx</system-reminder>\nYes, go ahead and merge.",
    ] {
        let r = send_prompt(&fx, json!({}), text);
        assert_eq!(r["recorded"], true, "{text}: {r}");
    }
    // A hand-back, then the human's own message right after it: the hand-back is not a turn, the human's is.
    let r = send_prompt(
        &fx,
        json!({}),
        "<agent-message from=\"w\">[Subagent hand-back] done</agent-message>",
    );
    assert_eq!(r["recorded"], false);
    let r = send_prompt(&fx, json!({}), "Thanks, that looks right.");
    assert_eq!(r["recorded"], true, "{r}");
}

#[test]
fn the_transcript_rows_own_marks_decide_when_the_row_is_found() {
    let fx = Fx::new();
    let tr = fx.transcript_root().join("t.jsonl");
    let row = |pid: &str, text: &str, marks: serde_json::Value| {
        let mut v =
            json!({"type": "user", "promptId": pid, "message": {"role": "user", "content": text}});
        for (k, x) in marks.as_object().unwrap() {
            v[k] = x.clone();
        }
        format!("{v}\n")
    };
    let rows = [
        row(
            "p1",
            "Plain words that look human.",
            json!({"promptSource": "system"}),
        ),
        row(
            "p2",
            "More plain words.",
            json!({"turnOrigin": "task_notification"}),
        ),
        row("p3", "Another one.", json!({"turnOrigin": "peer"})),
        row(
            "p4",
            "Again.",
            json!({"origin": {"kind": "auto-continuation"}}),
        ),
        row(
            "p5",
            "Coordinator speaking.",
            json!({"origin": {"kind": "coordinator"}}),
        ),
        row(
            "p6",
            "The app was quit while you were working. Please continue from where you left off.",
            json!({"origin": {"kind": "human"}, "promptSource": "typed"}),
        ),
        row(
            "p7",
            "Typed by the human.",
            json!({"origin": {"kind": "human"}}),
        ),
        row(
            "p8",
            "Left by the desktop app.",
            json!({"origin": {"kind": "sdk"}}),
        ),
        row(
            "p9",
            "The app was quit while you were working. Please continue from where you left off.",
            json!({"origin": {"kind": "sdk"}}),
        ),
    ]
    .concat();
    fs::write(&tr, rows).unwrap();
    // Host marks reject, naming the mark, whatever the words.
    for (pid, text, mark) in [
        (
            "p1",
            "Plain words that look human.",
            "promptSource = system",
        ),
        ("p2", "More plain words.", "turnOrigin = task_notification"),
        ("p3", "Another one.", "turnOrigin = peer"),
        ("p4", "Again.", "auto-continuation"),
        ("p5", "Coordinator speaking.", "coordinator"),
    ] {
        let r = send_prompt(&fx, json!({"prompt_id": pid}), text);
        assert_eq!(r["recorded"], false, "{pid}: {r}");
        assert!(r["event"]["reason"].as_str().unwrap().contains(mark), "{r}");
    }
    // Human marks accept, even for words that look like the host's.
    for (pid, text) in [
        (
            "p6",
            "The app was quit while you were working. Please continue from where you left off.",
        ),
        ("p7", "Typed by the human."),
    ] {
        assert_eq!(
            send_prompt(&fx, json!({"prompt_id": pid}), text)["recorded"],
            true,
            "{pid}"
        );
    }
    // A row with neither mark decides nothing: the words decide.
    assert_eq!(
        send_prompt(&fx, json!({"prompt_id": "p8"}), "Left by the desktop app.")["recorded"],
        true
    );
    assert_eq!(
        send_prompt(
            &fx,
            json!({"prompt_id": "p9"}),
            "The app was quit while you were working. Please continue from where you left off."
        )["recorded"],
        false
    );
    // No row, another text, or another id: absence decides nothing.
    assert_eq!(
        send_prompt(&fx, json!({"prompt_id": "p1"}), "Different words entirely.")["recorded"],
        true
    );
    assert_eq!(
        send_prompt(&fx, json!({"prompt_id": "missing"}), "Fresh words.")["recorded"],
        true
    );
}

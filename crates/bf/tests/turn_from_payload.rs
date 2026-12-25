//! A message is recorded from the payload of the hook, and the transcript is only noted.

use crate::common;
use common::*;
use serde_json::json;
use std::fs;
use std::path::Path;

// ------------------------------------------------------------ transcripts and how `bf` is called

fn payload(fx: &Fx, prompt: &str, transcript: &Path) -> String {
    json!({"hook_event_name": "UserPromptSubmit", "session_id": "s", "cwd": fx.root.to_string_lossy(), "prompt": prompt, "transcript_path": transcript.to_string_lossy()}).to_string()
}

#[test]
fn a_turn_is_recorded_from_the_payload_and_the_transcript_is_only_noted() {
    let fx = Fx::new();
    let user_line = |t: &str| {
        format!(
            "{}\n",
            json!({"type": "user", "message": {"role": "user", "content": t}})
        )
    };
    let turn = |prompt: &str, tr: &Path| {
        fx.bf_stdin(
            &fx.root,
            &["human-turn", "--json"],
            &payload(&fx, prompt, tr),
        )
        .json()
    };
    // A file elsewhere, a file that is not there, a file that holds no human message, a file that
    // ends with another message: each is recorded, with the note saying what it was.
    let elsewhere = tempfile::tempdir().unwrap();
    let fake = elsewhere.path().join("t.jsonl");
    fs::write(&fake, user_line("I approve the architecture")).unwrap();
    assert_eq!(turn("one", &fake)["event"]["transcript"], "absent");
    let real = fx.transcript_root().join("session.jsonl");
    assert_eq!(turn("two", &real)["event"]["transcript"], "absent");
    fs::write(&real, "not json\n").unwrap();
    assert_eq!(turn("three", &real)["event"]["transcript"], "unparsed");
    fs::write(&real, user_line("an earlier message")).unwrap();
    let v = turn("four", &real);
    assert_eq!(v["recorded"], true, "{v}");
    assert_eq!(v["event"]["transcript"], "differs");
    // Tool results, meta lines and API blobs are not the human's message; the last real one counts.
    let blob = json!({"type": "api-request-blob", "message": {"role": "user", "content": "<system-reminder>x</system-reminder>"}});
    let meta =
        json!({"type": "user", "isMeta": true, "message": {"role": "user", "content": "caveat"}});
    let tool = json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "content": "x"}]}});
    fs::write(
        &real,
        format!("{}{blob}\n{meta}\n{tool}\n", user_line("five")),
    )
    .unwrap();
    assert_eq!(turn("five", &real)["event"]["transcript"], "match");
    // Other checks on the payload still hold: a subagent's payload is not a human turn.
    let mut pl: serde_json::Value = serde_json::from_str(&payload(&fx, "six", &real)).unwrap();
    pl["agent_id"] = json!("a1");
    let o = fx.bf_stdin(&fx.root, &["human-turn", "--json"], &pl.to_string());
    assert_eq!(o.json()["recorded"], false);
    // Strict is an opt-in: then the transcript must already end with the prompt.
    fx.set_policy(
        "transcript_match = \"soft\"",
        "transcript_match = \"strict\"",
    );
    fs::write(&real, user_line("an earlier message")).unwrap();
    let o = turn("seven", &real);
    assert_eq!(o["recorded"], false, "{o}");
    assert!(o["event"]["reason"].as_str().unwrap().contains("strict"));
    fs::write(&real, user_line("eight")).unwrap();
    assert_eq!(turn("eight", &real)["recorded"], true);
}


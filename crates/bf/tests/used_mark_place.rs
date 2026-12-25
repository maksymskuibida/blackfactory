//! The mark of a used message lies in the log that holds the message.

use crate::common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;

const A: &str = "sess-a";

/// The hook's payload for a message of the human, with a session id or none.
fn hook(fx: &Fx, session: Option<&str>, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let mut payload = json!({
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    if let Some(s) = session {
        payload["session_id"] = json!(s);
    }
    let o = fx.bf_env(
        &fx.root,
        &["human-turn"],
        &payload.to_string(),
        &[("BF_TEST_UNTIED", "1")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let line = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn bfs(fx: &Fx, session: &str, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", session)])
}

/// A session the human's words tied to an intent, as the file of that tie leaves it.
fn tie_by_file(fx: &Fx, id: &str, intent: &str) {
    files::write(
        &fx.project(),
        id,
        &SessionFile {
            space: Some("default".into()),
            intent: Some(intent.into()),
            ..Default::default()
        },
    )
    .unwrap();
    fx.project().write_guard().unwrap();
}

#[test]
fn the_mark_of_a_used_message_lies_in_the_log_of_the_message() {
    let fx = Fx::new();
    tie_by_file(&fx, A, "first");
    let words = "Please start new work, delta.";
    hook(&fx, Some(A), words);
    let o = bfs(&fx, A, &["intent", "new", "delta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = events::load_log(&fx.project()).unwrap();
    let turn = log
        .events
        .iter()
        .rev()
        .find(|e| e["kind"] == "human.turn")
        .unwrap()["seq"]
        .clone();
    let marks: Vec<&Value> = log
        .events
        .iter()
        .filter(|e| e["kind"] == "message.used")
        .collect();
    assert!(!marks.is_empty(), "{:?}", log.events);
    assert!(marks.iter().all(|m| m["turn"] == turn));
    let st = bf::state::fold::replay_log_with(&log, &bf::decisions::Words::default());
    assert!(st.turns.iter().find(|t| json!(t.seq) == turn).unwrap().used);
}

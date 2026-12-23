//! Creating an intent marks the message it used once, with the decision, the thing and its hash.

use crate::common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;

const A: &str = "sess-a";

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

fn marks_of(log: &events::Log) -> Vec<Value> {
    log.events
        .iter()
        .filter(|e| e["kind"] == "message.used")
        .cloned()
        .collect()
}

// ---- one mark per message, with its kind, its thing and its hash ----------------------------

#[test]
fn a_creation_that_moves_the_session_writes_one_mark_with_kind_thing_and_hash() {
    let fx = Fx::new();
    tie_by_file(&fx, A, "first");
    let words = "Please start new work, delta.";
    hook(&fx, Some(A), words);
    let o = bfs(&fx, A, &["intent", "new", "delta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = events::load_log(&fx.project().with_intent("default", "first").unwrap()).unwrap();
    let marks = marks_of(&log);
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert_eq!(marks[0]["decision"], "create");
    assert_eq!(marks[0]["thing"], "default/delta");
    let hash = bf::util::sha256_hex(words.as_bytes());
    assert_eq!(marks[0]["hash"], hash.as_str());
}

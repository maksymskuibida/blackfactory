//! The check under the lock of the log refuses a used message for the kinds of a decision, and for no other.

use crate::common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;
use std::fs;

const A: &str = "sess-a";

fn hook(fx: &Fx, session: &str, text: &str) -> Out {
    use std::io::Write;
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": session,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_env(
        &fx.root,
        &["human-turn"],
        &payload.to_string(),
        &[("BF_TEST_UNTIED", "1")],
    );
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
    o
}

fn bfs(fx: &Fx, session: &str, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", session)])
}

fn tie(fx: &Fx, id: &str, space: &str, intent: &str) {
    files::write(
        &fx.project(),
        id,
        &SessionFile {
            space: Some(space.into()),
            intent: Some(intent.into()),
            ..Default::default()
        },
    )
    .unwrap();
    fx.project().write_guard().unwrap();
}

/// The number of the message with these words in the log of the intent.
fn turn_of(p: &bf::store::Project, text: &str) -> u64 {
    events::load_log(p)
        .unwrap()
        .events
        .iter()
        .find(|e| e["kind"] == "human.turn" && e["text"].as_str().is_some_and(|t| t.contains(text)))
        .map(|e| e["seq"].as_u64().unwrap())
        .unwrap_or_else(|| panic!("no message {text}"))
}

#[test]
fn the_recheck_refuses_the_decision_kinds_and_only_them() {
    let fx = Fx::new();
    tie(&fx, A, "default", "first");
    hook(&fx, A, "Hello.");
    let words = "Yes, approved. Start new work, beta.";
    hook(&fx, A, words);
    let p = fx.project();
    let seq = turn_of(&p, words);
    let o = bfs(&fx, A, &["intent", "new", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    // The absence flag's event cites a message the replay judges: refused.
    let r = bf::context::record::append(&p, "absent.set", json!({"session": A, "turn": seq}));
    assert!(r.is_err(), "absent.set citing a used message was written");
    // A kind the replay never judges against a message is written.
    assert!(bf::context::record::append(&p, "question.answered", json!({"question": "Q-9", "turn": seq})).is_ok());
}

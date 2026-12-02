//! K-11, probes of the review round r3 (r3.1), kept as permanent tests: the words a switch or a creation
//! used approve no gate of the intent they lie in (D-52).
//!
//! Every test goes through the real hook (`bf human-turn`) and the real commands.

mod common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;
use std::fs;
use std::io::Write;

const A: &str = "sess-a";
const B: &str = "sess-b";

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

/// A new intent, made on the words of a session of its own.
fn create(fx: &Fx, session: &str, name: &str) {
    let words = format!("Please start new work, {name}.");
    hook(fx, Some(session), &words);
    let o = bfs(fx, session, &["intent", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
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

/// Approving the idea gate of `first` on the words is refused: they were used by another decision.
fn approve_is_refused(fx: &Fx, words: &str) {
    let o = fx.bf(&["gate", "approve", "idea", "--intent", "first", "--quote", words]);
    assert_eq!(o.code, 2, "words already used decided a gate: {}", o.all());
    let gate = events::replay(&fx.project().with_intent("default", "first").unwrap())
        .unwrap()
        .gates
        .into_iter()
        .find(|g| g.id == "idea")
        .map(|g| g.status);
    assert_ne!(gate.as_deref(), Some("approved"));
}

#[test]
fn probe_k11_r3_words_used_by_a_switch_approve_no_gate_of_the_intent_left() {
    let fx = Fx::new();
    create(&fx, B, "beta");
    fx.must(&["gate", "open", "idea", "--intent", "first"]);
    tie_by_file(&fx, A, "first");
    let words = "Yes, approved. Move to beta.";
    hook(&fx, Some(A), words);
    let o = bfs(&fx, A, &["intent", "use", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    approve_is_refused(&fx, words);
}

#[test]
fn probe_k11_r3_words_used_by_a_creation_approve_no_gate_of_the_intent_left() {
    let fx = Fx::new();
    fx.must(&["gate", "open", "idea", "--intent", "first"]);
    tie_by_file(&fx, A, "first");
    let words = "Yes, approved. Please start new work, gamma.";
    hook(&fx, Some(A), words);
    let o = bfs(&fx, A, &["intent", "new", "gamma", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    approve_is_refused(&fx, words);
}


//! A message that moved a session is used, so it decides
//! nothing else afterwards (D-52: a gate and a switch each take a message of their own).
use crate::common;
use common::*;
use serde_json::json;
use std::io::Write;

fn say(fx: &Fx, session: &str, text: &str) -> Out {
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
    let line = json!({"type": "user", "message": {"role": "user", "content": text}});
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    writeln!(f, "{line}").unwrap();
    o
}

#[test]
fn probe_k11_r3_words_used_by_a_switch_approve_no_gate_of_the_intent_left() {
    let fx = Fx::new();
    let records = fx.root.join("factory/records");
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(
        records.join("idea.md"),
        "# Idea\n\n## Promises\n\n- N-1 | promise | It answers.\n",
    )
    .unwrap();
    let sid = "sess-probe-switch";
    let by = |args: &[&str]| fx.bf_env(&fx.root, args, "", &[("BF_SESSION", sid)]);
    // A second intent, made on the human's words; the session is moved to it.
    say(&fx, sid, "Hello.");
    let words = "Please start new work, beta.";
    say(&fx, sid, words);
    let o = by(&["intent", "new", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    // Back to the first intent on words, and a gate waits there.
    let words = "Please work on first.";
    say(&fx, sid, words);
    let o = by(&["intent", "use", "first", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = by(&["gate", "open", "idea", "--kind", "design"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = by(&["page", "set", "gate-idea", "https://example.com/pages/idea"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // One message, used by a switch to beta.
    let words = "Yes, approved. Move to beta.";
    say(&fx, sid, words);
    let o = by(&["intent", "use", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    // The same words, already used by the switch, must not approve the gate of first.
    let o = by(&["--intent", "first", "gate", "approve", "idea", "--quote", words]);
    assert_ne!(
        o.code, 0,
        "the words that moved the session also approved a gate: {}",
        o.all()
    );
}

#[test]
fn probe_k11_r3_words_used_by_a_creation_approve_no_gate_of_the_intent_in_hand() {
    let fx = Fx::new();
    let records = fx.root.join("factory/records");
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(
        records.join("idea.md"),
        "# Idea\n\n## Promises\n\n- N-1 | promise | It answers.\n",
    )
    .unwrap();
    let sid = "sess-probe-create";
    let by = |args: &[&str]| fx.bf_env(&fx.root, args, "", &[("BF_SESSION", sid)]);
    say(&fx, sid, "Hello.");
    let words = "Please work on first.";
    say(&fx, sid, words);
    let o = by(&["intent", "use", "first", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = by(&["gate", "open", "idea", "--kind", "design"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = by(&["page", "set", "gate-idea", "https://example.com/pages/idea"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // One message, used by the creation of beta, which lies in the log of first.
    let words = "Yes, approved. Please start new work, beta.";
    say(&fx, sid, words);
    let o = by(&["intent", "new", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = by(&["--intent", "first", "gate", "approve", "idea", "--quote", words]);
    assert_ne!(
        o.code, 0,
        "the words that created an intent also approved a gate: {}",
        o.all()
    );
}

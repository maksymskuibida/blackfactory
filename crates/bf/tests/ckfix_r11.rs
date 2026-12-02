//! K-11, the checkpoint review round 5, finding r5.1: the recheck under the log's lock refuses only the
//! events the replay judges against a human message, and `bf answer` writes the answered record only
//! after its event is in the log.
//!
//! Every test goes through the real commands.

mod common;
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



fn answered_events(p: &bf::store::Project) -> usize {
    events::load_log(p)
        .unwrap()
        .events
        .iter()
        .filter(|e| e["kind"] == "question.answered")
        .count()
}

#[test]
fn r5_1_an_answer_in_a_message_that_also_asked_for_new_work_is_taken_and_logged() {
    let fx = Fx::new();
    tie(&fx, A, "default", "first");
    let o = bfs(&fx, A, &["ask", "--stage", "idea", "--title", "Who is it for?"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Option A, please. Also start new work, beta.";
    hook(&fx, A, words);
    let o = bfs(&fx, A, &["intent", "new", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = fx.root.join("answer.json");
    fs::write(&f, json!({"answer": {"choice": "A"}}).to_string()).unwrap();
    let o = bfs(&fx, A, &["--intent", "first", "answer", "Q-1", "--file", f.to_str().unwrap()]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.all().contains("quote"), "{}", o.all());
    let p = fx.project();
    assert_eq!(answered_events(&p), 1);
    let q = bfs(&fx, A, &["--intent", "first", "questions", "--json"]);
    assert!(q.all().contains("answered_at"), "{}", q.all());
}

#[test]
fn r5_1_a_refused_answer_event_leaves_no_answered_record() {
    let fx = Fx::new();
    tie(&fx, A, "default", "first");
    let o = bfs(&fx, A, &["ask", "--stage", "idea", "--title", "Who is it for?"]);
    assert_eq!(o.code, 0, "{}", o.all());
    hook(&fx, A, "Option A, please.");
    // Break the log's write: a read-only log makes the append refuse, the record must stay open.
    let p = fx.project();
    let log = bf::events::Place::Intent.log_path(&p);
    let mut perm = fs::metadata(&log).unwrap().permissions();
    perm.set_readonly(true);
    fs::set_permissions(&log, perm.clone()).unwrap();
    let f = fx.root.join("answer.json");
    fs::write(&f, json!({"answer": {"choice": "A"}}).to_string()).unwrap();
    let o = bfs(&fx, A, &["--intent", "first", "answer", "Q-1", "--file", f.to_str().unwrap()]);
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    fs::set_permissions(&log, perm).unwrap();
    assert_ne!(o.code, 0, "{}", o.all());
    let q = bfs(&fx, A, &["--intent", "first", "questions", "--open"]);
    assert!(q.all().contains("open"), "{}", q.all());
}

#[test]
fn r5_1_the_recheck_refuses_the_decision_kinds_and_only_them() {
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
    let r = events::append(&p, "absent.set", json!({"session": A, "turn": seq}));
    assert!(r.is_err(), "absent.set citing a used message was written");
    // A kind the replay never judges against a message is written.
    assert!(events::append(&p, "question.answered", json!({"question": "Q-9", "turn": seq})).is_ok());
}

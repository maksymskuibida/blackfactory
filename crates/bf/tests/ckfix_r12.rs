//! K-11, the review of the fix of round 5: f1.1 (the settle and the unit accept kinds are rechecked under
//! the log's lock) and f1.3 (a retried `bf answer` finishes the record without a second event).
//! f1.2 (the tie of the list to the replay) is tested in `decisions.rs`, at `decision_turn_ok`.

mod common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;
use std::fs;

const A: &str = "sess-a";

fn hook(fx: &Fx, session: &str, text: &str) {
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
    fx.bf_env(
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
}

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", A)])
}

fn tie(fx: &Fx) {
    files::write(
        &fx.project(),
        A,
        &SessionFile {
            space: Some("default".into()),
            intent: Some("first".into()),
            ..Default::default()
        },
    )
    .unwrap();
    fx.project().write_guard().unwrap();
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
fn f1_1_the_settle_and_the_unit_accept_events_citing_a_used_message_are_refused() {
    let fx = Fx::new();
    tie(&fx);
    hook(&fx, A, "Hello.");
    let words = "Yes, approved. Start new work, beta.";
    hook(&fx, A, words);
    let p = fx.project();
    let seq = events::load_log(&p)
        .unwrap()
        .events
        .iter()
        .find(|e| e["kind"] == "human.turn" && e["text"].as_str().is_some_and(|t| t.contains("beta")))
        .map(|e| e["seq"].as_u64().unwrap())
        .unwrap();
    let o = bfs(&fx, &["intent", "new", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    for kind in ["checkpoint.fix.finding.settle", "unit.finding.accept"] {
        let r = events::append(&p, kind, json!({"turn": seq, "quote": "approved"}));
        assert!(r.is_err(), "{kind} citing a used message was written");
    }
}

#[test]
fn f1_3_a_retried_answer_finishes_the_record_without_a_second_event() {
    let fx = Fx::new();
    tie(&fx);
    let o = bfs(&fx, &["ask", "--stage", "idea", "--title", "Who is it for?"]);
    assert_eq!(o.code, 0, "{}", o.all());
    hook(&fx, A, "Option A, please.");
    let p = fx.project();
    let dir = p.records_dir();
    let f = fx.root.join("answer.json");
    fs::write(&f, json!({"answer": {"choice": "A"}}).to_string()).unwrap();
    let args = ["--intent", "first", "answer", "Q-1", "--file", f.to_str().unwrap()];
    // A records folder that cannot be written: the event goes in, the record write fails.
    let mut perm = fs::metadata(&dir).unwrap().permissions();
    let open = perm.clone();
    perm.set_readonly(true);
    fs::set_permissions(&dir, perm).unwrap();
    let o = bfs(&fx, &args);
    fs::set_permissions(&dir, open).unwrap();
    assert_ne!(o.code, 0, "{}", o.all());
    assert_eq!(answered_events(&p), 1);
    let o = bfs(&fx, &args);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(answered_events(&p), 1, "a retry added a second event");
    let q = bfs(&fx, &["--intent", "first", "questions", "--json"]);
    assert!(q.all().contains("answered_at"), "{}", q.all());
}

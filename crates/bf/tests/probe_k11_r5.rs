//! K-11 checkpoint review round 5 probe: the recheck under the log lock (r4.2) refuses every event
//! that cites a turn a registry mark took, also an event that is no decision, such as the answer to a
//! question, after its record was already written.
mod common;
use bf::events;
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
    let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &[("BF_TEST_UNTIED", "1")]);
    let line = json!({"type": "user", "message": {"role": "user", "content": text}});
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&tr).unwrap();
    writeln!(f, "{line}").unwrap();
    o
}

#[test]
fn probe_k11_r5_an_answer_given_in_words_that_also_created_an_intent_is_recorded_whole() {
    let fx = Fx::new();
    let sid = "sess-probe-answer";
    let by = |args: &[&str]| fx.bf_env(&fx.root, args, "", &[("BF_SESSION", sid)]);
    say(&fx, sid, "Hello.");
    let words = "Please work on first.";
    say(&fx, sid, words);
    let o = by(&["intent", "use", "first", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = by(&["ask", "--stage", "idea", "--title", "Which way?", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    eprintln!("ask: {}", o.all());
    let qid = o.json()["items"][0]["id"].as_str().or(o.json()["id"].as_str()).unwrap_or("Q-1").to_string();
    // The human answers and, in the same message, asks for new work.
    let words = "Option A. Please start new work, beta.";
    say(&fx, sid, words);
    let o = by(&["intent", "new", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = fx.root.join("ans.json");
    std::fs::write(&f, "{\"answer\": \"A\"}").unwrap();
    let o = by(&["--intent", "first", "answer", &qid, "--file", f.to_str().unwrap()]);
    eprintln!("answer: exit {} {}", o.code, o.all());
    let p = fx.project();
    let logged = events::load_log(&p).unwrap().events.iter().any(|e| e["kind"] == "question.answered");
    let rec = p.require_record(&qid).unwrap();
    let answered = rec.get("answer").is_some();
    eprintln!("event written: {logged}, record answered: {answered}");
    assert_eq!(answered, logged, "the record and the log disagree: record answered {answered}, event {logged}");
    assert_eq!(o.code, 0, "the answer was refused: {}", o.all());
}

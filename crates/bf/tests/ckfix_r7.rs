//! K-11, the fifth review round (r3.1 to r3.4): the words a tie, a move or a creation used lie used in
//! the log they were written in (D-52); a worker's token is found in the intent that holds it; the
//! current intent's file and its event change together.
//!
//! Every test goes through the real hook (`bf human-turn`) and the real commands.

mod common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::{json, Value};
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
fn words_that_moved_a_session_to_another_intent_cannot_approve_a_gate_of_the_intent_they_lie_in() {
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
fn words_that_created_an_intent_cannot_approve_a_gate_of_the_intent_they_lie_in() {
    let fx = Fx::new();
    fx.must(&["gate", "open", "idea", "--intent", "first"]);
    tie_by_file(&fx, A, "first");
    let words = "Yes, approved. Please start new work, gamma.";
    hook(&fx, Some(A), words);
    let o = bfs(&fx, A, &["intent", "new", "gamma", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    approve_is_refused(&fx, words);
}

#[test]
fn words_of_a_switch_with_no_session_id_cannot_approve_a_gate_of_the_intent_they_lie_in() {
    let fx = Fx::new();
    // `beta` is current: a message with no session id lies in its log, and the switch is read there.
    create(&fx, B, "beta");
    fx.must(&["gate", "open", "idea", "--intent", "beta"]);
    let words = "Yes, approved beta. Now go back to first.";
    hook(&fx, None, words);
    let o = fx.bf(&["intent", "use", "first", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf(&["gate", "approve", "idea", "--intent", "beta", "--quote", words]);
    assert_eq!(o.code, 2, "words already used decided a gate: {}", o.all());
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
    let st = events::replay_log_with(&log, &bf::decisions::Words::default());
    assert!(st.turns.iter().find(|t| json!(t.seq) == turn).unwrap().used);
}

// ---- r3.2: a worker's token is found in the intent that holds it -----------------------------------

#[test]
fn a_workers_token_of_an_intent_that_is_not_the_flat_first_one_makes_a_worker_command() {
    let w = TwoIntents::new();
    files::write(
        &w.project("default", "alpha"),
        "sess-def",
        &SessionFile {
            space: Some("default".into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
    // A token the intent `alpha` holds; no intent is the flat first one.
    let tokens = w.project("default", "alpha").tokens_path();
    fs::create_dir_all(tokens.parent().unwrap()).unwrap();
    fs::write(&tokens, json!({"U-1:builder": "tok-alpha"}).to_string()).unwrap();
    let o = w.bf_env(&["unit", "start", "U-1", "--intent", "alpha"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = w.bf_env(
        &[
            "report", "U-1", "--result", "blocked", "--note", "stuck", "--token", "tok-alpha",
            "--json",
        ],
        &[("BF_SESSION", "sess-def")],
    );
    assert_eq!(o.code, 0, "the command is refused: {}", o.all());
    assert!(
        !o.stderr.contains("no intent") && !o.stderr.contains("panicked"),
        "the command is refused as a command of a session with no intent: {}",
        o.all()
    );
    assert_eq!(o.json()["intent"], "alpha", "{}", o.all());
    assert_eq!(o.json()["space"], "default", "{}", o.all());
    // The report is written in the log of alpha, the intent the token belongs to.
    let log = events::load_log(&w.project("default", "alpha")).unwrap();
    assert!(
        log.events.iter().any(|e| e["kind"] == "unit.report"
            && e["unit"] == "U-1"
            && e["result"] == "blocked"),
        "alpha's log holds no blocked report of U-1: {:?}",
        log.events
            .iter()
            .filter(|e| e["kind"] == "unit.report")
            .collect::<Vec<_>>()
    );
}

// ---- r3.3: the file of the current intent and its event change together ---------------------------

#[test]
fn a_current_intent_that_cannot_be_logged_leaves_its_file_as_it_was() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    create(&fx, B, "beta");
    let file = fx.project().state_dir().join("current.json");
    let before = fs::read(&file).unwrap();
    let words = "Yes, go back to first.";
    hook(&fx, None, words);
    // The workspace log can be read but not appended to.
    let log = fx.root.join("factory/log/workspace.jsonl");
    let log = if log.exists() { log } else { fx.project().workspace_log_path() };
    let mode = fs::metadata(&log).unwrap().permissions().mode();
    fs::set_permissions(&log, fs::Permissions::from_mode(0o444)).unwrap();
    let o = fx.bf(&["intent", "use", "first", "--quote", words]);
    fs::set_permissions(&log, fs::Permissions::from_mode(mode)).unwrap();
    assert_ne!(o.code, 0, "{}", o.all());
    assert_eq!(fs::read(&file).unwrap(), before, "{}", o.all());
}

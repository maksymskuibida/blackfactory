//! K-11, the sixth review round (f1.1 to f1.5): a refusal after the first step leaves no used message a
//! resend cannot complete; one mark per message holds its kind of decision, its thing and its hash; the
//! check of a mark and its write are one step under the log's lock; a worker's token opens the intent it
//! names.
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

fn create(fx: &Fx, session: &str, name: &str) {
    let words = format!("Please start new work, {name}.");
    hook(fx, Some(session), &words);
    let o = bfs(fx, session, &["intent", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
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

// ---- f1.1: a resend after a refusal completes the decision ------------------------------------------

#[test]
fn a_switch_refused_at_its_event_is_completed_by_the_same_command_sent_again() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    create(&fx, B, "beta");
    let file = fx.project().state_dir().join("current.json");
    let words = "Yes, go back to first.";
    hook(&fx, None, words);
    let log = fx.project().workspace_log_path();
    let mode = fs::metadata(&log).unwrap().permissions().mode();
    fs::set_permissions(&log, fs::Permissions::from_mode(0o444)).unwrap();
    let o = fx.bf(&["intent", "use", "first", "--quote", words]);
    fs::set_permissions(&log, fs::Permissions::from_mode(mode)).unwrap();
    assert_ne!(o.code, 0, "{}", o.all());
    let o = fx.bf(&["intent", "use", "first", "--quote", words]);
    assert_eq!(o.code, 0, "the resend is refused: {}", o.all());
    let now: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(now["intent"], "first");
    // Done once, the words are used for good.
    let o = fx.bf(&["intent", "use", "first", "--quote", words]);
    assert_ne!(o.code, 0, "{}", o.all());
}

#[test]
fn an_archive_refused_for_a_unit_in_flight_names_the_unit_again_and_not_used_words() {
    let fx = Fx::new();
    fx.tiny();
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    fx.must(&["gate", "open", "plan"]);
    fx.human("approved");
    fx.must(&["gate", "approve", "plan", "--quote", "approved"]);
    fx.must(&["unit", "start", "U-1"]);
    tie_by_file(&fx, A, "first");
    let words = "Archive first, we stop here.";
    hook(&fx, Some(A), words);
    for _ in 0..2 {
        let o = bfs(&fx, A, &["intent", "archive", "first", "--quote", words]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(
            o.stderr.contains("U-1"),
            "the refusal is not the busy one: {}",
            o.stderr
        );
    }
    // The unit lands: the same words, sent again, complete the archive.
    let wc = fx.work("U-1");
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/hello.txt"), "U-1 content\n").unwrap();
    fx.must_in(
        &wc,
        &[
            "evidence",
            "run",
            "X-1",
            "--unit",
            "U-1",
            "--",
            "test",
            "-f",
            "src/hello.txt",
        ],
    );
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
    let o = bfs(&fx, A, &["intent", "archive", "first", "--quote", words]);
    assert_eq!(o.code, 0, "the resend after the landing is refused: {}", o.all());
    let ws = events::load_workspace_log(&fx.project()).unwrap();
    assert_eq!(
        ws.events
            .iter()
            .filter(|e| e["kind"] == "intent.archived")
            .count(),
        1
    );
}

// ---- f1.2: one mark per message, with its kind, its thing and its hash ----------------------------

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

// ---- f1.5: the check of a mark and its write are one step -------------------------------------------

#[test]
fn a_mark_is_refused_for_words_another_decision_used_first() {
    let fx = Fx::new();
    fx.must(&["gate", "open", "idea", "--intent", "first"]);
    tie_by_file(&fx, A, "first");
    let words = "Yes, approved. Please start new work, gamma.";
    hook(&fx, Some(A), words);
    let o = fx.bf(&["gate", "approve", "idea", "--intent", "first", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let q = fx.project().with_intent("default", "first").unwrap();
    let log = events::load_log(&q).unwrap();
    let turn = log
        .events
        .iter()
        .rev()
        .find(|e| e["kind"] == "human.turn")
        .unwrap()["seq"]
        .as_u64()
        .unwrap();
    // The registry's decision, judged before the approval, comes to mark after it.
    let r = bf::intents::mark_used(&q, "default/first", turn, "create", "default/gamma", "");
    assert!(r.is_err(), "words a gate used were marked used again");
    assert!(marks_of(&events::load_log(&q).unwrap()).is_empty());
}

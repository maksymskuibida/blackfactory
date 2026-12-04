//! K-11 follow-ups (FU-112): a decision holds its locks for the shortest step that needs them (D-50, C-4):
//! it lets the workspace lock and the session's log lock go right after its last event, so a hook message
//! sent while the command prints is recorded within the hook's wait cap.

mod common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;
use std::fs;
use std::io::Write;

const A: &str = "sess-a";
const B: &str = "sess-b";

fn payload(fx: &Fx, session: &str, text: &str) -> String {
    let tr = fx.transcript_root().join("transcript.jsonl");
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
    json!({
        "session_id": session,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    })
    .to_string()
}

fn hook(fx: &Fx, session: &str, text: &str, wait_ms: &str) -> Out {
    let body = payload(fx, session, text);
    fx.bf_env(
        &fx.root,
        &["human-turn"],
        &body,
        &[("BF_TEST_UNTIED", "1"), ("BF_LOCK_WAIT_MS", wait_ms)],
    )
}

fn bfs(fx: &Fx, session: &str, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", session)])
}

fn turns(fx: &Fx) -> usize {
    let q = fx.project().with_intent("docs", "manual").unwrap();
    let count = |l: events::Log| l.events.iter().filter(|e| e["kind"] == "human.turn").count();
    count(events::load_log(&q).unwrap()) + count(events::load_workspace_log(&q).unwrap())
}

#[test]
fn a_hook_message_sent_while_a_decision_prints_is_recorded_within_the_hook_wait_cap() {
    let fx = Fx::new();
    let words = "Make a new space called docs.";
    let o = hook(&fx, B, words, "2000");
    assert_eq!(o.code, 0, "{}", o.all());
    let o = bfs(&fx, B, &["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Start the work manual in space docs.";
    let o = hook(&fx, B, words, "2000");
    assert_eq!(o.code, 0, "{}", o.all());
    let o = bfs(
        &fx,
        B,
        &[
            "--space", "docs", "intent", "new", "manual", "--quote", words,
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    files::write(
        &fx.project(),
        A,
        &SessionFile {
            space: Some("docs".into()),
            intent: Some("manual".into()),
            ..Default::default()
        },
    )
    .unwrap();
    fx.project().write_guard().unwrap();

    let words = "Archive the intent manual.";
    let o = hook(&fx, A, words, "2000");
    assert_eq!(o.code, 0, "{}", o.all());
    let p = fx.project();
    let ctx = bf::session::Ctx {
        space: "docs".into(),
        intent: Some("manual".into()),
        session_id: Some(A.into()),
        source: bf::session::SessionSource::Variable,
        conductor: false,
        named: bf::session::Named::Session,
        no_space: false,
    };
    // The decision archives the intent and releases its locks right after its last event; the Said stays
    // alive here as it does while the command prints.
    let mut cleared = false;
    let said = bf::intents::archive(&p, &ctx, "docs", "manual", words, &mut cleared)
        .expect("the decision");
    // A hook message sent while the command prints is recorded within a short wait cap.
    let before = turns(&fx);
    let o = hook(&fx, A, "And what about the budget?", "300");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        turns(&fx),
        before + 1,
        "the message sent while the command prints was not recorded within the wait cap"
    );
    drop(said);
}

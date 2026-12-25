//! A message the hook delivers while a decision prints its answer is recorded.

use crate::common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;
use std::fs;

// ---- the decisions' events and locks ------------------------------------------------------------------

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

fn ctx_of(space: &str, intent: Option<&str>, session: &str) -> bf::session::Ctx {
    bf::session::Ctx {
        space: space.into(),
        intent: intent.map(str::to_string),
        session_id: Some(session.into()),
        source: bf::session::SessionSource::Variable,
        conductor: false,
        named: bf::session::Named::Session,
        no_space: false,
    }
}

#[test]
fn fu_112_a_hook_message_sent_while_a_decision_command_prints_is_recorded() {
    let fx = Fx::new();
    tie(&fx, A, "default", "first");
    hook(&fx, A, "Hello.");
    let w = "Please start new work, delta.";
    hook(&fx, A, w);
    let o = bfs(&fx, A, &["intent", "new", "delta", "--quote", w]);
    assert_eq!(o.code, 0, "{}", o.all());
    tie(&fx, A, "default", "first");
    let words = "Yes, go to delta now.";
    hook(&fx, A, words);
    let p = fx.project();
    let ctx = ctx_of("default", Some("first"), A);
    let said = bf::intents::judge_move(
        &p,
        &ctx,
        &bf::decisions::Named::id("delta"),
        "default",
        words,
    )
    .expect("the decision");
    // The move is the decision's last event.
    bf::intents::move_session(&p, &ctx, "default", Some("delta"), &said).unwrap();
    // The command is printing now: its words are still in hand, its locks are not held. A hook message
    // sent meanwhile is recorded within the hook's wait.
    let late = "A late message while it prints.";
    let o = hook(&fx, A, late);
    assert_eq!(o.code, 0, "{}", o.all());
    let logs = [
        events::load_log(&p.clone().with_intent("default", "delta").unwrap()).unwrap(),
        events::load_log(&p.clone().with_intent("default", "first").unwrap()).unwrap(),
        events::load_workspace_log(&p).unwrap(),
    ];
    let seen = logs.iter().any(|l| {
        l.events.iter().any(|e| {
            e["kind"] == "human.turn" && e["text"].as_str().is_some_and(|t| t.contains(late))
        })
    });
    assert!(seen, "the late message was not recorded: {}", o.all());
    drop(said);
}


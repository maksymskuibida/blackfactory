//! R-112 acceptance 11, C-54: `bf hook` opens the intent its payload's session is tied to, as
//! `bf human-turn` does, so every event does its work on a workspace with no flat first intent, acts on the
//! session's intent beside a flat first intent, and acts on no intent when the tied one cannot be opened
//! (F-810, F-812).

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const SESSION: &str = "s1";
/// A session tied to the flat first intent, where a test has one.
const OF_FIRST: &str = "s2";

/// Two intents and no flat first one; `s1` is tied to `alpha`, whose human-absent flag is on.
fn workspace() -> TwoIntents {
    let w = TwoIntents::new();
    tie(&w, SESSION, Some("alpha"));
    let o = w.bf_env_stdin(
        &["human-turn"],
        &json!({"session_id": SESSION, "cwd": w.root.to_string_lossy(),
            "hook_event_name": "UserPromptSubmit", "prompt": "/factory:human-absent"})
        .to_string(),
        &[("BF_TEST_UNTIED", "1")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(bf::absent::is_on(
        &bf::state::fold::replay(&w.project("default", "alpha")).unwrap()
    ));
    w
}

fn state_dir(w: &TwoIntents) -> PathBuf {
    w.project("default", "alpha").state_dir()
}

/// The session's file, tying it to `intent` of the default space, or to nothing.
fn tie(w: &TwoIntents, session: &str, intent: Option<&str>) {
    let dir = state_dir(w).join("sessions");
    fs::create_dir_all(&dir).unwrap();
    let f = json!({"space": intent.map(|_| "default"), "intent": intent});
    fs::write(dir.join(format!("{session}.json")), f.to_string()).unwrap();
}

fn hook(w: &TwoIntents, event: &str, mut payload: Value) -> Out {
    payload["cwd"] = json!(w.root.to_string_lossy());
    let o = w.bf_env_stdin(
        &["hook", event],
        &payload.to_string(),
        &[("BF_TEST_NO_CURRENT", "1")],
    );
    assert_eq!(o.code, 0, "a hook always exits 0: {}", o.all());
    o
}

fn journal(w: &TwoIntents, intent: &str) -> PathBuf {
    state_dir(w)
        .join("intents/default")
        .join(intent)
        .join("waits.journal")
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_default()
}

#[test]
fn each_event_does_its_work_on_a_workspace_with_no_flat_first_intent() {
    let w = workspace();
    let o = hook(&w, "start", json!({"session_id": SESSION}));
    let ctx = o.json()["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(ctx.contains("human-absent flag is on"), "{}", o.all());

    let o = hook(
        &w,
        "permission",
        json!({"session_id": SESSION, "tool_name": "Bash"}),
    );
    let v = o.json();
    let d = &v["hookSpecificOutput"]["decision"];
    assert_eq!(d["behavior"], "deny", "{}", o.all());
    assert_eq!(
        d["message"].as_str().unwrap(),
        bf::strings::t("hooks.permission.denied", &[])
    );

    let o = hook(
        &w,
        "elicitation",
        json!({"session_id": SESSION, "mcp_server_name": "x"}),
    );
    assert_eq!(
        o.json()["hookSpecificOutput"]["action"],
        "decline",
        "{}",
        o.all()
    );

    let before = read(&journal(&w, "alpha")).lines().count();
    hook(
        &w,
        "idle",
        json!({"session_id": SESSION, "message": "waiting for you"}),
    );
    let written = read(&journal(&w, "alpha"));
    assert_eq!(written.lines().count(), before + 1, "{written}");
    assert!(written.contains("waiting for you"), "{written}");
    assert!(
        !journal(&w, "beta").exists(),
        "a line was written for the other intent: {}",
        read(&journal(&w, "beta"))
    );
}

#[test]
fn with_no_session_id_the_workspaces_current_intent_is_opened() {
    let w = workspace();
    // The current intent is read against the workspace log, which the fixture's folders alone do not fill.
    bf::context::record::append_to(
        &w.project("default", "alpha"),
        &bf::events::Scope::Workspace,
        bf::events::Event::new(
            "intent.created",
            json!({"space": "default", "intent": "alpha"}),
        ),
    )
    .unwrap();
    fs::write(
        state_dir(&w).join("current.json"),
        json!({"space": "default", "intent": "alpha"}).to_string(),
    )
    .unwrap();
    let o = hook(&w, "permission", json!({"tool_name": "Bash"}));
    assert_eq!(
        o.json()["hookSpecificOutput"]["decision"]["behavior"],
        "deny",
        "{}",
        o.all()
    );
    hook(&w, "idle", json!({"message": "no session"}));
    assert!(read(&journal(&w, "alpha")).contains("no session"));
}

#[test]
fn a_session_tied_to_nothing_gets_no_answer_without_a_flat_first_intent() {
    let w = workspace();
    let _ = fs::remove_file(state_dir(&w).join("current.json"));
    tie(&w, SESSION, None);
    let written = read(&journal(&w, "alpha"));
    for payload in [
        json!({"session_id": SESSION, "tool_name": "Bash"}),
        // A session with no file at all, and no current intent: the same.
        json!({"session_id": "nofile", "tool_name": "Bash"}),
        json!({"tool_name": "Bash"}),
    ] {
        let o = hook(&w, "permission", payload);
        assert_eq!(o.stdout.trim(), "", "{}", o.all());
    }
    hook(&w, "idle", json!({"session_id": SESSION, "message": "x"}));
    assert_eq!(read(&journal(&w, "alpha")), written);
}

#[test]
fn a_tied_intent_that_cannot_be_opened_gets_no_answer_and_no_line_in_another() {
    let w = workspace();
    let _ = fs::remove_file(journal(&w, "alpha"));
    fs::remove_dir_all(w.root.join("factory/spaces/default/intents/alpha")).unwrap();
    let o = hook(
        &w,
        "permission",
        json!({"session_id": SESSION, "tool_name": "Bash"}),
    );
    assert_eq!(o.stdout.trim(), "", "{}", o.all());
    hook(
        &w,
        "idle",
        json!({"session_id": SESSION, "message": "lost"}),
    );
    for intent in ["alpha", "beta"] {
        assert!(!journal(&w, intent).exists(), "{intent}");
    }
    assert!(!state_dir(&w).join("waits.journal").exists());
}

/// A workspace whose first intent lies flat, with the intent `beta` beside it that the session is tied to.
fn beside_a_flat_first() -> Fx {
    let fx = Fx::light_intent();
    let words = "Start the beta work.";
    let o = fx.human(words);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_env(
        &fx.root,
        &["intent", "new", "beta", "--quote", words],
        "",
        &[],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let dir = fx.project().state_dir().join("sessions");
    fs::create_dir_all(&dir).unwrap();
    // Both intents have the human-absent flag on, set by the session that works on them.
    for (session, intent) in [(SESSION, "beta"), (OF_FIRST, "first")] {
        fs::write(
            dir.join(format!("{session}.json")),
            json!({"space": "default", "intent": intent}).to_string(),
        )
        .unwrap();
        let o = fx.bf_env(
            &fx.root,
            &["human-turn"],
            &json!({"session_id": session, "cwd": fx.root.to_string_lossy(),
                "hook_event_name": "UserPromptSubmit", "prompt": "/factory:human-absent"})
            .to_string(),
            &[("BF_TEST_UNTIED", "1")],
        );
        assert_eq!(o.code, 0, "{}", o.all());
    }
    for f in [flat_journal(&fx), beta_journal(&fx)] {
        let _ = fs::remove_file(f);
    }
    fx
}

fn flat_journal(fx: &Fx) -> PathBuf {
    fx.project().state_dir().join("waits.journal")
}

fn beta_journal(fx: &Fx) -> PathBuf {
    fx.project()
        .state_dir()
        .join("intents/default/beta/waits.journal")
}

fn flat_hook(fx: &Fx, event: &str, mut payload: Value) -> Out {
    payload["cwd"] = json!(fx.root.to_string_lossy());
    let o = fx.bf_env(
        &fx.root,
        &["hook", event],
        &payload.to_string(),
        &[("BF_TEST_NO_CURRENT", "1")],
    );
    assert_eq!(o.code, 0, "a hook always exits 0: {}", o.all());
    o
}

/// The answer to a permission prompt of the session, and whether the hook opened `first` for it: a hook that asks
/// for the state of an intent whose cached state is gone writes that file again.
fn answer_and_opened_first(fx: &Fx, session: &str) -> (Out, bool) {
    let cached = bf::statecache::cache_dir(&fx.project()).join("state.json");
    let _ = fs::remove_file(&cached);
    let o = flat_hook(
        fx,
        "permission",
        json!({"session_id": session, "tool_name": "Bash"}),
    );
    (o, cached.exists())
}

#[test]
fn beside_a_flat_first_intent_idle_writes_the_journal_of_the_sessions_intent() {
    let fx = beside_a_flat_first();
    flat_hook(
        &fx,
        "idle",
        json!({"session_id": SESSION, "message": "waiting for you"}),
    );
    assert!(read(&beta_journal(&fx)).contains("waiting for you"));
    assert!(
        !flat_journal(&fx).exists(),
        "a line was written for first: {}",
        read(&flat_journal(&fx))
    );
}

#[test]
fn a_tied_intent_that_cannot_be_opened_gets_no_answer_and_no_line_for_first() {
    let fx = beside_a_flat_first();
    // The check below sees a line: the event of a session that works on `first` leaves one.
    flat_hook(
        &fx,
        "idle",
        json!({"session_id": OF_FIRST, "message": "seen"}),
    );
    assert!(flat_journal(&fx).exists());
    fs::remove_file(flat_journal(&fx)).unwrap();

    let (o, opened) = answer_and_opened_first(&fx, OF_FIRST);
    assert_ne!(o.stdout.trim(), "", "{}", o.all());
    assert!(opened, "the sign that `first` was opened is gone");

    fs::remove_dir_all(fx.root.join("factory/spaces/default/intents/beta")).unwrap();
    let (o, opened) = answer_and_opened_first(&fx, SESSION);
    assert!(!opened, "first was opened");
    // The flag of `first` is on, so an answer here would come from it.
    assert_eq!(o.stdout.trim(), "", "{}", o.all());
    flat_hook(
        &fx,
        "idle",
        json!({"session_id": SESSION, "message": "lost"}),
    );
    assert!(!flat_journal(&fx).exists(), "{}", read(&flat_journal(&fx)));
    assert!(!beta_journal(&fx).exists());
}

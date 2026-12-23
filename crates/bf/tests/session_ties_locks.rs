//! How sessions are tied, proved against the program: the engine ties no session, the hook records a message of
//! a session tied to no intent in the workspace log under the notice, the tie is made only by the human's quoted
//! command, a creation makes its intent current unless it says not to, and a message with no session id decides
//! only by the name.

use crate::common;
use bf::session::files::{self};
use common::*;
use serde_json::json;
use std::fs;
use std::path::Path;

fn payload(root: &Path, session: Option<&str>, text: &str) -> String {
    let mut v = json!({
        "cwd": root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    });
    if let Some(s) = session {
        v["session_id"] = json!(s);
    }
    v.to_string()
}

/// Create an intent on the words of a message the hook recorded with no session id.
fn make(w: &TwoIntents, name: &str, extra: &[&str]) {
    let words = format!("create the intent {name}");
    w.bf_stdin(&["human-turn"], &payload(&w.root, None, &words));
    let mut args = vec!["intent", "new", name, "--quote", &words];
    args.extend_from_slice(extra);
    let o = w.bf_env(&args, &[]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The move that meets the held `sessions.lock`, refused after the wait limit and let through once the
/// lock is let go; `timed` also checks that the refusal came only after the wait limit.
fn the_move_meets_the_held_sessions_lock(timed: bool) {
    let w = TwoIntents::new();
    let pa = w.project("default", "alpha");
    // The session has the notice and then the human's answer, so its move on those words is allowed.
    make(&w, "gamma", &["--do-not-make-current"]);
    let untied = [("BF_TEST_UNTIED", "1")];
    for text in ["hello there", "please work on gamma"] {
        let o = w.bf_env_stdin(&["human-turn"], &payload(&w.root, Some("waiting-one"), text), &untied);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let held = bf::lock::state_leaf(&pa, "sessions.lock", "tie or move a session").unwrap();
    let l = bf::lock::held(&pa)
        .into_iter()
        .find(|l| l.path.ends_with("sessions.lock"))
        .expect("listed by lock::held");
    assert!(l.held);
    assert_eq!(l.holder.as_ref().unwrap().intent, "alpha");
    assert!(l.engine_command);
    // The move meets the held lock and is refused after the wait limit, with no endless wait.
    let args = ["intent", "use", "gamma", "--quote", "please work on gamma"];
    let env = [("BF_SESSION", "waiting-one"), ("BF_LOCK_WAIT_MS", "300")];
    let t = std::time::Instant::now();
    let o = w.bf_env(&args, &env);
    let took = t.elapsed();
    assert_eq!(o.code, 2, "{}", o.all());
    if timed {
        assert!(took >= std::time::Duration::from_millis(250), "refused before the wait limit");
    }
    assert!(o.all().contains("tie or move a session"), "{}", o.all());
    assert!(o.all().contains("did not finish in time"), "{}", o.all());
    assert!(
        files::read(&pa, "waiting-one").unwrap().is_none_or(|f| f.intent.is_none()),
        "the session was moved though the lock was held"
    );
    // The lock was the cause: the same command goes through once it is let go.
    drop(held);
    assert!(!bf::lock::held(&pa)
        .iter()
        .any(|l| l.path.ends_with("sessions.lock") && l.held));
    let o = w.bf_env(&args, &env);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = files::read(&pa, "waiting-one").unwrap().unwrap();
    assert_eq!(f.intent.as_deref(), Some("gamma"));
}

#[test]
fn timing_the_sessions_lock_refuses_only_after_its_wait_limit() {
    the_move_meets_the_held_sessions_lock(true);
}

#[test]
fn the_session_files_open_no_lock_file_of_their_own() {
    // Every file lock goes through lock.rs, so it has its place in the order, its wait limit and its
    // holder (D-50, TH-11).
    let t = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/session/files.rs")).unwrap();
    assert!(!t.contains("OpenOptions"), "a lock file opened outside lock.rs");
    assert!(t.contains("state_leaf"));
}

#[test]
fn the_session_module_comments_say_what_the_module_does_now() {
    let t = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/session.rs")).unwrap();
    assert!(!t.contains("a later unit"), "stale comment");
    assert!(!t.contains("Until the session's own"), "stale comment");
}


//! K-11, the seventh review round (f2.1 to f2.3): the mark of a listed content holds the content's hash,
//! so a resend whose content changed is refused; two resends of one decision never both complete; a
//! switch's mark holds the full target and its kind.
//!
//! Every test goes through the real hook (`bf human-turn`) and the real commands.

mod common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;

const A: &str = "sess-a";
const B: &str = "sess-b";

fn hook(fx: &Fx, session: &str, text: &str) {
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

fn new_space(fx: &Fx, name: &str) {
    let words = format!("Make a new space called {name}.");
    hook(fx, B, &words);
    let o = bfs(fx, B, &["space", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn new_intent(fx: &Fx, space: &str, name: &str) {
    let words = format!("Start the work {name} in space {space}.");
    hook(fx, B, &words);
    let o = bfs(
        fx,
        B,
        &["--space", space, "intent", "new", name, "--quote", &words],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn edit(path: &std::path::Path, from: &str, to: &str) {
    let t = fs::read_to_string(path).unwrap();
    assert!(t.contains(from), "{t}");
    fs::write(path, t.replacen(from, to, 1)).unwrap();
}

fn kinds(log: &events::Log, kind: &str) -> usize {
    log.events.iter().filter(|e| e["kind"] == kind).count()
}

fn read_only(path: &std::path::Path, on: bool) {
    let mode = if on { 0o444 } else { 0o644 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// A project with a space `docs` and an intent `manual` in it, the session tied to it, and the space's
/// file changed and listed by a diff.
fn docs_with_listed_change(fx: &Fx) -> std::path::PathBuf {
    new_space(fx, "docs");
    new_intent(fx, "docs", "manual");
    tie(fx, A, "docs", "manual");
    let file = fx.root.join("factory/spaces/docs/policy.toml");
    edit(&file, "builder = \"standard\"", "builder = \"strong\"");
    let d = bfs(fx, A, &["policy", "diff", "--space", "docs", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    file
}

// ---- f2.1: the mark holds the hash of the listed content --------------------------------------------

#[test]
fn an_acceptance_refused_at_its_event_is_not_completed_for_a_file_that_changed() {
    let fx = Fx::new();
    let file = docs_with_listed_change(&fx);
    let words = "Yes, accept the policy of space docs.";
    hook(&fx, A, words);
    let args = ["policy", "accept", "--space", "docs", "--quote", words];
    let ws = fx.project().workspace_log_path();
    read_only(&ws, true);
    let o = bfs(&fx, A, &args);
    read_only(&ws, false);
    assert_ne!(o.code, 0, "{}", o.all());
    // The file changes, is listed again, and the same command is sent again.
    edit(&file, "verifier = \"standard\"", "verifier = \"cheap\"");
    let d = bfs(&fx, A, &["policy", "diff", "--space", "docs", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    let o = bfs(&fx, A, &args);
    assert_eq!(o.code, 2, "new content accepted on old words: {}", o.all());
    let wl = events::load_workspace_log(&fx.project()).unwrap();
    assert_eq!(kinds(&wl, "policy.accepted"), 0);
}

#[test]
fn an_acceptance_refused_at_its_event_is_completed_for_the_same_file() {
    let fx = Fx::new();
    docs_with_listed_change(&fx);
    let words = "Yes, accept the policy of space docs.";
    hook(&fx, A, words);
    let args = ["policy", "accept", "--space", "docs", "--quote", words];
    let ws = fx.project().workspace_log_path();
    read_only(&ws, true);
    let o = bfs(&fx, A, &args);
    read_only(&ws, false);
    assert_ne!(o.code, 0, "{}", o.all());
    let o = bfs(&fx, A, &args);
    assert_eq!(o.code, 0, "{}", o.all());
    let wl = events::load_workspace_log(&fx.project()).unwrap();
    assert_eq!(kinds(&wl, "policy.accepted"), 1);
}

// ---- f2.2: two resends of one decision never both complete ------------------------------------------

#[test]
fn resends_running_at_once_complete_the_decision_once() {
    let fx = Fx::new();
    docs_with_listed_change(&fx);
    let words = "Yes, accept the policy of space docs.";
    hook(&fx, A, words);
    let args = ["policy", "accept", "--space", "docs", "--quote", words];
    let ws = fx.project().workspace_log_path();
    read_only(&ws, true);
    let o = bfs(&fx, A, &args);
    read_only(&ws, false);
    assert_ne!(o.code, 0, "{}", o.all());
    let outs: Vec<Out> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..6)
            .map(|_| s.spawn(|| bfs(&fx, A, &args)))
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let done = outs.iter().filter(|o| o.code == 0).count();
    let wl = events::load_workspace_log(&fx.project()).unwrap();
    assert_eq!(kinds(&wl, "policy.accepted"), 1, "{}", outs[0].all());
    assert_eq!(done, 1, "{:?}", outs.iter().map(|o| o.code).collect::<Vec<_>>());
}

// ---- f2.3: a switch's mark holds the full target and its kind ---------------------------------------

#[test]
fn a_switch_refused_after_its_mark_is_not_completed_by_a_move_to_another_target_of_the_name() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "default", "delta");
    new_intent(&fx, "docs", "delta");
    tie(&fx, A, "default", "first");
    let words = "Yes, go to delta now.";
    hook(&fx, A, words);
    let log = fx
        .project()
        .with_intent("default", "delta")
        .unwrap()
        .log_path();
    read_only(&log, true);
    let o = bfs(&fx, A, &["intent", "use", "delta", "--quote", words]);
    read_only(&log, false);
    assert_ne!(o.code, 0, "{}", o.all());
    let o = bfs(
        &fx,
        A,
        &["intent", "use", "delta", "--space", "docs", "--quote", words],
    );
    assert_eq!(o.code, 2, "a different move took the same words: {}", o.all());
    let d = events::load_log(&fx.project().with_intent("docs", "delta").unwrap()).unwrap();
    let moved = d
        .events
        .iter()
        .filter(|e| e["kind"] == "session.switched" && e["session"] == A)
        .count();
    assert_eq!(moved, 0);
}

#[test]
fn a_switch_refused_after_its_mark_is_completed_by_the_same_move() {
    let fx = Fx::new();
    new_intent(&fx, "default", "delta");
    tie(&fx, A, "default", "first");
    let words = "Yes, go to delta now.";
    hook(&fx, A, words);
    let log = fx
        .project()
        .with_intent("default", "delta")
        .unwrap()
        .log_path();
    read_only(&log, true);
    let o = bfs(&fx, A, &["intent", "use", "delta", "--quote", words]);
    read_only(&log, false);
    assert_ne!(o.code, 0, "{}", o.all());
    let o = bfs(&fx, A, &["intent", "use", "delta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_decision_holds_its_locks_until_its_event_so_a_second_one_waits() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    tie(&fx, A, "docs", "manual");
    let words = "Yes, accept the policy of space docs.";
    hook(&fx, A, words);
    std::env::set_var("BF_LOCK_WAIT_MS", "400");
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
    let go = |p: &bf::store::Project, ctx: &bf::session::Ctx| {
        bf::intents::decide_on(
            p,
            ctx,
            bf::decisions::Kind::Policy,
            words,
            "docs",
            None,
            true,
            false,
            Some("abc"),
        )
    };
    // The first decision's words are judged and marked; its event is not yet written.
    let first = go(&p, &ctx).expect("the first decision");
    // Another command sending the same words again waits for the first one's step and is refused.
    let second = std::thread::scope(|s| s.spawn(|| go(&p, &ctx).is_err()).join().unwrap());
    assert!(
        second,
        "a second decision took the words before the first one's event"
    );
    drop(first);
}

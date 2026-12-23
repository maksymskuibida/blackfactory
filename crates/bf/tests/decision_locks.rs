//! A decision holds its locks until its event is written, so a second one waits; one whose event could not be
//! written is completed by the same command, once, and by no other; and words another decision used are refused.

use crate::common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::os::unix::fs::MetadataExt;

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

#[test]
fn a_decision_holds_its_locks_until_its_event_so_a_second_one_waits() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    tie(&fx, A, "docs", "manual");
    let words = "Yes, accept the policy of space docs.";
    hook(&fx, A, words);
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
    let _cap = bf::lock::cap_wait(400);
    let second = std::thread::scope(|s| s.spawn(|| go(&p, &ctx).is_err()).join().unwrap());
    assert!(
        second,
        "a second decision took the words before the first one's event"
    );
    drop(first);
}

/// Hold the lock of the log of an intent as another process would, so that a command can read the log and not
/// write to it, while `f` runs.
fn with_the_log_held<T>(fx: &Fx, space: &str, intent: &str, f: impl FnOnce() -> T) -> T {
    let path = fx
        .project()
        .with_intent(space, intent)
        .unwrap()
        .engine_lock_file("log.lock");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let held = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .unwrap();
    held.lock().unwrap();
    let out = f();
    held.unlock().unwrap();
    out
}

/// The command of the session with a short wait for its locks.
fn soon(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(
        &fx.root,
        args,
        "",
        &[("BF_SESSION", A), ("BF_LOCK_WAIT_MS", "200")],
    )
}

fn kinds(fx: &Fx, space: &str, intent: &str, kind: &str) -> Vec<Value> {
    let p = fx.project().with_intent(space, intent).unwrap();
    let mut l = events::load_log(&p).unwrap().events;
    l.retain(|e| e["kind"] == kind);
    l
}

const GO: &str = "Yes, go to delta now.";

/// A session on `first` whose move to `default/delta` was refused at its event, after its mark was written.
fn refused_after_its_mark() -> Fx {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "default", "delta");
    new_intent(&fx, "docs", "delta");
    tie(&fx, A, "default", "first");
    hook(&fx, A, GO);
    let o = with_the_log_held(&fx, "default", "delta", || {
        soon(&fx, &["intent", "use", "delta", "--quote", GO])
    });
    assert_ne!(o.code, 0, "{}", o.all());
    let marks = kinds(&fx, "default", "first", "message.used");
    assert_eq!(marks.len(), 1, "the mark was written first: {marks:?}");
    let f = files::read(&fx.project(), A).unwrap().unwrap();
    assert_eq!(f.intent.as_deref(), Some("first"), "the session did not move");
    fx
}

#[test]
fn a_switch_refused_after_its_mark_is_completed_by_the_same_move() {
    let fx = refused_after_its_mark();
    let o = bfs(&fx, A, &["intent", "use", "delta", "--quote", GO]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = files::read(&fx.project(), A).unwrap().unwrap();
    assert_eq!(f.intent.as_deref(), Some("delta"));
    assert_eq!(kinds(&fx, "default", "first", "message.used").len(), 1);
}

#[test]
fn a_switch_refused_after_its_mark_is_not_completed_by_a_move_to_another_target_of_the_name() {
    let fx = refused_after_its_mark();
    let o = bfs(
        &fx,
        A,
        &["intent", "use", "delta", "--space", "docs", "--quote", GO],
    );
    assert_eq!(o.code, 2, "a different move took the same words: {}", o.all());
    let mut moved = kinds(&fx, "docs", "delta", "session.switched");
    moved.retain(|e| e["session"] == A);
    assert!(moved.is_empty(), "{moved:?}");
}

#[test]
fn resends_running_at_once_complete_the_decision_once() {
    let fx = refused_after_its_mark();
    let outs: Vec<Out> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..6)
            .map(|_| s.spawn(|| bfs(&fx, A, &["intent", "use", "delta", "--quote", GO])))
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let codes: Vec<i32> = outs.iter().map(|o| o.code).collect();
    assert_eq!(codes.iter().filter(|c| **c == 0).count(), 1, "{codes:?}");
    let mut moved = kinds(&fx, "default", "delta", "session.switched");
    moved.retain(|e| e["session"] == A);
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert_eq!(kinds(&fx, "default", "first", "message.used").len(), 1);
}

#[test]
fn a_mark_is_refused_for_words_another_decision_used_first() {
    let fx = Fx::new();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(
        p.records_dir().join("design.md"),
        "# Design\n\n## Requirements\n\n- N-1 | promise | The page loads in a second.\n",
    )
    .unwrap();
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/x"]);
    tie(&fx, A, "default", "first");
    let words = "Yes, the plan is approved. Please start new work, gamma.";
    hook(&fx, A, words);
    let o = fx.bf(&["gate", "approve", "plan", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let turn = kinds(&fx, "default", "first", "human.turn").pop().unwrap()["seq"]
        .as_u64()
        .unwrap();
    // The registry's decision, judged before the approval, comes to mark after it.
    let r = bf::intents::mark_used(&p, "default/first", turn, "create", "default/gamma", "");
    assert!(r.is_err(), "words a gate used were marked used again");
    assert!(kinds(&fx, "default", "first", "message.used").is_empty());
}

/// A call with no session id that makes `first` the current intent again, where only the write of its event
/// fails: a folder stands in the place of the workspace log, which stops root too, while the mark goes to the
/// log of `beta`, where the message lies.
#[test]
fn a_current_intent_that_cannot_be_logged_gives_its_file_back_and_the_same_command_completes_it_once() {
    let fx = Fx::new();
    new_intent(&fx, "default", "beta");
    let p = fx.project();
    let file = p.state_dir().join("current.json");
    let before = fs::read(&file).unwrap();
    let words = "Yes, go back to first.";
    let payload = json!({"cwd": fx.root.to_string_lossy(), "hook_event_name": "UserPromptSubmit",
        "transcript_path": fx.transcript_root().join("transcript.jsonl"), "prompt": words});
    let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &[("BF_TEST_UNTIED", "1")]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = p.workspace_log_path();
    let aside = log.with_extension("aside");
    let ctx = bf::session::Ctx {
        space: "default".into(),
        intent: Some("beta".into()),
        session_id: None,
        source: bf::session::SessionSource::None,
        conductor: false,
        named: bf::session::Named::Workspace,
        no_space: false,
    };
    let to = bf::decisions::Named::id("first");
    let said = bf::intents::judge_move(&p, &ctx, &to, "default", words).unwrap();
    let source = bf::session::current::Source::Words(&said, "first");
    let made = fs::metadata(&file).unwrap().ino();
    // A second name keeps the old file, so that its number is not given to a new one.
    fs::hard_link(&file, p.state_dir().join("current.kept")).unwrap();
    fs::rename(&log, &aside).unwrap();
    fs::create_dir(&log).unwrap();
    let r = bf::session::current::set(&p, Some(("default", "first")), source);
    drop(said);
    fs::remove_dir(&log).unwrap();
    fs::rename(&aside, &log).unwrap();
    assert!(r.is_err());
    assert_eq!(fs::read(&file).unwrap(), before, "the file is as it was");
    // It is a new file: the change was written first and then taken back.
    assert_ne!(fs::metadata(&file).unwrap().ino(), made, "the file was never touched");
    let marks = kinds(&fx, "default", "beta", "message.used");
    assert_eq!(marks.len(), 1, "the mark was written: {marks:?}");
    let args = ["intent", "use", "first", "--quote", words];
    let o = fx.bf(&args);
    assert_eq!(o.code, 0, "the resend is refused: {}", o.all());
    let now: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(now["intent"], "first");
    // Done once, the words are used for good.
    let o = fx.bf(&args);
    assert_ne!(o.code, 0, "{}", o.all());
}

//! A session tied to nothing, a call with no session id and the current intent: what each may decide, and
//! the locks of the session files.

use crate::common;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::{json, Value};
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

/// The hook as the engine leaves a session: the fixture's stand-in tie of a speaker is switched off.
fn hook(fx: &Fx, session: &str, text: &str) -> Out {
    fx.bf_env(
        &fx.root,
        &["human-turn"],
        &payload(&fx.root, Some(session), text),
        &[("BF_TEST_UNTIED", "1")],
    )
}

fn turns_in(log: &Path) -> Vec<Value> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["kind"] == "human.turn")
        .collect()
}

fn turn_of<'a>(turns: &'a [Value], text: &str) -> &'a Value {
    turns
        .iter()
        .find(|t| t["text"] == text)
        .unwrap_or_else(|| panic!("no recorded message {text:?} in {turns:?}"))
}

// ---- the hook with a session tied to nothing ----

#[test]
fn the_hook_records_a_session_tied_to_nothing_in_the_workspace_log_under_the_notice() {
    let fx = Fx::new();
    let ws = bf::store::layout::workspace_log(&fx.root);
    let first_log = fx.root.join("factory/log/events.jsonl");
    let before = turns_in(&first_log).len();
    let o = hook(&fx, "sess-new", "which intent are we in");
    assert_eq!(o.code, 0, "{}", o.all());
    // The hook asks the agent to ask the human, and ties nothing.
    let out: Value = serde_json::from_str(o.stdout.trim()).unwrap_or_else(|e| panic!("{e}: {}", o.all()));
    assert!(
        out["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .is_some_and(|c| !c.is_empty()),
        "{}",
        o.all()
    );
    let f = files::read(&fx.project(), "sess-new").unwrap();
    assert!(f.is_none_or(|f| f.space.is_none() && f.intent.is_none()));
    // The message lies in the workspace log with the notice, no intent, no space and no mark, and not in
    // the first intent's log.
    assert_eq!(turns_in(&first_log).len(), before);
    let turns = turns_in(&ws);
    let t = turn_of(&turns, "which intent are we in");
    assert_eq!(t["notice"], true, "{t}");
    assert_eq!(t["after_notice"], false, "{t}");
    assert_eq!(t["intent"], "", "{t}");
    assert_eq!(t["space"], "", "{t}");
    assert_eq!(t["conductor"], false, "{t}");
    assert!(t.get("mark").is_none(), "no mark of a tie exists any more: {t}");
    // The next message of the same session is an answer to the notice.
    hook(&fx, "sess-new", "work on first please");
    let turns = turns_in(&ws);
    assert_eq!(turn_of(&turns, "work on first please")["after_notice"], true);
}

// ---- a space with no intent ----

#[test]
fn a_session_in_a_space_with_no_intent_acts_on_no_flat_first_intent() {
    let fx = Fx::new();
    let p = fx.project();
    files::write(
        &p,
        "sess-docs",
        &SessionFile {
            space: Some("docs".into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
    let env = [("BF_SESSION", "sess-docs")];
    let first_log = fx.root.join("factory/log/events.jsonl");
    let before = fs::read_to_string(&first_log).unwrap();
    // A command that needs an intent is refused and names the space.
    let o = fx.bf_env(&fx.root, &["gate", "approve", "requirements", "--quote", "x"], "", &env);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("docs"), "{}", o.all());
    // `bf next` answers for no intent and the context names the space, never default/first.
    let o = fx.bf_env(&fx.root, &["next", "--json"], "", &env);
    assert_eq!(o.json()["space"], "docs", "{}", o.all());
    assert!(o.json()["intent"].is_null(), "{}", o.all());
    assert_eq!(fx.bf_env(&fx.root, &["log"], "", &env).code, 0);
    // The human's words in that session lie in the workspace log with the space, not in the first
    // intent's log.
    let o = hook(&fx, "sess-docs", "approve it all");
    assert_eq!(o.code, 0, "{}", o.all());
    let turns = turns_in(&bf::store::layout::workspace_log(&fx.root));
    let t = turn_of(&turns, "approve it all");
    assert_eq!(t["space"], "docs", "{t}");
    assert_eq!(t["intent"], "", "{t}");
    assert_eq!(fs::read_to_string(&first_log).unwrap(), before, "the first intent's log changed");
}

// ---- a session with no id ----

fn current_of(w: &TwoIntents, vars: &[(&str, &str)]) -> Value {
    let o = w.bf_env(&["intent", "list", "--json"], vars);
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()["intent"].clone()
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

#[test]
fn a_creation_with_no_session_id_makes_the_new_intent_current_unless_told_not_to() {
    let w = TwoIntents::new();
    assert!(current_of(&w, &[]).is_null());
    make(&w, "gamma", &[]);
    assert_eq!(current_of(&w, &[]), "gamma");
    // The flag leaves the current intent as it is.
    make(&w, "delta", &["--do-not-make-current"]);
    assert_eq!(current_of(&w, &[]), "gamma");
    // A new session with an id is tied to nothing, however many intents are open: the current intent
    // serves only a command with no id.
    let o = w.bf_env(&["status", "--json"], &[("BF_SESSION", "fresh-one")]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.json()["intent"].is_null(), "{}", o.all());
    let f = files::read(&w.project("default", "gamma"), "fresh-one").unwrap();
    assert!(f.is_none_or(|f| f.space.is_none() && f.intent.is_none()));
}

#[test]
fn a_switch_with_no_session_id_changes_the_current_intent_on_words_of_the_current_log_once() {
    let w = TwoIntents::new();
    make(&w, "gamma", &[]);
    make(&w, "delta", &[]);
    assert_eq!(current_of(&w, &[]), "delta");
    // Words of a session are no words of the workspace: the switch with no id refuses them.
    w.bf_stdin(&["human-turn"], &payload(&w.root, Some("hook-2"), "go to gamma now"));
    let o = w.bf_env(&["intent", "use", "gamma", "--quote", "go to gamma now"], &[]);
    assert_eq!(o.code, 2, "{}", o.all());
    // With no words it is refused too.
    assert_eq!(w.bf_env(&["intent", "use", "gamma"], &[]).code, 2);
    // Words recorded with no session id, in the log of the current intent, move it.
    w.bf_stdin(&["human-turn"], &payload(&w.root, None, "back to gamma please"));
    let o = w.bf_env(&["intent", "use", "gamma", "--quote", "back to gamma please"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(current_of(&w, &[]), "gamma");
    // The change is one event of the workspace log, with the log and the number of the message.
    let ws = fs::read_to_string(bf::store::layout::workspace_log(&w.root)).unwrap();
    let ev: Value = serde_json::from_str(
        ws.lines().rev().find(|l| l.contains("intent.current.set")).expect("current set event"),
    )
    .unwrap();
    assert_eq!(ev["intent"], "gamma", "{ev}");
    assert_eq!(ev["log"], "default/delta", "{ev}");
    assert!(ev["message"].as_u64().is_some(), "{ev}");
    // The same words move nothing a second time.
    let o = w.bf_env(&["intent", "use", "gamma", "--quote", "back to gamma please"], &[]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_new_session_is_tied_to_nothing_when_the_first_intent_is_archived() {
    let fx = Fx::new();
    fx.human("archive the intent first");
    let o = fx.bf(&["intent", "archive", "first", "--quote", "archive the intent first"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_env(&fx.root, &["status", "--json"], "", &[("BF_SESSION", "late-one")]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = files::read(&fx.project(), "late-one").unwrap().unwrap();
    assert_eq!((f.space, f.intent), (None, None));
    assert!(o.json()["intent"].is_null(), "{}", o.all());
}

#[test]
fn archiving_the_current_intent_leaves_none_current() {
    let w = TwoIntents::new();
    make(&w, "gamma", &[]);
    make(&w, "delta", &[]);
    let words = "archive the intent delta";
    w.bf_stdin(&["human-turn"], &payload(&w.root, None, words));
    let o = w.bf_env(&["intent", "archive", "delta", "--quote", words], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    // gamma is open and no record says it follows: none is current until one is made or chosen.
    assert!(current_of(&w, &[]).is_null());
    make(&w, "epsilon", &[]);
    assert_eq!(current_of(&w, &[]), "epsilon");
}

#[test]
fn an_archive_on_a_message_with_no_session_id_needs_the_name_of_the_intent() {
    let w = TwoIntents::new();
    make(&w, "gamma", &[]);
    make(&w, "delta", &[]);
    assert_eq!(current_of(&w, &[]), "delta");
    let log_before = fs::read_to_string(bf::store::layout::workspace_log(&w.root)).unwrap();
    // The words name no intent: the current one and another are both refused, for the same reason.
    let plain = "archive that one please";
    w.bf_stdin(&["human-turn"], &payload(&w.root, None, plain));
    for name in ["delta", "gamma"] {
        let o = w.bf_env(&["intent", "archive", name, "--quote", plain], &[]);
        assert_eq!(o.code, 2, "{name}: {}", o.all());
        assert!(
            o.all().contains("carries no session id") && o.all().contains(name),
            "{name}: {}",
            o.all()
        );
    }
    let log_after = fs::read_to_string(bf::store::layout::workspace_log(&w.root)).unwrap();
    assert!(!log_after.contains("intent.archived"), "an intent was archived");
    assert!(!log_before.contains("intent.archived"));
    assert_eq!(current_of(&w, &[]), "delta");
    // Words that hold the name archive a non-current intent, and the current one.
    let words = "archive the intent gamma";
    w.bf_stdin(&["human-turn"], &payload(&w.root, None, words));
    let o = w.bf_env(&["intent", "archive", "gamma", "--quote", words], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(current_of(&w, &[]), "delta");
    let words = "archive the intent delta";
    w.bf_stdin(&["human-turn"], &payload(&w.root, None, words));
    let o = w.bf_env(&["intent", "archive", "delta", "--quote", words], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(current_of(&w, &[]).is_null());
}

// ---- the locks ----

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
fn the_sessions_lock_waits_with_a_limit_names_its_holder_and_is_listed() {
    the_move_meets_the_held_sessions_lock(false);
}

#[test]
fn the_conductor_list_goes_through_its_own_leaf_lock_with_a_wait_limit_and_a_holder() {
    let w = TwoIntents::new();
    let pa = w.project("default", "alpha");
    let held = bf::lock::state_leaf(&pa, "marked.lock", "mark the conductor").unwrap();
    let l = bf::lock::held(&pa)
        .into_iter()
        .find(|l| l.path.ends_with("marked.lock"))
        .expect("listed by lock::held");
    assert!(l.held && l.engine_command);
    assert_eq!(l.holder.as_ref().unwrap().intent, "alpha");
    let _cap = bf::lock::cap_wait(200);
    let e = bf::session::marks::mark_conductor(&pa, "sess-m").unwrap_err();
    assert!(format!("{e:?}").contains("mark the conductor"), "{e:?}");
    assert!(files::read(&pa, "sess-m").unwrap().is_none_or(|f| !f.conductor));
    // Let go, the same call marks the session.
    drop(held);
    bf::session::marks::mark_conductor(&pa, "sess-m").unwrap();
    assert!(bf::session::files::marked_ids(&pa).iter().any(|i| i == "sess-m"));
}

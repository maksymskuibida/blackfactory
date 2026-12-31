//! A run of the earlier flow is history: no command, no hook and no `bf init` writes to it, its words are looked up
//! nowhere, a message that waits for it stops nothing, and the cleanup list still says whose its worktrees are.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

const SESSION: &str = "sess-1";

/// A project whose first intent is a run of the old flow, with a second intent `next`.
fn project() -> Fx {
    let fx = Fx::new().old_run();
    fs::create_dir_all(fx.root.join("factory/spaces/default/intents/next")).unwrap();
    fx
}

/// Mark `SESSION` as a main session and tie it to the old run, as the engine of before left them.
fn tie(fx: &Fx) {
    let state = fx.state_dir();
    fs::create_dir_all(state.join("sessions")).unwrap();
    fs::write(state.join("marked.json"), r#"{"ids":["sess-1"]}"#).unwrap();
    fs::write(state.join("sessions/sess-1.json"), r#"{"space":"default","intent":"first"}"#).unwrap();
}

fn says(fx: &Fx, session: &str, words: &str) -> String {
    let payload = json!({"session_id": session, "cwd": fx.root, "hook_event_name": "UserPromptSubmit", "prompt": words});
    let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &[("BF_TEST_UNTIED", "1")]);
    assert_eq!(o.code, 0, "{}", o.all());
    o.stdout
}

/// Leave a message for the old run in the spool, sealed, as the engine of before left it when it was replaced.
fn spooled(fx: &Fx, words: &str) -> PathBuf {
    let p = fx.project();
    let id = bf::turn_spool::put(&p, "human.turn", json!({"text": words, "session": SESSION}), false).unwrap();
    fx.state_dir().join("turns").join(format!("turn-{id}.json"))
}

#[test]
fn a_command_of_the_new_flow_writes_nothing_to_an_old_runs_log_and_says_what_to_do() {
    let fx = project();
    let before = fs::read(fx.project().log_path()).unwrap();
    let cases: &[&[&str]] = &[
        &["decision", "add", "--note", "--what", "x", "--why", "y"],
        &["cleanup", "add", "copy", "/x", "--why", "y"],
        &["judge", "mode", "strict"],
        &["page", "set", "gate-plan", "https://example.com/p"],
    ];
    for args in cases {
        let o = fx.refused(args);
        assert!(o.all().contains("bf intent new"), "{args:?}: {}", o.all());
    }
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), before);
}

#[test]
fn the_log_of_an_old_run_is_never_accepted_or_written_again() {
    let fx = project();
    let log = fx.project().log_path();
    let before = fs::read(&log).unwrap();
    fx.human("Accept the log.");
    let o = fx.refused(&["head", "accept", "--quote", "Accept the log"]);
    assert!(o.all().contains("old flow"), "{}", o.all());
    assert_eq!(fs::read(&log).unwrap(), before);
}

#[test]
fn init_run_again_writes_nothing_of_an_old_run() {
    let fx = project();
    let p = fx.project();
    // As on a machine that never wrote a head for it, and after the old records were removed.
    let head = p.layout.head_file(&p.state_dir());
    let _ = fs::remove_file(&head);
    let _ = fs::remove_dir_all(fx.root.join("factory/records"));
    let _ = fs::remove_dir_all(fx.root.join("factory/receipts"));
    let before = fs::read(p.log_path()).unwrap();
    fx.must(&["init"]);
    assert!(!head.exists(), "no head is written for a run of the old flow");
    assert!(!fx.root.join("factory/records").exists() && !fx.root.join("factory/receipts").exists());
    assert_eq!(fs::read(p.log_path()).unwrap(), before);
}

#[test]
fn words_that_only_an_old_log_holds_are_not_looked_up_there() {
    let fx = project();
    // Lines whose seals hold, so that nothing but the shape of the log keeps it from being replayed.
    let p = fx.project();
    let key = p.read_key().unwrap();
    let (mut text, mut last) = (String::new(), String::new());
    let lines = [json!({"kind": "project.init"}), json!({"kind": "human.turn", "text": "Please call it landing."})];
    for (i, line) in lines.iter().enumerate() {
        let mut line = line.as_object().cloned().unwrap();
        line.insert("seq".into(), (i + 1).into());
        line.insert("at".into(), "2026-01-01T00:00:00Z".into());
        line.insert("prev".into(), last.clone().into());
        last = bf::events::event_hash(&key, &last, &line);
        line.insert("h".into(), last.clone().into());
        text.push_str(&format!("{}\n", Value::Object(line)));
    }
    fs::write(p.log_path(), text).unwrap();
    let mut head = bf::events::read_head(&p).unwrap_or_default();
    head.count = lines.len() as u64;
    head.last_hash = last;
    bf::events::write_head(&p, &head).unwrap();
    let o = fx.refused(&["word", "--intent", "next", "--quote", "call it landing", "--seen"]);
    assert!(!o.all().contains("belongs to the intent first"), "{}", o.all());
}

#[test]
fn a_message_for_an_old_run_in_the_spool_stops_no_command() {
    let fx = project();
    let before = fs::read(fx.project().log_path()).unwrap();
    let file = spooled(&fx, "Typed just before the engine was swapped.");
    let left = fs::read(&file).unwrap();
    says(&fx, "sess-2", "Please call it landing.");
    let new = ["intent", "new", "landing", "--quote", "call it landing"];
    let new = fx.bf_env(&fx.root, &new, "", &[("CLAUDE_CODE_SESSION_ID", "sess-2")]);
    assert_eq!(new.code, 0, "{}", new.all());
    assert_eq!(fs::read(&file).unwrap(), left, "it stays where it is");
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), before);
}

#[test]
fn the_prompt_hook_in_a_session_on_an_old_run_says_what_was_passed_over_once() {
    let fx = project();
    tie(&fx);
    spooled(&fx, "Typed just before the engine was swapped.");
    let first = says(&fx, SESSION, "Good morning.");
    let v: Value = serde_json::from_str(&first).unwrap_or_else(|e| panic!("{e}: {first}"));
    assert!(v["systemMessage"].as_str().unwrap().contains("never reached its log: 1"), "{first}");
    assert!(!says(&fx, SESSION, "And again.").contains("never reached"));
}

#[test]
fn a_message_passed_over_is_said_once_and_is_never_the_humans_word() {
    let fx = project();
    spooled(&fx, "Yes, call it landing.");
    // Its words back no command, and the refusal is about the words, not about a lost message.
    let new = ["intent", "new", "landing", "--quote", "call it landing"];
    let o = fx.bf_env(&fx.root, &new, "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.all().contains("has no record"), "{}", o.all());
    // A command whose output nobody may read does not use up the one time it is said.
    assert!(!fx.bf(&["status", "--json"]).all().contains("never reached"));
    let next = fx.must(&["next"]).stdout;
    assert!(!next.contains("never reached"), "nothing is caught up on an old run: {next}");
    assert!(says(&fx, SESSION, "Hello.").contains("never reached its log: 1"));
    assert!(!says(&fx, SESSION, "Hello.").contains("never reached"));
}

#[test]
fn the_humans_words_in_a_session_on_an_old_run_make_a_new_intent_and_move_the_session() {
    let fx = project();
    tie(&fx);
    let before = fs::read(fx.project().log_path()).unwrap();
    says(&fx, SESSION, "Leave this run, and call the new one landing.");
    let as_it = |args: &[&str]| {
        let o = fx.bf_env(&fx.root, args, "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        o.stdout
    };
    as_it(&["intent", "new", "landing", "--quote", "call the new one landing"]);
    let file = fs::read_to_string(fx.state_dir().join("sessions/sess-1.json")).unwrap();
    assert!(file.contains("\"landing\""), "{file}");
    assert!(as_it(&["status"]).contains("design open"));
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), before);
}

#[test]
fn a_run_that_was_never_used_or_lies_beside_asks_for_nothing() {
    let fx = Fx::new().old_run_unused();
    assert!(!fx.must(&["next", "--intent", "first"]).stdout.contains("bf oldrun"));
    let fx = project();
    for args in [&["next"][..], &["status"], &["waiting"]] {
        let said = fx.must(&[args, &["--intent", "next"]].concat()).stdout;
        assert!(!said.contains("default/first"), "{args:?}: {said}");
    }
}

#[test]
fn a_worktree_of_an_old_run_is_listed_with_the_run_it_belongs_to() {
    let fx = project();
    let p = fx.project();
    let start = json!({"kind": "unit.start", "seq": 2, "unit": "U-1", "branch": "bf/U-1", "base": "bf/K-1"});
    fs::write(p.log_path(), format!("{}\n{start}\n", json!({"kind": "project.init", "seq": 1}))).unwrap();
    let other = fx.root.join("factory/spaces/default/intents/other/log");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("events.jsonl"), "{\"kind\":\"project.init\",\"seq\":1}\n").unwrap();
    let add = |path: &str, branch: &str| {
        let dir = fx.root.join(path);
        git(&fx.root, &["worktree", "add", "-q", "-b", branch, dir.to_str().unwrap()]);
        dir.canonicalize().unwrap().to_string_lossy().into_owned()
    };
    let by_branch = add("wt/k", "bf/K-1");
    let by_folder = add(".bf/work/default/other/U-1", "bf/default/other/U-1");
    let of_none = add("wt/mine", "mine");
    let list = ["cleanup", "list", "--no-size", "--intent", "next"];
    let v = fx.must(&[&list[..], &["--json"]].concat()).json();
    assert_eq!(v["nobodys"].as_array().unwrap().len(), 3, "{v}");
    let of = v["of_old_runs"].as_array().unwrap().iter();
    let of: Vec<(&str, &str)> = of.map(|x| (x["path"].as_str().unwrap(), x["runs"][0].as_str().unwrap())).collect();
    assert_eq!(of.len(), 2, "{v}");
    assert!(of.contains(&(&*by_branch, "default/first")), "{v}");
    assert!(of.contains(&(&*by_folder, "default/other")), "{v}");
    let list = fx.must(&list).stdout;
    assert!(list.contains(&format!("{by_folder} is a worktree of the old run default/other")), "{list}");
    assert!(list.contains(&format!("{of_none} is a worktree that no entry names")), "{list}");
    let next = fx.must(&["next", "--intent", "next"]).stdout;
    assert!(next.contains(&format!("{by_branch} (of the old run default/first)")), "{next}");
    assert!(next.contains(&of_none), "{next}");
}

/// A worktree of a run that nobody moved, whose move is half done or that was set aside stays: the last engine with that code
/// can still move the run. One that the engine of before closed is over.
#[test]
fn a_worktree_of_a_run_that_can_still_be_moved_is_to_be_left() {
    let fx = project();
    let dir = fx.root.join("wt/u");
    git(&fx.root, &["worktree", "add", "-q", "-b", "bf/U-1", dir.to_str().unwrap()]);
    let listed = |more: &[&str]| fx.must(&[&["cleanup", "list", "--no-size", "--intent", "next"], more].concat());
    let line = |kind: &str| {
        let line = json!({"run": "default/first", "to": "default/next", "why": "W"});
        let place = bf::events::Place::Workspace;
        bf::context::record::append_many_at(&fx.project(), place, vec![(kind.into(), line)]).unwrap();
    };
    let leave = "Leave it to the intent that moves that run";
    let aside = "set aside and can still be moved, so leave the worktree where it is";
    let past = "no other intent takes it away";
    for (kind, says, waits, set_aside) in [
        ("", leave, true, false),
        ("oldrun.started", leave, true, false),
        ("oldrun.aside", aside, false, true),
        ("oldrun.started", leave, true, false),
        ("oldrun.done", past, false, false),
    ] {
        if !kind.is_empty() {
            line(kind);
        }
        let said = listed(&[]).stdout;
        assert!(said.contains("worktree of the old run default/first") && said.contains(says), "{kind}: {said}");
        for other in [leave, aside, past].iter().filter(|x| **x != says) {
            assert!(!said.contains(other), "{kind}: {said}");
        }
        let v = listed(&["--json"]).json();
        let of = &v["of_old_runs"][0];
        assert_eq!((&of["waits"], &of["set_aside"]), (&json!(waits), &json!(set_aside)), "{kind}: {v}");
    }
}

/// Costs and messages behind the line that closed a run open it no more.
#[test]
fn a_worktree_of_a_run_that_the_old_engine_closed_is_left_to_nobody() {
    let fx = project();
    let dir = fx.root.join("wt/u");
    git(&fx.root, &["worktree", "add", "-q", "-b", "bf/U-1", dir.to_str().unwrap()]);
    let list = || fx.must(&["cleanup", "list", "--no-size", "--intent", "next"]).stdout;
    assert!(list().contains("Leave it to the intent that moves that run"), "{}", list());
    let log = fx.project().log_path();
    let mut text = fs::read_to_string(&log).unwrap();
    for (n, kind) in ["run.stop", "cost.recorded", "human.turn"].iter().enumerate() {
        text += &format!("{}\n", json!({"kind": kind, "seq": 3 + n}));
    }
    fs::write(&log, text).unwrap();
    assert!(list().contains("no other intent takes it away") && list().contains("or remove it"), "{}", list());
}

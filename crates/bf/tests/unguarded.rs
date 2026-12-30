//! A session in which the harness does not run `bf guard` hears so from the commands it runs, and no other session does.

use crate::common::*;
use serde_json::json;
use std::fs;

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
/// A session that no words tied to an intent.
const NEW: &str = "0b6f1c3e-dddd-eeee-ffff-1234567890ab";
const LINE: &str = "This session runs without the guard";
const COMMANDS: [&[&str]; 4] = [&["next"], &["status"], &["doctor"], &["harness", "check"]];

/// What each of the commands says in the session.
fn say(fx: &Fx) -> Vec<bool> {
    let env = [("CLAUDE_CODE_SESSION_ID", SESSION)];
    let said = COMMANDS.map(|args| {
        let args = [args, &["--intent", "first"]].concat();
        let o = fx.bf_env(&fx.root, &args, "", &env);
        let dir = fx.root.to_string_lossy().to_string();
        assert!(!o.stdout.contains(LINE) || o.stdout.contains(&dir), "{}", o.all());
        o.stdout.contains(LINE)
    });
    said.to_vec()
}

fn guard(fx: &Fx) {
    guard_of(fx, SESSION);
}

fn guard_of(fx: &Fx, session: &str) {
    let root = fx.root.to_string_lossy().to_string();
    let call = json!({"session_id": session, "cwd": root, "hook_event_name": "PreToolUse",
        "tool_name": "Bash", "tool_input": {"command": "ls"}});
    let args = ["guard", "--root", &root];
    let o = fx.bf_env(&fx.root, &args, &call.to_string(), &[("BF_TEST_UNTIED", "1")]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// Rows of a tool call at this second from now, with its result when it is finished.
fn tool(fx: &Fx, from_now: i64, finished: bool, agent: bool) {
    tool_of(fx, SESSION, from_now, finished, agent);
}

fn tool_of(fx: &Fx, session: &str, from_now: i64, finished: bool, agent: bool) {
    let folder = fx.transcript_root().join("project");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join(format!("{session}.jsonl"));
    let at = bf::util::now_secs().saturating_add_signed(from_now);
    let at = bf::util::rfc3339(at);
    let row = |kind: &str, part: serde_json::Value| {
        json!({"type": kind, "timestamp": at, "isSidechain": agent, "sessionId": session, "cwd": fx.root.to_string_lossy(),
            "message": {"role": kind, "content": [part]}})
        .to_string()
            + "\n"
    };
    let id = format!("toolu_{from_now}_{agent}");
    let mut text = fs::read_to_string(&file).unwrap_or_default();
    text += &row("assistant", json!({"type": "tool_use", "id": id, "name": "Bash", "input": {}}));
    if finished {
        text += &row("user", json!({"type": "tool_result", "tool_use_id": id, "content": "x"}));
    }
    fs::write(file, text).unwrap();
}

#[test]
fn a_session_whose_tool_calls_pass_no_guard_is_told_and_one_at_its_start_is_not() {
    let fx = Fx::light_intent();
    assert_eq!(say(&fx), [false; 4], "no transcript");
    // The call that runs the command itself, and the call of an agent.
    tool(&fx, -300, false, false);
    tool(&fx, -300, true, true);
    assert_eq!(say(&fx), [false; 4], "nothing finished yet");
    tool(&fx, -200, true, false);
    assert_eq!(say(&fx), [true; 4]);
    let env = [("CLAUDE_CODE_SESSION_ID", SESSION)];
    let o = fx.bf_env(&fx.root, &["doctor", "--intent", "first"], "", &env);
    assert_eq!(o.code, 2, "{}", o.all());
    // The harness calls the guard now, for instance because it was installed meanwhile.
    guard(&fx);
    assert_eq!(say(&fx), [false; 4]);
}

/// Every new session is tied to no intent. It hears of it all the same, in words and as data.
#[test]
fn a_session_tied_to_no_intent_is_told_by_next_and_status_too() {
    let fx = Fx::light_intent();
    let env = [("CLAUDE_CODE_SESSION_ID", NEW)];
    let says = || {
        ["next", "status"].map(|cmd| {
            let text = fx.bf_env(&fx.root, &[cmd], "", &env);
            assert_eq!(text.code, 0, "{}", text.all());
            assert!(text.stdout.contains("intent: none"), "{}", text.stdout);
            let data = fx.bf_env(&fx.root, &[cmd, "--json"], "", &env).json();
            assert_eq!(data["guard"].is_string(), text.stdout.contains(LINE), "{data}");
            text.stdout.contains(LINE)
        })
    };
    tool_of(&fx, NEW, -200, false, false);
    assert_eq!(says(), [false; 2]);
    tool_of(&fx, NEW, -100, true, false);
    assert_eq!(says(), [true; 2]);
    guard_of(&fx, NEW);
    assert_eq!(says(), [false; 2]);
}

/// The hooks belong to the session, so a guarded one asks about another project with nothing said.
#[test]
fn a_guarded_session_that_asks_about_another_project_is_not_told_that_it_has_no_guard() {
    let fx = Fx::light_intent();
    let other = fx.state_base.parent().unwrap().join("other");
    fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q", "-b", "main"]);
    assert_eq!(fx.bf_env(&other, &["init"], "", &[]).code, 0);
    // The other project has no note of where the transcripts of this fixture lie.
    tool_of(&fx, NEW, -200, true, false);
    let moved = moved_harness(&fx);
    let env = [("CLAUDE_CODE_SESSION_ID", NEW), ("CLAUDE_CONFIG_DIR", &moved)];
    let says = || {
        [&["status"][..], &["doctor"], &["harness", "check"]].map(|args| {
            let o = fx.bf_env(&other, args, "", &env);
            o.stdout.contains(LINE)
        })
    };
    assert_eq!(says(), [true; 3]);
    guard_of(&fx, NEW);
    assert_eq!(says(), [false; 3]);
}

/// Moves the folder of the harness, as `CLAUDE_CONFIG_DIR` does, with the transcripts in it, and gives where it is.
fn moved_harness(fx: &Fx) -> String {
    let moved = fx.state_base.parent().unwrap().join("moved");
    fs::create_dir_all(&moved).unwrap();
    fs::rename(fx.transcript_root(), moved.join("projects")).unwrap();
    moved.to_string_lossy().to_string()
}

/// The harness keeps the transcripts elsewhere when its folder is moved, and no hook of this session said so.
#[test]
fn a_moved_folder_of_the_harness_is_looked_into() {
    let fx = Fx::light_intent();
    tool(&fx, -200, true, false);
    let at = moved_harness(&fx);
    let says = |env: &[(&str, &str)]| {
        let o = fx.bf_env(&fx.root, &["status", "--intent", "first"], "", env);
        o.stdout.contains(LINE)
    };
    let session = ("CLAUDE_CODE_SESSION_ID", SESSION);
    assert!(!says(&[session]));
    assert!(says(&[session, ("CLAUDE_CONFIG_DIR", &at)]));
}

/// Where the guard can leave no mark, a missing one says nothing.
#[test]
fn nothing_is_said_where_no_mark_can_be_written() {
    let fx = Fx::light_intent();
    tool(&fx, -200, true, false);
    fs::write(fx.root.join(".bf/guard-calls"), "no folder").unwrap();
    assert_eq!(say(&fx), [false; 4]);
}

/// The harness's sandbox hides the state folder from the commands, because the settings deny it. The hooks run outside it.
#[test]
fn a_session_whose_commands_do_not_see_the_state_folder_is_told_the_truth() {
    let fx = Fx::light_intent();
    tool(&fx, -200, true, false);
    let hidden = fx.state_base.parent().unwrap().join("hidden");
    fs::create_dir_all(&hidden).unwrap();
    let hidden = hidden.to_string_lossy().to_string();
    let env = [("CLAUDE_CODE_SESSION_ID", SESSION), ("BF_STATE_HOME", &hidden)];
    let says = || {
        let args = ["status", "--intent", "first"];
        fx.bf_env(&fx.root, &args, "", &env).stdout.contains(LINE)
    };
    assert!(says());
    guard(&fx);
    assert!(!says());
}

/// The guard refuses what poses as the human only where a state folder is, so its marks must not make one.
#[test]
fn the_guard_makes_no_state_folder_and_answers_as_before_where_there_is_none() {
    let fx = Fx::light_intent();
    let outside = tempfile::tempdir().unwrap();
    let none = outside.path().join("no-state");
    let none = none.to_string_lossy().to_string();
    let answer = |dir: &std::path::Path| {
        let dir = dir.to_string_lossy().to_string();
        let call = json!({"session_id": NEW, "cwd": dir, "hook_event_name": "PreToolUse",
            "tool_name": "Bash", "tool_input": {"command": "bf human-turn"}});
        let env = [("BF_TEST_UNTIED", "1"), ("BF_STATE_HOME", none.as_str())];
        let o = fx.bf_env(outside.path(), &["guard", "--root", &dir], &call.to_string(), &env);
        o.stdout
    };
    let first = answer(outside.path());
    assert!(!first.contains("deny"), "{first}");
    answer(&fx.root);
    assert_eq!(answer(outside.path()), first);
    assert!(!std::path::Path::new(&none).exists());
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

/// A call made outside every project leaves no mark, so it says nothing of the guard.
#[test]
fn calls_outside_every_project_say_nothing() {
    let fx = Fx::light_intent();
    let outside = tempfile::tempdir().unwrap();
    tool(&fx, -200, true, false);
    let file = fx.transcript_root().join("project").join(format!("{SESSION}.jsonl"));
    let text = fs::read_to_string(&file).unwrap();
    let (here, there) = (fx.root.to_string_lossy(), outside.path().to_string_lossy());
    fs::write(&file, text.replace(&*here, &there)).unwrap();
    assert_eq!(say(&fx), [false; 4]);
}

#[test]
fn a_mark_from_before_the_last_tool_calls_says_nothing_for_them() {
    let fx = Fx::light_intent();
    tool(&fx, -200, true, false);
    guard(&fx);
    let marks: Vec<_> = fs::read_dir(fx.root.join(".bf/guard-calls")).unwrap().collect();
    // The mark, and the file that keeps the folder out of git.
    assert_eq!(marks.len(), 2);
    let age = |secs: u64| {
        let file = fs::File::options()
            .write(true)
            .open(fx.root.join(".bf/guard-calls").join(SESSION))
            .unwrap();
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(secs);
        file.set_modified(at).unwrap();
    };
    // The session sat idle since its last guarded call.
    age(150);
    assert_eq!(say(&fx), [false; 4]);
    // It was taken up again in a folder with no hooks.
    age(400);
    assert_eq!(say(&fx), [true; 4]);
}

/// A machine without the key keeps the mark in the same place.
#[test]
fn a_machine_without_the_key_tells_the_two_apart_too() {
    let fx = Fx::light_intent();
    fs::remove_file(fx.state_dir().join("key")).unwrap();
    tool(&fx, -200, true, false);
    let env = [("CLAUDE_CODE_SESSION_ID", SESSION)];
    let says = || {
        let o = fx.bf_env(&fx.root, &["status", "--intent", "first"], "", &env);
        o.stdout.contains(LINE)
    };
    assert!(says());
    guard(&fx);
    assert!(!says());
}

#[test]
fn a_byte_order_mark_before_the_settings_is_no_fault_and_the_check_names_the_file() {
    let fx = Fx::light_intent();
    let file = fx.root.join(".claude/settings.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let settings = include_str!("../../../harness/claude/settings.fragment.json");
    fs::write(&file, format!("\u{feff}{settings}")).unwrap();
    let v = fx.must(&["harness", "check", "--json"]).json();
    assert_eq!((&v["settings_readable"], &v["hooks_missing"]), (&json!(true), &json!([])), "{v}");
    assert_eq!(v["settings_file"], json!(file.to_string_lossy()));
    let said = fx.must(&["harness", "check"]).stdout;
    assert!(said.contains(&format!("read from {}", file.display())), "{said}");
}

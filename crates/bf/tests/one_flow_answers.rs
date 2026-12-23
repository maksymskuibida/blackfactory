//! What the commands and the hooks of the one flow say around the run in hand: a run of the old flow is
//! named and its log is not read, the state of an intent comes from the one standing, and a hook with
//! nothing registered for its event reads no log.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";

/// A project whose first intent is a run of the old flow.
fn old_run() -> Fx {
    Fx::new().old_run()
}

fn hook(fx: &Fx, event: &str, session: &str, extra: Value) -> Out {
    let mut payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy()});
    for (k, v) in extra.as_object().unwrap() {
        payload[k] = v.clone();
    }
    let o = fx.bf_stdin(&fx.root, &["hook", event], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

/// How often a call loaded or replayed a log.
fn loads(fx: &Fx, args: &[&str], stdin: &str) -> (Out, u64) {
    let tmp = tempfile::tempdir().unwrap();
    let stats = tmp.path().join("loads.json");
    let at = stats.to_str().unwrap().to_string();
    let o = fx.bf_env(&fx.root, args, stdin, &[("BF_TEST_LOAD_STATS", &at)]);
    let v: Value = fs::read_to_string(&stats)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    (o, v["replays"].as_u64().unwrap_or(0))
}

#[test]
fn the_commands_that_show_a_run_name_an_old_one_and_replay_nothing_of_it() {
    let fx = old_run();
    let log = fs::read(fx.project().log_path()).unwrap();
    for call in [
        &["status"][..],
        &["next"],
        &["waiting"],
        &["gate", "list"],
        &["gate", "show", "plan"],
        &["ledger"],
        &["cleanup", "list"],
        &["absent", "status"],
    ] {
        let (o, replays) = loads(&fx, call, "");
        assert_eq!(o.code, 0, "{call:?}: {}", o.all());
        assert!(o.stdout.contains("default/first"), "{call:?}: {}", o.stdout);
        assert!(o.stdout.contains("bf oldrun"), "{call:?}: {}", o.stdout);
        assert_eq!(replays, 0, "{call:?} replayed a log");
        let mut with_json = call.to_vec();
        with_json.push("--json");
        assert_eq!(fx.must(&with_json).json()["old_run"], "default/first", "{call:?}");
    }
    let line = fx.bf_stdin(
        &fx.root,
        &["progress"],
        &json!({"cwd": fx.root.to_string_lossy()}).to_string(),
    );
    assert_eq!(line.stdout.trim().lines().count(), 1, "{}", line.all());
    assert!(line.stdout.contains("default/first"), "{}", line.all());
    let doctor = fx.bf(&["doctor"]);
    assert!(doctor.stdout.contains("bf oldrun"), "{}", doctor.all());
    // A command that would act on it is told the way on.
    let o = fx.refused(&["gate", "open", "plan", "--kind", "design"]);
    assert!(o.all().contains("bf oldrun start"), "{}", o.all());
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), log);
}

/// The engine of before was stopped between the line and the head: the log goes on after the line the head names.
/// The engine takes such a log as whole, so it is an old run all the same.
#[test]
fn an_old_run_whose_log_is_ahead_of_its_head_is_not_read_either() {
    let fx = old_run();
    let path = fx.project().log_path();
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str(&format!("{}\n", json!({"seq": 3, "kind": "unit.start", "unit": "U-2", "h": "x"})));
    fs::write(&path, &text).unwrap();
    for call in [&["status"][..], &["next"], &["waiting"], &["gate", "list"], &["ledger"]] {
        let (o, replays) = loads(&fx, call, "");
        assert_eq!(o.code, 0, "{call:?}: {}", o.all());
        assert!(o.stdout.contains("bf oldrun"), "{call:?}: {}", o.stdout);
        assert_eq!(replays, 0, "{call:?} replayed a log");
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

#[test]
fn the_guard_table_is_written_without_a_replay_of_an_old_run() {
    let fx = old_run();
    let p = fx.project();
    fs::write(p.log_path(), "{\"kind\":\"project.init\",\"seq\":1}\nnot a line\n").unwrap();
    p.write_guard().unwrap();
    let table: Value =
        serde_json::from_str(&fs::read_to_string(fx.root.join(".bf/guard.json")).unwrap()).unwrap();
    assert_eq!(table["sections"][0]["worktrees"], json!([]));
    assert_eq!(table["sections"][0]["absent"]["on"], false);
}

#[test]
fn the_panels_list_of_records_is_empty_and_no_error() {
    let fx = Fx::light_intent();
    let v = fx.must(&["record", "list", "--json"]).json();
    assert_eq!(v["items"], json!([]), "{v}");
    fx.must(&["record", "list"]);
}

#[test]
fn doctor_speaks_of_the_one_flow_only() {
    let fx = Fx::light_intent();
    let o = fx.bf(&["doctor", "--json"]);
    let v = o.json();
    let names: Vec<&str> = v["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["check"].as_str())
        .collect();
    for wanted in ["key", "sandbox", "hooks", ".gitignore"] {
        assert!(names.contains(&wanted), "{wanted}: {names:?}");
    }
    let text = fx.bf(&["doctor"]).stdout.to_lowercase();
    for gone in ["checkpoint", "amendment", "plan ", "unit", "review round", "bf record"] {
        assert!(!text.contains(gone), "`{gone}` in: {text}");
    }
}

fn intent_state(fx: &Fx, name: &str) -> String {
    let v = fx.must(&["intent", "list", "--json"]).json();
    let rows = v["intents"].as_array().unwrap();
    let row = rows.iter().find(|r| r["name"] == name).unwrap();
    row["state"].as_str().unwrap().to_string()
}

#[test]
fn the_state_of_an_intent_comes_from_its_standing_and_no_line_gives_a_next_step() {
    let fx = Fx::light_intent();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(
        p.records_dir().join("design.md"),
        "# Design\n\n## R\n\n- N-1 | promise | It loads.\n",
    )
    .unwrap();
    assert_eq!(intent_state(&fx, "first"), "design");
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    fx.human("Yes, build it.");
    fx.must(&["word", "--quote", "Yes, build it", "--gate", "plan"]);
    assert_eq!(intent_state(&fx, "first"), "building");
    fx.human("Make an intent named second.");
    let as_it = |args: &[&str]| {
        let o = fx.bf_env(&fx.root, args, "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        o
    };
    as_it(&["intent", "new", "second", "--quote", "an intent named second"]);
    fx.human("Go back to first now.");
    let o = as_it(&["intent", "use", "first", "--quote", "Go back to first"]);
    assert!(o.stdout.contains("building"), "{}", o.stdout);
    assert!(!o.stdout.contains("bf next"), "{}", o.stdout);
    // An old run is named as one.
    let old = old_run();
    assert_eq!(intent_state(&old, "first"), "old");
}

#[test]
fn an_entry_for_everyone_reaches_a_session_tied_to_no_intent() {
    for fx in [Fx::light_intent(), old_run()] {
        fx.must(&["hooks", "add", "stop", "--reminder", "Write the ledger."]);
        fx.must(&["hooks", "add", "start", "--reminder", "Read the ledger."]);
        let o = hook(&fx, "stop", "a-session-tied-to-nothing", json!({}));
        assert!(o.stdout.contains("Write the ledger."), "{}", o.all());
        let o = hook(&fx, "start", "a-session-tied-to-nothing", json!({}));
        assert!(o.stdout.contains("Read the ledger."), "{}", o.all());
    }
}

#[test]
fn a_hook_with_no_entry_replays_no_log_and_the_flag_still_answers() {
    let fx = Fx::light_intent();
    for event in ["permission", "elicitation", "start", "idle", "stop"] {
        let payload = json!({"session_id": SESSION, "cwd": fx.root.to_string_lossy()});
        let (o, replays) = loads(&fx, &["hook", event], &payload.to_string());
        assert_eq!(o.stdout.trim(), "", "{event}: {}", o.all());
        assert_eq!(replays, 0, "{event}");
    }
    let never = fx.must(&["absent", "status", "--json"]).json()["hooks_never_reached"].clone();
    assert_eq!(never, json!(["ask-answer"]));
    fx.human("/factory:human-absent");
    let o = hook(&fx, "permission", SESSION, json!({"tool_name": "Bash"}));
    assert_eq!(o.json()["hookSpecificOutput"]["decision"]["behavior"], "deny");
    // The line of the flag and a registered reminder are both said at a start.
    fx.must(&["hooks", "add", "start", "--reminder", "Read the ledger."]);
    let o = hook(&fx, "start", SESSION, json!({}));
    let said = o.json()["hookSpecificOutput"]["additionalContext"].to_string();
    assert!(said.contains("human-absent flag is on"), "{said}");
    assert!(said.contains("Read the ledger."), "{said}");
}

#[test]
fn a_typed_return_hands_over_the_reminder_to_show_the_list_first_once() {
    let fx = Fx::light_intent();
    fx.must(&[
        "decision", "add", "--important", "--what", "One table.", "--why", "Less code.", "--undo",
        "Split it.", "--redo-cost", "An hour.",
    ]);
    fx.human("/factory:human-absent");
    let o = fx.human("I'm here");
    assert!(o.stdout.contains("Show the list first"), "{}", o.all());
    let given = |fx: &Fx| {
        fx.intent_log_lines()
            .iter()
            .filter(|e| e["kind"] == "reminder.given")
            .count()
    };
    assert_eq!(given(&fx), 1);
    // With nothing on the list there is nothing to show.
    let fx = Fx::light_intent();
    fx.human("/factory:human-absent");
    let o = fx.human("I'm here");
    assert!(!o.stdout.contains("Show the list first"), "{}", o.all());
    assert_eq!(given(&fx), 0);
}

#[test]
fn a_message_that_names_a_model_is_recorded_like_any_other() {
    let fx = Fx::light_intent();
    let o = fx.human("Required model: Some Model high\nBuild the page.");
    assert!(!o.stdout.contains("block"), "{}", o.all());
    let last = fx.intent_log_lines().pop().unwrap();
    assert_eq!(last["kind"], "human.turn");
    assert!(last["text"].as_str().unwrap().starts_with("Required model"));
}

#[test]
fn a_command_runs_in_a_working_copy_an_old_run_left() {
    let fx = Fx::light_intent();
    let copy = fx.root.join(".bf/work/U-1");
    fs::create_dir_all(&copy).unwrap();
    let o = fx.bf_in(&copy, &["gate", "list"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_worker_in_a_session_of_its_own_names_the_intent() {
    let fx = Fx::light_intent();
    let env = [
        ("CLAUDE_CODE_SESSION_ID", "a-worker-of-its-own"),
        ("BF_TEST_UNTIED", "1"),
    ];
    let call = [
        "decision", "add", "--note", "--what", "A note.", "--why", "It was asked.",
    ];
    let o = fx.bf_env(&fx.root, &call, "", &env);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("--intent <name>"), "{}", o.all());
    assert!(!o.all().contains("bf report"), "{}", o.all());
    let named = [&call[..], &["--intent", "first"]].concat();
    let o = fx.bf_env(&fx.root, &named, "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The log of the workspace is shared by old and new: every kind an older engine wrote into it is read past.
#[test]
fn a_workspace_log_with_every_old_kind_reads_with_no_error() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let source = include_str!("../src/events/workspace.rs");
    let mut kinds: Vec<String> = source
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|k| {
            k.contains('.')
                && !k.ends_with('.')
                && k.chars().all(|c| c.is_ascii_lowercase() || c == '.' || c == '_')
        })
        .map(str::to_string)
        .collect();
    kinds.sort();
    kinds.dedup();
    assert!(kinds.len() > 15, "{kinds:?}");
    for made_up in ["checkpoint.closed", "policy.accept", "amend.open", "a.kind.nobody_knows"] {
        kinds.push(made_up.to_string());
    }
    for k in &kinds {
        let data = json!({"space": "old", "intent": "gone", "turn": 1, "quote": "yes", "text": "t",
            "repo": "app", "id": "RU-1", "session": "s"});
        // A kind the append itself refuses with these fields was never in a log that way.
        let _ = bf::events::append_many_at(&p, bf::events::Place::Workspace, vec![(k.clone(), data)]);
    }
    let written = fs::read_to_string(p.workspace_log_path()).unwrap();
    assert!(written.contains("a.kind.nobody_knows"), "{written}");
    assert!(written.lines().count() > 10, "{written}");
    for args in [&["status"][..], &["next"], &["waiting"], &["intent", "list"], &["oldrun", "list"], &["doctor"]] {
        let o = fx.bf(args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    }
    let state = bf::events::replay_workspace(&p).unwrap();
    assert!(state.chain_ok);
}

/// `bf init` makes a project and no intent: the first one is made on the human's words.
#[test]
fn init_makes_no_intent_that_nobody_asked_for() {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let (root, state, home) = (base.join("proj"), base.join("state"), base.join("home"));
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&home).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["commit", "-q", "--allow-empty", "-m", "start"]);
    let bf = |args: &[&str], stdin: &str| {
        use std::io::Write;
        let mut child = std::process::Command::new(bin())
            .args(args)
            .current_dir(&root)
            .env("BF_STATE_HOME", &state)
            .env("BF_TEST_ACCOUNT_HOME", &home)
            .env("CLAUDE_CODE_SESSION_ID", SESSION)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let o = child.wait_with_output().unwrap();
        let said = |b: &[u8]| String::from_utf8_lossy(b).to_string();
        (o.status.code().unwrap_or(-1), said(&o.stdout), said(&o.stderr))
    };
    let must = |args: &[&str], stdin: &str| {
        let (code, out, err) = bf(args, stdin);
        assert_eq!(code, 0, "{args:?}: {out}{err}");
        out
    };
    must(&["init", "--name", "demo"], "");
    must(&["init"], "");
    let list: Value = serde_json::from_str(&must(&["intent", "list", "--json"], "")).unwrap();
    assert_eq!(list["intents"], json!([]), "{list}");
    for args in [
        &["status"][..],
        &["next"],
        &["waiting"],
        &["doctor"],
        &["hooks", "list"],
        &["record", "list"],
    ] {
        let (code, out, err) = bf(args, "");
        assert!(code == 0 || args[0] == "record", "{args:?}: {out}{err}");
    }
    let (code, _, err) = bf(&["decision", "add", "--note", "--what", "x", "--why", "y"], "");
    assert_eq!(code, 2);
    assert!(err.contains("bf intent new"), "{err}");
    let oldrun = must(&["oldrun", "list"], "");
    assert!(!oldrun.contains("first"), "{oldrun}");
    let words = json!({"session_id": SESSION, "cwd": root, "hook_event_name": "UserPromptSubmit",
        "prompt": "Make an intent named landing."});
    must(&["human-turn"], &words.to_string());
    let made = must(&["intent", "new", "landing", "--quote", "an intent named landing"], "");
    assert!(!made.contains("design") && !made.contains("bf next"), "{made}");
    let list: Value = serde_json::from_str(&must(&["intent", "list", "--json"], "")).unwrap();
    assert_eq!(list["intents"].as_array().unwrap().len(), 1, "{list}");
    must(&["decision", "add", "--note", "--what", "A note.", "--why", "Asked."], "");
    assert!(root.join("factory/spaces/default/intents/landing/log/events.jsonl").is_file());
    assert!(!root.join("factory/log").exists());
}

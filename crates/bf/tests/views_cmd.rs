//! `bf next`, `bf waiting`, `bf status`, `bf progress` and `bf policy` in the one flow.

use crate::common;
use common::*;

fn light(fx: &Fx, args: &[&str]) -> Out {
    let o = fx.bf(args);
    assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
    o
}

#[test]
fn a_new_run_has_nothing_open_and_nothing_waiting() {
    let fx = Fx::new().light();
    let next = light(&fx, &["next", "--json"]).json();
    let way = "how this gets built: not decided";
    assert_eq!(next["checklist"], serde_json::json!([way]), "{next}");
    assert!(light(&fx, &["waiting"]).stdout.contains("Nothing waits"));
    let status = light(&fx, &["status", "--json"]).json();
    assert_eq!(status["gates"].as_array().unwrap().len(), 0, "{status}");
    assert!(status["progress"].as_str().unwrap().contains("design"));
    let line = light(&fx, &["progress"]).stdout;
    assert_eq!(line.trim_end().lines().count(), 1, "{line}");
}

#[test]
fn an_item_of_the_ledger_that_waits_for_the_human_is_listed() {
    let fx = Fx::light_intent();
    std::fs::write(
        fx.project().layout.intent_git().join("ledger.md"),
        "# Stands\n\n## Now\n\n- L-1 | task | Pick a name.\n  waits: you\n",
    )
    .unwrap();
    assert!(light(&fx, &["waiting"]).stdout.contains("L-1: Pick a name."));
}

#[test]
fn an_edited_policy_is_on_the_checklist_until_it_is_read() {
    // A run of the one flow: nothing is written to the log of an old one.
    let fx = Fx::new().light();
    let path = fx.root.join("factory/policy.md");
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    text.push_str("\n# be careful\n");
    std::fs::write(&path, text).unwrap();
    let before = light(&fx, &["next"]).stdout;
    assert!(before.contains("policy file changed"), "{before}");
    let shown = light(&fx, &["policy", "--all"]).stdout;
    assert!(shown.contains("be careful"), "{shown}");
    let after = light(&fx, &["next"]).stdout;
    assert!(!after.contains("policy file changed"), "{after}");
}

#[test]
fn the_ledger_gives_what_the_engine_knows_before_a_file_exists() {
    let fx = Fx::light_intent();
    let got = light(&fx, &["ledger", "--json"]).json();
    assert!(got["engine"]["checklist"].is_array(), "{got}");
    assert!(light(&fx, &["ledger"]).stdout.contains("no ledger file yet"));
}

#[test]
fn doctor_times_the_guard_the_status_line_next_and_the_end_of_a_turn() {
    let fx = Fx::new();
    let rows = light(&fx, &["doctor", "--perf", "--json"]).json();
    let names: Vec<&str> = rows["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["command"].as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "guard (in process)",
            "guard (child process)",
            "status line (child process)",
            "next (child process)",
            "hook stop, on a copy of the intent (child process)"
        ]
    );
    // The copy is gone, and the real project never saw the end of a turn.
    let mut left = Vec::new();
    for e in std::fs::read_dir(fx.state_dir()).unwrap() {
        left.push(e.unwrap().file_name().to_string_lossy().to_string());
    }
    assert!(left.iter().all(|n| !n.starts_with("perf-")), "{left:?}");
    let marks = std::fs::read_to_string(fx.state_dir().join("hooks.json")).unwrap_or_default();
    assert!(!marks.contains("stop"), "{marks}");
}

#[test]
fn a_session_tied_to_no_work_is_answered_and_never_brings_the_engine_down() {
    // Two intents and no flat first one: a session tied to nothing has no intent in hand.
    let two = TwoIntents::new();
    let flow = [];
    let env = [("BF_SESSION", "sess-none")];
    // The table is the project's: these entries also speak to a session with no intent.
    let said = ["--reminder", "Say so.", "--end", "gate:design"];
    for entry in [
        &["--engine", "checklist"][..],
        &["--engine", "cleanup-list"],
        &["--engine", "ledger"],
        &said,
    ] {
        let mut args = vec!["hooks", "add", "post-tool", "--intent", "alpha"];
        args.extend_from_slice(entry);
        let o = two.bf_env(&args, &flow);
        assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
    }
    for args in [&["waiting"][..], &["policy"], &["progress"], &["status"]] {
        let o = two.bf_env(args, &env);
        assert!(!o.all().contains("panicked"), "bf {args:?}: {}", o.all());
    }
    let payload = serde_json::json!({
        "cwd": two.root,
        "session_id": "sess-none",
        "tool_name": "Bash",
        "tool_input": {"command": "ls"},
    });
    let o = two.bf_env_stdin(&["hook", "post-tool"], &payload.to_string(), &env);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.all().contains("panicked"), "{}", o.all());
    assert!(o.stdout.contains("Say so."), "{}", o.all());
}

#[test]
fn a_ledger_with_a_broken_line_is_shown_whole_and_one_that_is_no_text_keeps_the_last_version() {
    let fx = Fx::new().light();
    let path = fx.project().layout.intent_git().join("ledger.md");
    let good = "# Stands\n\n## Now\n\n- L-1 | task | Pick a name.\n  waits: you\n";
    std::fs::write(&path, format!("- L-0 | broken\n{good}- L-2 | task | Pick a day.\n  waits: you\n")).unwrap();
    let said = light(&fx, &["waiting"]).stdout;
    assert!(said.contains("L-1: Pick a name.") && said.contains("L-2: Pick a day."), "{said}");
    std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
    let said = light(&fx, &["waiting"]).stdout;
    assert!(said.contains("L-1: Pick a name.") && said.contains("cannot be read as text"), "{said}");
    assert!(light(&fx, &["ledger"]).stdout.contains("L-1: Pick a name."));
}

#[test]
fn a_record_that_does_not_read_is_named_and_never_reads_as_removed_promises() {
    let fx = Fx::new().light();
    let dir = fx.project().records_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bad.md"), "# Bad\n\n## S\n\n- broken\n").unwrap();
    let o = fx.bf_env(&fx.root, &["status"], "", &[]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("bad.md"), "{}", o.all());
}

#[test]
fn a_settings_file_that_does_not_read_stops_nothing_and_is_named() {
    let fx = Fx::new().light();
    std::fs::write(fx.root.join("factory/policy.toml"), "<<<<<<< ours\n").unwrap();
    let said = light(&fx, &["next"]).stdout;
    assert!(said.contains("factory/policy.toml"), "{said}");
}

#[test]
fn a_session_that_starts_on_an_out_of_date_harness_is_told_in_one_line() {
    let fx = Fx::new().light();
    let payload = serde_json::json!({"cwd": fx.root, "session_id": "sess-1"}).to_string();
    let start = || {
        fx.bf_env(
            &fx.root,
            &["hook", "start"],
            &payload,
            &[("BF_TEST_OLD_FLOW", "0")],
        )
    };
    assert!(!start().stdout.contains("out of date"));
    std::fs::create_dir_all(fx.root.join(".claude")).unwrap();
    std::fs::write(fx.root.join(".claude/.bf-harness"), "old\n").unwrap();
    let o = start();
    assert!(o.stdout.contains("out of date"), "{}", o.all());
}

#[test]
fn the_status_and_the_ledger_give_the_open_list_and_the_leftovers_with_their_size() {
    let fx = Fx::new().light();
    light(
        &fx,
        &[
            "decision", "add", "--important", "--what", "Ship it on Friday.", "--why", "Asked.",
            "--undo", "Revert.", "--redo-cost", "A day.",
        ],
    );
    let left = fx.root.join("leftover");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("f"), vec![0u8; 2_000_000]).unwrap();
    let path = left.to_string_lossy().to_string();
    light(&fx, &["cleanup", "add", "build", &path, "--why", "a test"]);
    light(&fx, &["cleanup", "list"]);
    let status = light(&fx, &["status"]).stdout;
    assert!(status.contains("D-1: Ship it on Friday."), "{status}");
    assert!(status.contains("MB"), "{status}");
    let got = light(&fx, &["ledger", "--json"]).json();
    assert_eq!(got["engine"]["open"][0]["id"], "D-1", "{got}");
    assert_eq!(got["engine"]["notes"]["count"], 0, "{got}");
    assert!(got["engine"]["promises"].is_array(), "{got}");
    assert_eq!(got["engine"]["absent"], false, "{got}");
}

#[test]
fn a_once_command_waits_when_the_time_is_used_up_and_a_stopped_one_is_listed() {
    let fx = Fx::new().light();
    let add = |args: &[&str]| {
        let mut all = vec!["hooks", "add", "post-tool"];
        all.extend_from_slice(args);
        light(&fx, &all);
    };
    add(&["--command", "sleep 30"]);
    add(&["--command", "echo later", "--end", "once"]);
    let payload = serde_json::json!({"cwd": fx.root, "session_id": "sess-1", "tool_name": "Bash"});
    let o = fx.bf_env(
        &fx.root,
        &["hook", "post-tool"],
        &payload.to_string(),
        &[("BF_TEST_OLD_FLOW", "0")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let listed = light(&fx, &["hooks", "list"]).stdout;
    assert!(listed.contains("H-2"), "the once entry stays: {listed}");
    assert!(listed.contains("stopped"), "{listed}");
}

#[test]
fn a_machine_without_the_key_is_told_of_the_harness_and_says_what_it_did_not_check() {
    let fx = Fx::new().light();
    std::fs::create_dir_all(fx.root.join(".claude")).unwrap();
    std::fs::write(fx.root.join(".claude/.bf-harness"), "old\n").unwrap();
    std::fs::remove_file(fx.project().key_path()).unwrap();
    let payload = serde_json::json!({"cwd": fx.root, "session_id": "sess-1"}).to_string();
    let o = fx.bf_env(
        &fx.root,
        &["hook", "start"],
        &payload,
        &[("BF_TEST_OLD_FLOW", "0")],
    );
    assert!(o.stdout.contains("out of date"), "{}", o.all());
    let got = light(&fx, &["ledger", "--json"]).json();
    assert_eq!(got["engine"]["checked"], false, "{got}");
    // The table is in the log, so a machine without the key knows it too.
    assert_eq!(got["engine"]["hooks"], serde_json::json!([]), "{got}");
}

/// One tool call that is over, as the harness tells the hook.
fn post_tool(fx: &Fx) -> Out {
    let payload = serde_json::json!({"cwd": fx.root, "session_id": "sess-1", "tool_name": "Bash"});
    fx.bf_env(
        &fx.root,
        &["hook", "post-tool"],
        &payload.to_string(),
        &[("BF_TEST_OLD_FLOW", "0")],
    )
}

#[test]
fn a_once_entry_fires_once_and_a_machine_without_the_key_runs_no_entry_before_a_tool() {
    let fx = Fx::new().light();
    light(
        &fx,
        &["hooks", "add", "post-tool", "--reminder", "Only once.", "--end", "once"],
    );
    assert!(post_tool(&fx).stdout.contains("Only once."));
    assert!(!post_tool(&fx).stdout.contains("Only once."));
    light(&fx, &["hooks", "add", "pre-tool", "--command", "echo ran-before"]);
    let payload = serde_json::json!({
        "cwd": fx.root,
        "session_id": "sess-1",
        "tool_name": "Bash",
        "tool_input": {"command": "ls"},
    });
    let guard = || {
        fx.bf_env(
            &fx.root,
            &["guard", "--root", &fx.root.to_string_lossy()],
            &payload.to_string(),
            &[("BF_TEST_OLD_FLOW", "0")],
        )
    };
    assert!(guard().stdout.contains("ran-before"), "{}", guard().all());
    std::fs::remove_file(fx.project().key_path()).unwrap();
    assert!(!guard().stdout.contains("ran-before"), "{}", guard().all());
}

#[test]
fn a_second_push_of_a_session_to_a_public_repository_is_told_again() {
    let fx = Fx::new().light();
    let config = fx.root.join("factory/config.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("public = true\n{text}")).unwrap();
    let payload = serde_json::json!({
        "cwd": fx.root,
        "session_id": "sess-1",
        "tool_name": "Bash",
        "tool_input": {"command": "git push"},
    });
    let guard = || {
        fx.bf_env(
            &fx.root,
            &["guard", "--root", &fx.root.to_string_lossy()],
            &payload.to_string(),
            &[("BF_TEST_OLD_FLOW", "0")],
        )
        .stdout
    };
    let first = guard();
    assert!(first.contains("public repository"), "{first}");
    let second = guard();
    assert!(second.contains("public repository"), "{second}");
}

#[test]
fn an_entry_that_ends_at_a_gate_goes_when_the_gate_is_approved() {
    let fx = Fx::new().light();
    let records = fx.project().records_dir();
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(records.join("a.md"), "# A\n\n## S\n\n- N-1 | promise | It works.\n").unwrap();
    light(&fx, &["gate", "open", "plan", "--kind", "design"]);
    let end = ["--reminder", "Until the plan.", "--end", "gate:plan"];
    let mut add = vec!["hooks", "add", "post-tool"];
    add.extend(end);
    light(&fx, &add);
    assert!(post_tool(&fx).stdout.contains("Until the plan."));
    light(
        &fx,
        &["page", "set", "gate-plan", "https://example.com/pages/plan"],
    );
    fx.human("I approve the plan");
    light(
        &fx,
        &["gate", "approve", "plan", "--quote", "I approve the plan"],
    );
    assert!(!post_tool(&fx).stdout.contains("Until the plan."));
    let listed = light(&fx, &["hooks", "list"]).stdout;
    assert!(!listed.contains("Until the plan."), "{listed}");
}

/// An approved design whose one promise is then taken out, so that its removal is an open change.
fn with_an_open_change() -> Fx {
    let fx = Fx::light_intent();
    let records = fx.project().records_dir();
    std::fs::create_dir_all(&records).unwrap();
    let design = records.join("design.md");
    std::fs::write(&design, "# Design\n\n- N-1 | promise | It loads fast.\n").unwrap();
    light(&fx, &["gate", "open", "plan", "--kind", "design"]);
    light(&fx, &["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    fx.human("I approve the plan.");
    light(
        &fx,
        &["gate", "approve", "plan", "--quote", "I approve the plan"],
    );
    std::fs::write(&design, "# Design\n").unwrap();
    fx
}

fn redo(fx: &Fx, id: &str) {
    // A list shows the entry, then the human asks for it to be done again.
    light(fx, &["next"]);
    let words = format!("Redo {id}.");
    fx.human(&words);
    light(fx, &["word", "--redo", id, "--quote", &words]);
}

#[test]
fn a_change_whose_redo_was_asked_for_waits_for_claude_and_not_for_the_human() {
    let fx = with_an_open_change();
    let waits = |fx: &Fx| light(fx, &["waiting", "--json"]).json()["waiting"].to_string();
    assert!(waits(&fx).contains("N-1"), "{}", waits(&fx));
    redo(&fx, "N-1");
    assert!(!waits(&fx).contains("N-1"), "{}", waits(&fx));
    let status = light(&fx, &["status", "--json"]).json();
    assert!(!status["waiting"].to_string().contains("N-1"), "{status}");
    let open = status["open"].as_array().unwrap();
    assert_eq!(open[0]["redo_asked"], true, "{status}");
    let engine = light(&fx, &["ledger", "--json"]).json();
    assert_eq!(engine["engine"]["open"][0]["redo_asked"], true, "{engine}");
}

#[test]
fn the_ledger_names_a_verification_under_way_and_what_a_gate_says() {
    let fx = with_an_open_change();
    let before = light(&fx, &["ledger", "--json"]).json();
    let engine = &before["engine"];
    assert_eq!(engine["under_way"], serde_json::Value::Null, "{engine}");
    assert_eq!(engine["gates"][0]["moved"], false, "{engine}");
    assert!(engine["hooks_fault"].is_null(), "{engine}");
    let asker = bf::context::caller::Caller {
        session: "asker".into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    let mut cx = bf::statecache::Cx::new(&fx.project());
    bf::verify::start::start(&mut cx, &asker, &[]).unwrap();
    let after = light(&fx, &["ledger", "--json"]).json();
    assert_eq!(after["engine"]["under_way"], 1, "{after}");
    let status = light(&fx, &["status", "--json"]).json();
    assert_eq!(status["gates"][0]["moved"], false, "{status}");
}

#[test]
fn a_hook_table_that_does_not_read_is_not_an_empty_list() {
    let fx = Fx::light_intent();
    light(
        &fx,
        &["hooks", "add", "post-tool", "--reminder", "Look again."],
    );
    let state = fx.state_dir();
    for file in [
        bf::around::hooktable::copy_path(&state),
        bf::around::hooktable::path(&state),
    ] {
        if file.exists() {
            std::fs::write(file, "not a table").unwrap();
        }
    }
    let got = light(&fx, &["ledger", "--json"]).json();
    assert_eq!(got["engine"]["hooks"], serde_json::Value::Null, "{got}");
    assert!(got["engine"]["hooks_fault"].is_string(), "{got}");
}

//! `bf oldrun` and the stop hook's old-run reminder, run as the harness runs them: every form, every
//! refusal and every silence. A fixture's own project is a run of the old flow, its log as the old
//! engine started it.

use crate::common;
use crate::oldrun_reading::{approve_design, ask_for_files, pinned, read_all};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;

const SESSION: &str = "sess-1";

/// A project whose first intent is a run of the old flow, with a second intent `next` to move it to.
fn project() -> Fx {
    let fx = Fx::new().old_run();
    fs::create_dir_all(fx.root.join("factory/spaces/default/intents/next")).unwrap();
    fx
}

/// The old log as these lines and nothing else.
fn old_log(fx: &Fx, lines: &[Value]) {
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(fx.project().log_path(), text).unwrap();
}

/// An old log with one approved requirement, one approved unit and one answer.
fn approved_log(fx: &Fx) {
    let rec = |id: &str, kind: &str| {
        (
            id.to_string(),
            json!({"h": format!("h-{id}"), "rec": {"id": id, "kind": kind, "title": format!("title {id}")}}),
        )
    };
    let snapshot: serde_json::Map<String, Value> = [rec("R-1", "requirement"), rec("U-1", "unit")]
        .into_iter()
        .collect();
    old_log(
        fx,
        &[
            json!({"kind": "project.init", "seq": 1}),
            json!({"kind": "gate.open", "seq": 2, "gate": "idea-r1", "gate_kind": "idea", "round": 1, "snapshot": snapshot}),
            json!({"kind": "gate.approve", "seq": 3, "gate": "idea-r1", "quote": "approve", "turn": 1}),
            json!({"kind": "question.answered", "seq": 4, "question": "Q-1", "answer": "yes", "turn": 1}),
        ],
    );
}

const COVERING: &str = "# Design\n\n## Promises\n\n- A-1 | promise | One thing. [R-1 all]\n  pins: R-1 @R-1\n\n## Ledger\n\n- M-1 | machinery | Units.\n  of: unit\n  count: 1\n- L-1 | answer | Yes, it stands.\n  from: Q-1\n";

fn records(fx: &Fx, text: &str) -> String {
    let dir = fx.root.join("new-records");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), pinned(fx, "default/first", text)).unwrap();
    dir.to_string_lossy().to_string()
}

fn ok(fx: &Fx, args: &[&str]) -> String {
    let o = fx.bf(args);
    assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    o.stdout
}

/// The output of a check that finds no gap and lacks nothing but the reading.
fn no_gap(fx: &Fx, dir: &str) -> String {
    let o = fx.bf(&["oldrun", "check", "default/first", "--records", dir]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("leave no other gap"), "{}", o.all());
    o.stdout
}

fn refused(fx: &Fx, args: &[&str]) -> String {
    let o = fx.bf(args);
    assert_eq!(o.code, 2, "{args:?}: {}", o.all());
    o.all()
}

fn workspace_kinds(fx: &Fx) -> Vec<String> {
    let text = fs::read_to_string(fx.project().workspace_log_path()).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["kind"].as_str().map(str::to_string))
        .filter(|k| k.starts_with("oldrun."))
        .collect()
}

#[test]
fn a_run_is_listed_started_and_finished_and_each_is_recorded_and_its_old_log_untouched() {
    let fx = project();
    let before = fs::read(fx.project().log_path()).unwrap();
    assert!(ok(&fx, &["oldrun", "list"]).contains("default/first"));
    assert!(ok(&fx, &["oldrun"]).contains("not handled"));
    let started = fx.bf_env(
        &fx.root,
        &["oldrun", "start", "default/first", "--to", "next"],
        "",
        &[("CLAUDE_CODE_SESSION_ID", SESSION)],
    );
    assert_eq!(started.code, 0, "{}", started.all());
    assert!(ok(&fx, &["oldrun", "list"]).contains("moving"));
    let tie = fs::read_to_string(fx.state_dir().join("sessions/sess-1.json")).unwrap();
    assert!(tie.contains("\"next\""), "{tie}");
    ok(&fx, &["oldrun", "aside", "default/first", "--why", "kept"]);
    assert!(ok(&fx, &["oldrun", "list"]).contains("set aside"));
    // Done is the last step, after every item of the new files was read.
    let records = fx.root.join("factory/spaces/default/intents/next/records");
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("design.md"), "# D\n\n## Promises\n\n- N-1 | promise | One.\n  from: new\n- L-1 | unit | In flight.\n  from: U-1\n").unwrap();
    read_all(&fx, "default/first", &records.to_string_lossy());
    // The run that was set aside is taken up again, and the human approves the design.
    approve_design(&fx, "default/first", "next");
    ok(&fx, &["oldrun", "done", "default/first"]);
    assert!(ok(&fx, &["oldrun", "list"]).contains("moved"));
    assert_eq!(
        workspace_kinds(&fx),
        ["oldrun.started", "oldrun.aside", "oldrun.started", "oldrun.done"]
    );
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), before);
}

#[test]
fn a_new_intent_counts_from_above_the_numbers_of_the_old_run() {
    let fx = project();
    let rec = |id: &str| json!({"h": id, "rec": {"id": id, "kind": "decision", "title": id}});
    old_log(
        &fx,
        &[
            json!({"kind": "project.init", "seq": 1}),
            json!({"kind": "gate.open", "seq": 2, "gate": "idea-r1", "gate_kind": "idea", "round": 1, "snapshot": {"D-7": rec("D-7"), "C-3": rec("C-3")}}),
            json!({"kind": "gate.approve", "seq": 3, "gate": "idea-r1", "quote": "approve", "turn": 1}),
        ],
    );
    let log = fx.root.join("factory/spaces/default/intents/next/log/events.jsonl");
    let starts = || -> Vec<Value> {
        let text = fs::read_to_string(&log).unwrap();
        let lines = text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap());
        lines.filter(|v| v["kind"] == "numbers.start").collect()
    };
    ok(&fx, &["oldrun", "start", "default/first", "--to", "next"]);
    assert_eq!(starts()[0]["above"], json!({"D": 7, "C": 3}));
    // A second start has nothing to add.
    ok(&fx, &["oldrun", "start", "default/first", "--to", "next"]);
    assert_eq!(starts().len(), 1);
    let args = ["decision", "add", "--note", "--what", "x", "--why", "y", "--undo", "z", "--redo-cost", "none", "--intent", "next"];
    assert!(ok(&fx, &args).contains("D-8"));
}

#[test]
fn a_start_with_no_session_says_that_nothing_was_tied() {
    let fx = project();
    let said = ok(&fx, &["oldrun", "start", "default/first", "--to", "next"]);
    assert!(said.contains("no session was tied"), "{said}");
}

#[test]
fn facts_and_check_read_the_old_log_and_report_the_sum() {
    let fx = project();
    approved_log(&fx);
    let all = ok(&fx, &["oldrun", "facts", "default/first", "--json"]);
    assert!(all.contains("R-1") && all.contains("U-1"), "{all}");
    assert!(ok(&fx, &["oldrun", "facts", "default/first"]).contains("2 approved ids"));
    let dir = records(&fx, COVERING);
    let good = no_gap(&fx, &dir);
    assert!(good.contains("accounts for 2 of 2"), "{good}");
    assert!(good.contains("bf oldrun readback default/first --records"), "{good}");
}

#[test]
fn the_records_folder_of_an_intent_is_checked_and_read_back_with_the_ledger_beside_it() {
    let fx = project();
    approved_log(&fx);
    let (design, ledger) = COVERING.split_once("## Ledger").unwrap();
    let ledger = format!("# Ledger\n\n## Kept{ledger}");
    let intent = fx.root.join("factory/spaces/default/intents/next");
    let put = |folder: &str| -> String {
        let dir = intent.join(folder);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("design.md"), pinned(&fx, "default/first", design)).unwrap();
        dir.to_string_lossy().to_string()
    };
    let dir = put("records");
    let check = |dir: &str| fx.bf(&["oldrun", "check", "default/first", "--records", dir]);
    let without = check(&dir);
    assert_eq!(without.code, 2, "{}", without.all());
    assert!(without.all().contains("answer to Q-1 is in no item"), "{}", without.all());
    fs::write(intent.join("ledger.md"), &ledger).unwrap();
    for named in [dir.clone(), format!("{dir}/"), format!("{dir}/.")] {
        let with = check(&named);
        assert!(with.all().contains("leave no other gap"), "{named}: {}", with.all());
        assert!(with.stdout.contains("accounts for 2 of 2"), "{}", with.all());
    }
    let read = ok(&fx, &["oldrun", "readback", "default/first", "--records", &dir]);
    assert!(read.contains("L-1 (../ledger.md, line"), "{read}");
    assert!(read.contains("Q-1, a question the human answered") && read.contains("holds no words for it"), "{read}");
    assert!(!read.contains("never approved"), "{read}");
    // The folder of the intent holds both, and each is read once.
    let whole = check(&intent.to_string_lossy());
    assert!(whole.all().contains("leave no other gap"), "{}", whole.all());
    // A folder of another name has no ledger beside it.
    assert!(check(&put("drafts")).all().contains("answer to Q-1 is in no item"));
}

#[test]
fn a_check_with_a_gap_prints_it_and_refuses() {
    let fx = project();
    approved_log(&fx);
    let dir = records(&fx, &COVERING.replace(" [R-1 all]\n  pins: R-1 @R-1", "\n  from: new"));
    let said = refused(&fx, &["oldrun", "check", "default/first", "--records", &dir]);
    assert!(said.contains("R-1 (requirement") && said.contains("1 gaps"), "{said}");
}

#[test]
fn each_command_that_cannot_go_on_says_why() {
    let fx = project();
    let empty = fx.root.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let empty = empty.to_string_lossy().to_string();
    let cases: &[(&[&str], &str)] = &[
        (&["oldrun", "nope"], "has no command"),
        (&["oldrun", "done"], "no run is named"),
        (&["oldrun", "done", "first"], "`space/intent`"),
        (&["oldrun", "done", "default/absent"], "no log of the old flow"),
        (&["oldrun", "facts", "default/next"], "no log of the old flow"),
        (&["oldrun", "start", "default/first"], "the new intent is not named"),
        (&["oldrun", "start", "default/first", "--to", "nowhere"], "no other intent of that name"),
        (&["oldrun", "start", "default/first", "--to", "default/first"], "no other intent of that name"),
        (&["oldrun", "aside", "default/first"], "the reason is not given"),
        (&["oldrun", "aside", "default/first", "--why", "  "], "the reason is not given"),
        (&["oldrun", "check", "default/first"], "is not named"),
        (&["oldrun", "check", "default/first", "--records", &empty], "no markdown file"),
        (&["oldrun", "readback", "default/first"], "is not named"),
        (&["oldrun", "readback", "default/first", "--records", &empty], "no markdown file"),
    ];
    for (args, words) in cases {
        let said = refused(&fx, args);
        assert!(said.contains(words), "{args:?}: {said}");
    }
    assert!(workspace_kinds(&fx).is_empty(), "a refused command records nothing");
}

#[test]
fn a_new_project_has_no_old_run_to_list() {
    let fx = Fx::light_intent();
    assert!(ok(&fx, &["oldrun", "list"]).contains("no run started on the old flow"));
}

#[test]
fn a_state_file_that_cannot_be_written_stops_the_command_with_words() {
    let fx = project();
    fs::create_dir_all(fx.state_dir().join("old-runs.json")).unwrap();
    let o = fx.bf(&["oldrun", "aside", "default/first", "--why", "kept"]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert!(o.all().contains("cannot be written"), "{}", o.all());
    assert!(workspace_kinds(&fx).is_empty());
}

// ---- the stop hook ---------------------------------------------------------------------------------

/// Mark `SESSION` as a main session and tie it to an intent, as the old engine left them.
pub fn tie(fx: &Fx, intent: &str) {
    let state = fx.state_dir();
    fs::create_dir_all(state.join("sessions")).unwrap();
    fs::write(state.join("marked.json"), r#"{"ids":["sess-1"]}"#).unwrap();
    fs::write(
        state.join("sessions/sess-1.json"),
        format!(r#"{{"space":"default","intent":"{intent}"}}"#),
    )
    .unwrap();
}

fn stop(fx: &Fx, event: &str, extra: Value) -> String {
    let mut payload = json!({"session_id": SESSION, "cwd": fx.root, "hook_event_name": "Stop"});
    for (k, v) in extra.as_object().unwrap() {
        payload[k] = v.clone();
    }
    let o = fx.bf_stdin(&fx.root, &["hook", event], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    o.stdout
}

fn blocked(out: &str) -> bool {
    serde_json::from_str::<Value>(out)
        .map(|v| v["decision"] == "block" && v["reason"].as_str().is_some_and(|r| r.contains("default/first")))
        .unwrap_or(false)
}

#[test]
fn the_end_of_a_turn_of_an_old_run_is_told_once_and_the_old_log_stays() {
    let fx = project();
    tie(&fx, "first");
    let before = fs::read(fx.project().log_path()).unwrap();
    let first = stop(&fx, "stop", json!({}));
    assert!(blocked(&first), "{first}");
    assert_eq!(stop(&fx, "stop", json!({})), "", "told a moment ago");
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), before);
}

#[test]
fn every_reason_to_be_silent_prints_nothing() {
    // A second stop in one turn, an agent's stop, and another event.
    let fx = project();
    tie(&fx, "first");
    assert_eq!(stop(&fx, "stop", json!({"stop_hook_active": true})), "");
    assert_eq!(stop(&fx, "stop", json!({"agent_id": "a1", "agent_type": "builder"})), "");
    assert!(!stop(&fx, "ask-answer", json!({})).contains("block"));
    // A session the old engine did not mark, and one tied to nothing.
    let fx = project();
    assert_eq!(stop(&fx, "stop", json!({})), "");
    fs::write(fx.state_dir().join("marked.json"), r#"{"ids":["sess-1"]}"#).unwrap();
    assert_eq!(stop(&fx, "stop", json!({})), "");
    // A run a command dealt with.
    let fx = project();
    tie(&fx, "first");
    let done = bf::oldrun::state::Entry::Done { at: 1 };
    bf::oldrun::state::set(&fx.state_dir(), "default/first", done).unwrap();
    assert_eq!(stop(&fx, "stop", json!({})), "");
    // A run the old engine closed.
    let fx = project();
    tie(&fx, "first");
    old_log(
        &fx,
        &[json!({"kind": "project.init"}), json!({"kind": "run.stop"})],
    );
    assert_eq!(stop(&fx, "stop", json!({})), "");
    // An intent of the new flow.
    let fx = Fx::light_intent();
    tie(&fx, "first");
    assert!(!blocked(&stop(&fx, "stop", json!({}))));
}

// ---- nothing is written to an old run --------------------------------------------------------------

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
        let o = fx.bf(args);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert!(o.all().contains("bf oldrun"), "{args:?}: {}", o.all());
    }
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), before);
}

#[test]
fn the_checklist_names_an_old_run_until_it_is_moved_or_set_aside() {
    let fx = project();
    // In the run itself the command names the run and the way on.
    assert!(ok(&fx, &["next"]).contains("bf oldrun start default/first"));
    let next = ["next", "--intent", "next"];
    let open = ok(&fx, &next);
    assert!(open.contains("The old run default/first is neither migrated"), "{open}");
    assert!(!ok(&fx, &["waiting", "--intent", "next"]).contains("default/first"));
    ok(&fx, &["oldrun", "start", "default/first", "--to", "next"]);
    let moving = ok(&fx, &next);
    assert!(moving.contains("default/first was started at 20"), "{moving}");
    ok(&fx, &["oldrun", "aside", "default/first", "--why", "it is finished"]);
    let after = ok(&fx, &next);
    assert!(!after.contains("is neither migrated"), "{after}");
    assert!(!after.contains("bf oldrun start"), "{after}");
}

#[test]
fn a_run_that_was_made_and_never_used_asks_for_nothing() {
    let fx = Fx::new().old_run_unused();
    assert!(ok(&fx, &["oldrun", "list"]).contains("default/first  empty"));
    assert!(!ok(&fx, &["next", "--intent", "first"]).contains("old run"));
}

#[test]
fn a_run_is_not_moved_to_another_run_of_the_old_flow() {
    let fx = project();
    let log = fx.root.join("factory/spaces/default/intents/next/log");
    fs::create_dir_all(&log).unwrap();
    fs::write(log.join("events.jsonl"), "{\"kind\":\"session.switched\"}\n").unwrap();
    let said = refused(&fx, &["oldrun", "start", "default/first", "--to", "next"]);
    assert!(said.contains("itself a run of the old flow"), "{said}");
    assert!(workspace_kinds(&fx).is_empty());
}

#[test]
fn each_new_item_is_read_back_beside_the_approved_text_of_its_sources() {
    let fx = project();
    let rec = json!({"id": "R-1", "kind": "requirement", "title": "Send it", "text": "Never at night."});
    old_log(
        &fx,
        &[
            json!({"kind": "project.init", "seq": 1}),
            json!({"kind": "gate.open", "seq": 2, "gate": "g", "gate_kind": "idea", "snapshot": {"R-1": {"h": "a", "rec": rec}}}),
            json!({"kind": "gate.approve", "seq": 3, "gate": "g", "quote": "approve"}),
        ],
    );
    let dir = records(&fx, COVERING);
    let run = ["oldrun", "readback", "default/first"];
    let read = |more: &[&'static str]| -> Vec<&str> {
        [&run[..], more, &["--records", dir.as_str()]].concat()
    };
    let all = ok(&fx, &read(&[]));
    assert!(all.contains("A-1 (design.md, line 5): One thing.") && all.contains("2 [text] Never at night."), "{all}");
    let one: Value = serde_json::from_str(&ok(&fx, &[&read(&["A-1"])[..], &["--json"]].concat())).unwrap();
    assert_eq!(one["items"][0]["sources"][0]["units"][1]["text"], "Never at night.", "{one}");
    let said = refused(&fx, &read(&["A-9"]));
    assert!(said.contains("read back A-9"), "{said}");
    // A new promise is read back too, and only files with neither have nothing to read.
    records(&fx, &COVERING.replace(" [R-1 all]\n  pins: R-1 @R-1", "\n  from: new"));
    assert!(ok(&fx, &read(&[])).contains("It says that it is new."));
    records(&fx, "# Ledger\n\n## Counts\n\n- M-1 | machinery | Units.\n  of: unit\n  count: 1\n");
    assert!(ok(&fx, &read(&[])).contains("hold no promise"));
}

/// Run a command whose reader takes 200 bytes and goes away. Gives the exit code and the error text.
fn cut_short(fx: &Fx, args: &[&str]) -> (Option<i32>, String) {
    let home = fx.state_base.parent().unwrap().join("account-home");
    fs::create_dir_all(&home).unwrap();
    let mut child = std::process::Command::new(bin())
        .args(args)
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_TEST_ACCOUNT_HOME", &home)
        .env("HOME", &home)
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("BF_SESSION")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut start = [0; 200];
    let mut out = child.stdout.take().unwrap();
    out.read_exact(&mut start).unwrap();
    drop(out);
    let ended = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&ended.stderr).to_string();
    (ended.status.code(), stderr)
}

/// A reader that stops early, such as `head -c 200`, ends the command quietly: no panic, and the exit code of the
/// command itself.
#[test]
fn a_reader_that_stops_early_ends_the_command_quietly() {
    let fx = project();
    let rec = json!({"id": "R-1", "kind": "requirement", "title": "Long", "text": "Never at night. ".repeat(40_000)});
    old_log(
        &fx,
        &[
            json!({"kind": "project.init", "seq": 1}),
            json!({"kind": "gate.open", "seq": 2, "gate": "g", "gate_kind": "idea", "snapshot": {"R-1": {"h": "a", "rec": rec}}}),
            json!({"kind": "gate.approve", "seq": 3, "gate": "g", "quote": "approve"}),
        ],
    );
    let dir = records(&fx, COVERING);
    let readback = ["oldrun", "readback", "default/first", "--records", dir.as_str()];
    // More than a pipe holds, so the command is still writing when the reader goes away.
    assert!(ok(&fx, &readback).len() > 500_000);
    for more in [&[][..], &["--json"]] {
        let (code, stderr) = cut_short(&fx, &[&readback[..], more].concat());
        assert_eq!(code, Some(0), "{stderr}");
        assert_eq!(stderr, "");
    }
    // A refusal stays one, with nobody there to read it.
    let (code, _) = cut_short(&fx, &["oldrun", "readback", "default/first", "--json"]);
    assert_eq!(code, Some(2));
}

/// Leave a message for the old run in the spool, sealed, as the engine of before left it at the swap.
fn spooled(fx: &Fx, words: &str) -> std::path::PathBuf {
    let p = fx.project();
    let id = bf::turn_spool::put(&p, "human.turn", json!({"text": words, "session": SESSION}), false).unwrap();
    fx.state_dir().join("turns").join(format!("turn-{id}.json"))
}

#[test]
fn a_message_for_an_old_run_in_the_spool_stops_no_command_and_is_reported_with_the_facts() {
    let fx = project();
    let before = fs::read(fx.project().log_path()).unwrap();
    let file = spooled(&fx, "Typed just before the engine was swapped.");
    fx.bf_env(&fx.root, &["human-turn"], &json!({"session_id": "sess-2", "cwd": fx.root,
        "hook_event_name": "UserPromptSubmit", "prompt": "Please call it landing."}).to_string(), &[("BF_TEST_UNTIED", "1")]);
    let new = fx.bf_env(
        &fx.root,
        &["intent", "new", "landing", "--quote", "call it landing"],
        "",
        &[("CLAUDE_CODE_SESSION_ID", "sess-2")],
    );
    assert_eq!(new.code, 0, "{}", new.all());
    assert!(file.exists(), "it stays where it is");
    let facts: Value =
        serde_json::from_str(&ok(&fx, &["oldrun", "facts", "default/first", "--json"])).unwrap();
    assert_eq!(facts["unrecorded"][0]["words"], "Typed just before the engine was swapped.");
    assert_eq!(facts["unrecorded"][0]["sealed"], true);
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), before);
}

#[test]
fn the_prompt_hook_in_a_session_on_an_old_run_says_what_was_passed_over_once() {
    let fx = project();
    tie(&fx, "first");
    spooled(&fx, "Typed just before the engine was swapped.");
    let say = |words: &str| {
        let payload = json!({"session_id": SESSION, "cwd": fx.root, "hook_event_name": "UserPromptSubmit", "prompt": words});
        let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &[("BF_TEST_UNTIED", "1")]);
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    };
    let first = say("Good morning.");
    let v: Value = serde_json::from_str(&first).unwrap_or_else(|e| panic!("{e}: {first}"));
    assert!(v["systemMessage"].as_str().unwrap().contains("never reached its log: 1"), "{first}");
    assert!(!say("And again.").contains("never reached"));
}

#[test]
fn a_message_passed_over_is_said_once_and_is_never_the_humans_word() {
    let fx = project();
    let file = spooled(&fx, "Yes, call it landing.");
    // Its words back no command, and the refusal is about the words, not about a lost message.
    let o = fx.bf_env(
        &fx.root,
        &["intent", "new", "landing", "--quote", "call it landing"],
        "",
        &[("CLAUDE_CODE_SESSION_ID", SESSION)],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.all().contains("has no record"), "{}", o.all());
    // A command whose output nobody may read does not use up the one time it is said.
    assert!(!fx.bf(&["status", "--json"]).all().contains("never reached"));
    let next = ok(&fx, &["next"]);
    assert!(!next.contains("never reached"), "nothing is caught up on an old run: {next}");
    let payload = json!({"session_id": SESSION, "cwd": fx.root, "hook_event_name": "UserPromptSubmit", "prompt": "Hello."});
    let hook = || fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &[("BF_TEST_UNTIED", "1")]).stdout;
    assert!(hook().contains("never reached its log: 1"));
    assert!(!hook().contains("never reached"));
    // A message whose seal does not hold is reported as that.
    let text = fs::read_to_string(&file).unwrap().replace("call it landing", "delete it all");
    fs::write(&file, text).unwrap();
    let facts: Value =
        serde_json::from_str(&ok(&fx, &["oldrun", "facts", "default/first", "--json"])).unwrap();
    assert_eq!(facts["unrecorded"][0]["sealed"], false);
}

#[test]
fn the_humans_words_in_a_session_on_an_old_run_make_the_new_intent_and_move_the_session() {
    let fx = project();
    tie(&fx, "first");
    let before = fs::read(fx.project().log_path()).unwrap();
    let words = "Yes, move this run to the rebuilt engine and call the new one landing.";
    let payload = json!({"session_id": SESSION, "cwd": fx.root, "hook_event_name": "UserPromptSubmit", "prompt": words});
    let said = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(said.code, 0, "{}", said.all());
    for args in [
        &["intent", "new", "landing", "--quote", "call the new one landing"][..],
        &["oldrun", "start", "default/first", "--to", "landing"][..],
    ] {
        let o = fx.bf_env(&fx.root, args, "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    }
    let file = fs::read_to_string(fx.state_dir().join("sessions/sess-1.json")).unwrap();
    assert!(file.contains("\"landing\""), "{file}");
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), before);
    assert_eq!(stop(&fx, "stop", json!({})), "", "the session left the old run");
}


// ---- the whole journey -----------------------------------------------------------------------------

/// Every file of a folder with its bytes.
fn all_files(dir: &std::path::Path, out: &mut std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() {
            all_files(&path, out);
        } else {
            out.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
}

#[test]
fn a_run_is_moved_in_its_own_chat_from_the_start_to_the_humans_yes_and_nothing_of_it_changes() {
    let fx = project();
    approved_log(&fx);
    tie(&fx, "first");
    let p = fx.project();
    let mut before = Default::default();
    for dir in [p.records_dir(), p.log_path().parent().unwrap().to_path_buf()] {
        all_files(&dir, &mut before);
    }
    let say = |words: &str| {
        let payload = json!({"session_id": SESSION, "cwd": fx.root, "hook_event_name": "UserPromptSubmit", "prompt": words});
        let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &[("BF_TEST_UNTIED", "1")]);
        assert_eq!(o.code, 0, "{}", o.all());
    };
    let run = |args: &[&str]| {
        let o = fx.bf_env(&fx.root, args, "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        o.stdout
    };
    assert!(blocked(&stop(&fx, "stop", json!({}))));
    say("Move it, and call the new one landing.");
    run(&["intent", "new", "landing", "--quote", "call the new one landing"]);
    run(&["oldrun", "start", "default/first", "--to", "landing"]);
    // From the start on, the human's messages in this chat belong to the new intent.
    say("Go on with the design.");
    let q = p.clone().with_intent("default", "landing").unwrap();
    let new_log = || fs::read_to_string(q.log_path()).unwrap();
    assert!(new_log().contains("Go on with the design."));
    // The migrator writes the files and checks them, and the gate opens on them.
    fs::create_dir_all(q.records_dir()).unwrap();
    fs::write(q.records_dir().join("design.md"), pinned(&fx, "default/first", COVERING)).unwrap();
    let dir = q.records_dir().to_string_lossy().to_string();
    // Somebody who did not write them reads them.
    read_all(&fx, "default/first", &dir);
    run(&["oldrun", "check", "default/first", "--records", &dir]);
    // The record of Q-1 is gone, so nobody knows which files it names. The gate shows that, and the yes answers it.
    let asked = ask_for_files(&fx);
    assert!(asked.code == 0 && asked.stdout.contains("as D-1"), "{}", asked.all());
    run(&["gate", "open", "design", "--kind", "design"]);
    run(&["page", "set", "gate-design", "https://example.com/pages/design"]);
    // A yes that asks for a change to the page approves nothing here either.
    say("Yes, I approve the design, but please rename the button.");
    let word = ["word", "--quote", "I approve the design", "--gate", "design"];
    let o = fx.bf_env(&fx.root, &word, "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
    assert!(o.code == 2 && o.stderr.contains("\"but please rename the button\""), "{}", o.all());
    say("Yes, I approve the design.");
    run(&word);
    let status = run(&["status"]);
    assert!(!run(&["waiting"]).contains("gate design"), "{status}");
    assert!(new_log().contains("I approve the design"));
    run(&["oldrun", "done", "default/first"]);
    let mut after = Default::default();
    for dir in [p.records_dir(), p.log_path().parent().unwrap().to_path_buf()] {
        all_files(&dir, &mut after);
    }
    assert!(before == after, "the old run's folder changed");
}

#[test]
fn a_run_set_aside_goes_on_the_list_for_the_human() {
    let fx = project();
    let env = [("CLAUDE_CODE_SESSION_ID", SESSION)];
    for args in [
        &["oldrun", "start", "default/first", "--to", "next"][..],
        &["oldrun", "aside", "default/first", "--why", "kept"],
    ] {
        let o = fx.bf_env(&fx.root, args, "", &env);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let o = fx.bf_env(&fx.root, &["waiting"], "", &[env[0]]);
    assert!(o.stdout.contains("D-1"), "{}", o.all());
}

#[test]
fn a_run_set_aside_from_its_own_session_is_filed_where_it_was_started_to() {
    let fx = project();
    let env = [("CLAUDE_CODE_SESSION_ID", SESSION)];
    let start = fx.bf_env(
        &fx.root,
        &["oldrun", "start", "default/first", "--to", "next"],
        "",
        &[],
    );
    assert_eq!(start.code, 0, "{}", start.all());
    let o = fx.bf_env(
        &fx.root,
        &["oldrun", "aside", "default/first", "--why", "kept", "--json"],
        "",
        &env,
    );
    assert_eq!(o.json()["filed"], true, "{}", o.all());
}

#[test]
fn the_log_of_an_old_run_is_never_accepted_or_written_again() {
    let fx = project();
    approved_log(&fx);
    let log = fx.project().log_path();
    let before = fs::read(&log).unwrap();
    fx.human("Accept the log.");
    let said = refused(&fx, &["head", "accept", "--quote", "Accept the log"]);
    assert!(said.contains("old flow"), "{said}");
    assert_eq!(fs::read(&log).unwrap(), before);
}

#[test]
fn a_run_set_aside_with_no_new_intent_goes_on_the_list_with_the_first_command_that_has_one() {
    let fx = project();
    let env = [("CLAUDE_CODE_SESSION_ID", SESSION)];
    tie(&fx, "first");
    let aside = ["oldrun", "aside", "default/first", "--why", "It is finished", "--json"];
    let o = fx.bf_env(&fx.root, &aside, "", &env);
    assert_eq!(o.json()["filed"], false, "{}", o.all());
    let list = || ok(&fx, &["decision", "list", "--intent", "next"]);
    let filed = |text: &str| text.matches("default/first is set aside").count();
    // A command in the old run's own chat has no intent that takes it, and nothing is written there.
    let before = fs::read(fx.project().log_path()).unwrap();
    fx.bf_env(&fx.root, &["next"], "", &env);
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), before);
    // The first command in a new intent files it, with the reason, and none files it again.
    ok(&fx, &["status", "--intent", "next"]);
    let listed = list();
    assert_eq!(filed(&listed), 1, "{listed}");
    ok(&fx, &["status", "--intent", "next"]);
    assert_eq!(filed(&list()), 1);
    let log = fx.project().with_intent("default", "next").unwrap().log_path();
    let log = fs::read_to_string(log).unwrap();
    assert!(log.contains("It is finished"), "{log}");
    assert!(log.contains("bf oldrun start default/first --to INTENT"), "{log}");
}

#[test]
fn a_run_taken_up_again_before_it_was_listed_is_not_listed_as_set_aside() {
    let fx = project();
    let env = [("CLAUDE_CODE_SESSION_ID", SESSION)];
    tie(&fx, "first");
    for args in [
        &["oldrun", "aside", "default/first", "--why", "kept"][..],
        &["oldrun", "start", "default/first", "--to", "next"],
        &["status"],
    ] {
        let o = fx.bf_env(&fx.root, args, "", &env);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    }
    let list = ok(&fx, &["decision", "list", "--intent", "next"]);
    assert!(!list.contains("is set aside"), "{list}");
}

#[test]
fn a_run_that_is_being_moved_stays_named_after_its_records_were_removed() {
    let fx = project();
    approved_log(&fx);
    ok(&fx, &["oldrun", "start", "default/first", "--to", "next"]);
    // Git takes the folder away with the last file in it.
    let records = fx.root.join("factory/records");
    let _ = fs::remove_dir_all(&records);
    assert!(!records.exists());
    let list = ok(&fx, &["oldrun", "list"]);
    assert!(list.contains("default/first  moving"), "{list}");
    let next = ok(&fx, &["next", "--intent", "next"]);
    assert!(next.contains("default/first was started at 20"), "{next}");
}

#[test]
fn an_answer_whose_question_record_is_gone_is_said_wherever_it_is_read() {
    let fx = project();
    approved_log(&fx);
    let question = fx.root.join("factory/records/Q-1.toml");
    fs::create_dir_all(question.parent().unwrap()).unwrap();
    let record = "title = \"How many decimals?\"\n[answer]\nchoice = \"b\"\n[[options]]\nkey = \"b\"\ntext = \"Three\"\n";
    fs::write(&question, record).unwrap();
    let text = COVERING.replace("Yes, it stands.", "Three.");
    let dir = records(&fx, &text);
    let read = || {
        [
            ok(&fx, &["oldrun", "facts", "default/first"]),
            no_gap(&fx, &dir),
            ok(&fx, &["oldrun", "readback", "default/first", "--records", &dir]),
        ]
    };
    let there = read();
    assert!(there[2].contains("* Three") && there[2].contains("How many decimals?"), "{}", there[2]);
    assert!(there.iter().all(|said| !said.contains("cannot be read")), "{there:?}");
    fs::remove_file(&question).unwrap();
    for said in read() {
        assert!(said.contains("Q-1") && said.contains("gone or cannot be read"), "{said}");
    }
    let facts: Value =
        serde_json::from_str(&ok(&fx, &["oldrun", "facts", "default/first", "--json"])).unwrap();
    assert_eq!(facts["answers"][0]["record_missing"], true);
}

#[test]
fn a_promise_in_the_ledger_carries_no_old_id() {
    let fx = project();
    approved_log(&fx);
    let intent = fx.root.join("factory/spaces/default/intents/next");
    let records = intent.join("records");
    fs::create_dir_all(&records).unwrap();
    let ledger = "# Ledger\n\n## Kept\n\n- L-2 | promise | One thing. [R-1 all]\n  pins: R-1 @R-1\n- M-1 | machinery | Units.\n  of: unit\n  count: 1\n- L-1 | answer | Yes.\n  from: Q-1\n";
    fs::write(intent.join("ledger.md"), pinned(&fx, "default/first", ledger)).unwrap();
    let design = |from: &str| {
        let text = format!("# Design\n\n## Promises\n\n- N-1 | promise | One thing.{from}\n");
        fs::write(records.join("design.md"), pinned(&fx, "default/first", &text)).unwrap();
    };
    // The records folder, and the folder of the intent that holds both.
    for dir in [&records, &intent] {
        let dir = dir.to_string_lossy().to_string();
        let check = ["oldrun", "check", "default/first", "--records", &dir];
        design("\n  from: new");
        let said = refused(&fx, &check);
        assert!(said.contains("R-1 (requirement") && said.contains("1 gaps"), "{said}");
        design(" [R-1 all]\n  pins: R-1 @R-1");
        assert!(no_gap(&fx, &dir).contains("accounts for 2 of 2"));
    }
}

#[test]
fn the_facts_say_how_many_lines_of_the_old_log_cannot_be_read() {
    let fx = project();
    approved_log(&fx);
    assert!(!ok(&fx, &["oldrun", "facts", "default/first"]).contains("Lines of the old log"), "none yet");
    let log = fx.project().log_path();
    let mut text = fs::read_to_string(&log).unwrap();
    text.push_str("{\"kind\":\"human.tu\n");
    fs::write(&log, text).unwrap();
    let said = ok(&fx, &["oldrun", "facts", "default/first"]);
    assert!(said.contains("Lines of the old log that cannot be read: 1."), "{said}");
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
    ok(&fx, &["init"]);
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
    let lines = [
        json!({"kind": "project.init"}),
        json!({"kind": "human.turn", "text": "Please call it landing."}),
    ];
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
    let o = fx.bf(&["word", "--intent", "next", "--quote", "call it landing", "--seen"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.all().contains("belongs to the intent first"), "{}", o.all());
}

#[test]
fn a_run_set_aside_is_not_filed_in_an_archived_intent() {
    let fx = project();
    let env = [("CLAUDE_CODE_SESSION_ID", SESSION)];
    tie(&fx, "first");
    fs::create_dir_all(fx.root.join("factory/spaces/default/intents/shut")).unwrap();
    let place = json!({"space": "default", "intent": "shut"});
    bf::context::record::append_many_at(
        &fx.project(),
        bf::events::Place::Workspace,
        vec![("intent.archived".to_string(), place)],
    )
    .unwrap();
    let aside = ["oldrun", "aside", "default/first", "--why", "It is finished"];
    assert_eq!(fx.bf_env(&fx.root, &aside, "", &env).code, 0);
    let filed = |intent: &str| {
        let log = fx.project().with_intent("default", intent).unwrap().log_path();
        let log = fs::read_to_string(log).unwrap_or_default();
        log.matches("default/first is set aside").count()
    };
    ok(&fx, &["status", "--intent", "shut"]);
    assert_eq!(filed("shut"), 0, "nobody sees the list of an archived intent");
    ok(&fx, &["status", "--intent", "next"]);
    assert_eq!((filed("shut"), filed("next")), (0, 1));
}

//! What wakes a lead: the notice that its watch is gone, and the scheduled wake that the session records.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const LEAD: &str = "11111111-aaaa-bbbb-cccc-1234567890ab";
const OTHER: &str = "22222222-aaaa-bbbb-cccc-1234567890ab";
const STOPPED: &str = "yours was stopped from outside";
const ENDED: &str = "No watch runs: yours ended";
const OVERDUE: &str = "The scheduled wake did not come";
const TASK: &str = "the scheduled task that wakes session";

fn job(fx: &Fx, text: &str) {
    let dir = fx.project().layout.jobs_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("door"), text).unwrap();
}

/// A call of `session` at the time that the engine sees `later` minutes from now.
fn call(fx: &Fx, session: &str, later: u64, args: &[&str]) -> Out {
    let now = (bf::util::now_secs() + later * 60).to_string();
    let all = [args, &["--intent", "first"]].concat();
    let env = [("CLAUDE_CODE_SESSION_ID", session), ("BF_TEST_NOW", &now)];
    fx.bf_env(&fx.root, &all, "", &env)
}

fn said(fx: &Fx, later: u64, args: &[&str]) -> String {
    let o = call(fx, LEAD, later, args);
    assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
    o.stdout
}

/// What the start of a prompt hands the session.
fn prompt(fx: &Fx, session: &str, later: u64) -> String {
    let now = (bf::util::now_secs() + later * 60).to_string();
    let payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit", "prompt": "Go on."});
    let env = [("BF_TEST_NOW", now.as_str())];
    let o = fx.bf_env(&fx.root, &["hook", "prompt"], &payload.to_string(), &env);
    assert_eq!(o.code, 0, "{}", o.all());
    o.stdout
}

/// The note of the last watch of the lead.
fn last(fx: &Fx) -> PathBuf {
    let dir = fx.project().intent_state_file("watch");
    dir.join(format!("{LEAD}.last.json"))
}

fn read(file: &PathBuf) -> Value {
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

fn start(fx: &Fx) -> Child {
    start_with(fx, &["--wake", "time"])
}

fn start_with(fx: &Fx, wake: &[&str]) -> Child {
    let child = hermetic(Command::new(bin()))
        .args(["watch", "--minutes", "5", "--intent", "first"])
        .args(wake)
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("CLAUDE_CODE_SESSION_ID", LEAD)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    let runs = || last(fx).is_file() && read(&last(fx))["pid"] == child.id();
    while !runs() {
        assert!(Instant::now() < until, "the watch leaves its note");
        std::thread::sleep(Duration::from_millis(50));
    }
    child
}

fn kill(mut child: Child) {
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn a_watch_that_was_killed_is_told_once_and_again_after_a_quarter_of_an_hour() {
    let fx = Fx::light_intent();
    job(&fx, "Fix the door.\n");
    // One that never watched hears nothing.
    assert!(!prompt(&fx, LEAD, 0).contains("No watch runs"));
    let watch = start(&fx);
    assert!(!prompt(&fx, LEAD, 0).contains("No watch runs"), "it runs");
    kill(watch);
    let told = prompt(&fx, LEAD, 0);
    for part in [STOPPED, "1 open jobs", "`bf watch --wake time`"] {
        assert!(told.contains(part), "{part}: {told}");
    }
    // Once, wherever it is looked at. The data form tells nobody, so it still holds the line.
    for args in [&["next"][..], &["pulse"], &["job", "show", "door"]] {
        assert!(!said(&fx, 1, args).contains(STOPPED), "{args:?}");
        let data: Value = serde_json::from_str(&said(&fx, 1, &[args, &["--json"]].concat())).unwrap();
        assert!(data["wake"].as_str().unwrap().contains(STOPPED), "{args:?}: {data}");
    }
    assert!(!prompt(&fx, LEAD, 14).contains(STOPPED));
    assert!(said(&fx, 16, &["next"]).contains(STOPPED));
    assert!(!said(&fx, 17, &["pulse"]).contains(STOPPED));
    assert!(said(&fx, 32, &["pulse"]).contains(STOPPED));
    assert!(said(&fx, 48, &["job", "show", "door"]).contains(STOPPED));
    // Another session never had that watch. A job that came back or is closed needs none.
    assert!(!prompt(&fx, OTHER, 64).contains("No watch runs"));
    job(&fx, "state: closed\n");
    assert!(!prompt(&fx, LEAD, 64).contains("No watch runs"));
}

#[test]
fn a_watch_that_ended_is_told_when_no_new_one_was_started() {
    let fx = Fx::light_intent();
    job(&fx, "Fix the door.\n");
    said(&fx, 0, &["watch", "--wake", "time", "--minutes", "0"]);
    assert!(!prompt(&fx, LEAD, 4).contains("No watch runs"), "it may be started again");
    assert!(prompt(&fx, LEAD, 6).contains(ENDED));
    // Started again in time, there is nothing to say.
    let watch = start(&fx);
    assert!(!prompt(&fx, LEAD, 30).contains("No watch runs"));
    kill(watch);
}

#[test]
fn a_number_that_another_program_took_is_no_watch() {
    let fx = Fx::light_intent();
    job(&fx, "Fix the door.\n");
    kill(start(&fx));
    // This very program runs under the number, and it did not start when the watch did.
    let mut note = read(&last(&fx));
    note["pid"] = json!(std::process::id());
    note["start"] = json!(note["start"].as_i64().unwrap() - 1000);
    fs::write(last(&fx), note.to_string()).unwrap();
    assert!(prompt(&fx, LEAD, 0).contains(STOPPED));
}

/// The entries for the scheduled task on the cleanup list, by their state.
fn entries(fx: &Fx, state: &str) -> usize {
    let v: Value = serde_json::from_str(&said(fx, 0, &["cleanup", "list", "--json"])).unwrap();
    let rows = v["entries"].as_array().unwrap().iter();
    rows.filter(|e| e["state"] == state && e["target"].as_str().unwrap().starts_with(TASK))
        .count()
}

const SLOW: [&str; 5] = ["watch", "--wake", "slow", "--every", "30"];

fn looks(fx: &Fx, later: u64, minutes: &str) -> String {
    said(fx, later, &[&SLOW[..], &["--minutes", minutes]].concat())
}

#[test]
fn a_watch_has_to_say_what_ends_it() {
    let fx = Fx::light_intent();
    let no = |args: &[&str], part: &str| {
        let o = call(&fx, LEAD, 0, &[&["watch"], args].concat());
        assert_eq!(o.code, 1, "{args:?}: {}", o.all());
        assert!(o.all().contains(part), "{args:?}: {}", o.all());
    };
    for args in [&[][..], &["--minutes", "0"], &["--wake", "always"], &["--wake="]] {
        no(args, "Does something else wake this session by the clock");
        no(args, "it survives a restart of the machine");
    }
    // Both the error and the help say how long the other kind lives, and when to name another time.
    no(&[], "give another `--minutes` where this harness has another limit");
    let help = fx.must(&["watch", "--help"]).stdout;
    assert!(help.contains("lives 100 minutes") && help.contains("limit of two hours"), "{help}");
    no(&["--wake", "slow"], "`--wake slow` needs `--every`");
    for every in ["0", "soon", "-5"] {
        no(&["--wake", "slow", "--every", every], "`--wake slow` needs `--every`");
    }
    no(&["--wake", "time", "--every", "30"], "goes with `--wake slow` alone");
    assert!(!last(&fx).exists(), "none of them started");
}

#[test]
fn a_watch_beside_a_scheduled_task_ends_for_a_slow_place_alone() {
    let fx = Fx::light_intent();
    job(&fx, "Fix the door.\n");
    // Nothing is slow when a short time has passed, and it goes on.
    let mut watch = start_with(&fx, &SLOW[1..]);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(watch.try_wait().unwrap().is_none());
    kill(watch);
    // The end of its life names the scheduled wake. In the other mode it does not.
    let o = looks(&fx, 0, "0");
    assert!(o.contains("nothing is slow. The scheduled wake is the one to act on."), "{o}");
    assert!(!said(&fx, 0, &["watch", "--wake", "time", "--minutes", "0"]).contains("scheduled wake"));
    let o = looks(&fx, 25, "0");
    assert!(o.starts_with("Slow in the build: Nothing has moved") || o.contains("\nSlow in the build: Nothing has moved"), "{o}");
}

#[test]
fn a_scheduled_wake_that_did_not_come_is_told_at_the_next_prompt() {
    let fx = Fx::light_intent();
    job(&fx, "Fix the door.\n");
    looks(&fx, 0, "0");
    // The watch lived its life, and the task wakes the session: nothing is gone.
    assert!(!said(&fx, 40, &["next"]).contains("No watch runs"));
    assert_eq!(prompt(&fx, LEAD, 30).trim(), "");
    // From one prompt to the next no longer than the interval and a quarter of an hour.
    assert!(!prompt(&fx, LEAD, 74).contains(OVERDUE));
    let told = prompt(&fx, LEAD, 120);
    assert!(told.contains(OVERDUE) && told.contains("every 30 minutes"), "{told}");
    assert!(!told.contains("No watch runs"), "{told}");
    assert!(!prompt(&fx, LEAD, 121).contains(OVERDUE), "once");
    // One that is killed is told all the same, with the command as the session had it.
    kill(start_with(&fx, &SLOW[1..]));
    let told = prompt(&fx, LEAD, 0);
    assert!(told.contains(STOPPED), "{told}");
    assert!(told.contains("`bf watch --wake slow --every 30`"), "{told}");
    // Without an open job nothing is told, and a watch for the time makes the engine forget the task.
    job(&fx, "state: closed\n");
    assert!(!prompt(&fx, LEAD, 400).contains(OVERDUE));
    job(&fx, "Fix the door.\n");
    said(&fx, 0, &["watch", "--wake", "time", "--minutes", "0"]);
    assert!(!prompt(&fx, LEAD, 500).contains(OVERDUE));
}

#[test]
fn the_last_closed_job_puts_the_scheduled_task_on_the_cleanup_list_once() {
    let fx = Fx::light_intent();
    job(&fx, "Fix the door.\n");
    looks(&fx, 0, "0");
    assert_eq!(entries(&fx, "left"), 0, "a job is open");
    job(&fx, "state: closed\n");
    prompt(&fx, LEAD, 0);
    assert_eq!(entries(&fx, "left"), 1);
    said(&fx, 0, &["next"]);
    assert_eq!(entries(&fx, "left"), 1, "one entry");
    // Another job and another watch: the one entry goes on standing for the task.
    job(&fx, "Fix the door again.\n");
    looks(&fx, 0, "0");
    job(&fx, "state: closed\n");
    assert_eq!(entries(&fx, "left"), 1);
    // Closing it says that the task is ended.
    said(&fx, 0, &["cleanup", "done", "C-1"]);
    assert_eq!((entries(&fx, "left"), entries(&fx, "done")), (0, 1));
    job(&fx, "Fix the door.\n");
    assert!(!prompt(&fx, LEAD, 500).contains(OVERDUE));
    // A task that is set for a later job is another one.
    looks(&fx, 0, "0");
    job(&fx, "state: closed\n");
    assert_eq!((entries(&fx, "left"), entries(&fx, "done")), (1, 1));
}

#[test]
fn a_machine_without_the_key_keeps_the_same_notes_in_the_project() {
    let fx = Fx::light_intent();
    job(&fx, "Fix the door.\n");
    let state = tempfile::tempdir().unwrap();
    let state = state.path().to_string_lossy().to_string();
    let at = |later: u64, args: &[&str]| {
        let now = (bf::util::now_secs() + later * 60).to_string();
        let env = [("BF_STATE_HOME", state.as_str()), ("CLAUDE_CODE_SESSION_ID", LEAD), ("BF_TEST_NOW", &now)];
        let o = fx.bf_env(&fx.root, &[args, &["--intent", "first"]].concat(), "", &env);
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    };
    at(0, &["watch", "--wake", "time", "--minutes", "0"]);
    assert!(at(6, &["next"]).contains(ENDED));
    at(0, &[&SLOW[..], &["--minutes", "0"]].concat());
    assert!(!at(60, &["next"]).contains(ENDED));
    job(&fx, "state: closed\n");
    assert!(at(0, &["cleanup", "list"]).contains(TASK));
}

/// Whatever ended the watch, its text says to look for a rule worth keeping.
#[test]
fn every_wake_text_asks_for_rules_worth_keeping() {
    let fx = Fx::light_intent();
    let asks = "worth keeping as a rule, and if so propose it now with its level";
    let time = said(&fx, 0, &["watch", "--wake", "time", "--minutes", "0"]);
    assert!(time.contains("The time is up") && time.contains(asks), "{time}");
    job(&fx, "Fix the door.\n");
    let silent = said(&fx, 25, &["watch", "--wake", "time", "--minutes", "0"]);
    assert!(silent.contains("Nothing has moved") && silent.contains(asks), "{silent}");
    let again = said(&fx, 25, &["watch", "--wake", "time", "--minutes", "0"]);
    assert!(again.contains("Told before and still so") && again.contains(asks), "{again}");
    let data: Value = serde_json::from_str(&said(&fx, 0, &["watch", "--wake", "time", "--minutes", "0", "--json"])).unwrap();
    assert!(data["next"].as_str().unwrap().contains(asks), "{data}");
}

/// `bf next` as the harness runs it in the session of the lead: by itself, or by an agent of this type.
fn next_of(fx: &Fx, agent: &str, more: &[&str]) -> Out {
    let args = [&["next", "--intent", "first"], more].concat();
    let mut call = json!({"session_id": LEAD, "cwd": fx.root.to_string_lossy(), "tool_name": "Bash",
        "hook_event_name": "PreToolUse", "tool_use_id": "t-1",
        "tool_input": {"command": format!("bf {}", args.join(" "))}});
    if !agent.is_empty() {
        call["agent_id"] = json!("a-1");
        call["agent_type"] = json!(agent);
    }
    let seen = fx.bf_stdin(&fx.root, &["guard"], &call.to_string());
    assert_eq!(seen.code, 0, "{}", seen.all());
    let o = fx.bf_env(&fx.root, &args, "", &[("CLAUDE_CODE_SESSION_ID", LEAD)]);
    assert_eq!(o.code, 0, "{}", o.all());
    call["hook_event_name"] = json!("PostToolUse");
    fx.bf_stdin(&fx.root, &["hook", "post-tool"], &call.to_string());
    o
}

/// An agent runs in the session of its lead, and what only a lead is told does not reach it.
#[test]
fn the_sentences_for_a_lead_go_to_no_agent_and_no_session_under_another() {
    let fx = Fx::light_intent();
    job(&fx, "Fix the door.\n");
    let brief = json!({"session_id": OTHER, "cwd": fx.root.to_string_lossy(),
        "prompt": "Task (from the session that started this one):\n\nBuild the parser."});
    fx.bf_stdin(&fx.root, &["human-turn"], &brief.to_string());
    kill(start(&fx));
    let lines = [
        "Propose a rule the moment you see one",
        "You own how the work runs.",
        "Decide how heavy the checks are",
        "Checks fit the change",
        "A watch does not last",
        "a build runs with no watch",
        STOPPED,
    ];
    let none = |who: &str, text: String, but: &str| {
        for line in lines {
            assert!(!text.contains(line), "{who}: {line}: {text}");
        }
        assert!(text.contains(but), "{who}: {text}");
    };
    for more in [&[][..], &["--json"]] {
        none("agent", next_of(&fx, "implementer", more).stdout, "");
        none("migrator", next_of(&fx, "migrator", more).stdout, "You move an old run.");
        none("worker", call(&fx, OTHER, 0, &[&["next"], more].concat()).stdout, "");
    }
    // The agents took no word from the lead, which still hears that its watch is gone.
    for more in [&["--json"][..], &[]] {
        let text = next_of(&fx, "", more).stdout;
        for line in lines {
            assert!(text.contains(line), "{line}: {text}");
        }
    }
}

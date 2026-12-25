//! A machine without the project's key is a reader: it reads, writes only its own file of lines without a
//! seal, and gets one "no" for every sealed act. A clone here is a copy of the project with a state folder
//! that holds nothing.

use crate::common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};

const NO_KEY: &str = "does not hold the project's key";

/// A project as a real one is: its workspace log holds a line, as every `bf intent new` leaves one.
fn with_workspace_log() -> Fx {
    let fx = Fx::light_intent();
    let line = ("workspace.note".to_string(), serde_json::json!({"text": "a line"}));
    bf::context::record::append_many_at(&fx.project(), bf::events::Place::Workspace, vec![line]).unwrap();
    fx
}

struct Clone {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    state: PathBuf,
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        // The local folder is never cloned.
        if e.file_name() == ".bf" {
            continue;
        }
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy(&e.path(), &target);
        } else {
            fs::copy(e.path(), target).unwrap();
        }
    }
}

fn clone_of(fx: &Fx) -> Clone {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("clone");
    let state = tmp.path().join("state");
    copy(&fx.root, &root);
    fs::create_dir_all(&state).unwrap();
    Clone {
        _tmp: tmp,
        root,
        state,
    }
}

fn run(fx: &Fx, c: &Clone, args: &[&str]) -> Out {
    feed(fx, c, args, "")
}

fn feed(fx: &Fx, c: &Clone, args: &[&str], stdin: &str) -> Out {
    let state = c.state.to_string_lossy().to_string();
    // A fresh clone has no current intent: its commands name it.
    let mut all = args.to_vec();
    let intent = fx.project().layout.intent.clone().unwrap_or_default();
    if !matches!(args.first(), Some(&"human-turn" | &"hook" | &"guard" | &"init")) {
        let at = all.iter().position(|a| *a == "--").unwrap_or(all.len());
        all.insert(at, "--intent");
        all.insert(at + 1, &intent);
    }
    fx.bf_env(&c.root, &all, stdin, &[("BF_STATE_HOME", &state)])
}

fn ok(o: Out) -> Out {
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

/// Bring the clone's own files to the key machine, as a sync would.
fn bring(fx: &Fx, c: &Clone) {
    let dir = fx.project().layout.intent_git().join("from");
    let rel = dir.strip_prefix(&fx.project().root).unwrap().to_path_buf();
    copy(&c.root.join(rel), &dir);
}

fn add_decision(fx: &Fx, c: &Clone, what: &str) -> Out {
    ok(run(
        fx,
        c,
        &[
            "decision",
            "add",
            "--important",
            "--what",
            what,
            "--why",
            "it was needed",
            "--undo",
            "take it back",
            "--redo-cost",
            "an hour",
        ],
    ))
}

fn add_cleanup(fx: &Fx, c: &Clone) -> Out {
    ok(run(
        fx,
        c,
        &[
            "cleanup",
            "add",
            "build",
            "/tmp/b",
            "--why",
            "a build folder",
        ],
    ))
}

fn key_of(out: &str) -> String {
    let at = out.find("from-").expect("an id without a seal");
    out[at..at + "from-".len() + 8].to_string()
}

#[test]
fn what_reads_works_and_says_at_the_top_that_the_key_is_not_here() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let o = ok(run(&fx, &c, &["progress"]));
    assert_eq!(o.stdout.lines().count(), 1, "{}", o.all());
    assert!(o.stdout.contains("not checked here"), "{}", o.all());
    for args in [
        &["status"][..],
        &["next"],
        &["waiting"],
        &["gate", "list"],
        &["decision", "list"],
        &["cleanup", "list"],
        &["cleanup"],
        &["page", "list"],
        &["oldrun", "list"],
        &["verify", "show"],
        &["ledger"],
        &["log"],
        &["policy"],
        &["job", "list"],
    ] {
        let o = ok(run(&fx, &c, args));
        assert!(o.stdout.contains(NO_KEY), "{args:?}: {}", o.all());
    }
    let o = ok(run(&fx, &c, &["hooks", "list"]));
    assert!(o.stdout.contains("no entries. (not checked here)"), "{}", o.all());
    let o = ok(run(&fx, &c, &["doctor"]));
    assert!(o.stdout.contains("it is a reader"), "{}", o.all());
    let o = ok(run(&fx, &c, &["judge", "mode"]));
    assert!(o.stdout.contains(NO_KEY), "{}", o.all());
}

#[test]
fn every_sealed_act_gets_the_one_no() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    for args in [
        &["word", "--quote", "go", "--seen"][..],
        &["gate", "open", "plan", "--kind", "design"],
        &["gate", "approve", "plan", "--quote", "go"],
        &["verify", "start"],
        &["verify", "record"],
        &["verdict", "ask"],
        &["change", "file", "N-1"],
        &["hooks", "add"],
        &["judge", "mode", "strict"],
        &["intent", "new", "x"],
        &["page", "set", "gate-plan", "https://example.com/x"],
        &["oldrun", "start", "default/old", "--to", "x"],
        &["oldrun", "done", "default/old"],
        &["oldrun", "ask", "default/old", "--records", "x"],
        &["oldrun", "clear", "default/old", "N-1", "--records", "x", "--why", "x"],
        &["oldrun", "read", "default/old", "--records", "x", "--token", "t", "--file", "f"],
        &["oldrun", "aside", "default/old", "--why", "x"],
        &["decision", "redone", "D-1"],
        &["hooks", "remove", "H-1"],
    ] {
        let o = run(&fx, &c, args);
        assert_ne!(o.code, 0, "{args:?}: {}", o.all());
        assert!(o.all().contains("the act is sealed"), "{args:?}: {}", o.all());
    }
}

#[test]
fn a_decision_and_a_cleanup_entry_land_in_an_own_file_and_show_in_both_lists() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let second = clone_of(&fx);
    add_decision(&fx, &c, "used the small library");
    let added = add_cleanup(&fx, &c);
    add_decision(&fx, &second, "skipped the slow path");

    let list = ok(run(&fx, &c, &["decision", "list"]));
    assert!(
        list.stdout.contains("used the small library") && list.stdout.contains("not sealed"),
        "{}",
        list.all()
    );
    let clean = ok(run(&fx, &c, &["cleanup", "list"]));
    assert!(clean.stdout.contains(&key_of(&added.stdout)), "{}", clean.all());
    assert!(clean.stdout.contains("on this machine"), "{}", clean.all());

    bring(&fx, &c);
    bring(&fx, &second);
    let dir = fx.project().layout.intent_git().join("from");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    let o = ok(fx.bf(&["decision", "list"]));
    assert!(o.stdout.contains("used the small library"), "{}", o.all());
    assert!(o.stdout.contains("skipped the slow path"), "{}", o.all());
    assert!(!o.stdout.contains(NO_KEY), "{}", o.all());
    let o = ok(fx.bf(&["cleanup", "list"]));
    assert!(o.stdout.contains("on the machine"), "{}", o.all());
    ok(fx.bf(&["log", "--verify"]));
}

#[test]
fn seen_covers_the_lines_as_shown_and_a_later_line_is_open_again() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    add_decision(&fx, &c, "used the small library");
    bring(&fx, &c);
    // A word about the list needs a gate to have been opened.
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(
        p.records_dir().join("design.md"),
        "# Design\n\napprove: rule\n\n- N-1 | promise | It works.\n",
    )
    .unwrap();
    ok(fx.bf(&["gate", "open", "plan", "--kind", "design"]));
    ok(fx.bf(&["page", "set", "gate-plan", "https://example.com/x"]));
    ok(fx.human("I have seen the list"));
    ok(fx.bf(&["word", "--quote", "I have seen the list", "--seen"]));
    let o = ok(fx.bf(&["decision", "list"]));
    assert!(!o.stdout.contains("used the small library"), "{}", o.all());

    add_decision(&fx, &c, "cut the second screen");
    bring(&fx, &c);
    let o = ok(fx.bf(&["decision", "list"]));
    assert!(o.stdout.contains("cut the second screen"), "{}", o.all());
    assert!(!o.stdout.contains("used the small library"), "{}", o.all());
}

/// The list shows the line, the human has it redone, and nothing shows it again: the word on the list names it
/// as not shown.
#[test]
fn a_redone_line_without_a_seal_that_was_not_shown_again_is_named_as_open() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    add_decision(&fx, &c, "used the small library");
    bring(&fx, &c);
    let id = key_of(&ok(fx.in_harness("", &["decision", "list"])).stdout);
    ok(fx.human(&format!("Redo {id}.")));
    ok(fx.bf(&["word", "--quote", &format!("Redo {id}"), "--redo", &id]));
    ok(fx.bf(&["decision", "redone", &id]));
    ok(fx.bf(&[
        "decision", "add", "--important", "--what", "One table.", "--why", "Less code.",
        "--undo", "Split it.", "--redo-cost", "An hour.",
    ]));
    // Nothing showed either of them since.
    ok(fx.human("I saw it all."));
    let o = fx.bf(&["word", "--quote", "I saw it all", "--seen"]);
    assert_eq!(o.code, 2, "nothing was shown: {}", o.all());
    assert!(o.all().contains(&id), "{}", o.all());
    ok(fx.in_harness("", &["decision", "list"]));
    ok(fx.human("Now I saw it all."));
    ok(fx.bf(&["word", "--quote", "Now I saw it all", "--seen"]));
    let o = ok(fx.bf(&["decision", "list"]));
    assert!(!o.stdout.contains(&id) && !o.stdout.contains("One table"), "{}", o.all());
}

#[test]
fn a_line_without_a_seal_never_closes_a_sealed_entry() {
    let fx = with_workspace_log();
    ok(fx.bf(&[
        "cleanup",
        "add",
        "build",
        "/tmp/a",
        "--why",
        "the key machine's build",
    ]));
    let c = clone_of(&fx);
    let o = run(&fx, &c, &["cleanup", "done", "C-1"]);
    assert!(o.all().contains("the act is sealed"), "{}", o.all());

    // A line written by hand that tries it is shown and changes nothing.
    let added = add_cleanup(&fx, &c);
    let dir = fx.project().layout.intent_git().join("from");
    bring(&fx, &c);
    fs::write(
        dir.join("someone.elsewhere.jsonl"),
        "{\"v\":1,\"act\":\"cleanup.removed\",\"who\":\"someone\",\"machine\":\"x\",\"data\":{\"key\":\"C-1\"}}\n",
    )
    .unwrap();
    let o = ok(fx.bf(&["cleanup", "list"]));
    assert!(o.stdout.contains("tries to close C-1"), "{}", o.all());

    // The key machine closes an entry without a seal only with a sentence of why.
    let key = key_of(&added.stdout);
    let o = fx.bf(&["cleanup", "done", &key]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    ok(fx.bf(&["cleanup", "done", &key, "--why", "that machine is gone"]));
    let o = ok(fx.bf(&["cleanup", "list", "--json"]));
    let v: serde_json::Value = serde_json::from_str(&o.stdout).unwrap();
    let state = |k: &str| {
        v["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["key"] == k)
            .unwrap()["state"]
            .clone()
    };
    assert_eq!(state(&key), "done");
    assert_eq!(state("C-1"), "left");
}

#[test]
fn a_session_closes_what_it_added_itself() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let key = key_of(&add_cleanup(&fx, &c).stdout);
    ok(run(&fx, &c, &["cleanup", "done", &key]));
    let o = ok(run(&fx, &c, &["cleanup", "list", "--json"]));
    assert!(o.stdout.contains("\"done\""), "{}", o.all());
}

#[test]
fn a_check_gives_a_receipt_without_a_seal() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let o = ok(run(&fx, &c, &["verify", "run", "builds", "--", "true"]));
    assert!(o.stdout.contains("carries no seal"), "{}", o.all());
    let dir = fx.project().receipts_dir();
    let rel = dir.strip_prefix(&fx.project().root).unwrap().to_path_buf();
    let receipt = fs::read_dir(c.root.join(rel))
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("from-"))
        .expect("the reader's receipt");
    let text = fs::read_to_string(receipt.path()).unwrap();
    assert!(text.contains("sealed = false"), "{text}");
    assert!(!text.contains("seal = "), "{text}");
}

#[test]
fn the_hooks_end_well_record_nothing_and_deny_nothing() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let log = fx.project().log_path();
    let rel = log.strip_prefix(&fx.project().root).unwrap().to_path_buf();
    let before = fs::read_to_string(c.root.join(&rel)).unwrap();
    let cwd = c.root.to_string_lossy().to_string();
    let prompt = serde_json::json!({"session_id": "s", "cwd": cwd, "prompt": "hello",
        "hook_event_name": "UserPromptSubmit"});
    let o = ok(feed(&fx, &c, &["human-turn"], &prompt.to_string()));
    assert_eq!(o.stdout.trim(), "", "{}", o.all());
    let stop = serde_json::json!({"session_id": "s", "cwd": cwd});
    let o = ok(feed(&fx, &c, &["hook", "stop"], &stop.to_string()));
    assert_eq!(o.stdout.trim(), "", "{}", o.all());
    let call = serde_json::json!({"session_id": "s", "cwd": cwd, "tool_name": "Write",
        "tool_input": {"file_path": c.root.join("factory/records/x.md"), "content": "x"}});
    let o = ok(feed(&fx, &c, &["guard", "--root", &cwd], &call.to_string()));
    assert!(!o.stdout.contains("deny"), "{}", o.all());
    assert_eq!(fs::read_to_string(c.root.join(&rel)).unwrap(), before);
}

#[test]
fn init_makes_no_second_key_unless_asked() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let id = fx.project().config.project_id.clone();
    let key = c.state.join("blackfactory").join(&id).join("key");
    let o = ok(run(&fx, &c, &["init"]));
    assert!(o.stdout.contains("No key was made"), "{}", o.all());
    assert!(!key.exists() && !c.state.join(&id).join("key").exists());
    let o = ok(run(&fx, &c, &["init", "--new-key"]));
    assert!(o.stdout.contains("no longer checked"), "{}", o.all());
    let o = ok(run(&fx, &c, &["doctor", "--help"]));
    assert!(!o.stdout.is_empty());
}

#[test]
fn a_reader_never_calls_a_log_broken_for_the_lack_of_the_key() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let o = run(&fx, &c, &["log", "--verify"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("says nothing about the log"), "{}", o.all());
    assert!(!o.all().contains("broken"), "{}", o.all());
    let o = ok(run(&fx, &c, &["log"]));
    let events: Vec<&str> = o.stdout.lines().filter(|l| l.contains("human.turn")).collect();
    assert!(!events.is_empty(), "{}", o.all());
    assert!(events.iter().all(|l| l.contains("not checked here")), "{}", o.all());
}

#[test]
fn a_gate_and_its_facts_read_on_a_reader_say_they_were_not_checked() {
    let fx = with_workspace_log();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), "# D\n\n- N-1 | promise | It works.\n").unwrap();
    ok(fx.bf(&["gate", "open", "plan", "--kind", "design"]));
    let c = clone_of(&fx);
    let o = ok(run(&fx, &c, &["gate", "show", "plan"]));
    for l in o.stdout.lines().skip(1).filter(|l| !l.starts_with("space:")) {
        assert!(l.contains("not checked here"), "{l}");
    }
    let o = ok(run(&fx, &c, &["gate", "show", "plan", "--json"]));
    let v: serde_json::Value = serde_json::from_str(&o.stdout).unwrap();
    assert_eq!(v["checked"], false);
}

#[test]
fn a_line_of_an_unknown_version_is_left_out_with_one_sentence() {
    let fx = with_workspace_log();
    let dir = fx.project().layout.intent_git().join("from");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.b.jsonl"), "{\"v\":9,\"act\":\"x\"}\n").unwrap();
    for args in [&["cleanup", "list"][..], &["decision", "list"], &["status"], &["next"]] {
        let o = ok(fx.bf(args));
        assert!(o.stdout.contains("another format version"), "{args:?}: {}", o.all());
    }
}

#[test]
fn the_guard_denies_nothing_on_a_reader_whose_files_do_not_parse() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let cwd = c.root.to_string_lossy().to_string();
    let call = serde_json::json!({"session_id": "s", "cwd": cwd, "tool_name": "Bash",
        "tool_input": {"command": "ls"}});
    // One file after the other, and at last a config that names no project.
    for (file, text) in [
        (bf::store::layout::policy_file(&c.root), "[broken\n"),
        (bf::store::layout::workspace_file(&c.root), "[broken\n"),
        (bf::store::layout::config_file(&c.root), "project = \n"),
    ] {
        fs::write(&file, text).unwrap();
        let o = ok(feed(&fx, &c, &["guard", "--root", &cwd], &call.to_string()));
        assert!(!o.stdout.contains("deny"), "{}: {}", file.display(), o.all());
    }
}

#[test]
fn an_empty_key_file_is_no_key() {
    let fx = with_workspace_log();
    let key = fx.project().key_path();
    fs::write(&key, "").unwrap();
    let o = ok(fx.bf(&["init", "--new-key"]));
    assert!(o.stdout.contains("bf head accept"), "{}", o.all());
    assert!(!fs::read_to_string(&key).unwrap().trim().is_empty());
}

#[test]
fn a_cleanup_key_that_looks_like_one_without_a_seal_is_refused() {
    let fx = with_workspace_log();
    let o = fx.bf(&["cleanup", "add", "build", "/tmp/a", "--why", "x", "--key", "from-1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
}

#[test]
fn after_a_new_key_the_human_takes_both_logs_and_the_work_goes_on() {
    let fx = with_workspace_log();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), "# D\n\n- N-1 | promise | It works.\n").unwrap();
    fs::remove_file(p.key_path()).unwrap();
    let o = ok(fx.bf(&["init", "--new-key"]));
    assert!(o.stdout.contains("bf head accept"), "{}", o.all());
    let o = fx.bf(&["gate", "open", "plan", "--kind", "design"]);
    assert_eq!(o.code, 2, "{}", o.all());
    ok(fx.human("Yes, take the log."));
    let o = ok(fx.bf(&["head", "accept", "--quote", "take the log"]));
    assert!(o.stdout.contains("workspace log too"), "{}", o.all());
    ok(fx.bf(&["log", "--verify"]));
    ok(fx.bf(&["gate", "open", "plan", "--kind", "design"]));
    ok(fx.bf(&["page", "set", "gate-plan", "https://example.com/x"]));
    ok(fx.human("Yes, I approve the plan."));
    ok(fx.bf(&["gate", "approve", "plan", "--quote", "I approve the plan"]));
}

#[test]
fn the_human_is_told_of_the_list_when_only_lines_without_a_seal_are_open() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    ok(fx.human("I am leaving for the day."));
    ok(fx.bf(&["word", "--quote", "leaving for the day", "--absent"]));
    add_decision(&fx, &c, "used the small library");
    bring(&fx, &c);
    ok(fx.human("Stop treating me as gone."));
    let o = ok(fx.bf(&["word", "--quote", "as gone", "--back"]));
    assert!(o.stdout.contains("Show the list first"), "{}", o.all());
}

#[test]
fn a_redo_of_a_line_without_a_seal_stands_until_it_is_recorded() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let key = key_of(&add_decision(&fx, &c, "used the small library").stdout);
    bring(&fx, &c);
    ok(fx.human("Redo the library choice."));
    ok(fx.bf(&["word", "--quote", "Redo the library choice", "--redo", &key]));
    let o = ok(fx.bf(&["next"]));
    assert!(o.stdout.contains(&format!("redo {key}")), "{}", o.all());
    ok(fx.bf(&["decision", "redone", &key]));
    let o = ok(fx.in_harness("", &["decision", "list"]));
    assert!(o.stdout.contains("used the small library"), "{}", o.all());
    ok(fx.human("Good, keep the library."));
    ok(fx.bf(&["word", "--quote", "keep the library", "--keep", &key]));
    let o = ok(fx.bf(&["decision", "list"]));
    assert!(!o.stdout.contains("used the small library"), "{}", o.all());
}

/// A session with no intent, as on a machine whose state folder is gone: nothing is tied by hand.
#[test]
fn after_a_new_key_a_session_with_no_intent_can_repair_the_workspace_and_choose_one() {
    let fx = with_workspace_log();
    fs::remove_dir_all(fx.project().state_dir()).unwrap();
    let env = [("BF_TEST_UNTIED", "1"), ("BF_SESSION", "fresh-1")];
    let bf = |args: &[&str]| fx.bf_env(&fx.root, args, "", &env);
    let say = |text: &str| {
        let payload = serde_json::json!({"session_id": "fresh-1", "cwd": fx.root.to_string_lossy(),
            "hook_event_name": "UserPromptSubmit", "prompt": text});
        ok(fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &env));
    };
    ok(bf(&["init", "--new-key"]));
    say("Take the logs.");
    let o = bf(&["head", "accept", "--quote", "words nobody typed"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = ok(bf(&["head", "accept", "--quote", "Take the logs"]));
    assert!(o.stdout.contains("bf intent use"), "{}", o.all());
    // One message is one decision, and a log that verifies is not taken again.
    let o = bf(&["head", "accept", "--quote", "Take the logs"]);
    assert_eq!(o.code, 2, "{}", o.all());
    say("Use the intent first.");
    ok(bf(&["intent", "use", "first", "--quote", "Use the intent first"]));
    say("Take the log.");
    ok(bf(&["head", "accept", "--quote", "Take the log"]));
    ok(bf(&["log", "--verify"]));
    ok(bf(&["next"]));
}

#[test]
fn a_reader_does_not_say_that_a_path_of_the_key_machine_is_gone() {
    let fx = with_workspace_log();
    ok(fx.bf(&["cleanup", "add", "build", "/tmp/not-here-at-all", "--why", "a build"]));
    let c = clone_of(&fx);
    let o = ok(run(&fx, &c, &["cleanup"]));
    assert!(o.stdout.contains("/tmp/not-here-at-all"), "{}", o.all());
    assert!(!o.stdout.contains("is gone"), "{}", o.all());
}

#[test]
fn the_setup_script_is_printed_bare_on_a_clone_without_the_key() {
    let fx = Fx::new();
    let c = clone_of(&fx);
    let state = c.state.to_string_lossy().to_string();
    let o = ok(fx.bf_env(&c.root, &["cloud", "setup"], "", &[("BF_STATE_HOME", &state)]));
    assert!(o.stdout.starts_with("#!/bin/sh\n"), "{}", o.all());
}

#[test]
fn the_data_and_the_lines_of_a_reader_say_that_no_seal_was_checked() {
    let fx = with_workspace_log();
    ok(fx.bf(&["page", "set", "plan", "https://example.com/pages/plan"]));
    let o = ok(fx.bf(&["page", "list", "--json"]));
    let v = o.items();
    assert_eq!(v[0]["checked"], true, "{v}");
    let c = clone_of(&fx);
    for args in [&["page", "list", "--json"][..], &["log", "--json"]] {
        let o = ok(run(&fx, &c, args));
        let v = o.items();
        let rows = v.as_array().unwrap();
        assert!(!rows.is_empty(), "{args:?}");
        assert!(rows.iter().all(|r| r["checked"] == false), "{args:?}: {v}");
    }
    let o = ok(run(&fx, &c, &["audit", "--json"]));
    let v: serde_json::Value = serde_json::from_str(&o.stdout).unwrap();
    assert_eq!(v["checked"], false);
    let o = ok(run(&fx, &c, &["audit"]));
    let day = |l: &&str| l.starts_with("20");
    assert!(o.stdout.lines().filter(day).count() > 0, "{}", o.all());
    assert!(o.stdout.lines().filter(day).all(|l| l.contains("not checked here")), "{}", o.all());
}

/// The log of the workspace, read by a session in a clone that works on no intent.
#[test]
fn a_reader_with_no_intent_reads_the_workspace_log_and_is_told_to_name_one() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let state = c.state.to_string_lossy().to_string();
    let env = [("BF_STATE_HOME", state.as_str()), ("BF_SESSION", "s-reader"), ("BF_TEST_UNTIED", "1")];
    let o = ok(fx.bf_env(&c.root, &["log"], "", &env));
    let line = o.stdout.lines().find(|l| l.contains("workspace.note")).expect("the line");
    assert!(line.contains("not checked here"), "{line}");
    let o = fx.bf_env(&c.root, &["cleanup", "list"], "", &env);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("--intent NAME"), "{}", o.all());
    assert!(!o.all().contains("bf intent use"), "{}", o.all());
}

#[test]
fn a_receipt_of_a_reader_proves_nothing_on_the_key_machine() {
    let fx = with_workspace_log();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), "# D\n\n- N-1 | promise | It works.\n").unwrap();
    let c = clone_of(&fx);
    ok(run(&fx, &c, &["verify", "run", "builds", "--", "true"]));
    let rel = p.receipts_dir().strip_prefix(&p.root).unwrap().to_path_buf();
    copy(&c.root.join(&rel), &p.receipts_dir());
    let file = fs::read_dir(p.receipts_dir())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|f| f.file_name().unwrap().to_string_lossy().starts_with("from-"))
        .expect("the receipt was brought");
    let id = file.file_stem().unwrap().to_string_lossy().to_string();
    let who = |s: &str| bf::context::caller::Caller {
        session: s.into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    let mut cx = bf::statecache::Cx::new(&p);
    let s = bf::verify::start::start(&mut cx, &who("asker"), &[]).unwrap();
    let results = c.state.join("results.md");
    fs::write(&results, format!("- N-1 | pass | It works.\n  receipts: {id}\n")).unwrap();
    let handed = bf::verify::record::Handed {
        token: &s.token,
        file: &results,
        dirs: &[fx.root.display().to_string()],
    };
    let mut cx = bf::statecache::Cx::new(&p);
    let done = bf::verify::record::record(&mut cx, &who("verifier"), &handed).unwrap();
    assert!(!done.passing, "{done:?}");
    assert_eq!(done.failed, ["N-1"]);
    assert!(done.why.iter().any(|w| w.contains(&id)), "{done:?}");
}

/// What a reader runs with the words of its session, or with none.
fn as_session(fx: &Fx, c: &Clone, session: &str, args: &[&str]) -> Out {
    let state = c.state.to_string_lossy().to_string();
    let mut env = vec![("BF_STATE_HOME", state.as_str()), ("BF_TEST_UNTIED", "1")];
    if !session.is_empty() {
        env.extend([("BF_SESSION", session), ("CLAUDE_CODE_SESSION_ID", session)]);
    }
    fx.bf_env(&c.root, args, "", &env)
}

#[test]
fn a_name_that_no_folder_and_no_log_knows_is_refused_on_a_reader() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let decision = [
        "decision", "add", "--important", "--what", "x", "--why", "x", "--undo", "x", "--redo-cost", "x",
    ];
    for args in [
        &decision[..],
        &["cleanup", "add", "build", "/tmp/b", "--why", "x"],
        &["decision", "list"],
        &["cleanup", "list"],
        &["next"],
        &["status"],
        &["waiting"],
        &["gate", "list"],
        &["ledger"],
        &["log"],
        &["audit"],
        &["absent", "status"],
    ] {
        let named = [args, &["--intent", "no-such-intent"]].concat();
        let o = as_session(&fx, &c, "", &named);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert!(o.all().contains("no-such-intent"), "{args:?}: {}", o.all());
        assert_four_parts(&o.stderr);
    }
    let left = c.root.join("factory/spaces/default/intents/no-such-intent");
    assert!(!left.exists(), "nothing is written for an intent that is not there");
}

/// The log of the workspace names an intent whose folder did not come with the copy.
#[test]
fn an_intent_that_only_the_workspace_log_knows_takes_a_decision_on_a_reader() {
    let fx = with_workspace_log();
    ok(fx.human("Start the shop, please."));
    ok(fx.bf(&["intent", "new", "shop", "--quote", "Start the shop"]));
    let c = clone_of(&fx);
    let folder = c.root.join("factory/spaces/default/intents/shop");
    fs::remove_dir_all(&folder).unwrap();
    let o = ok(as_session(&fx, &c, "", &[
        "decision", "add", "--important", "--what", "x", "--why", "x", "--undo", "x", "--redo-cost", "x",
        "--intent", "shop",
    ]));
    assert!(o.stdout.contains("from-"), "{}", o.all());
}

#[test]
fn every_fact_of_a_sealed_line_says_on_a_reader_that_it_was_not_checked() {
    let fx = with_workspace_log();
    ok(fx.human("I am leaving for the day."));
    ok(fx.bf(&["word", "--quote", "leaving for the day", "--absent"]));
    let c = clone_of(&fx);
    let json = |args: &[&str]| -> serde_json::Value {
        let o = ok(as_session(&fx, &c, "s-reader", args));
        serde_json::from_str(&o.stdout).unwrap()
    };
    let o = ok(run(&fx, &c, &["absent", "status"]));
    let flag = o.stdout.lines().find(|l| l.contains("flag is on")).expect("the flag");
    assert!(flag.contains("not checked here"), "{flag}");
    assert!(!o.stdout.contains("never called"), "{}", o.all());
    assert!(o.stdout.contains("is not known on this machine"), "{}", o.all());
    let v = json(&["absent", "status", "--json", "--intent", "first"]);
    assert_eq!((&v["checked"], &v["hooks_never_reached"]), (&false.into(), &serde_json::Value::Null));

    let o = ok(as_session(&fx, &c, "s-reader", &["intent", "list"]));
    let row = o.stdout.lines().find(|l| l.contains("first")).expect("the intent");
    assert_eq!(row.matches("not checked here").count(), 2, "{row}");
    assert_eq!(json(&["intent", "list", "--json"])["checked"], false);
    let o = ok(as_session(&fx, &c, "s-reader", &["space", "list"]));
    let row = o.stdout.lines().find(|l| l.contains("default")).expect("the space");
    assert!(row.contains("not checked here"), "{row}");
    assert_eq!(json(&["space", "list", "--json"])["checked"], false);

    // A session that works on no intent.
    let o = ok(as_session(&fx, &c, "s-reader", &["status"]));
    let row = o.stdout.lines().find(|l| l.contains("first  space")).expect("the intent");
    assert!(row.contains("not checked here"), "{row}");
    assert_eq!(json(&["status", "--json"])["checked"], false);
    // On the machine with the key nothing of it is said.
    for args in [&["absent", "status"][..], &["intent", "list"], &["space", "list"], &["status"]] {
        let o = ok(fx.bf(args));
        assert!(!o.stdout.contains("not checked here"), "{args:?}: {}", o.all());
    }
}

#[test]
fn a_reader_with_no_intent_is_told_to_name_one_and_not_to_tie_itself() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    for word in ["next", "waiting", "status"] {
        let o = ok(as_session(&fx, &c, "s-reader", &[word]));
        assert!(o.stdout.contains("--intent NAME"), "{word}: {}", o.all());
        assert!(!o.stdout.contains("bf intent use"), "{word}: {}", o.all());
        assert!(!o.stdout.contains("ties the session"), "{word}: {}", o.all());
    }
    let o = as_session(&fx, &c, "", &["next"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("--intent NAME"), "{}", o.all());
}

/// Without a session id everybody has the same name, on every machine.
#[test]
fn a_clone_does_not_close_the_entry_of_another_clone_that_has_no_name_either() {
    let fx = with_workspace_log();
    let (one, two) = (clone_of(&fx), clone_of(&fx));
    let key = key_of(&add_cleanup(&fx, &one).stdout);
    add_decision(&fx, &two, "something of its own");
    let from = fx.project().layout.intent_git().join("from");
    let from = from.strip_prefix(&fx.project().root).unwrap().to_path_buf();
    copy(&one.root.join(&from), &two.root.join(&from));
    let o = run(&fx, &two, &["cleanup", "done", &key]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("the act is sealed"), "{}", o.all());
    // A line that says so all the same changes nothing.
    let line = format!(
        "{{\"v\":1,\"act\":\"cleanup.removed\",\"who\":\"unknown\",\"machine\":\"zz\",\"data\":{{\"key\":\"{key}\"}}}}\n"
    );
    fs::write(two.root.join(&from).join("unknown.zz.jsonl"), line).unwrap();
    let o = ok(run(&fx, &two, &["cleanup", "list"]));
    assert!(o.stdout.contains(&format!("tries to close {key}")), "{}", o.all());
    // The clone that added it closes it.
    ok(run(&fx, &one, &["cleanup", "done", &key]));
}

#[test]
fn a_damaged_own_file_is_named_and_costs_only_what_cannot_be_read() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    add_decision(&fx, &c, "used the small library");
    bring(&fx, &c);
    let dir = fx.project().layout.intent_git().join("from");
    let file = fs::read_dir(&dir).unwrap().flatten().next().unwrap().path();
    let mut bytes = b"{\"v\":1,\"act\":\"x\xff\n".to_vec();
    bytes.extend(fs::read(&file).unwrap());
    fs::write(&file, bytes).unwrap();
    let name = file.file_name().unwrap().to_string_lossy().to_string();
    for args in [&["decision", "list"][..], &["cleanup", "list"], &["next"], &["status"]] {
        let o = ok(fx.bf(args));
        assert!(o.stdout.contains(&name), "{args:?}: {}", o.all());
        assert!(!o.stdout.contains("another format version"), "{args:?}: {}", o.all());
        if args[0] != "cleanup" {
            assert!(o.stdout.contains("used the small library"), "{args:?}: {}", o.all());
        }
    }
    let v = ok(fx.bf(&["decision", "list", "--json"])).json();
    assert_eq!((&v["skipped"], &v["damaged"]), (&0.into(), &serde_json::json!([name])));
}

#[test]
fn a_line_without_a_seal_says_who_said_it_and_not_that_a_seal_was_not_checked() {
    let fx = with_workspace_log();
    ok(fx.bf(&["cleanup", "add", "build", "/tmp/a", "--why", "the key machine's build"]));
    let c = clone_of(&fx);
    ok(run(&fx, &c, &[
        "decision", "add", "--important", "--what", "used the small library", "--why", "x", "--undo", "x",
        "--redo-cost", "x", "--who", "the builder",
    ]));
    let key = key_of(&add_cleanup(&fx, &c).stdout);
    let o = ok(run(&fx, &c, &["decision", "list"]));
    assert!(o.stdout.contains("said by the builder"), "{}", o.all());
    for word in ["next", "status"] {
        let o = ok(run(&fx, &c, &[word]));
        let line = |part: &str| o.stdout.lines().find(|l| l.contains(part)).expect("the line");
        let decision = line("used the small library");
        assert!(decision.contains("said by the builder"), "{decision}");
        assert!(!decision.contains("not checked here"), "{decision}");
        let entry = line(&key);
        assert!(entry.contains("said by unknown, not sealed"), "{entry}");
        assert!(!entry.contains("not checked here"), "{entry}");
        // The sealed entry stands in a line of its own, and nobody checked its seal.
        assert!(line("C-1").contains("not checked here"), "{}", o.all());
    }
}

#[test]
fn a_line_without_a_seal_that_no_list_showed_is_kept_when_the_words_name_it() {
    let fx = with_workspace_log();
    let c = clone_of(&fx);
    let id = key_of(&add_decision(&fx, &c, "used the small library").stdout);
    bring(&fx, &c);
    ok(fx.human("That is fine."));
    let o = fx.bf(&["word", "--quote", "That is fine", "--keep", &id]);
    assert_eq!(o.code, 2, "{}", o.all());
    let words = format!("Keep {id}.");
    ok(fx.human(&words));
    ok(fx.bf(&["word", "--quote", &words, "--keep", &id]));
    let o = ok(fx.bf(&["decision", "list"]));
    assert!(!o.stdout.contains("used the small library"), "{}", o.all());
}

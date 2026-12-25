//! No command writes behind a broken line of the log it writes to. An old line of the workspace log is changed in
//! place, with its length, the time of the file and every kept copy of the state as they were, and each command that
//! writes to that log says no and changes nothing. With the line back as it was, the same command goes through.

use crate::common;
use bf::events::{self, Place};
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const S: &str = "sess-damage";

fn run(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", S)])
}

fn must(fx: &Fx, args: &[&str]) -> Out {
    let o = run(fx, args);
    assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    o
}

fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({"session_id": S, "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(), "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit", "prompt": text});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

/// Two more lines in the workspace log, so that its first one is an old one.
fn grow(fx: &Fx) {
    for n in 0..2 {
        let line = json!({"space": format!("s{n}")});
        let lines = vec![("space.archived".to_string(), line)];
        bf::context::record::append_many_at(&fx.project(), Place::Workspace, lines).unwrap();
    }
}

/// A log whose first line was changed in place, and how it was before.
struct Damaged {
    file: PathBuf,
    whole: Vec<u8>,
    at: SystemTime,
}

fn put(file: &Path, bytes: &[u8], at: SystemTime) {
    fs::write(file, bytes).unwrap();
    let f = fs::File::options().write(true).open(file).unwrap();
    f.set_modified(at).unwrap();
}

/// Change one digit in the first line of a log and nothing else that a stat shows.
fn damage(file: PathBuf) -> Damaged {
    let whole = fs::read(&file).unwrap();
    let at = fs::metadata(&file).unwrap().modified().unwrap();
    let text = String::from_utf8(whole.clone()).unwrap();
    assert!(text.lines().count() > 1, "the changed line must be an old one: {text}");
    let year = text.find("\"at\":\"2").unwrap() + "\"at\":\"".len();
    let mut bad = whole.clone();
    bad[year] = b'3';
    put(&file, &bad, at);
    Damaged { file, whole, at }
}

/// Damage the workspace log, after the state was kept.
fn damage_workspace(fx: &Fx) -> Damaged {
    let p = fx.project();
    assert!(bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
    assert!(fx.state_dir().join("workspace.replay").is_file(), "no state is kept");
    let d = damage(p.workspace_log_path());
    // The kept state still answers for the old lines. Only a look at every line sees the change.
    assert!(bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
    assert!(!events::load_whole(&p, Place::Workspace).unwrap().chain_ok);
    d
}

impl Damaged {
    fn put_right(&self) {
        put(&self.file, &self.whole, self.at);
    }
}

/// Every file below a folder with its bytes.
fn files_below(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(d) = open.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() {
                out.push((path.clone(), Vec::new()));
                open.push(path);
            } else {
                out.push((path.clone(), fs::read(&path).unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// What a command could leave half done: the files of the factory with its logs, who works where, the copies of a
/// space's files, how far each old run is, and where the branches of the project stand.
fn standing(fx: &Fx) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = files_below(&fx.root.join("factory"));
    let state = fx.state_dir();
    for d in ["sessions", "spaces"] {
        out.extend(files_below(&state.join(d)));
    }
    for f in ["current.json", "old-runs.json"] {
        out.push((state.join(f), fs::read(state.join(f)).unwrap_or_default()));
    }
    // The time a session was last seen moves with every command.
    for (path, bytes) in &mut out {
        if path.parent() == Some(&state.join("sessions")) {
            if let Ok(mut v) = serde_json::from_slice::<Value>(bytes) {
                v["saved_at"] = json!(0);
                *bytes = v.to_string().into_bytes();
            }
        }
    }
    out
}

/// The "no" says how to go on, in one text wherever it comes from: the file is put back, the human takes the log with the
/// sentence it quotes, or the work goes on in another session. It warns of the ways that drop lines.
fn names_the_ways_on(text: &str) {
    for way in [
        "put it back exactly as it was",
        "Do not edit, stash or reset the log",
        "\"take the log\"",
        "bf head accept --quote",
        "Or work in another session",
    ] {
        assert!(text.contains(way), "`{way}` is not named: {text}");
    }
}

/// The command is a "no" that changes nothing while an old line of the workspace log is broken, and goes through once
/// the line is as it was.
fn refused_then_done(fx: &Fx, args: &[&str]) -> Out {
    let d = damage_workspace(fx);
    let before = standing(fx);
    let o = run(fx, args);
    assert_eq!(o.code, 2, "{args:?}: {}", o.all());
    assert_four_parts(&o.stderr);
    assert!(o.stderr.contains("line 1"), "{args:?} names no line: {}", o.stderr);
    names_the_ways_on(&o.stderr);
    let after = standing(fx);
    let differ: Vec<_> = after.iter().filter(|x| !before.contains(x)).map(|x| &x.0).collect();
    assert!(differ.is_empty() && after.len() == before.len(), "{args:?} changed {differ:?}");
    d.put_right();
    let o = must(fx, args);
    assert_eq!(run(fx, &["log", "--verify", "--all"]).code, 0, "{args:?}");
    o
}

#[test]
fn an_intent_is_made_archived_brought_back_and_chosen_only_on_a_whole_workspace_log() {
    let fx = Fx::new();
    grow(&fx);
    for (words, act) in [
        ("Start the alpha work now.", vec!["intent", "new", "alpha"]),
        ("Work on alpha.", vec!["intent", "use", "alpha"]),
        ("Work on first again.", vec!["intent", "use", "first"]),
        ("Archive alpha for now.", vec!["intent", "archive", "alpha"]),
        ("Unarchive alpha please.", vec!["intent", "unarchive", "alpha"]),
    ] {
        say(&fx, words);
        refused_then_done(&fx, &[&act[..], &["--quote", words]].concat());
    }
}

#[test]
fn a_space_is_made_archived_and_brought_back_only_on_a_whole_workspace_log() {
    let fx = Fx::new();
    grow(&fx);
    for (words, act) in [
        ("Make a new space called docs.", "new"),
        ("Archive the space docs.", "archive"),
        ("Unarchive the space docs.", "unarchive"),
    ] {
        say(&fx, words);
        refused_then_done(&fx, &["space", act, "docs", "--quote", words]);
    }
}

#[test]
fn a_repository_is_brought_in_only_on_a_whole_workspace_log() {
    let fx = Fx::workspace(&["app"]);
    let code = fx.repo_dir("app");
    let base = fx.root.parent().unwrap().to_path_buf();
    let bare = base.join("app-remote.git");
    git(&base, &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()]);
    git(&code, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&code, &["push", "-q", "origin", "main"]);
    let was = git(&code, &["rev-parse", "main"]);
    // The remote is one commit ahead.
    fs::write(code.join("new.txt"), "new\n").unwrap();
    git(&code, &["add", "new.txt"]);
    git(&code, &["commit", "-q", "-m", "new"]);
    git(&code, &["push", "-q", "origin", "main"]);
    let ahead = git(&code, &["rev-parse", "main"]);
    git(&code, &["reset", "-q", "--hard", &was]);
    grow(&fx);
    let d = damage_workspace(&fx);
    let before = standing(&fx);
    let o = run(&fx, &["--space", "default", "--intent", "first", "repo", "sync", "app"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("line 1"), "{}", o.stderr);
    names_the_ways_on(&o.stderr);
    assert_eq!(standing(&fx), before);
    assert_eq!(git(&code, &["rev-parse", "main"]), was, "the branch moved with no line");
    d.put_right();
    must(&fx, &["--space", "default", "--intent", "first", "repo", "sync", "app"]);
    assert_eq!(git(&code, &["rev-parse", "main"]), ahead);
}

/// The guard's pass for a call of the acceptance, as the hook files it.
fn pass(fx: &Fx) -> PathBuf {
    let p = fx.project();
    let by = bf::context::caller::Caller {
        session: S.into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    let dir = p.state_dir();
    bf::context::caller::write_pass_in(&p.read_key().unwrap(), &dir, "space edit ", &by).unwrap();
    let mut files = fs::read_dir(dir).unwrap().flatten().map(|e| e.path());
    files.find(|f| f.file_name().unwrap().to_string_lossy().starts_with("caller-pass-")).unwrap()
}

/// A session in the space and in no intent, with an edit copy that brings one new rule.
fn edited_space() -> Fx {
    let fx = Fx::new();
    let place = SessionFile {
        space: Some("default".into()),
        ..Default::default()
    };
    files::write(&fx.project(), S, &place).unwrap();
    fx.project().write_guard().unwrap();
    must(&fx, &["space", "edit"]);
    let copy = bf::spacefiles::edit::edit_dir(&fx.project(), "default");
    fs::create_dir_all(copy.join("rules")).unwrap();
    fs::write(copy.join("rules/team.md"), "Be kind.\n").unwrap();
    fx
}

#[test]
fn a_change_of_a_spaces_files_is_listed_and_accepted_only_on_a_whole_workspace_log() {
    let fx = edited_space();
    say(&fx, "Hello.");
    say(&fx, "I look at the rules.");
    refused_then_done(&fx, &["space", "edit", "diff"]);
    let words = "Yes, accept the change of the space files.";
    say(&fx, words);
    let pass = pass(&fx);
    let accept = ["space", "edit", "accept", "--quote", words];
    let o = refused_then_done(&fx, &accept);
    assert!(!pass.exists(), "{}", o.all());
    let rule = bf::spacefiles::space_dir(&fx.project(), "default").join("rules/team.md");
    assert_eq!(fs::read_to_string(rule).unwrap(), "Be kind.\n");
}

#[test]
fn an_edit_copy_is_dropped_only_on_a_whole_workspace_log() {
    let fx = edited_space();
    say(&fx, "Hello.");
    must(&fx, &["space", "edit", "diff"]);
    let copy = bf::spacefiles::edit::edit_dir(&fx.project(), "default");
    let d = damage_workspace(&fx);
    let o = run(&fx, &["space", "edit", "drop"]);
    assert_eq!(o.code, 2, "{}", o.all());
    names_the_ways_on(&o.stderr);
    assert!(copy.join("rules/team.md").is_file(), "the copy is gone with no line");
    d.put_right();
    must(&fx, &["space", "edit", "drop"]);
    assert!(!copy.exists());
}

#[test]
fn a_changed_file_of_a_space_waits_for_a_whole_log_and_is_then_put_back_with_a_line() {
    let fx = edited_space();
    say(&fx, "Hello.");
    must(&fx, &["space", "edit", "diff"]);
    let words = "Yes, accept the change of the space files.";
    say(&fx, words);
    pass(&fx);
    must(&fx, &["space", "edit", "accept", "--quote", words]);
    let rule = bf::spacefiles::space_dir(&fx.project(), "default").join("rules/team.md");
    let d = damage_workspace(&fx);
    fs::write(&rule, "Somebody else's rule.\n").unwrap();
    let log = fs::read(&d.file).unwrap();
    bf::spacefiles::edit::look(&fx.project());
    assert_eq!(fs::read(&d.file).unwrap(), log);
    assert_eq!(fs::read_to_string(&rule).unwrap(), "Somebody else's rule.\n");
    d.put_right();
    let told = bf::spacefiles::edit::look(&fx.project());
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(fs::read_to_string(&rule).unwrap(), "Be kind.\n");
}

#[test]
fn an_old_run_is_started_finished_and_set_aside_only_on_a_whole_workspace_log() {
    let fx = Fx::new().old_run();
    fs::create_dir_all(fx.root.join("factory/spaces/default/intents/next")).unwrap();
    grow(&fx);
    must(&fx, &["oldrun", "list"]);
    refused_then_done(&fx, &["oldrun", "start", "default/first", "--to", "next"]);
    // A move is done once every item of the new files was read and the design is approved.
    let records = fx.root.join("factory/spaces/default/intents/next/records");
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("design.md"), "# D\n\n## Promises\n\n- N-1 | promise | One.\n  from: new\n- L-1 | unit | In flight.\n  from: U-1\n").unwrap();
    crate::oldrun_reading::read_all(&fx, "default/first", &records.to_string_lossy());
    crate::oldrun_reading::approve_design(&fx, "default/first", "next");
    refused_then_done(&fx, &["oldrun", "done", "default/first"]);
    refused_then_done(&fx, &["oldrun", "aside", "default/first", "--why", "Not needed."]);
}

/// A session reaches an intent whose log is broken, or its human could never take that log. The line that says so goes
/// to the workspace log.
#[test]
fn a_session_can_move_to_an_intent_whose_log_is_broken_and_nothing_is_written_there() {
    let fx = Fx::new();
    say(&fx, "Start the alpha work now.");
    must(&fx, &["intent", "new", "alpha", "--quote", "Start the alpha work now."]);
    say(&fx, "Work on alpha.");
    must(&fx, &["intent", "use", "alpha", "--quote", "Work on alpha."]);
    must(&fx, &["decision", "add", "--note", "--what", "A helper.", "--why", "Shorter."]);
    say(&fx, "Work on first again.");
    must(&fx, &["intent", "use", "first", "--quote", "Work on first again."]);
    let alpha = fx.project().with_intent("default", "alpha").unwrap();
    let d = damage(alpha.log_path());
    let log = fs::read(&d.file).unwrap();
    say(&fx, "Work on alpha.");
    must(&fx, &["intent", "use", "alpha", "--quote", "Work on alpha."]);
    assert_eq!(fs::read(&d.file).unwrap(), log);
    let at = files::read(&fx.project(), S).unwrap().unwrap();
    assert_eq!(at.intent.as_deref(), Some("alpha"));
    let workspace = events::load_whole(&fx.project(), Place::Workspace).unwrap();
    assert!(workspace.chain_ok);
    let moved = |e: &&Value| e["kind"] == "session.switched" && e["to"]["intent"] == "alpha";
    assert!(workspace.events.iter().rfind(moved).is_some());
    let o = run(&fx, &["status"]);
    assert_eq!(o.code, 2, "{}", o.all());
    say(&fx, "Take the log.");
    must(&fx, &["head", "accept", "--quote", "Take the log."]);
    must(&fx, &["log", "--verify", "--all"]);
}

#[test]
fn a_hook_and_a_rule_are_set_only_on_a_whole_workspace_log() {
    let fx = Fx::light_intent();
    must(&fx, &["status"]);
    let hook = ["hooks", "add", "stop", "--reminder", "Refresh the ledger."];
    fx.must(&hook);
    fx.must(&["hooks", "add", "stop", "--reminder", "Look at the plan."]);
    let rule = ["rule", "propose", "--level", "factory", "--text", "Be brief.", "--why", "It helps."];
    for args in [&hook[..], &rule[..]] {
        let d = damage_workspace(&fx);
        let log = fs::read(&d.file).unwrap();
        let o = fx.refused(args);
        names_the_ways_on(&o.stderr);
        assert_eq!(fs::read(&d.file).unwrap(), log, "{args:?}");
        d.put_right();
        fx.must(args);
    }
}

#[test]
fn a_message_waits_while_the_workspace_log_is_broken_and_holds_back_no_other_log() {
    let fx = Fx::light_intent();
    say(&fx, "Hello.");
    let p = fx.project();
    let to_workspace = |text: &str| {
        let payload = json!({"session_id": "sess-none", "cwd": fx.root.to_string_lossy(),
            "hook_event_name": "UserPromptSubmit", "prompt": text});
        let env = [("BF_TEST_UNTIED", "1"), ("BF_TEST_NO_CURRENT", "1")];
        let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &env);
        assert_eq!(o.code, 0, "the hook never fails for it: {}", o.all());
    };
    to_workspace("A first message to no intent.");
    to_workspace("A second message to no intent.");
    let d = damage_workspace(&fx);
    let log = fs::read(&d.file).unwrap();
    to_workspace("This one waits.");
    assert_eq!(fs::read(&d.file).unwrap(), log);
    // The steps of a later message for the intent's log are done all the same: the flag is set by it.
    fx.human("/factory:human-absent");
    let kinds = |fx: &Fx| -> Vec<String> {
        let lines = fx.intent_log_lines();
        lines.iter().filter_map(|l| l["kind"].as_str().map(String::from)).collect()
    };
    assert!(kinds(&fx).iter().any(|k| k == "absent.set"), "{:?}", kinds(&fx));
    d.put_right();
    to_workspace("And one more.");
    let text = fs::read_to_string(p.workspace_log_path()).unwrap();
    for words in ["This one waits.", "And one more."] {
        assert_eq!(text.matches(words).count(), 1, "{words}");
    }
    assert!(events::load_whole(&p, Place::Workspace).unwrap().chain_ok);
}

#[test]
fn an_act_that_writes_to_the_intents_log_alone_goes_on() {
    let fx = Fx::light_intent();
    fx.must(&["hooks", "add", "stop", "--reminder", "Refresh the ledger."]);
    fx.must(&["hooks", "add", "stop", "--reminder", "Look at the plan."]);
    let d = damage_workspace(&fx);
    let log = fs::read(&d.file).unwrap();
    fx.must(&["decision", "add", "--note", "--what", "A helper.", "--why", "Shorter."]);
    fx.must(&["cleanup", "add", "copy", "/nowhere/copy", "--why", "A copy."]);
    fx.must(&["judge", "mode", "strict"]);
    assert_eq!(fs::read(&d.file).unwrap(), log);
}

/// The hooks still write the human's messages to an intent's log, so that a human who comes back can end the absent
/// flag. Everything else is a "no".
#[test]
fn a_command_writes_nothing_behind_a_broken_line_of_an_intents_log() {
    let fx = Fx::light_intent();
    fx.must(&["decision", "add", "--note", "--what", "A helper.", "--why", "Shorter."]);
    let p = fx.project();
    let d = damage(p.log_path());
    let log = fs::read(&d.file).unwrap();
    for kind in ["page.published", "message.used", "session.switched"] {
        let why = bf::context::record::append(&p, kind, json!({"name": "x", "url": "u"}));
        let why = why.unwrap_err().to_string();
        assert!(why.contains("line 1"), "{kind}: {why}");
        names_the_ways_on(&why);
    }
    say(&fx, "Hello.");
    assert_ne!(fs::read(&d.file).unwrap(), log);
}

#[test]
fn a_short_workspace_log_and_a_broken_one_without_a_kept_state_name_the_ways_on_too() {
    let fx = Fx::new();
    grow(&fx);
    let words = "Start the alpha work now.";
    say(&fx, words);
    let make = ["intent", "new", "alpha", "--quote", words];
    let log = fx.project().workspace_log_path();
    let whole = fs::read_to_string(&log).unwrap();
    // Without the kept state the first look at the log refuses, with a text of its own.
    let d = damage_workspace(&fx);
    fs::remove_file(fx.state_dir().join("workspace.replay")).unwrap();
    let o = run(&fx, &make);
    assert_eq!(o.code, 2, "{}", o.all());
    names_the_ways_on(&o.stderr);
    d.put_right();
    let short = whole.split_inclusive('\n').next().unwrap();
    fs::write(&log, short).unwrap();
    let line = vec![("space.archived".to_string(), json!({"space": "s9"}))];
    let why = bf::context::record::append_many_at(&fx.project(), Place::Workspace, line).unwrap_err().to_string();
    names_the_ways_on(&why);
    assert_eq!(fs::read_to_string(&log).unwrap(), short);
}

/// The checks from before a command has its log in hand say the same as the append.
#[test]
fn a_gate_and_a_command_on_a_broken_log_give_the_same_text() {
    let fx = Fx::light_intent();
    fx.must(&["hooks", "add", "stop", "--reminder", "Refresh the ledger."]);
    fx.must(&["hooks", "add", "stop", "--reminder", "Look at the plan."]);
    let approve = ["gate", "approve", "plan", "--quote", "a first word"];
    let d = damage_workspace(&fx);
    let o = fx.refused(&approve);
    names_the_ways_on(&o.stderr);
    assert!(o.stderr.contains("the workspace log does not verify"), "{}", o.stderr);
    d.put_right();
    damage(fx.project().log_path());
    for args in [&approve[..], &["status"], &["decision", "list"], &["page", "list"]] {
        let o = fx.refused(args);
        names_the_ways_on(&o.stderr);
        assert!(o.stderr.contains("the log of this intent does not verify"), "{args:?}: {}", o.stderr);
    }
}

#[test]
fn words_and_duties_on_a_changed_workspace_log_give_the_same_text() {
    let fx = Fx::light_intent();
    fx.must(&["hooks", "add", "stop", "--reminder", "Refresh the ledger."]);
    fx.must(&["hooks", "add", "stop", "--reminder", "Look at the plan."]);
    let gone = "I am leaving for the day.";
    let calls: [(&str, &[&str]); 3] = [
        (gone, &["word", "--quote", gone, "--absent"]),
        ("I am back.", &["word", "--quote", "I am back.", "--back"]),
        (
            "Go on.",
            &["duty", "add", "ledger", "--for", "everyone", "--proof", "record", "--why", "Keep it."],
        ),
    ];
    for (words, args) in calls {
        say(&fx, words);
        let d = damage_workspace(&fx);
        let o = run(&fx, args);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        names_the_ways_on(&o.stderr);
        assert!(o.stderr.contains("line 1"), "{args:?}: {}", o.stderr);
        d.put_right();
        must(&fx, args);
    }
}

/// A line changed after the state was kept is found by the quick read of the end of the log, with the same text.
#[test]
fn a_new_line_that_was_changed_gives_the_same_text() {
    let fx = Fx::light_intent();
    grow(&fx);
    let p = fx.project();
    assert!(bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
    let from = events::CachedHead {
        count: 0,
        len: 0,
        last_hash: String::new(),
        first_seq: 1,
    };
    let path = p.workspace_log_path();
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replacen("\"s0\"", "\"s7\"", 1)).unwrap();
    let why = events::load_tail(&p, Place::Workspace, &from).unwrap_err().to_string();
    names_the_ways_on(&why);
}

/// What the text says of another session holds for every kind of damage: a session of an intent can still write to the
/// cleanup list.
#[test]
fn the_cleanup_list_takes_an_entry_whatever_is_wrong_with_the_workspace_log() {
    let fx = Fx::light_intent();
    grow(&fx);
    let path = fx.project().workspace_log_path();
    let whole = fs::read_to_string(&path).unwrap();
    let first = whole.split_inclusive('\n').next().unwrap().to_string();
    let unsealed = "{\"kind\":\"space.archived\",\"space\":\"x\",\"seq\":99}\n";
    for (n, bad) in [
        first,
        format!("{whole}no json\n"),
        format!("{whole}{unsealed}"),
        whole.replacen("\"s0\"", "\"s7\"", 1),
    ]
    .iter()
    .enumerate()
    {
        fs::write(&path, bad).unwrap();
        let target = format!("/nowhere/copy-{n}");
        fx.must(&["cleanup", "add", "copy", &target, "--why", "A copy."]);
        assert_eq!(&fs::read_to_string(&path).unwrap(), bad);
    }
}

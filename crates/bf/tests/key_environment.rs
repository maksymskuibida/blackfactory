//! The project's key from the environment: a machine without a key file whose variable holds the key does every
//! sealed act, a missing or a wrong key makes a reader, and the key is shown and written nowhere.

use crate::common;
use bf::key::VARIABLE;
use common::*;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
const DESIGN: &str = "# Design\n\napprove: rule\n\n- N-1 | promise | It works in a second.\n";

/// A project with a line in its workspace log whose key file is gone. The key is what the file held.
struct Cloud {
    fx: Fx,
    key: String,
    /// What was printed, and the words of each command that worked.
    said: RefCell<Vec<Out>>,
    done: RefCell<Vec<Vec<String>>>,
}

fn cloud() -> Cloud {
    let fx = Fx::light_intent();
    let p = fx.project();
    let line = ("workspace.note".to_string(), json!({"text": "a line"}));
    bf::context::record::append_many_at(&p, bf::events::Place::Workspace, vec![line]).unwrap();
    without_key_file(fx)
}

fn without_key_file(fx: Fx) -> Cloud {
    let p = fx.project();
    let key = p.read_key().unwrap();
    fs::remove_file(p.key_path()).unwrap();
    Cloud {
        fx,
        key,
        said: RefCell::default(),
        done: RefCell::default(),
    }
}

impl Cloud {
    fn with(&self, value: &str, args: &[&str], stdin: &str) -> Out {
        self.with_env(args, stdin, &[(VARIABLE, value)])
    }

    fn with_env(&self, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Out {
        let o = self.fx.bf_env(&self.fx.root, args, stdin, env);
        if o.code == 0 {
            let words = args.iter().map(|a| a.to_string()).collect();
            self.done.borrow_mut().push(words);
        }
        let kept = Out {
            code: o.code,
            stdout: o.stdout.clone(),
            stderr: o.stderr.clone(),
        };
        self.said.borrow_mut().push(kept);
        o
    }

    /// A command with the right key in the variable.
    fn bf(&self, args: &[&str]) -> Out {
        ok(self.with(&self.key, args, ""))
    }

    fn human(&self, text: &str) -> Out {
        let tr = self.fx.transcript_root().join("transcript.jsonl");
        let payload = json!({"session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab",
            "transcript_path": tr.to_string_lossy(), "cwd": self.fx.root.to_string_lossy(),
            "hook_event_name": "UserPromptSubmit", "prompt": text});
        ok(self.with(&self.key, &["human-turn"], &payload.to_string()))
    }

    /// The guard's answer to a command of a session or of an agent of it.
    fn guard(&self, value: &str, agent: Option<(&str, &str)>, command: &str) -> Out {
        let mut call = json!({"tool_name": "Bash", "tool_input": {"command": command},
            "session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab", "cwd": self.fx.root.to_string_lossy()});
        if let Some((id, kind)) = agent {
            call["agent_id"] = json!(id);
            call["agent_type"] = json!(kind);
        }
        ok(self.with(value, &["guard"], &call.to_string()))
    }

    /// A command that the guard saw first, as the harness runs it.
    fn seen(&self, agent: Option<(&str, &str)>, args: &[&str], stdin: &str) -> Out {
        let said = self.guard(&self.key, agent, &format!("bf {}", args.join(" ")));
        assert!(!said.stdout.contains("deny"), "{}", said.all());
        ok(self.with(&self.key, args, stdin))
    }

    fn design(&self, text: &str) {
        let dir = self.fx.project().records_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("design.md"), text).unwrap();
    }

    fn results(&self) -> String {
        let file = self.fx.root.parent().unwrap().join("results.md");
        fs::write(&file, "- N-1 | pass | It works.\n  steps: Opened it.\n").unwrap();
        file.to_string_lossy().to_string()
    }

    /// The move of a run of the old flow: started, read by an agent that did not ask for it and that fails an item
    /// first, and done.
    fn moves_an_old_run(&self) {
        let log = self.fx.root.join("factory/spaces/default/intents/before/log");
        fs::create_dir_all(&log).unwrap();
        fs::write(log.join("events.jsonl"), "{\"kind\":\"project.init\",\"seq\":1}\n").unwrap();
        self.bf(&["oldrun", "start", "default/before", "--to", "first"]);
        self.design(&DESIGN.replace("a second", "one second").replace("second.\n", "second.\n  from: new\n"));
        // The judge calls the edit a fix, so the human's word still covers the promise.
        let ask = self.seen(None, &["verdict", "ask", "--json", "--intent", "first"], "");
        let token = ask.json()["token"].as_str().unwrap().to_string();
        let give = ["verdict", "give", "--token", &token, "--file", "-", "--intent", "first"];
        self.seen(Some(("judge-2", "judge")), &give, "- N-1 | fix | It says that it is new.");
        let dir = self.fx.project().records_dir().to_string_lossy().to_string();
        let of_run = ["default/before", "--records", &dir];
        let ask = self.seen(None, &[&["oldrun", "ask"], &of_run[..], &["--json"]].concat(), "");
        let token = ask.json()["token"].as_str().unwrap().to_string();
        let items = self.bf(&[&["oldrun", "readback"], &of_run[..], &["--json"]].concat()).json();
        let items = items["items"].as_array().unwrap();
        let of = |i: &Value, k: &str| i[k].as_str().unwrap().to_string();
        let verdicts = |word: &str| -> String {
            let one = |i| format!("- {} | {word} | It is new.\n  mark: {}\n", of(i, "id"), of(i, "mark"));
            items.iter().map(one).collect()
        };
        let file = self.fx.root.parent().unwrap().join("verdicts.md");
        fs::write(&file, verdicts("fail")).unwrap();
        let named = file.to_string_lossy().to_string();
        let read = ["--token", &token, "--file", &named];
        let reader = Some(("reader-1", "reviewer"));
        let read = [&["oldrun", "read"], &of_run[..], &read[..]].concat();
        self.seen(reader, &read, "");
        for i in items {
            let id = of(i, "id");
            let clear = ["oldrun", "clear", "default/before", &id, "--records", &dir, "--why", "Wrong."];
            self.seen(None, &clear, "");
        }
        fs::write(&file, verdicts("pass")).unwrap();
        self.seen(reader, &read, "");
        // A promise needs a second reader, and the design and the cleared fail need the human's word.
        self.seen(Some(("reader-2", "reviewer")), &read, "");
        self.seen(None, &["oldrun", "outside-ask", "default/before"], "");
        self.bf(&["judge", "mode", "strict", "--intent", "first"]);
        self.bf(&["gate", "open", "plan", "--kind", "design", "--intent", "first"]);
        self.bf(&["page", "set", "gate-plan", "https://example.com/x", "--intent", "first"]);
        self.human("Yes, I approve the plan of the move.");
        self.bf(&["word", "--quote", "I approve the plan of the move", "--gate", "plan", "--intent", "first"]);
        self.bf(&["oldrun", "done", "default/before"]);
    }

    /// Every kind of sealed act of an intent and of the workspace, with hooks and the guard between them.
    fn journey(&self) {
        let fx = &self.fx;
        self.bf(&["doctor"]);
        self.bf(&["init"]);
        self.design(DESIGN);
        let agents = fx.root.join(".claude/agents");
        fs::create_dir_all(&agents).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents/judge.md"),
            agents.join("judge.md"),
        )
        .unwrap();
        self.bf(&[
            "decision", "add", "--important", "--what", "One table.", "--why", "Less code.", "--undo",
            "Split it.", "--redo-cost", "An hour.",
        ]);
        self.bf(&["gate", "open", "plan", "--kind", "design"]);
        self.bf(&["page", "set", "gate-plan", "https://example.com/x"]);
        self.human("Yes, I approve the plan.");
        self.bf(&["word", "--quote", "Yes, I approve the plan", "--gate", "plan"]);
        self.human("Redo D-1.");
        self.bf(&["word", "--quote", "Redo D-1.", "--redo", "D-1"]);
        self.bf(&["decision", "redone", "D-1"]);
        self.bf(&["cleanup", "add", "build", "/tmp/b", "--why", "a build folder"]);
        self.bf(&["cleanup", "done", "C-1"]);
        self.bf(&["hooks", "add", "stop", "--reminder", "look at the list"]);
        let stop = json!({"session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab", "hook_event_name": "Stop",
            "cwd": fx.root.to_string_lossy()});
        let o = ok(self.with(&self.key, &["hook", "stop"], &stop.to_string()));
        assert!(o.stdout.contains("look at the list"), "{}", o.all());
        self.bf(&["hooks", "remove", "H-1"]);
        self.seen(None, &["hooks", "setter", "add", "conductor-1"], "");
        self.bf(&["pulse", "record", "cloud build", "passed"]);
        self.seen(None, &["check", "add", "works", "--why", "It shows that it works.", "--", "true"], "");
        self.bf(&[
            "duty", "add", "tests", "--for", "everyone", "--proof", "check", "--firm", "--check", "works",
            "--why", "The lead wants to see it.",
        ]);
        self.bf(&["duty", "run", "tests"]);
        let jobs = fx.project().layout.jobs_dir();
        fs::create_dir_all(&jobs).unwrap();
        fs::write(jobs.join("tables"), "Lay the tables.\n").unwrap();
        self.bf(&["job", "handback", "tables"]);
        self.bf(&["duty", "drop", "tests", "--why", "The work is done."]);
        self.seen(None, &["check", "add", "gone", "--why", "x", "--", "true"], "");
        self.seen(None, &["check", "drop", "gone", "--why", "x"], "");
        // The human's other words: on a decision, a change of a promise, the judge, the list and being away.
        self.bf(&[
            "decision", "add", "--important", "--what", "Two screens.", "--why", "Easier.", "--undo",
            "Join them.", "--redo-cost", "An hour.",
        ]);
        self.bf(&["judge", "mode", "strict"]);
        self.design(&DESIGN.replace("a second", "two seconds"));
        self.seen(None, &["decision", "list"], "");
        self.seen(None, &["next"], "");
        for (words, act) in [
            ("Keep D-2, please.", &["--keep", "D-2"][..]),
            ("N-1 is fine.", &["--change", "N-1"]),
            ("The judge may be less strict.", &["--loosen-judge"]),
            ("I have seen the list.", &["--seen"]),
            ("I am leaving for the day.", &["--absent"]),
            ("I am back.", &["--back"]),
        ] {
            self.human(words);
            self.bf(&[&["word", "--quote", words], act].concat());
        }
        self.bf(&["judge", "mode", "normal"]);
        // The judge's one-use token and the pass of the guard.
        self.design(&DESIGN.replace("a second", "one second"));
        let ask = self.seen(None, &["verdict", "ask", "--json"], "");
        let token = ask.json()["token"].as_str().unwrap().to_string();
        self.seen(
            Some(("judge-1", "judge")),
            &["verdict", "give", "--token", &token, "--file", "-"],
            "- N-1 | fix | Only the wording changed.",
        );
        fx.commit_all("the design");
        self.seen(None, &["verify", "start"], "");
        self.bf(&["verify", "abandon", "V-1", "--why", "The machine was needed."]);
        let start = self.seen(None, &["verify", "start", "--json"], "");
        let token = start.json()["token"].as_str().unwrap().to_string();
        let verifier = Some(("verifier-1", "verifier"));
        self.seen(verifier, &["verify", "run", "--token", &token, "works"], "");
        self.seen(verifier, &["check", "ask", "more", "--token", &token, "--why", "x", "--", "true"], "");
        self.seen(None, &["check", "decline", "more", "--why", "x"], "");
        let file = self.results();
        self.seen(verifier, &["verify", "record", "--token", &token, "--file", &file], "");
        self.bf(&["gate", "open", "done", "--kind", "final"]);
        self.bf(&["page", "set", "gate-done", "https://example.com/y"]);
        // A message that finds the log held waits in the spool, and the next command writes it.
        let held = bf::lock::intent_log(&fx.project(), "hold the log as a long reader would").unwrap();
        self.human("Yes, now it is done.");
        drop(held);
        self.bf(&["gate", "approve", "done", "--quote", "now it is done"]);
        self.human("Please make an intent named second.");
        self.bf(&["intent", "new", "second", "--quote", "make an intent named second"]);
        // A move and an archiving take the words of the session that asks.
        let session = |args: &[&str]| {
            let env = [(VARIABLE, self.key.as_str()), ("CLAUDE_CODE_SESSION_ID", SESSION)];
            ok(self.with_env(args, "", &env));
        };
        for (what, name) in [("space", "docs"), ("intent", "second")] {
            if what == "space" {
                self.human("Please make a space named docs.");
                session(&["space", "new", name, "--quote", "make a space named docs"]);
            }
            for act in ["use", "archive", "unarchive"] {
                let words = format!("Please {act} the {what} {name}.");
                self.human(&words);
                session(&[what, act, name, "--quote", &words]);
            }
        }
        self.moves_an_old_run();
        for intent in ["first", "second"] {
            self.bf(&["log", "--verify", "--intent", intent]);
            self.bf(&["status", "--intent", intent]);
        }
    }
}

fn ok(o: Out) -> Out {
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

fn files_below(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let kind = e.file_type().unwrap();
        if kind.is_dir() {
            files_below(&e.path(), out);
        } else if kind.is_file() {
            out.push(e.path());
        }
    }
}

/// The folder that holds everything of the fixture: the project, its state folder and the transcripts.
fn all_files(fx: &Fx) -> Vec<PathBuf> {
    let mut out = Vec::new();
    files_below(fx.root.parent().unwrap(), &mut out);
    out
}

#[test]
fn a_key_from_the_environment_makes_a_key_machine() {
    let c = cloud();
    let doctor = c.bf(&["doctor"]);
    assert!(doctor.stdout.contains("holds the project's key. It comes from the variable"), "{}", doctor.all());
    c.journey();
    assert!(!c.fx.project().key_path().exists());
    // An act that is added to the list has to come into the journey, or here with its reason.
    let elsewhere = [
        // The human's own steps on a log or a key that was lost.
        "head accept",
        // Of the old flow: the one flow has no such step, or needs a run of the old flow.
        "absent on", "absent off", "policy accept", "oldrun aside",
        // They write the same log through the same append, and need a remote, a long log or a filed change.
        "repo sync", "log rotate", "change",
        // It writes the workspace's list and seals the guard table, as `init` does here; a project folder has no list.
        "repo add",
    ];
    let done = c.done.borrow();
    for act in bf::reader::sealed_examples() {
        let ran = done.iter().any(|d| act.iter().all(|w| d.iter().any(|x| x == w)));
        let name = act.join(" ");
        assert!(ran != elsewhere.contains(&name.as_str()), "{name}: in the journey {ran}");
    }
}

#[test]
fn the_key_is_never_written_or_printed() {
    let c = cloud();
    c.journey();
    ok(c.with(&c.key, &["log", "--intent", "first"], ""));
    c.with(&c.key, &["init", "--new-key"], "");
    // A key of another project is shown no more than the right one.
    let other = "a-key-of-another-project-0123456789";
    for args in [&["doctor"][..], &["status"], &["gate", "open", "x", "--kind", "design"], &["init"]] {
        let o = c.with(other, args, "");
        assert!(!o.all().contains(other), "{args:?}");
    }
    let sha = bf::util::sha256_hex(c.key.as_bytes());
    let said = c.said.borrow();
    assert!(said.len() > 40, "{} outputs", said.len());
    for o in said.iter() {
        assert!(!o.all().contains(&c.key) && !o.all().contains(&sha));
    }
    let files = all_files(&c.fx);
    assert!(files.len() > 20, "the scan saw {} files", files.len());
    for f in files {
        let bytes = fs::read(&f).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        for secret in [c.key.as_str(), &sha, other] {
            assert!(!text.contains(secret), "{} holds it", f.display());
        }
    }
}

#[test]
fn a_missing_and_a_wrong_key_are_a_reader() {
    let c = cloud();
    let wrong_words = "its value is not the key of this project";
    // An act on a cleanup entry that carries a seal needs the key too.
    c.bf(&["cleanup", "add", "build", "/tmp/b", "--why", "a build folder"]);
    let mut acts = bf::reader::sealed_examples();
    acts.push(vec!["cleanup", "done", "C-1"]);
    for (value, wrong) in [(UNSET_VARIABLE, false), ("", false), ("0123456789abcdef", true)] {
        let status = ok(c.with(value, &["status"], ""));
        assert!(status.stdout.contains("so it is a reader"), "{}", status.all());
        let doctor = ok(c.with(value, &["doctor"], ""));
        assert!(doctor.stdout.contains("it is a reader"), "{}", doctor.all());
        for o in [&status, &doctor] {
            assert_eq!(o.stdout.contains(wrong_words), wrong, "{value:?}: {}", o.all());
            assert!(o.stdout.contains(VARIABLE), "{}", o.all());
        }
        for act in &acts {
            // It has words of its own in the one flow, on every machine.
            if act[0] == "policy" {
                continue;
            }
            let args = act.as_slice();
            let o = c.with(value, args, "");
            assert_ne!(o.code, 0, "{args:?}: {}", o.all());
            assert!(o.all().contains("the act is sealed"), "{args:?}: {}", o.all());
            assert!(o.all().contains(VARIABLE), "{args:?}: {}", o.all());
            let named_wrong = o.all().contains("is not the key of this project");
            assert_eq!(named_wrong, wrong, "{args:?}: {}", o.all());
            assert_eq!(o.all().contains("start a new session"), wrong, "{}", o.all());
        }
        let init = ok(c.with(value, &["init"], ""));
        assert_eq!(init.stdout.contains(wrong_words), wrong, "{}", init.all());
        assert!(!c.fx.project().key_path().exists());
    }
}

#[test]
fn a_key_is_right_when_it_sealed_any_line_and_an_intents_log_answers_without_a_workspace_log() {
    // A line at the end that the key did not make hides nothing.
    let c = cloud();
    let log = c.fx.project().workspace_log_path();
    let whole = fs::read_to_string(&log).unwrap();
    fs::write(&log, format!("{whole}{{\"seq\":9,\"kind\":\"x\",\"prev\":\"\",\"h\":\"00\"}}\n")).unwrap();
    // The machine checks the log, and so finds that line. A reader would take the log as it reads.
    let o = c.with(&c.key, &["doctor"], "");
    assert!(o.all().contains("hash chain"), "{}", o.all());
    let o = c.with("0123", &["doctor"], "");
    assert!(o.stdout.contains("it is a reader"), "{}", o.all());

    let c = without_key_file(Fx::light_intent());
    let p = c.fx.project();
    let _ = fs::remove_file(p.workspace_log_path());
    let _ = fs::remove_file(p.workspace_head_path());
    let o = c.with(&c.key, &["doctor"], "");
    assert!(o.stdout.contains("It comes from the variable"), "{}", o.all());
    let o = c.with("0123", &["doctor"], "");
    assert!(o.stdout.contains("it is a reader"), "{}", o.all());
}

#[test]
fn the_hooks_and_the_guard_are_quiet_without_the_right_key() {
    let c = cloud();
    let p = c.fx.project();
    let logs = || [fs::read(p.log_path()).unwrap(), fs::read(p.workspace_log_path()).unwrap()];
    c.bf(&["hooks", "add", "stop", "--reminder", "look at the list"]);
    let before = logs();
    let closed = format!("cat {}", c.fx.state_dir().join("key").display());
    assert!(c.guard(&c.key, None, &closed).stdout.contains("deny"), "a key machine refuses this");
    let cwd = c.fx.root.to_string_lossy().to_string();
    for (session, value) in [("s-1", UNSET_VARIABLE), ("s-2", ""), ("s-3", "0123456789abcdef")] {
        let prompt = json!({"session_id": session, "cwd": cwd, "hook_event_name": "UserPromptSubmit",
            "transcript_path": c.fx.transcript_root().join("transcript.jsonl"), "prompt": "Yes, go on."});
        let stop = json!({"session_id": session, "cwd": cwd, "hook_event_name": "Stop"});
        for (args, payload) in [(&["human-turn"][..], &prompt), (&["hook", "stop"], &stop)] {
            let o = ok(c.with(value, args, &payload.to_string()));
// A reader shows a reminder of the table, marked as not checked, and nothing else.
            let quiet = match args[0] {
                "hook" => o.stdout.contains("look at the list (not checked here)"),
                _ => o.stdout.trim().is_empty(),
            };
            assert!(quiet, "{args:?} with {value:?}: {}", o.all());
        }
        let o = c.guard(value, None, &closed);
        assert!(!o.stdout.contains("deny"), "{value:?}: {}", o.all());
    }
    assert!(before == logs(), "a hook wrote to a log");
    // The message was not kept for later either.
    c.bf(&["status"]);
    assert!(before == logs(), "a message came into a log");
}

#[test]
fn a_stray_file_or_an_unreadable_key_is_no_key_for_the_guard() {
    let c = cloud();
    let base = c.fx.state_dir().parent().unwrap().to_path_buf();
    let closed = format!("cat {}", c.fx.state_dir().join("key").display());
    let passes = |why: &str| {
        for value in [UNSET_VARIABLE, "0123456789abcdef"] {
            let o = c.guard(value, None, &closed);
            assert!(!o.stdout.contains("deny"), "{why}: {}", o.all());
        }
    };
    fs::write(base.join(".DS_Store"), "x").unwrap();
    passes("a plain file beside the state folders");
    let other = base.join("another-project");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("key"), [0xff, 0xfe]).unwrap();
    passes("a key file that cannot be read");
    // The key of another project on this machine is closed from here as well.
    fs::write(other.join("key"), "0123").unwrap();
    let o = c.guard(UNSET_VARIABLE, None, &closed);
    assert!(o.stdout.contains("deny"), "{}", o.all());
}

#[test]
fn a_key_that_no_line_can_confirm_is_not_called_wrong() {
    let c = cloud();
    let p = c.fx.project();
    for log in [p.workspace_log_path(), p.log_path()] {
        fs::write(log, "").unwrap();
    }
    let doctor = c.with(&c.key, &["doctor"], "");
    let refused = c.with(&c.key, &["gate", "open", "plan", "--kind", "design"], "");
    assert_ne!(refused.code, 0, "{}", refused.all());
    for o in [doctor, refused] {
        assert!(o.all().contains("can confirm the value"), "{}", o.all());
        assert!(o.all().contains("bf sync"), "{}", o.all());
        assert!(!o.all().contains("is not the key of this project"), "{}", o.all());
    }
}

#[test]
fn a_key_file_that_cannot_be_read_is_named_and_the_variable_does_not_take_its_place() {
    let c = cloud();
    let file = c.fx.project().key_path();
    fs::write(&file, [0xff, 0xfe, 0x00]).unwrap();
    let o = ok(c.with(&c.key, &["doctor"], ""));
    assert!(o.stdout.contains("it cannot be read: "), "{}", o.all());
    let o = c.with(&c.key, &["gate", "open", "plan", "--kind", "design"], "");
    assert!(o.all().contains("the act is sealed") && o.all().contains("cannot be read"), "{}", o.all());
    let o = c.with(UNSET_VARIABLE, &["init", "--new-key"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    assert_eq!(fs::read(&file).unwrap(), [0xff, 0xfe, 0x00]);
}

#[test]
fn a_key_file_wins_over_the_variable() {
    let c = cloud();
    let file = c.fx.project().key_path();
    fs::write(&file, &c.key).unwrap();
    for value in ["0123456789abcdef", c.key.as_str()] {
        let o = ok(c.with(value, &["doctor"], ""));
        assert!(o.stdout.contains("It comes from the key file"), "{}", o.all());
        ok(c.with(value, &["cleanup", "add", "build", "/tmp/a", "--why", "x"], ""));
        ok(c.with(value, &["log", "--verify"], ""));
        ok(c.with(value, &["init"], ""));
        assert_eq!(fs::read_to_string(&file).unwrap(), c.key);
    }
    // An empty file is no key: the variable is asked.
    fs::write(&file, "\n").unwrap();
    let o = ok(c.with(&c.key, &["doctor"], ""));
    assert!(o.stdout.contains("It comes from the variable"), "{}", o.all());
}

#[test]
fn init_writes_no_key_file_for_a_project_that_exists_while_the_variable_is_set() {
    let c = cloud();
    let file = c.fx.project().key_path();
    for value in [c.key.as_str(), "0123456789abcdef"] {
        ok(c.with(value, &["init"], ""));
        let o = c.with(value, &["init", "--new-key"], "");
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.stderr);
        assert!(!file.exists());
    }
    ok(c.with(UNSET_VARIABLE, &["init", "--new-key"], ""));
    assert!(file.exists());
}

fn words_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
}

/// Does a file import `key::*`, in any form of a `use`?
fn takes_all_of_key(text: &str) -> bool {
    let tight: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    tight.split("key::").skip(1).any(|rest| {
        rest.starts_with('*')
            || rest
                .strip_prefix('{')
                .and_then(|r| r.split(['}', ';']).next())
                .is_some_and(|names| names.split(',').any(|n| n == "*"))
    })
}

#[test]
fn the_scan_sees_every_form_of_an_import() {
    for form in [
        "use crate::key::VARIABLE;",
        "use crate::key::{self, VARIABLE as V};",
        "use crate::{key::{self, VARIABLE as V}};",
        "let v = crate::key::VARIABLE;",
    ] {
        assert!(words_of(form).any(|w| w == "VARIABLE"), "{form}");
    }
    for form in ["use crate::key::*;", "use crate::{key::{self, *}, util};", "use crate::{\n key::{\n*\n}};"] {
        assert!(takes_all_of_key(form), "{form}");
    }
    assert!(!takes_all_of_key("use super::key::{self, Origin};"));
}

#[test]
fn one_function_gives_the_key() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    files_below(&src, &mut files);
    let mut seen = 0;
    for f in files {
        let rel = f.strip_prefix(&src).unwrap().to_string_lossy().to_string();
        let text = fs::read_to_string(&f).unwrap();
        if rel == "key.rs" {
            seen += 1;
            continue;
        }
        // The unit tests of a file may name what they like: only what runs is read.
        let runs = text.split("#[cfg(test)]\nmod tests {").next().unwrap();
        for way in [
            VARIABLE,
            "join(\"key\")",
            "&self.root, \"key\"",
            "/key\"",
        ] {
            // Whatever form an import takes, it has to write the name or take everything. The setup script names it in
        // two texts and reads nothing.
        let named = words_of(runs).filter(|w| *w == "VARIABLE").count();
        assert_eq!(named, if rel == "cloud.rs" { 2 } else { 0 }, "{rel} names the variable");
        assert!(!takes_all_of_key(runs), "{rel} takes in everything of the key");
            assert!(!runs.contains(way), "{rel} has {way}");
        }
        assert!(!runs.contains("key::file(") || rel == "store.rs" || rel == "context/caller/table.rs", "{rel} asks for the key file");
        for l in runs.lines().filter(|l| l.contains("key_path()")) {
            assert!(l.contains("pub fn key_path"), "{rel}: {l}");
        }
    }
    assert_eq!(seen, 1);
}

#[test]
fn no_started_process_sees_the_key() {
    let c = cloud();
    let fx = &c.fx;
    // The policy may name variables a check gets: the key is not one of them.
    let policy = fx.root.join("factory/policy.toml");
    let text = fs::read_to_string(&policy).unwrap();
    let mut table: toml::Table = toml::from_str(&text).unwrap();
    let exec = table["exec"].as_table_mut().unwrap();
    exec.insert("env".into(), toml::Value::try_from(vec![VARIABLE, "BF_TEST_SEEN"]).unwrap());
    // Git is a program that writes its environment down and then runs the real one.
    let out = fx.root.parent().unwrap().join("seen");
    fs::create_dir_all(&out).unwrap();
    let real = exec["git"].as_str().unwrap().to_string();
    let git = fx.root.parent().unwrap().join("git-that-tells");
    fs::write(
        &git,
        format!("#!/bin/sh\nenv >> '{}/git'\nexec '{real}' \"$@\"\n", out.display()),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    exec.insert("git".into(), toml::Value::String(git.to_string_lossy().to_string()));
    fs::write(&policy, toml::to_string(&table).unwrap()).unwrap();

    let run = |args: &[&str], stdin: &str| {
        let env = [(VARIABLE, c.key.as_str()), ("BF_TEST_SEEN", "passed on")];
        ok(fx.bf_env(&fx.root, args, stdin, &env))
    };
    // A command of the hook table.
    let line = format!("env > '{}/hook'", out.display());
    run(&["hooks", "add", "stop", "--command", &line], "");
    let stop = json!({"session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab", "hook_event_name": "Stop",
        "cwd": fx.root.to_string_lossy()});
    run(&["hook", "stop"], &stop.to_string());
    // A check.
    c.design(DESIGN);
    fs::write(fx.root.join("env.sh"), format!("env > '{}/check'\n", out.display())).unwrap();
    fx.commit_all("a script that tells its environment");
    c.seen(None, &["check", "add", "env", "--why", "It tells the environment.", "--", "sh", "env.sh"], "");
    let start = c.seen(None, &["verify", "start", "--json"], "");
    let token = start.json()["token"].as_str().unwrap().to_string();
    run(&["verify", "run", "--token", &token, "env"], "");

    for name in ["git", "hook", "check"] {
        let text = fs::read_to_string(out.join(name)).unwrap_or_default();
        assert!(text.contains("PATH="), "{name} wrote no environment down");
        assert!(!text.contains(VARIABLE) && !text.contains(&c.key), "{name} saw the key");
    }
    let check = fs::read_to_string(out.join("check")).unwrap();
    assert!(check.contains("BF_TEST_SEEN=passed on"), "{check}");
}

#[test]
fn the_guard_adds_no_rule_for_the_variable() {
    let c = cloud();
    for command in [
        "echo $BF_PROJECT_KEY",
        "printenv BF_PROJECT_KEY | wc -c",
        "grep -rn BF_PROJECT_KEY .",
        "git commit -m 'Name $BF_PROJECT_KEY in the documents'",
    ] {
        // A key machine by the variable, a machine without a key, and one with a wrong key.
        for value in [c.key.as_str(), UNSET_VARIABLE, "0123456789abcdef"] {
            let o = c.guard(value, None, command);
            assert!(!o.stdout.contains("deny"), "{command}: {}", o.all());
        }
    }
    // What the guard closes stays closed with the key from the environment.
    let file = c.fx.state_dir().join("key");
    let o = c.guard(&c.key, None, &format!("cat {}", file.display()));
    assert!(o.stdout.contains("deny"), "{}", o.all());
    // The installed rule file holds the sentence that the harness's own check guards.
    let rules = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../harness/claude/rules/factory.md"
    );
    let rules = fs::read_to_string(rules).unwrap();
    for part in [
        "prints, copies or passes on the project's key or the environment that holds it",
        "No session changes a rule file that the human did not ask for",
        "name those words to the judge in the same turn",
    ] {
        assert!(rules.contains(part), "the rules lack: {part}");
    }
}

#[test]
fn the_setup_script_names_the_variable_in_a_comment_and_reads_nothing() {
    let c = cloud();
    let o = c.bf(&["cloud", "setup"]);
    let named: Vec<&str> = o.stdout.lines().filter(|l| l.contains(VARIABLE)).collect();
    assert_eq!(named.len(), 1, "{}", o.all());
    assert!(named[0].starts_with('#'), "{}", named[0]);
    assert!(!o.stdout.contains(&c.key));
}

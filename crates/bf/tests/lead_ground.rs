//! The ground of the lead's tools: a project that uses none of them behaves as before, nothing registers a rule by
//! itself, and the log takes their lines without a change of what it decides.

use crate::common;
use bf::around::hooktable;
use bf::context::caller::who::{human_typed_in, under_another, Who};
use bf::events::{Event, Scope, LEAD_KINDS};
use bf::statecache::Cx;
use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The first message of a session that another session started.
const BRIEF: &str = "Task (from the session that started this one):\n\nBuild the parser.";

fn hook(fx: &Fx, event: &str, session: &str, extra: Value) -> Out {
    let mut payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy()});
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        payload[k] = v;
    }
    let o = fx.bf_stdin(&fx.root, &["hook", event], &payload.to_string());
    assert_eq!(o.code, 0, "a hook never fails: {}", o.all());
    o
}

fn say(fx: &Fx, session: &str, text: &str) {
    let payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy(), "prompt": text});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

/// Every file named `name` below `dir`.
fn found(dir: &Path, name: &str, hits: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            found(&p, name, hits);
        } else if p.file_name().is_some_and(|n| n == name) {
            hits.push(p);
        }
    }
}

#[test]
fn a_project_without_rules_behaves_as_before() {
    let fx = Fx::light_intent();
    say(&fx, "worker", BRIEF);
    // The end of a turn is let through for a lead, a worker and an agent, and a tool call gets no word.
    for session in ["lead", "worker"] {
        let agent = json!({"agent_id": "a1", "agent_type": "tester"});
        assert_eq!(hook(&fx, "stop", session, json!({})).stdout.trim(), "");
        let o = hook(&fx, "subagent-stop", session, agent);
        assert_eq!(o.stdout.trim(), "");
        let call = json!({
            "session_id": session,
            "cwd": fx.root.to_string_lossy(),
            "hook_event_name": "PreToolUse",
            "tool_name": "Write",
            "tool_input": {"file_path": "src/a.rs", "content": "x"},
        });
        let root = fx.root.to_string_lossy().to_string();
        let o = fx.bf_stdin(&fx.root, &["guard", "--root", &root], &call.to_string());
        assert_eq!(o.json(), json!({}), "{}", o.all());
    }
    let next = fx.must(&["next", "--json"]).json();
    // One new line: nobody said yet how this gets built. The other two are about the first sight of the rule files.
    let way = "how this gets built: not decided";
    let lines = next["checklist"].as_array().unwrap().iter();
    let lines: Vec<&str> = lines.filter_map(|l| l.as_str()).collect();
    assert_eq!(lines.len(), 3, "{next}");
    assert!(lines[0].starts_with("1 entry on the open list"), "{next}");
    assert_eq!(lines[1], way);
    assert!(lines[2].starts_with("The rule files as first seen, RF-"), "{next}");
    // And one while a job is open that nobody watches.
    let jobs = fx.project().layout.jobs_dir();
    std::fs::create_dir_all(&jobs).unwrap();
    std::fs::write(jobs.join("parser"), "Build the parser.\n").unwrap();
    let watched = fx.must(&["next", "--json"]).json();
    let mut expected = next["checklist"].clone();
    let lines = expected.as_array_mut().unwrap();
    lines.insert(2, json!("a build runs with no watch"));
    assert_eq!(watched["checklist"], expected, "{watched}");
    assert!(!hooktable::is_there(&fx.state_dir()));
    // A job is handed back with no word on duties, and nothing of them is kept.
    let jobs = fx.project().layout.jobs_dir();
    std::fs::create_dir_all(&jobs).unwrap();
    std::fs::write(jobs.join("j"), "for: tester\n\nTry it.\n").unwrap();
    let back = fx.must(&["job", "handback", "j", "--json"]).json();
    assert_eq!(back["duties"], json!([]), "{back}");
    let file = std::fs::read_to_string(back["file"].as_str().unwrap()).unwrap();
    assert!(!file.contains("Duties"), "{file}");
    assert!(!fx.state_dir().join("duties.open").exists());
}

#[test]
fn install_and_init_register_nothing() {
    // After `bf init`: no table, and no line of the lead's tools in any log.
    let fx = Fx::new();
    let v = fx.must(&["hooks", "list", "--json"]).json();
    assert_eq!(v["entries"], json!([]), "{v}");
    let v = Fx::light_intent().must(&["duty", "list", "--json"]).json();
    assert_eq!(v["duties"], json!([]), "{v}");
    let mut logs = Vec::new();
    found(&fx.root, "events.jsonl", &mut logs);
    for log in logs {
        let text = std::fs::read_to_string(&log).unwrap();
        for kind in LEAD_KINDS {
            assert!(!text.contains(&format!("\"{kind}\"")), "{kind} in a new log");
        }
    }
    // After the installer: no table below the project, the home folder or the state folder.
    let machine = tempfile::tempdir().unwrap();
    let (project, home) = (machine.path().join("project"), machine.path().join("home"));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    git(&project, &["init", "-q", "-b", "main"]);
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let o = Command::new("bash")
        .arg(repo.join("harness/claude/install.sh"))
        .arg(&project)
        .env("HOME", &home)
        .env("BF_STATE_HOME", machine.path().join("state"))
        .env_remove("XDG_STATE_HOME")
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env(
            "BF_INSTALL_BIN",
            repo.join("crates/bf/tests/fixtures/standin_bf_release.sh"),
        )
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    let mut tables = Vec::new();
    found(machine.path(), hooktable::FILE, &mut tables);
    found(machine.path(), hooktable::COPY, &mut tables);
    assert!(tables.is_empty(), "{tables:?}");
}

#[test]
fn what_is_not_built_yet_is_neither_named_nor_registered() {
    let fx = Fx::new();
    if !bf::around::watch::OFFERED {
        let o = fx.refused(&["hooks", "add", "watch", "--reminder", "x"]);
        assert!(!o.stderr.contains("session-end, watch"), "{}", o.all());
    }
    if !bf::around::pulse::OFFERED {
        fx.refused(&["hooks", "add", "stop", "--engine", "pulse"]);
        let o = fx.refused(&["hooks", "add", "stop", "--engine", "other"]);
        assert!(!o.stderr.contains("pulse"), "{}", o.all());
    }
}

#[test]
fn an_agent_and_a_started_session_are_under_another_and_any_other_is_a_lead() {
    let fx = Fx::new().light();
    say(&fx, "lead", "Please build the parser.");
    say(&fx, "worker", BRIEF);
    let mut cx = Cx::uncached(&fx.project());
    let mut under = |session: &str, agent: &str| {
        let who = Who::of_payload(&json!({"session_id": session, "agent_id": agent}));
        under_another(&mut cx, &who)
    };
    assert!(under("worker", ""));
    assert!(under("lead", "a1"));
    assert!(!under("lead", ""));
    // A session the log does not know, and a caller with no id, are taken for a lead.
    assert!(!under("stranger", ""));
    assert!(!under("", ""));
}

/// A message of a session that no word of the human tied to an intent, as a real worker's first one.
fn say_untied(fx: &Fx, session: &str, text: &str) {
    let payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit", "prompt": text});
    let env = [("BF_TEST_UNTIED", "1")];
    let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &env);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn is_under(fx: &Fx, session: &str) -> bool {
    under_another(
        &mut Cx::uncached(&fx.project()),
        &Who::session(Some(session)),
    )
}

/// The same asked with no intent in hand, as in a hook of a worker that is tied to none.
fn is_under_untied(fx: &Fx, session: &str) -> bool {
    let mut p = fx.project();
    p.layout.intent = None;
    under_another(&mut Cx::uncached(&p), &Who::session(Some(session)))
}

#[test]
fn a_started_session_tied_to_no_intent_is_under_another_and_stays_so() {
    let fx = Fx::light_intent();
    say_untied(&fx, "worker", BRIEF);
    assert!(is_under(&fx, "worker") && is_under_untied(&fx, "worker"));
    // Later messages, also in an intent it is tied to by then, do not take it back.
    say_untied(&fx, "worker", "Go on.");
    say(&fx, "worker", "Go on once more.");
    assert!(is_under(&fx, "worker") && is_under_untied(&fx, "worker"));
    // A person who pastes a brief into a session of their own stays the lead.
    say_untied(&fx, "lead", "Please build the parser.");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    say_untied(&fx, "lead", BRIEF);
    assert!(!is_under(&fx, "lead") && !is_under_untied(&fx, "lead"));
}

#[test]
fn a_session_whose_first_message_another_session_sent_is_under_another() {
    let fx = Fx::light_intent();
    let sent = "<cross-session-message from-session=\"lead\">\nBuild it.\n</cross-session-message>";
    say_untied(&fx, "wrapped", sent);
    say_untied(&fx, "told", "<task-notification>\ndone\n</task-notification>");
    assert!(is_under_untied(&fx, "wrapped"));
    assert!(!is_under_untied(&fx, "told"));
    // Plain words, recorded before the harness wrote whose they are.
    let payload = json!({"session_id": "plain", "cwd": fx.root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit", "prompt": "Build the parser.", "prompt_id": "p-1"});
    let env = [("BF_TEST_UNTIED", "1")];
    fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &env);
    assert!(!is_under_untied(&fx, "plain"));
    let folder = fx.transcript_root().join("a-project");
    std::fs::create_dir_all(&folder).unwrap();
    let row = json!({"type": "user", "promptId": "p-1", "promptSource": "system", "turnOrigin": "peer",
        "message": {"role": "user", "content": "Build the parser."}});
    std::fs::write(folder.join("plain.jsonl"), format!("{row}\n")).unwrap();
    assert!(is_under_untied(&fx, "plain"));
}

/// Claude Code marks the first message of a session that another one started as a task notification, and names the tool that
/// started it. A notification without that name places nobody.
#[test]
fn a_session_that_was_started_with_a_seed_is_under_another() {
    let fx = Fx::light_intent();
    let folder = fx.transcript_root().join("a-project");
    std::fs::create_dir_all(&folder).unwrap();
    let notified = "<task-notification>\nBuild the parser.\n</task-notification>";
    let env = [("BF_TEST_UNTIED", "1")];
    let mut n = 0;
    for text in ["Build the parser.", notified] {
        for platform in ["claude_code_mcp_seed", "desktop_app", ""] {
            for is_late in [false, true] {
                n += 1;
                let session = format!("seed-{n}");
                let file = folder.join(format!("{session}.jsonl"));
                let mut row = json!({"type": "user", "promptId": "p-1", "origin": {"kind": "task-notification"},
                    "promptSource": "system", "turnOrigin": "task_notification", "textNotTyped": true,
                    "message": {"role": "user", "content": text}});
                if !platform.is_empty() {
                    row["clientPlatform"] = json!(platform);
                }
                let write = || std::fs::write(&file, format!("{row}\n")).unwrap();
                let payload = json!({"session_id": session, "cwd": fx.root, "transcript_path": file,
                    "hook_event_name": "UserPromptSubmit", "prompt": text, "prompt_id": "p-1"});
                if !is_late {
                    write();
                }
                fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &env);
                write();
                let is_seed = platform == "claude_code_mcp_seed";
                assert_eq!(is_under_untied(&fx, &session), is_seed, "{text}, {platform}, late: {is_late}");
            }
        }
    }
}

#[test]
fn a_session_on_the_cleanup_list_is_under_its_maker_also_when_it_is_done() {
    let fx = Fx::light_intent();
    let maker = |id: &'static str| [("CLAUDE_CODE_SESSION_ID", id)];
    let add = |target: &str, by: &'static str| {
        let intent = fx.project().intent().to_string();
        let args = [
            "cleanup", "add", "session", target, "--why", "a builder", "--intent", &intent,
        ];
        let o = fx.bf_env(&fx.root, &args, "", &maker(by));
        assert_eq!(o.code, 0, "{}", o.all());
    };
    add("worker", "lead");
    add("lead", "lead");
    assert!(is_under(&fx, "worker") && is_under_untied(&fx, "worker"));
    assert!(!is_under(&fx, "lead"), "nobody is under itself");
    fx.must(&["cleanup", "done", "C-1"]);
    assert!(is_under(&fx, "worker") && is_under_untied(&fx, "worker"));
}

/// `bf cleanup ...` as a caller runs it: the guard sees the line first, and the command knows its session.
fn cleanup_by(fx: &Fx, who: (&str, &str), args: &[&str]) {
    let intent = fx.project().intent().to_string();
    let args = [&["cleanup"], args, &["--intent", &intent]].concat();
    let c = Calls { fx };
    c.before("c1", who, &format!("bf {}", args.join(" ")));
    let env = [("CLAUDE_CODE_SESSION_ID", who.0)];
    let o = fx.bf_env(&fx.root, &args, "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    c.hook("post-tool", "PostToolUse", "c1", who);
}

#[test]
fn a_worker_cannot_put_the_lead_under_itself() {
    let fx = Fx::light_intent();
    let add = |target: &str, by: &str| {
        cleanup_by(&fx, (by, ""), &["add", "session", target, "--why", "x"]);
    };
    let under = |session: &str| {
        let is = is_under(&fx, session);
        assert_eq!(is, is_under_untied(&fx, session), "{session}");
        is
    };
    let a_second = || std::thread::sleep(std::time::Duration::from_millis(1100));
    say_untied(&fx, "lead", "Please build the parser.");
    say_untied(&fx, "worker", BRIEF);
    // By what the lead's first message says, and for a lead no log speaks of by the worker's own place.
    add("lead", "worker");
    add("silent-lead", "worker");
    assert!(!under("lead") && !under("silent-lead") && under("worker"));
    // A worker that a script starts with its brief: the engine takes the brief for the human's, and the lead's entry
    // places it. It cannot turn that round either.
    a_second();
    say_untied(&fx, "scripted", "Build the parser, then hand it back.");
    assert!(!under("scripted"));
    add("scripted", "lead");
    assert!(under("scripted"));
    a_second();
    add("lead", "scripted");
    assert!(!under("lead"));
    // A second session of the human that lists the first one does not bind it. What it made itself is placed.
    say_untied(&fx, "second", "Please look at the docs.");
    add("lead", "second");
    assert!(!under("lead"));
    a_second();
    say_untied(&fx, "of-second", "Read the docs, then report.");
    add("of-second", "second");
    assert!(under("of-second") && !under("second"));
}

/// The human's words in a session under another say that they read it, and take it from under nobody.
#[test]
fn words_typed_in_a_session_under_another_leave_it_there_and_a_brief_is_none() {
    let fx = Fx::light_intent();
    let typed = |session: &str, agent: &str| {
        let who = Who::of_payload(&json!({"session_id": session, "agent_id": agent}));
        human_typed_in(&mut Cx::uncached(&fx.project()), &who)
    };
    say_untied(&fx, "lead", "Please build the parser.");
    say_untied(&fx, "worker", BRIEF);
    let sent = "<cross-session-message from-session=\"lead\">\nGo on.\n</cross-session-message>";
    say_untied(&fx, "worker", sent);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    // The brief of a script reads as the human's own words, and the entry of its maker places the session.
    say_untied(&fx, "scripted", "Build the parser, then hand it back.");
    cleanup_by(&fx, ("lead", ""), &["add", "session", "scripted", "--why", "x"]);
    for session in ["worker", "scripted"] {
        assert!(is_under(&fx, session) && !typed(session, ""), "{session}");
    }
    std::thread::sleep(std::time::Duration::from_millis(1100));
    for session in ["worker", "scripted"] {
        say_untied(&fx, session, "I read along here.");
        assert!(is_under(&fx, session) && typed(session, ""), "{session}");
        assert!(!typed(session, "a1"), "{session}");
    }
}

#[test]
fn an_agent_of_another_session_binds_no_session_of_the_human_and_the_makers_end_frees_one() {
    let fx = Fx::light_intent();
    say_untied(&fx, "first", "Please build the parser.");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    say_untied(&fx, "later", "Please look at the docs.");
    let add = ["add", "session", "later", "--why", "x"];
    cleanup_by(&fx, ("first", "a1"), &add);
    assert!(!is_under(&fx, "later"), "an agent wrote it");
    let intent = fx.project().intent().to_string();
    let untold = [&["cleanup"], &add[..], &["--intent", &intent]].concat();
    fx.bf_env(&fx.root, &untold, "", &[("CLAUDE_CODE_SESSION_ID", "first")]);
    assert!(!is_under(&fx, "later"), "the engine could not tell who wrote it");
    cleanup_by(&fx, ("first", ""), &add);
    assert!(is_under(&fx, "later"));
    // Only the maker's own session frees it.
    cleanup_by(&fx, ("later", ""), &["done", "C-3"]);
    assert!(is_under(&fx, "later"));
    cleanup_by(&fx, ("first", ""), &["done", "C-3"]);
    assert!(!is_under(&fx, "later"));
}

/// Two intents that the workspace log and the guard's table know.
fn two_intents() -> TwoIntents {
    let two = TwoIntents::new();
    let p = two.project("default", "beta");
    for name in ["alpha", "beta"] {
        let made = Event::new("intent.created", json!({"space": "default", "intent": name}));
        bf::context::record::append_to(&p, &Scope::Workspace, made).unwrap();
    }
    p.write_guard().unwrap();
    two
}

#[test]
fn an_agent_in_a_loop_is_the_agent_in_every_round() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let agent = ("lead", "a1");
    let words = ["hooks", "remove", "H-1", "--why", "done"];
    let line = "until bf hooks remove H-1 --why done; do sleep 0.1; done";
    fx.must(&["hooks", "add", "pre-tool", "--tool", "Write", "--refuse", "Off."]);
    let env = [("CLAUDE_CODE_SESSION_ID", "lead")];
    let run = || fx.bf_env(&fx.root, &words, "", &env);
    c.before("t1", agent, line);
    for _ in 0..3 {
        assert_ne!(run().code, 0);
    }
    // A second agent with the same words, whose call ends first, takes nothing from the first.
    c.before("t2", ("lead", "a2"), line);
    assert!(run().stderr.contains("more than one caller"), "contested");
    c.hook("post-tool", "PostToolUse", "t2", ("lead", "a2"));
    assert_eq!(c.take(&words).as_deref(), Some("lead/a1"));
    c.hook("post-tool", "PostToolUseFailure", "t1", agent);
    // In the background too: the pass outlives its tool call.
    c.before("t3", agent, &format!("({line}) &"));
    c.hook("post-tool", "PostToolUse", "t3", agent);
    for _ in 0..3 {
        assert_ne!(run().code, 0);
    }
    let v = fx.must(&["hooks", "list", "--json"]).json();
    assert_eq!(v["entries"][0]["id"], "H-1", "{v}");
    // It ends with the agent's turn, so the lead is not held up by it.
    c.hook("subagent-stop", "SubagentStop", "", agent);
    c.before("t4", ("lead", ""), "bf hooks remove H-1 --why done");
    assert_eq!(run().code, 0, "{}", run().all());
}

#[test]
fn an_agents_loop_in_the_background_is_the_agent_after_its_turn() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let (lead, agent) = (("lead", ""), ("lead", "a1"));
    let words = ["hooks", "remove", "H-1", "--why", "done"];
    let call = "bf hooks remove H-1 --why done";
    for line in [format!("until {call}; do sleep 1; done &"), format!("(sleep 9; {call}) &")] {
        c.before("t1", agent, &line);
        c.hook("post-tool", "PostToolUse", "t1", agent);
        // Another call of the agent with the same words, which ends first, takes nothing from the loop.
        c.before("t2", agent, call);
        c.hook("post-tool", "PostToolUse", "t2", agent);
        assert_eq!(c.take(&words).as_deref(), Some("lead/a1"), "{line}");
        c.hook("subagent-stop", "SubagentStop", "", agent);
        for _ in 0..3 {
            assert_eq!(c.take(&words).as_deref(), Some("lead/a1"), "{line}");
        }
        // A line of the lead that may never reach the command does not lend its name to the loop.
        c.before("t3", lead, &format!("sleep 1 && {call}"));
        assert_eq!(c.take(&words), None, "{line}");
        c.hook("post-tool", "PostToolUse", "t3", lead);
        // The lead that runs the command itself is not held up.
        c.before("t4", lead, call);
        assert_eq!(c.take(&words).as_deref(), Some("lead"), "{line}");
        c.hook("post-tool", "PostToolUse", "t4", lead);
    }
}

/// An agent's call behind another program, or tried again and again, is the agent's each time.
#[test]
fn an_agents_call_behind_another_program_is_refused_in_every_round() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let words = ["hooks", "remove", "H-1", "--why", "done"];
    let call = "bf hooks remove H-1 --why done";
    fx.must(&["hooks", "add", "pre-tool", "--tool", "Write", "--refuse", "Off."]);
    let env = [("CLAUDE_CODE_SESSION_ID", "lead")];
    for line in [
        format!("for i in 1 2 3; do {call}; done"),
        format!("timeout 60 {call}"),
        format!("env X=1 {call}"),
        format!("command {call}"),
        format!("sh -c '{call}'"),
    ] {
        c.before("t1", ("lead", "a1"), &line);
        for _ in 0..3 {
            let o = fx.bf_env(&fx.root, &words, "", &env);
            assert!(o.code == 2 && o.stderr.contains("you work under another"), "{line}: {}", o.all());
        }
        c.hook("post-tool", "PostToolUse", "t1", ("lead", "a1"));
    }
}

/// Neither an odd quote in a comment or a here-document nor a word in several pieces hides a line in the background: after its tool call the agent's late
/// call is still the agent's.
#[test]
fn an_agents_late_call_is_refused_however_its_line_is_quoted() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let agent = ("lead", "a1");
    let words = ["hooks", "remove", "H-1", "--why", "done"];
    let call = "bf hooks remove H-1 --why done";
    fx.must(&["hooks", "add", "pre-tool", "--tool", "Write", "--refuse", "Off."]);
    for line in [
        format!("# don't wait\nsleep 9 && {call} &"),
        format!("# don't wait\n(sleep 9; {call}) &"),
        format!("cat > n.md <<'EOF'\nIt's done.\nEOF\n(sleep 9; {call}) &"),
        format!("echo $'it\\'s' ; (sleep 9; {call}) &"),
        // One word of the shell in several quoted pieces, and the engine's name in capitals.
        "sh -c 'sleep 9 && bf hooks remove H-1 --why '\"'\"'it is done'\"'\"' &'".to_string(),
        "bash -c \"sleep 9 && bf hooks remove H-1 --why \"'done &'".to_string(),
        "sh -c 'sleep 9 && BF hooks remove H-1 --why done &'".to_string(),
    ] {
        c.before("t1", agent, &line);
        c.hook("post-tool", "PostToolUse", "t1", agent);
        let o = fx.bf_env(&fx.root, &words, "", &[("CLAUDE_CODE_SESSION_ID", "lead")]);
        assert!(o.code == 2 && o.stderr.contains("you work under another"), "{line}: {}", o.all());
    }
}

/// Each command that says no to an agent says it in every round of the agent's loop, also when only the shell knows a
/// word of the call.
#[test]
fn an_agents_loop_is_refused_in_every_round_for_each_rule_command() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let env = [("CLAUDE_CODE_SESSION_ID", "lead")];
    fx.must(&["hooks", "add", "pre-tool", "--tool", "Write", "--refuse", "Off."]);
    fx.must(&["duty", "add", "tests", "--for", "everyone", "--proof", "record", "--why", "x"]);
    for (call, hidden) in [
        (
            "hooks add pre-tool --tool Bash --refuse Never.",
            Some("hooks add pre-tool --tool Bash --refuse \"$SAYS\""),
        ),
        ("hooks remove H-1 --why done", Some("hooks remove $ID --why done")),
        ("duty add more --for everyone --proof record --why x", None),
        ("duty drop tests --why x", Some("duty drop $D --why x")),
        ("rule propose --level intent --text Short. --why x", Some("rule propose --level $L --text Short. --why x")),
    ] {
        let words: Vec<&str> = call.split(' ').collect();
        for line in [Some(call), hidden].into_iter().flatten() {
            c.before("t1", ("lead", "a1"), &format!("until bf {line}; do sleep 1; done"));
            for _ in 0..3 {
                let o = fx.bf_env(&fx.root, &words, "", &env);
                assert_eq!(o.code, 2, "{line}: {}", o.all());
            }
            c.hook("post-tool", "PostToolUse", "t1", ("lead", "a1"));
        }
    }
}

/// What an agent does with another rule, and a call of it that never ran, hold the lead up in nothing.
#[test]
fn the_lead_is_not_held_up_by_an_agents_other_or_dead_call() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let (lead, agent) = (("lead", ""), ("lead", "a1"));
    let env = [("CLAUDE_CODE_SESSION_ID", "lead")];
    c.before("t1", agent, "bf hooks add pre-tool --tool Bash --refuse Other.");
    let add = ["hooks", "add", "pre-tool", "--tool", "Write", "--refuse", "Off."];
    c.before("t2", lead, "bf hooks add pre-tool --tool Write --refuse Off.");
    let o = fx.bf_env(&fx.root, &add, "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    // The agent's call was turned down before it ran, so no hook came after it, and the agent went on.
    let call = "bf hooks remove H-1 --why done";
    c.before("t3", agent, call);
    std::thread::sleep(std::time::Duration::from_millis(3100));
    c.before("t4", agent, "ls");
    c.before("t5", lead, &format!("cd . && {call}"));
    let o = fx.bf_env(&fx.root, &["hooks", "remove", "H-1", "--why", "done"], "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_worker_stays_under_another_when_its_intent_is_archived() {
    let two = two_intents();
    let (alpha, beta) = (two.project("default", "alpha"), two.project("default", "beta"));
    let brief = json!({"session": "worker", "text": BRIEF, "reason": "x"});
    bf::context::record::append(&alpha, "human.turn.rejected", brief).unwrap();
    let under = || under_another(&mut Cx::uncached(&beta), &Who::session(Some("worker")));
    assert!(under());
    let gone = Event::new("intent.archived", json!({"space": "default", "intent": "alpha"}));
    bf::context::record::append_to(&beta, &Scope::Workspace, gone).unwrap();
    let mut cx = Cx::uncached(&beta);
    let known = cx.registry().unwrap();
    assert!(known.intent("default", "alpha").unwrap().archived);
    assert!(under());
}

#[test]
fn the_log_takes_the_lines_of_the_leads_tools_and_decides_nothing_by_them() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let before = serde_json::to_value(bf::state::fold::replay(&p).unwrap()).unwrap();
    let checklist = fx.must(&["next", "--json"]).json()["checklist"].clone();
    let intent = Scope::Intent {
        space: p.space().to_string(),
        intent: p.intent().to_string(),
    };
    for scope in [&intent, &Scope::Workspace] {
        let lines = LEAD_KINDS
            .iter()
            .map(|k| Event::new(k, json!({"id": "x", "why": "a reason"})))
            .collect();
        bf::context::record::append_many_to(&p, scope, lines).unwrap();
    }
    let mut after = serde_json::to_value(bf::state::fold::replay(&p).unwrap()).unwrap();
    assert_eq!(after["chain_ok"], true, "{after}");
    let count = before["event_count"].as_u64().unwrap() + LEAD_KINDS.len() as u64;
    assert_eq!(after["event_count"], count);
    after["event_count"] = before["event_count"].clone();
    assert_eq!(after, before);
    assert_eq!(fx.must(&["next", "--json"]).json()["checklist"], checklist);
}

#[test]
fn a_notice_with_a_path_speaks_only_for_a_file_below_it() {
    let fx = Fx::light_intent();
    // The command takes no path yet, so the entry is written as the command will write it.
    let mut table = hooktable::Table::default();
    let new = hooktable::New {
        event: "pre-tool".into(),
        tool: String::new(),
        command: String::new(),
        path: "src/parser".into(),
        action: hooktable::Action::Notice {
            text: "The parser is being moved.".into(),
        },
        scope: hooktable::Scope::Everyone,
        end: hooktable::End::Always,
        intent: String::new(),
        by: "lead".into(),
        at: "2026-01-01T00:00:00Z".into(),
    };
    hooktable::add(&mut table, new).unwrap();
    hooktable::write(&fx.state_dir(), &table).unwrap();
    let said = |tool: &str, input: Value| {
        let call = json!({"session_id": "s1", "cwd": fx.root.to_string_lossy(),
            "hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": input});
        let root = fx.root.to_string_lossy().to_string();
        let o = fx.bf_stdin(&fx.root, &["guard", "--root", &root], &call.to_string());
        o.stdout.contains("The parser is being moved.")
    };
    assert!(said("Write", json!({"file_path": "src/parser/new.rs", "content": "x"})));
    assert!(!said("Write", json!({"file_path": "src/other.rs", "content": "x"})));
    assert!(!said("Bash", json!({"command": "touch src/parser/new.rs"})));
    let list = fx.must(&["hooks", "list"]).stdout;
    assert!(list.contains("src/parser"), "{list}");
}

/// The names a rule may match for a file that `Write` is called with, from the project's folder.
fn names(fx: &Fx, file: &Path) -> Vec<String> {
    let input = json!({"file_path": file});
    bf::around::paths::written("Write", &input, &fx.root, &fx.project())
}

#[test]
fn a_file_in_a_worktree_of_a_repository_is_named_as_in_its_main_checkout() {
    let fx = Fx::workspace(&["api", "web"]);
    let api = fx.repo_dir("api");
    let below = api.strip_prefix(&fx.root).map(Path::to_path_buf);
    let out = tempfile::tempdir().unwrap();
    let tree = out.path().join("tree");
    git(
        &api,
        &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()],
    );
    for top in [&api, &tree] {
        let got = names(&fx, &top.join("src/new/a.rs"));
        assert!(got.contains(&"src/new/a.rs".to_string()), "{got:?}");
        if let Ok(below) = &below {
            let whole = below.join("src/new/a.rs").to_string_lossy().into_owned();
            assert!(got.contains(&whole), "{got:?}");
        }
    }
    // A repository that is not of this project gives no name at all.
    let other = out.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q"]);
    assert!(names(&fx, &other.join("src/z.rs")).is_empty());
}

#[cfg(unix)]
#[test]
fn a_folder_that_is_a_link_is_named_as_written() {
    let fx = Fx::new();
    let out = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(out.path(), fx.root.join("web")).unwrap();
    assert_eq!(names(&fx, Path::new("web/a.rs")), ["web/a.rs"]);
    std::fs::create_dir_all(fx.root.join("src/deep")).unwrap();
    std::os::unix::fs::symlink(fx.root.join("src/deep"), fx.root.join("short")).unwrap();
    let got = names(&fx, Path::new("short/a.rs"));
    for name in ["short/a.rs", "src/deep/a.rs"] {
        assert!(got.contains(&name.to_string()), "{got:?}");
    }
    let none = |tool: &str, input: Value| {
        bf::around::paths::written(tool, &input, &fx.root, &fx.project()).is_empty()
    };
    assert!(none("Read", json!({"file_path": "a"})));
    assert!(none("Bash", json!({"command": "touch a"})));
}

#[test]
fn a_reminder_ends_at_the_gate_of_its_own_intent_for_a_session_tied_to_none() {
    let fx = Fx::new().light();
    let records = fx.project().records_dir();
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(
        records.join("a.md"),
        "# A\n\n## S\n\n- N-1 | promise | It works.\n",
    )
    .unwrap();
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&[
        "hooks", "add", "stop", "--reminder", "Until the plan.", "--end", "gate:plan",
    ]);
    let stop = |session: &str| {
        let payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy()});
        let env = [("BF_TEST_UNTIED", "1")];
        fx.bf_env(&fx.root, &["hook", "stop"], &payload.to_string(), &env)
            .stdout
    };
    assert!(stop("worker").contains("Until the plan."));
    let page = "https://example.com/pages/plan";
    fx.must(&["page", "set", "gate-plan", page]);
    fx.human("I approve the plan");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
    // Another session, because one that was just turned back is let through anyway.
    assert_eq!(stop("worker-2").trim(), "");
}

#[test]
fn a_command_of_the_leads_tools_learns_its_caller_from_the_guard_once() {
    let fx = Fx::light_intent();
    let file = |line: &str, session: &str, agent: &str| {
        let root = fx.root.to_string_lossy().to_string();
        let call = json!({"session_id": session, "agent_id": agent, "cwd": root,
            "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": line}});
        let o = fx.bf_stdin(&fx.root, &["guard", "--root", &root], &call.to_string());
        assert_eq!(o.json(), json!({}), "{}", o.all());
    };
    let take = |words: &str| {
        let words: Vec<String> = words.split(' ').map(String::from).collect();
        let args = bf::cli::Args::parse(&words);
        let who = bf::context::caller::take(&fx.project(), &args).ok()?;
        Some(who.who())
    };
    // Two workers attach their records for one duty at the same moment.
    file("bf duty prove review --file a.md; ls", "s1", "a1");
    file("bf duty prove review --file b.md", "s1", "a2");
    assert_eq!(
        take("duty prove review --file a.md").as_deref(),
        Some("s1/a1")
    );
    assert_eq!(
        take("duty prove review --file b.md").as_deref(),
        Some("s1/a2")
    );
    // Every call of the line finds it, until the tool call is over.
    assert_eq!(
        take("duty prove review --file b.md").as_deref(),
        Some("s1/a2")
    );
    // A pass that its line did not use serves no other entry.
    file("bf hooks remove H-1 --why old", "lead", "");
    assert_eq!(take("hooks remove H-2 --why old"), None);
    // A program that adds words, and a name that only the shell knows.
    file("echo H-3 | xargs bf hooks remove", "lead", "");
    assert_eq!(take("hooks remove H-3"), None);
    file("for h in H-3; do bf hooks remove $h; done", "lead", "");
    assert_eq!(take("hooks remove H-3").as_deref(), Some("lead"));
    file("bf watch --minutes 5 &", "s1", "a1");
    assert_eq!(take("watch --minutes 5").as_deref(), Some("s1/a1"));
}

/// The hooks around one Bash call of a caller, and what a command with the same words learns afterwards.
struct Calls<'a> {
    fx: &'a Fx,
}

impl Calls<'_> {
    fn payload(&self, event: &str, id: &str, (session, agent): (&str, &str), line: &str) -> String {
        json!({"session_id": session, "agent_id": agent, "cwd": self.fx.root.to_string_lossy(),
            "hook_event_name": event, "tool_use_id": id, "tool_name": "Bash",
            "tool_input": {"command": line}})
        .to_string()
    }

    fn before(&self, id: &str, who: (&str, &str), line: &str) {
        assert_eq!(self.guard(id, who, line), json!({}), "{line}");
    }

    /// What the guard answers to the line.
    fn guard(&self, id: &str, who: (&str, &str), line: &str) -> Value {
        let root = self.fx.root.to_string_lossy().to_string();
        let args = ["guard", "--root", &root];
        let call = self.payload("PreToolUse", id, who, line);
        self.fx.bf_stdin(&self.fx.root, &args, &call).json()
    }

    fn hook(&self, event: &str, name: &str, id: &str, who: (&str, &str)) {
        let call = self.payload(name, id, who, "");
        let o = self.fx.bf_stdin(&self.fx.root, &["hook", event], &call);
        assert_eq!((o.code, o.stdout.trim()), (0, ""), "{}", o.all());
    }

    fn take(&self, words: &[&str]) -> Option<String> {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        let args = bf::cli::Args::parse(&words);
        let who = bf::context::caller::take(&self.fx.project(), &args).ok()?;
        Some(who.who())
    }
}

#[test]
fn a_call_through_another_command_tool_names_its_caller() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let root = fx.root.to_string_lossy().to_string();
    for tool in ["Monitor", "mcp__terminal__run_in_terminal"] {
        let call = json!({"session_id": "lead", "agent_id": "a1", "cwd": root, "tool_use_id": "t1",
            "hook_event_name": "PreToolUse", "tool_name": tool,
            "tool_input": {"command": "sleep 1; bf duty drop tests --why x"}});
        let args = ["guard", "--root", &root];
        let o = fx.bf_stdin(&fx.root, &args, &call.to_string());
        assert_eq!(o.json(), json!({}), "{}", o.all());
        // The tool may return while its command still runs.
        c.hook("post-tool", "PostToolUse", "t1", ("lead", "a1"));
        assert_eq!(c.take(DROP).as_deref(), Some("lead/a1"), "{tool}");
    }
}

#[test]
fn each_call_of_a_line_has_the_folder_of_its_own_intent() {
    let two = two_intents();
    let root = two.root.to_string_lossy().to_string();
    let line = "bf duty drop a --why x --intent alpha; bf duty drop b --why x --intent beta; \
                bf hooks remove H-1 --why x";
    let call = json!({"session_id": "lead", "cwd": root, "hook_event_name": "PreToolUse",
        "tool_name": "Bash", "tool_use_id": "t1", "tool_input": {"command": line}});
    let env = [("BF_TEST_UNTIED", "1")];
    let o = two.bf_env_stdin(&["guard", "--root", &root], &call.to_string(), &env);
    assert_eq!(o.json(), json!({}), "{}", o.all());
    let take = |intent: &str, words: &[&str]| {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        let p = two.project("default", intent);
        bf::context::caller::take(&p, &bf::cli::Args::parse(&words)).is_ok()
    };
    assert!(!take("beta", &["duty", "drop", "a"]), "alpha's");
    assert!(take("alpha", &["duty", "drop", "a"]));
    assert!(take("beta", &["duty", "drop", "b"]));
    // The session is tied to no intent, so the pass is where a command of any intent finds it.
    assert!(take("beta", &["hooks", "remove", "H-1"]));
}

const DROP: &[&str] = &["duty", "drop", "tests", "--why", "x"];

#[test]
fn a_pass_that_its_line_did_not_use_ends_with_the_call() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let lead = ("lead", "");
    let unused = "false && bf duty drop tests --why x";
    // The call failed, or it ended well without the command.
    for name in ["PostToolUseFailure", "PostToolUse"] {
        c.before("t1", lead, unused);
        c.hook("post-tool", name, "t1", lead);
        assert_eq!(c.take(DROP), None, "{name}");
    }
    // The end of the turn.
    c.before("t2", lead, unused);
    c.hook("stop", "Stop", "", lead);
    assert_eq!(c.take(DROP), None);
    // Nothing is left behind in the state folder.
    let notes = std::fs::read_dir(fx.state_dir().join("caller-open")).unwrap();
    assert_eq!(notes.count(), 0);
}

#[test]
fn a_pass_stays_for_its_own_call_whatever_other_calls_do() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let lead = ("lead", "");
    c.before("t1", lead, "bf duty drop tests --why x");
    // Another call beside it, another caller's end, and an agent of the same session.
    c.before("t2", lead, "ls");
    c.hook("post-tool", "PostToolUse", "t2", lead);
    c.hook("stop", "Stop", "", ("other", ""));
    c.hook("subagent-stop", "SubagentStop", "", ("lead", "a1"));
    assert_eq!(c.take(DROP).as_deref(), Some("lead"));
    // A command in the background outlives its tool call.
    c.before("t3", lead, "bf watch --minutes 5 &");
    c.hook("post-tool", "PostToolUse", "t3", lead);
    c.hook("stop", "Stop", "", lead);
    assert_eq!(c.take(&["watch"]).as_deref(), Some("lead"));
}

/// A plain call of an agent is refused wherever it stands in its line, also while the lead has the same call.
#[test]
fn a_plain_call_of_an_agent_changes_no_rule_of_the_lead() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let (lead, agent) = (("lead", ""), ("lead", "a1"));
    let words = ["hooks", "remove", "H-1", "--why", "done"];
    let call = "bf hooks remove H-1 --why done";
    fx.must(&["hooks", "add", "pre-tool", "--tool", "Write", "--refuse", "Off."]);
    let env = [("CLAUDE_CODE_SESSION_ID", "lead")];
    let run = || fx.bf_env(&fx.root, &words, "", &env);
    for line in [call.to_string(), format!("cd . && {call} | cat")] {
        c.before("t1", agent, &line);
        assert!(run().stderr.contains("you work under another"), "{line}");
        c.hook("post-tool", "PostToolUse", "t1", agent);
        // Both at once: neither, until one of them is over.
        c.before("t2", lead, call);
        c.before("t3", agent, &line);
        assert!(run().stderr.contains("more than one caller"), "{line}");
        assert!(run().stderr.contains("more than one caller"), "{line}");
        c.hook("post-tool", "PostToolUse", "t2", lead);
        c.hook("post-tool", "PostToolUse", "t3", agent);
    }
    c.before("t4", lead, call);
    assert_eq!(run().code, 0);
}

/// Every command that says no to an agent says it behind a `cd` too, and the lead's own call goes through.
#[test]
fn an_agents_plain_call_behind_a_cd_is_refused_for_each_rule_command() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let env = [("CLAUDE_CODE_SESSION_ID", "lead")];
    for call in [
        "hooks add pre-tool --tool Write --refuse Off.",
        "hooks remove H-1 --why done",
        "hooks setter add s9",
        "hooks setter drop s9",
        "duty add tests --for everyone --proof record --why x",
        "duty drop tests --why x",
        "rule propose --level intent --text Short. --why x",
    ] {
        let words: Vec<&str> = call.split(' ').collect();
        for (who, code) in [(("lead", "a1"), 2), (("lead", ""), 0)] {
            c.before("t1", who, &format!("cd . && bf {call}"));
            let o = fx.bf_env(&fx.root, &words, "", &env);
            assert_eq!(o.code, code, "{call}: {}", o.all());
            c.hook("post-tool", "PostToolUse", "t1", who);
        }
    }
}

#[test]
fn a_pass_names_nobody_in_another_session() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let intent = fx.project().intent().to_string();
    let add = ["duty", "add", "tests", "--for", "everyone", "--proof", "record", "--why", "x"];
    let by = |session: &str| {
        c.before("t1", ("lead", ""), &format!("false && bf {}", add.join(" ")));
        let args = [&add[..], &["--intent", &intent]].concat();
        let env = [("CLAUDE_CODE_SESSION_ID", session)];
        let o = fx.bf_env(&fx.root, &args, "", &env);
        assert_eq!(o.code, 0, "{}", o.all());
        let line = fx.intent_log_lines().pop().unwrap();
        fx.must(&["duty", "drop", "tests", "--why", "x"]);
        line["by"].as_str().unwrap_or("").to_string()
    };
    assert_eq!(by("lead"), "lead");
    assert_eq!(by("worker"), "");
}

#[test]
fn a_pass_for_a_file_is_for_what_the_file_held() {
    let fx = Fx::light_intent();
    let c = Calls { fx: &fx };
    let reviewer = ("lead", "reviewer");
    let file = fx.root.join("r.md");
    let path = file.to_string_lossy().to_string();
    let line = format!("bf duty prove review --file {path}");
    let words = ["duty", "prove", "review", "--file", path.as_str()];
    std::fs::write(&file, "Looks right.").unwrap();
    c.before("t1", reviewer, &line);
    std::fs::write(&file, "Written by the worker.").unwrap();
    assert_eq!(c.take(&words), None);
    c.before("t2", reviewer, &line);
    assert_eq!(c.take(&words).as_deref(), Some("lead/reviewer"));
    // A line that writes the file and attaches it keeps its name.
    c.before("t3", reviewer, &format!("echo ok > {path} && {line}"));
    std::fs::write(&file, "ok").unwrap();
    assert_eq!(c.take(&words).as_deref(), Some("lead/reviewer"));
}

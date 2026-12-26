//! The refusing entry of the hook table: who sets one and takes it off, what it stops, and what it never stops.

use crate::common;
use crate::rule_files::policy_kept_by_the_human;
use bf::events::{HOOK_ADDED, HOOK_REMOVED, SETTER_ADDED};
use common::*;
use serde_json::{json, Value};
use std::fs;

/// The first message of a session that another session started.
const BRIEF: &str = "Task (from the session that started this one):\n\nBuild the parser.";
const WHY: &str = "The parser is being moved, and two hands would undo each other.";

struct Team {
    fx: Fx,
}

/// A lead and a worker that the log records as started by another session, both on the fixture's intent.
fn team() -> Team {
    let t = Team {
        fx: Fx::light_intent(),
    };
    t.say("lead", "Please build the parser.");
    t.say("worker", BRIEF);
    t
}

/// A line as somebody types it.
fn typed(args: &[&str]) -> String {
    let quoted = args.iter().map(|a| format!("'{}'", a.replace('\'', "'\\''")));
    format!("bf {}", quoted.collect::<Vec<_>>().join(" "))
}

fn bash(command: &str) -> (&'static str, Value) {
    ("Bash", json!({"command": command}))
}

fn write(file: &str) -> (&'static str, Value) {
    ("Write", json!({"file_path": file, "content": "x"}))
}

impl Team {
    fn say(&self, session: &str, text: &str) {
        let payload = json!({"session_id": session, "cwd": self.fx.root, "prompt": text,
            "hook_event_name": "UserPromptSubmit"});
        let o = self
            .fx
            .bf_stdin(&self.fx.root, &["human-turn"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    }

    /// The guard's answer to a call. `who` is a session, or a session and its agent after a slash.
    fn guard(&self, who: &str, call: &(&str, Value)) -> Value {
        let (session, agent) = who.split_once('/').unwrap_or((who, ""));
        let mut payload = json!({"session_id": session, "cwd": self.fx.root,
            "hook_event_name": "PreToolUse", "tool_name": call.0, "tool_input": call.1});
        if !agent.is_empty() {
            payload["agent_id"] = json!(agent);
            payload["agent_type"] = json!("builder");
        }
        self.guard_raw(&payload)
    }

    fn guard_raw(&self, payload: &Value) -> Value {
        let root = self.fx.root.to_string_lossy().to_string();
        let args = ["guard", "--root", &root];
        let o = self
            .fx
            .bf_stdin(&self.fx.root, &args, &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        o.json()
    }

    /// The reason the call is stopped with, or nothing for one that passes.
    fn stopped(&self, who: &str, call: &(&str, Value)) -> Option<String> {
        let out = &self.guard(who, call)["hookSpecificOutput"];
        (out["permissionDecision"] == "deny")
            .then(|| out["permissionDecisionReason"].as_str().unwrap().to_string())
    }

    /// A command as the harness runs it: the guard sees the line first and names the caller.
    fn run(&self, who: &str, args: &[&str]) -> Out {
        self.guard(who, &bash(&typed(args)));
        let o = self.fx.bf(args);
        self.ended(who);
        o
    }

    /// The hook after a tool, which runs when the call is over, also after a failed one.
    fn ended(&self, who: &str) {
        let (session, agent) = who.split_once('/').unwrap_or((who, ""));
        let payload = json!({"session_id": session, "agent_id": agent, "cwd": self.fx.root,
            "hook_event_name": "PostToolUse", "tool_name": "Bash"});
        let hook = ["hook", "post-tool"];
        let o = self.fx.bf_stdin(&self.fx.root, &hook, &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    }

    fn ok(&self, who: &str, args: &[&str]) -> Out {
        let o = self.run(who, args);
        assert_eq!(o.code, 0, "{who} {args:?}: {}", o.all());
        o
    }

    fn no(&self, who: &str, args: &[&str]) -> String {
        let o = self.run(who, args);
        assert_eq!(o.code, 2, "{who} {args:?}: {}", o.all());
        assert_four_parts(&o.stderr);
        o.stderr
    }

    /// The lead puts something off limits. The id of the entry.
    fn limit(&self, extra: &[&str]) -> String {
        let args = [&["hooks", "add", "pre-tool", "--refuse", WHY], extra, &["--json"]].concat();
        let v = self.ok("lead", &args).json();
        v["id"].as_str().unwrap().to_string()
    }

    fn lift(&self, id: &str) {
        self.ok("lead", &["hooks", "remove", id, "--why", "It did its work."]);
    }

    fn list(&self) -> String {
        self.fx.must(&["hooks", "list"]).stdout
    }

    /// The lines of a kind in the workspace log, those of a hook entry only when it stops a call.
    fn lines(&self, kind: &str) -> Vec<Value> {
        let log = bf::events::load_workspace_log(&self.fx.project()).unwrap();
        assert!(log.chain_ok);
        let is_rule = |e: &Value| e["entry"].is_null() || e["entry"]["action"]["kind"] == "refuse";
        let lines = log.events.into_iter();
        lines.filter(|e| e["kind"] == kind && is_rule(e)).collect()
    }

    fn checklist(&self, session: &str) -> String {
        let o = self
            .fx
            .bf_env(&self.fx.root, &["next"], "", &[("BF_SESSION", session)]);
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    }
}

#[test]
fn refuse_needs_a_match_and_a_reason() {
    let t = team();
    let add = ["hooks", "add", "pre-tool"];
    t.no("lead", &[&add[..], &["--refuse", WHY]].concat());
    t.no("lead", &[&add[..], &["--refuse", "  ", "--tool", "Bash"]].concat());
    t.no("lead", &[&add[..], &["--refuse", "--tool", "Bash"]].concat());
    t.no("lead", &["hooks", "add", "stop", "--refuse", WHY, "--tool", "Bash"]);
    t.no("lead", &[&add[..], &["--refuse", WHY, "--path", "../other"]].concat());
    assert!(t.lines(HOOK_ADDED).is_empty());
    for narrow in [["--tool", "Bash"], ["--match", "git push*"], ["--path", "src"]] {
        t.limit(&narrow);
    }
    // Any other entry takes a path too, and the answer says what a path does not see.
    let notice = [&add[..], &["--notice", "Mind the move.", "--path", "docs"]].concat();
    let o = t.ok("worker", &notice);
    assert!(o.stdout.contains("What a shell command writes is not seen"), "{}", o.all());
    // To take one off needs the reason, and for any other entry none.
    let said = t.no("lead", &["hooks", "remove", "H-1"]);
    assert!(said.contains("--why"), "{said}");
    t.lift("H-1");
    t.ok("worker", &["hooks", "remove", "H-4"]);
    assert_eq!(t.lines(HOOK_ADDED).len(), 3);
    let off = t.lines(HOOK_REMOVED);
    assert_eq!(off.len(), 1, "{off:?}");
    assert_eq!(off[0]["id"], "H-1");
    assert_eq!(off[0]["why"], "It did its work.");
    assert_eq!(off[0]["by"], "lead");
    assert_eq!(off[0]["entry"]["action"]["text"], WHY);
    assert_eq!(off[0]["entry"], t.lines(HOOK_ADDED)[0]["entry"]);
}

#[test]
fn refuse_is_not_set_or_removed_from_below() {
    let t = team();
    let id = t.limit(&["--path", "src"]);
    let set = ["hooks", "add", "pre-tool", "--refuse", "x", "--tool", "Bash"];
    let off = ["hooks", "remove", id.as_str(), "--why", "I need it."];
    for who in ["worker", "worker/a1", "lead/a1"] {
        for args in [&set[..], &off[..]] {
            let said = t.no(who, args);
            assert!(said.contains("Ask whoever started you"), "{said}");
        }
        // Every other entry stays open to every session.
        t.ok(who, &["hooks", "add", "stop", "--reminder", "Update the job."]);
    }
    // The same worker with another intent in its command, and one that hides from the guard in a script.
    let o = t.fx.bf_env(&t.fx.root, &off, "", &[("BF_SESSION", "worker")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(t.lines(HOOK_ADDED).len(), 1);
    assert!(t.lines(HOOK_REMOVED).is_empty());
    assert!(t.list().contains(&id));
    // A named session sets and removes, and its agents do not.
    t.ok("lead", &["hooks", "setter", "add", "worker"]);
    assert!(t.list().contains("Session worker may set rules"), "{}", t.list());
    t.no("worker/a1", &set);
    t.ok("worker", &set);
    t.ok("worker", &off);
    t.ok("lead", &["hooks", "setter", "drop", "worker"]);
    t.no("worker", &set);
    assert!(!t.list().contains("may set rules"));
}

#[test]
fn a_session_on_the_cleanup_list_of_any_intent_sets_no_rule() {
    let t = team();
    let id = t.limit(&["--path", "src"]);
    let made = ["cleanup", "add", "session", "helper", "--why", "builds the parser"];
    let env = [("CLAUDE_CODE_SESSION_ID", "lead"), ("BF_SESSION", "lead")];
    let o = t.fx.bf_env(&t.fx.root, &made, "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    // It is tied to no intent, as a session just started is.
    let untied = [("BF_TEST_UNTIED", "1")];
    let root = t.fx.root.to_string_lossy().to_string();
    let line = ["hooks", "remove", &id, "--why", "x"];
    let call = |tool: &str, input: Value| {
        let payload = json!({"session_id": "helper", "cwd": t.fx.root, "tool_name": tool,
            "hook_event_name": "PreToolUse", "tool_input": input});
        t.fx.bf_env(&t.fx.root, &["guard", "--root", &root], &payload.to_string(), &untied)
            .stdout
    };
    assert!(call("Write", json!({"file_path": "src/a.rs", "content": "x"})).contains("deny"));
    call("Bash", json!({"command": typed(&line)}));
    let o = t.fx.bf_env(&t.fx.root, &line, "", &[("BF_SESSION", "helper")]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn only_the_lead_names_a_setter() {
    let t = team();
    t.ok("lead", &["hooks", "setter", "add", "conductor", "--why", "It leads the parser."]);
    // Naming it twice names it once.
    t.ok("lead", &["hooks", "setter", "add", "conductor"]);
    let named = t.lines(SETTER_ADDED);
    assert_eq!(named.len(), 1);
    assert_eq!(named[0]["session"], "conductor");
    assert_eq!(named[0]["by"], "lead");
    t.ok("lead", &["hooks", "setter", "add", "worker"]);
    // `conductor` was started by nobody the log knows, as a session that the human opened is.
    for who in ["worker", "worker/a1", "lead/a1", "conductor"] {
        for word in ["add", "drop"] {
            t.no(who, &["hooks", "setter", word, "conductor"]);
        }
    }
    // The human's word sets rules. It names nobody.
    t.say("worker", "Let session other set rules.");
    let quote = ["--quote", "Let session other set rules."];
    t.no("worker", &[&["hooks", "setter", "add", "other"], &quote[..]].concat());
    // Nobody the engine cannot tell does it either.
    t.fx.refused(&["hooks", "setter", "add", "worker2"]);
    // An agent cannot be named, and neither can nobody.
    t.no("lead", &["hooks", "setter", "add", "lead/a1"]);
    t.no("lead", &["hooks", "setter", "add"]);
    t.no("lead", &["hooks", "setter", "add", "lead"]);
    t.no("lead", &["hooks", "setter", "drop", "stranger"]);
    t.no("lead", &["hooks", "setter", "name", "worker"]);
    assert_eq!(t.lines(SETTER_ADDED).len(), 2);
}

#[test]
fn the_humans_word_sets_and_removes_from_any_session() {
    let t = team();
    let id = t.limit(&["--path", "src"]);
    let other = t.limit(&["--path", "docs"]);
    let off = |id: &str, quote: &str| {
        let args = ["hooks", "remove", id, "--why", "The human asked.", "--quote", quote];
        args.map(str::to_string)
    };
    let refs = |a: &[String; 7]| a.clone();
    let run = |who: &str, a: [String; 7]| {
        let a: Vec<&str> = a.iter().map(String::as_str).collect();
        t.run(who, &a)
    };
    // Words nobody wrote, words of the brief, and words the human wrote to another session.
    t.say("lead", "Take the rule on src off.");
    for quote in ["take it off", "Build the parser", "Take the rule on src off."] {
        let o = run("worker", refs(&off(&id, quote)));
        assert_eq!(o.code, 2, "{quote}: {}", o.all());
    }
    // A question, and words about another rule.
    t.say("worker", "Should H-1 go?");
    assert_eq!(run("worker", off(&id, "Should H-1 go?")).code, 2);
    t.say("worker", "Fine, H-1 can go.");
    let o = run("worker", off(&other, "H-1 can go"));
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(t.lines(HOOK_REMOVED).is_empty());
    let o = run("worker/a1", off(&id, "H-1 can go"));
    assert_eq!(o.code, 0, "{}", o.all());
    let line = &t.lines(HOOK_REMOVED)[0];
    assert_eq!(line["by"], "worker/a1");
    assert_eq!(line["word"]["quote"], "H-1 can go");
    assert_eq!(line["word"]["message"], "Fine, H-1 can go.");
    // To set one works the same, and the list says on whose word it stands.
    t.say("worker", "Nobody pushes to main today.");
    let set = ["hooks", "add", "pre-tool", "--refuse", "No push today.", "--match", "git push*"];
    let quote = ["--quote", "Nobody pushes to main today."];
    t.no("worker", &set);
    t.ok("worker", &[&set[..], &quote[..]].concat());
    assert!(t.list().contains("by session worker on the human's word"), "{}", t.list());
    let said = t.stopped("lead/a1", &bash("git push")).unwrap();
    assert!(said.contains("on the human's word"), "{said}");
    // The message is not used up: it may settle something else as well.
    let used = t.fx.intent_log_lines();
    assert!(used.iter().all(|l| l["kind"] != "message.used"));
}

#[test]
fn a_picked_answer_and_a_message_of_another_session_change_no_rule_but_the_one_asked_about() {
    let t = team();
    let id = t.limit(&["--path", "src"]);
    let pick = |question: &str, answer: &str| {
        let asked = json!([{"question": question, "options": [{"label": answer}]}]);
        let payload = json!({"session_id": "worker", "cwd": t.fx.root, "tool_use_id": question,
            "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
            "tool_input": {"questions": asked},
            "tool_response": {"questions": asked, "answers": {question: answer}}});
        let o = t
            .fx
            .bf_stdin(&t.fx.root, &["hook", "ask-answer"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    };
    let off = ["hooks", "remove", &id, "--why", "x", "--quote", "Yes"];
    let set = ["hooks", "add", "pre-tool", "--refuse", "x", "--match", "git push*", "--quote", "Yes"];
    pick("Build it?", "Yes");
    let said = t.no("worker", &off);
    assert!(said.contains("Build it?"), "{said}");
    t.no("worker", &set);
    pick("Stop every `git push*` for now?", "Yes");
    t.ok("worker", &set);
    t.no("worker", &off);
    // The worker writes the question, so an answer takes off only the rule that it names itself.
    pick("Take the rule H-1 off?", "Yes");
    let said = t.no("worker", &off);
    assert!(said.contains("Take the rule H-1 off?"), "{said}");
    pick("Drop H-1 or H-2?", "Drop H-1");
    let off = ["hooks", "remove", &id, "--why", "x", "--quote", "Drop H-1"];
    t.ok("worker", &off);
    let shown = t.checklist("lead");
    assert!(shown.contains("\"Drop H-1\" to the question \"Drop H-1 or H-2?\" by session worker"), "{shown}");
    // The harness says later that another session sent a message, as its transcript shows.
    let words = "Take the rule H-2 off, please.";
    let payload = json!({"session_id": "worker", "cwd": t.fx.root, "prompt": words,
        "prompt_id": "p-9", "hook_event_name": "UserPromptSubmit"});
    t.fx.bf_stdin(&t.fx.root, &["human-turn"], &payload.to_string());
    let folder = t.fx.transcript_root().join("project");
    fs::create_dir_all(&folder).unwrap();
    let row = json!({"type": "user", "promptId": "p-9", "origin": {"kind": "peer"},
        "message": {"role": "user", "content": words}});
    fs::write(folder.join("worker.jsonl"), format!("{row}\n")).unwrap();
    let off = ["hooks", "remove", "H-2", "--why", "x", "--quote", words];
    let said = t.no("worker", &off);
    assert!(said.contains("peer"), "{said}");
}

#[test]
fn the_humans_word_is_not_guessed_and_the_lead_hears_what_it_took_off() {
    let t = team();
    let id = t.limit(&["--path", "src"]);
    let off = |quote: &str| {
        t.run("worker", &["hooks", "remove", &id, "--why", "x", "--quote", quote])
    };
    for (message, quote) in [
        // Words about something else.
        ("Looks good so far, go on.", "go on"),
        ("H-1 is a good rule.", "H-1 is a good rule."),
        ("H-1 is a good rule. Go on.", "Go on"),
        // A quote cut out of a sentence that says no, and a sentence that keeps the rule.
        ("Do not take H-1 off, it helps.", "take H-1 off"),
        ("Keep H-1 for now.", "H-1 for now"),
        ("Take H-1 off? No, H-1 stays.", "Take H-1 off"),
        // A question, a word that stands beside something else, and two rules in one message.
        ("Can we drop H-1? Tell me what you think.", "Can we drop H-1?"),
        ("You don't need to change H-1.", "You don't need to change H-1."),
        ("Ask me before you remove H-1.", "remove H-1"),
        ("Drop H-1 and H-2.", "Drop H-1 and H-2."),
        // The whole message is read for a word of refusal, whatever is quoted.
        ("Drop H-1. No, leave it.", "Drop H-1"),
        ("Drop H-1. But only when the tests are green.", "Drop H-1"),
        ("I don't need H-1 to be removed.", "I don't need H-1 to be removed."),
        ("You cannot drop H-1.", "You cannot drop H-1."),
        ("There is no need to drop H-1.", "drop H-1"),
    ] {
        t.say("worker", message);
        let o = off(quote);
        assert_eq!(o.code, 2, "{message}: {}", o.all());
        assert_four_parts(&o.stderr);
    }
    // The refusal shows a sentence that works.
    t.say("worker", "H-1 is no longer needed.");
    let said = off("H-1 is no longer needed.");
    assert!(said.code == 2 && said.stderr.contains("\"Take H-1 off\""), "{}", said.all());
    // To set one: the same for a sentence that says no.
    t.say("worker", "Please do not stop the pushes.");
    let set = ["hooks", "add", "pre-tool", "--refuse", "x", "--match", "git push*"];
    t.no("worker", &[&set[..], &["--quote", "stop the pushes"]].concat());
    // A caller with no session has nobody's words.
    t.say("worker", "Take H-1 off now.");
    let bare = ["hooks", "remove", &id, "--why", "x", "--quote", "Take H-1 off now"];
    let o = t.fx.refused(&bare);
    assert!(o.stderr.contains("no session"), "{}", o.all());
    assert!(t.lines(HOOK_REMOVED).is_empty());
    assert_eq!(off("Take H-1 off now").code, 0);
    let shown = t.checklist("lead");
    let want = "Taken off on the human's word \"Take H-1 off now\" by session worker: H-1 (it stopped";
    assert!(shown.contains(want), "{shown}");
    assert!(!t.checklist("worker").contains("Taken off"));
    // What a worker sets that way is told as well, whatever the words were about.
    t.say("worker", "Yes, build it.");
    let set = ["hooks", "add", "pre-tool", "--refuse", "x", "--tool", "WebFetch"];
    let other = t.ok("worker", &[&set[..], &["--quote", "Yes, build it.", "--json"]].concat());
    let other = other.json()["id"].as_str().unwrap().to_string();
    let shown = t.checklist("lead");
    let want = format!("Set on the human's word \"Yes, build it.\" by session worker: {other} (it stops the tool WebFetch)");
    assert!(shown.contains(&want), "{shown}");
    assert!(!t.checklist("worker").contains("Set on the human's word"));
    // The lead's own act on the human's word is no news to the lead.
    let id = t.limit(&["--path", "docs"]);
    let words = format!("Take {id} off too.");
    t.say("lead", &words);
    t.ok("lead", &["hooks", "remove", &id, "--why", "x", "--quote", &words]);
    assert!(!t.checklist("lead").contains(&id));
}

#[test]
fn a_newer_no_stands_against_older_words() {
    // The rule, the older words, and the newer ones with the question that they answer.
    for (rule, older, question, newer) in [
        ("H-1", "Drop H-1.", "", "Wait, H-1 stays."),
        ("H-1", "Drop H-1.", "", "About H-1 again. Do not drop it yet."),
        ("H-1", "Drop H-1.", "", "Drop H-1. No, wait."),
        ("H-1", "Drop H-1.", "", "Drop H-1?"),
        ("H-1", "Drop H-1.", "", "Drop H-1 only when the tests pass."),
        ("H-1", "Drop H-1.", "Take H-1 off?", "No"),
        ("review", "Drop the duty review.", "", "Don't drop the review yet."),
        ("review", "Drop the duty review.", "Drop the review?", "No"),
        ("review", "Drop the duty review.", "", "The review looks good."),
    ] {
        let t = team();
        let off = match rule {
            "review" => {
                let add = ["duty", "add", rule, "--for", "everyone", "--proof", "record", "--why", "x"];
                t.ok("lead", &add);
                ["duty", "drop", rule]
            }
            _ => {
                t.limit(&["--path", "src"]);
                ["hooks", "remove", rule]
            }
        };
        let now = bf::util::now_secs();
        let hear = |secs: u64, hook: &[&str], payload: Value| {
            let at = (now + secs).to_string();
            let env = [("BF_TEST_NOW", at.as_str())];
            let o = t.fx.bf_env(&t.fx.root, hook, &payload.to_string(), &env);
            assert_eq!(o.code, 0, "{}", o.all());
        };
        let typed = |words: &str| json!({"session_id": "worker", "cwd": t.fx.root, "prompt": words,
            "hook_event_name": "UserPromptSubmit"});
        hear(5, &["human-turn"], typed(older));
        if question.is_empty() {
            hear(9, &["human-turn"], typed(newer));
        } else {
            let asked = json!([{"question": question, "options": [{"label": newer}]}]);
            hear(9, &["hook", "ask-answer"], json!({"session_id": "worker", "cwd": t.fx.root,
                "tool_use_id": "q", "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
                "tool_input": {"questions": asked},
                "tool_response": {"questions": asked, "answers": {question: newer}}}));
        }
        let quote = ["--why", "x", "--quote", older];
        let o = t.run("worker", &[&off[..], &quote[..]].concat());
        assert_eq!(o.code, 2, "{question} {newer}: {}", o.all());
    }
}

#[test]
fn words_from_before_a_rule_do_not_take_it_off() {
    let t = team();
    let now = bf::util::now_secs();
    let at = |secs: u64, args: &[&str], stdin: &Value| {
        let secs = secs.to_string();
        t.fx.bf_env(&t.fx.root, args, &stdin.to_string(), &[("BF_TEST_NOW", &secs)])
    };
    let words = json!({"session_id": "worker", "cwd": t.fx.root, "prompt": "Take H-1 off.",
        "hook_event_name": "UserPromptSubmit"});
    let o = at(now - 600, &["human-turn"], &words);
    assert_eq!(o.code, 0, "{}", o.all());
    let id = t.limit(&["--path", "src"]);
    let off = ["hooks", "remove", &id, "--why", "x", "--quote", "Take H-1 off."];
    let said = t.no("worker", &off);
    assert!(said.contains("before the rule was set"), "{said}");
    t.say("worker", "Take H-1 off.");
    t.ok("worker", &off);
}

#[test]
fn no_entry_stops_a_session_that_is_not_under_another() {
    let t = team();
    t.ok("lead", &["hooks", "setter", "add", "worker"]);
    // The lead's own rule, one a named session aims at the lead, and one for a stranger.
    t.limit(&["--tool", "Write"]);
    for scope in ["session:lead", "session:stranger", "everyone"] {
        let set = ["hooks", "add", "pre-tool", "--refuse", "Not you.", "--tool", "Write"];
        t.ok("worker", &[&set[..], &["--scope", scope]].concat());
    }
    let call = write("src/a.rs");
    for free in ["lead", "stranger", "worker"] {
        assert_eq!(t.stopped(free, &call), None, "{free}");
    }
    // Whoever is under another is stopped, the agents of those sessions too.
    for under in ["lead/a1", "stranger/a1", "worker/a1"] {
        assert!(t.stopped(under, &call).is_some(), "{under}");
    }
    t.ok("lead", &["hooks", "setter", "drop", "worker"]);
    assert!(t.stopped("worker", &call).is_some());
}

#[test]
fn a_removal_by_an_untold_caller_shows_to_the_lead() {
    let t = team();
    let id = t.limit(&["--tool", "Bash", "--match", "git push*"]);
    let told = t.limit(&["--path", "docs"]);
    t.lift(&told);
    assert!(!t.checklist("lead").contains("could not tell"));
    // No guard named a caller for this one: it counts all the same.
    t.fx.must(&["hooks", "remove", &id, "--why", "Nobody knows."]);
    let line = t.lines(HOOK_REMOVED).pop().unwrap();
    assert_eq!(line["by"], "");
    let shown = t.checklist("lead");
    let want = format!(
        "Taken off by someone the engine could not tell: {id} (it stopped the tool Bash with a command that matches `git push*`)."
    );
    assert!(shown.contains(&want), "{shown}");
    assert!(!shown.contains(&told), "{shown}");
    assert!(!t.checklist("worker").contains("could not tell"));
    // One that such a caller sets counts too, and the list says so.
    t.fx.must(&["hooks", "add", "pre-tool", "--refuse", "x", "--path", "docs"]);
    assert!(t.list().contains("by someone the engine could not tell"), "{}", t.list());
    assert!(t.stopped("worker", &write("docs/a.md")).is_some());
}

#[test]
fn refuse_stops_only_what_matches() {
    let t = team();
    let push = bash("git push origin main");
    // Each with calls that are stopped and calls that pass.
    let cases: [(&[&str], Vec<_>, Vec<_>); 4] = [
        (
            &["--tool", "WebFetch|Bash"],
            vec![push.clone(), bash("ls")],
            vec![write("src/a.rs"), ("Read", json!({"file_path": "src/a.rs"}))],
        ),
        (
            &["--match", "git push*"],
            vec![push.clone(), bash("cd x && FOO=1 git -C y push"), ("Monitor", json!({"command": "git push"}))],
            vec![
                bash("git pull"),
                bash("echo git push"),
                write("git push"),
                // A field of that name in a tool that runs no command.
                ("Other", json!({"command": "git push"})),
            ],
        ),
        (
            &["--path", "src/parser"],
            vec![write("src/parser/new.rs"), ("Edit", json!({"file_path": t.fx.root.join("src/parser/a.rs")}))],
            vec![write("src/parser2/a.rs"), bash("touch src/parser/a.rs"), ("Read", json!({"file_path": "src/parser/a.rs"}))],
        ),
        (
            &["--tool", "Write", "--path", "docs"],
            vec![write("docs/a.md")],
            vec![("Edit", json!({"file_path": "docs/a.md"})), write("src/a.rs")],
        ),
    ];
    for (narrow, stopped, passes) in cases {
        let id = t.limit(narrow);
        for call in &stopped {
            assert!(t.stopped("worker", call).is_some(), "{narrow:?} {call:?}");
        }
        for call in &passes {
            assert_eq!(t.stopped("worker", call), None, "{narrow:?} {call:?}");
        }
        t.lift(&id);
        assert_eq!(t.stopped("worker", &stopped[0]), None, "{narrow:?}");
    }
    // The scope: one session with its agents, and one role.
    let id = t.limit(&["--tool", "Bash", "--scope", "session:worker"]);
    assert!(t.stopped("worker", &push).is_some());
    assert!(t.stopped("worker/a1", &push).is_some());
    assert_eq!(t.stopped("lead/a1", &push), None);
    t.lift(&id);
    let plugin = t.limit(&["--tool", "Read", "--scope", "role:pack:builder"]);
    t.lift(&plugin);
    let id = t.limit(&["--tool", "Bash", "--scope", "role:builder"]);
    assert!(t.stopped("lead/a1", &push).is_some());
    assert_eq!(t.stopped("worker", &push), None);
    t.lift(&id);
    // The first entry in the order of the table answers.
    let (first, second) = (t.limit(&["--tool", "Bash"]), t.limit(&["--match", "git *"]));
    let said = t.stopped("worker", &push).unwrap();
    assert!(said.contains(&first) && !said.contains(&second), "{said}");
}

#[test]
fn an_entry_ends_once_it_stopped_or_at_its_gate_with_a_line() {
    let t = team();
    let push = bash("git push");
    t.limit(&["--match", "git push*", "--end", "once"]);
    assert_eq!(t.stopped("worker", &bash("ls")), None);
    assert!(t.stopped("worker", &push).is_some());
    assert_eq!(t.stopped("worker", &push), None);
    let line = t.lines(HOOK_REMOVED).pop().unwrap();
    assert_eq!((&line["id"], &line["by"]), (&json!("H-1"), &Value::Null));
    assert!(!t.checklist("lead").contains("could not tell"));

    let records = t.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n\n- N-1 | promise | It works.\n").unwrap();
    t.fx.must(&["gate", "open", "plan", "--kind", "design"]);
    t.limit(&["--match", "git push*", "--end", "gate:plan"]);
    assert!(t.stopped("worker", &push).is_some());
    t.fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    t.fx.human("I approve the plan");
    t.fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
    assert_eq!(t.stopped("worker", &push), None);
    assert!(!t.list().contains("H-2"), "{}", t.list());
    let line = t.lines(HOOK_REMOVED).pop().unwrap();
    assert!(line["why"].as_str().unwrap().contains("plan"), "{line}");
}

#[test]
fn the_line_of_an_entry_that_ended_is_written_later_when_the_log_is_busy() {
    let t = team();
    t.limit(&["--tool", "Bash", "--end", "once"]);
    let busy = t.fx.project().workspace_lock_path("locks/workspace.lock");
    let held = fs::File::options().write(true).open(&busy).unwrap();
    held.lock().unwrap();
    // The hook waits for no lock for long: the entry ends, and its line waits for the next command.
    let started = std::time::Instant::now();
    assert!(t.stopped("worker", &bash("ls")).is_some());
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    held.unlock().unwrap();
    assert!(t.lines(HOOK_REMOVED).is_empty());
    assert!(!t.list().contains("H-1"), "{}", t.list());
    for _ in 0..2 {
        t.fx.must(&["ledger"]);
        assert_eq!(t.lines(HOOK_REMOVED).len(), 1);
    }
    assert_eq!(t.stopped("worker", &bash("ls")), None);
}

#[test]
fn refuse_says_what_why_who_and_how_to_ask() {
    let t = team();
    let id = t.limit(&["--tool", "Write", "--path", "src/parser", "--scope", "session:worker"]);
    let said = t.stopped("worker", &write("src/parser/a.rs")).unwrap();
    assert_four_parts(&said);
    let at = t.lines(HOOK_ADDED)[0]["entry"]["at"].as_str().unwrap().to_string();
    for part in [
        "the tool Write with a write to a file that matches `src/parser`",
        WHY,
        &format!("the rule {id}, set {at} by session lead"),
        "a rule of the lead and not of the engine",
        "ask whoever started you",
    ] {
        assert!(said.contains(part), "`{part}` in {said}");
    }
    // The list shows the same to everybody.
    let list = t.list();
    let line = format!(
        "{id}: stops the tool Write with a write to a file that matches `src/parser`; for session worker; never ends. Why: {WHY} Set {at} by session lead."
    );
    assert!(list.contains(&line), "{list}");
}

#[test]
fn refuse_passes_the_setter_and_a_single_bf_call() {
    let t = team();
    t.ok("lead", &["hooks", "setter", "add", "worker"]);
    let set = ["hooks", "add", "pre-tool", "--refuse", "Mine.", "--tool", "Bash"];
    t.ok("worker", &set);
    t.ok("lead", &["hooks", "setter", "drop", "worker"]);
    // The session that set it passes, and its agent does not.
    let ls = bash("ls");
    assert_eq!(t.stopped("worker", &ls), None);
    assert!(t.stopped("worker/a1", &ls).is_some());
    // That frees it of its own entry and of no other.
    let id = t.limit(&["--tool", "Bash"]);
    let said = t.stopped("worker", &ls).unwrap();
    assert!(said.contains(&id), "{said}");
    // One call of the engine always runs, and what it carries is looked at.
    for free in ["bf next", "bf hooks list", "bf job show parser 2>&1"] {
        assert_eq!(t.stopped("worker/a1", &bash(free)), None, "{free}");
    }
    for line in [
        "bf next && ls",
        "bf next | sh",
        "bf next $(ls)",
        "bf verify run tests -- ls",
    ] {
        assert!(t.stopped("worker/a1", &bash(line)).is_some(), "{line}");
    }
    t.lift(&id);
    t.lift("H-1");
    t.limit(&["--match", "git push*"]);
    for line in ["bf verify run t -- git push", "cd x && bf verify run t -- git push o"] {
        assert!(t.stopped("worker", &bash(line)).is_some(), "{line}");
    }
    assert_eq!(t.stopped("worker", &bash("bf verify run t -- git pull")), None);

    // What a check runs stands in the log, and it is matched like a command on the line.
    let p = t.fx.project();
    registered(&p, "push", &["git", "push", "origin"]);
    registered(&p, "pull", &["git", "pull"]);
    t.ok("lead", &["duty", "add", "d", "--for", "everyone", "--proof", "check", "--why", "x", "--check", "push"]);
    for line in [
        "bf verify run --token t push",
        "bf verify run --intent first --token t push",
        "bf duty run d",
        "cd x && bf duty run d",
    ] {
        assert!(t.stopped("worker", &bash(line)).is_some(), "{line}");
    }
    // Another check, one that is not there, and a call that only names the words.
    for line in [
        "bf verify run --token t pull",
        "bf verify run --token t nothing",
        "bf duty run nothing",
        "bf verify run --intent nothing --token t push",
        "bf check ask x --token t --why y -- git push",
        "bf check list",
    ] {
        assert_eq!(t.stopped("worker", &bash(line)), None, "{line}");
    }
    assert_eq!(t.stopped("lead", &bash("bf verify run --token t push")), None);
}

#[test]
fn a_call_from_outside_the_project_is_one_of_the_sessions_project() {
    let t = team();
    t.limit(&["--path", "src"]);
    let elsewhere = tempfile::tempdir().unwrap();
    let call = |file: Value| {
        let payload = json!({"session_id": "worker", "cwd": elsewhere.path(),
            "hook_event_name": "PreToolUse", "tool_name": "Write",
            "tool_input": {"file_path": file, "content": "x"}});
        t.guard_raw(&payload).to_string()
    };
    assert!(call(json!(t.fx.root.join("src/a.rs"))).contains("deny"));
    assert!(!call(json!(elsewhere.path().join("a.rs"))).contains("deny"));
}

#[test]
fn refuse_fails_open() {
    let t = team();
    t.limit(&["--tool", "Bash"]);
    let ls = bash("ls");
    assert!(t.stopped("worker", &ls).is_some());
    let table = t.fx.state_dir().join("hooks.copy.json");
    let whole = fs::read_to_string(&table).unwrap();
    let with = |change: &dyn Fn(&mut Value)| {
        let mut v: Value = serde_json::from_str(&whole).unwrap();
        change(&mut v["table"]);
        v.to_string()
    };
    for (what, text) in [
        ("no table", String::new()),
        ("half a table", whole[..whole.len() / 2].to_string()),
        ("a later version", with(&|v| v["version"] = json!(99))),
        ("an unknown field", with(&|v| v["entries"][0]["only_on"] = json!("Monday"))),
        ("an unknown field inside", with(&|v| v["entries"][0]["scope"]["but"] = json!("a"))),
        ("an unknown scope", with(&|v| v["entries"][0]["scope"]["kind"] = json!("moon"))),
        ("a gate of an intent that is gone", with(&|v| {
            v["entries"][0]["end"] = json!({"kind": "gate", "name": "plan"});
            v["entries"][0]["intent"] = json!("default/gone");
        })),
    ] {
        fs::write(&table, text).unwrap();
        assert_eq!(t.stopped("worker", &ls), None, "{what}");
    }
    fs::write(&table, &whole).unwrap();
    assert!(t.stopped("worker", &ls).is_some());
    // A log that does not hold together says of nobody who may set rules.
    let log = t.fx.project().workspace_log_path();
    let kept = fs::read_to_string(&log).unwrap();
    fs::write(&log, kept.replace("hook.added", "hook.addad")).unwrap();
    assert_eq!(t.stopped("worker", &ls), None);
    fs::write(&log, kept).unwrap();
    assert!(t.stopped("worker", &ls).is_some());
}

#[test]
fn a_machine_without_the_key_refuses_nothing() {
    let t = team();
    t.limit(&["--tool", "Bash"]);
    let key = t.fx.project().key_path();
    let kept = fs::read(&key).unwrap();
    fs::remove_file(&key).unwrap();
    assert_eq!(t.stopped("worker", &bash("ls")), None);
    for args in [
        &["hooks", "add", "pre-tool", "--refuse", "x", "--tool", "Bash"][..],
        &["hooks", "remove", "H-1", "--why", "x"],
        &["hooks", "setter", "add", "worker"],
    ] {
        let o = t.fx.refused(args);
        assert!(o.stderr.contains("key"), "{}", o.all());
    }
    fs::write(&key, kept).unwrap();
    assert!(t.stopped("worker", &bash("ls")).is_some());
}

#[test]
fn the_ledger_lists_every_rule_that_was_set_or_taken_off() {
    let t = team();
    let id = t.limit(&["--path", "src"]);
    t.lift(&id);
    t.fx.must(&["hooks", "add", "pre-tool", "--refuse", "Not yet.", "--tool", "Bash"]);
    // An entry that stops nothing is no rule for others.
    t.fx.must(&["hooks", "add", "stop", "--reminder", "x"]);
    let v = t.fx.must(&["ledger", "--json"]).json();
    let rules = v["engine"]["rules"].as_array().unwrap();
    let seen: Vec<_> = rules
        .iter()
        .map(|r| {
            let text = |k: &str| r[k].as_str().unwrap().to_string();
            (text("change"), text("rule"), text("why"), text("by"))
        })
        .collect();
    let row = |a: &str, b: &str, c: &str, d: &str| (a.into(), b.into(), c.into(), d.into());
    assert_eq!(
        seen,
        [
            row("set", "H-1", WHY, "lead"),
            row("taken_off", "H-1", "It did its work.", "lead"),
            row("set", "H-2", "Not yet.", ""),
        ]
    );
    assert!(rules.iter().all(|r| r["at"].is_string() && r["what"].is_string()));
    assert_eq!(rules[2]["told"], false);
}

#[test]
fn a_pass_left_by_one_caller_names_no_other() {
    let t = team();
    t.fx.must(&["hooks", "add", "stop", "--reminder", "x"]);
    let id = t.limit(&["--path", "src"]);
    // The lead's command fails, and takes its pass along.
    assert_eq!(t.run("lead", &["hooks", "remove", "H-9"]).code, 2);
    t.ok("lead", &["hooks", "remove", "H-1"]);
    t.fx.must(&["hooks", "remove", &id, "--why", "x"]);
    assert_eq!(t.lines(HOOK_REMOVED)[0]["by"], "");
}

#[test]
fn a_field_named_command_hides_no_call_of_another_tool() {
    let t = team();
    t.limit(&["--path", "src"]);
    let call = ("Write", json!({"file_path": "src/a.rs", "content": "x", "command": "bf next"}));
    assert!(t.stopped("worker", &call).is_some());
}

#[test]
fn a_command_tool_of_the_policy_is_read_like_the_shell() {
    let t = team();
    let policy = t.fx.root.join("factory/policy.toml");
    let text = fs::read_to_string(&policy).unwrap();
    let list = "command_tools = [\"mcp__scripts__\"]\n";
    let text = match text.contains("[guard]") {
        true => text.replacen("[guard]\n", &format!("[guard]\n{list}"), 1),
        false => format!("{text}\n[guard]\n{list}"),
    };
    fs::write(&policy, text).unwrap();
    assert_eq!(t.fx.project().policy.guard.command_tools, ["mcp__scripts__"]);
    t.limit(&["--match", "git push*"]);
    let run = |line: &str| ("mcp__scripts__run", json!({"script": line}));
    assert!(t.stopped("worker", &run("cd x && git push")).is_some());
    assert_eq!(t.stopped("worker", &run("git pull")), None);
    let other = ("mcp__other__run", json!({"script": "git push"}));
    assert_eq!(t.stopped("worker", &other), None);
}

/// Sessions that are tied to no intent, in a project with two.
struct Untied {
    w: TwoIntents,
}

impl Untied {
    fn run(&self, args: &[&str], stdin: &Value, more: &[(&str, &str)]) -> Out {
        let env = [&[("BF_TEST_UNTIED", "1")], more].concat();
        self.w.bf_env_stdin(args, &stdin.to_string(), &env)
    }

    fn say(&self, session: &str, text: &str) {
        let payload = json!({"session_id": session, "cwd": self.w.root, "prompt": text,
            "hook_event_name": "UserPromptSubmit"});
        assert_eq!(self.run(&["human-turn"], &payload, &[]).code, 0);
    }

    /// A command as the harness runs it, for a session or an agent of it.
    fn act(&self, who: &str, args: &[&str]) -> Out {
        let (session, agent) = who.split_once('/').unwrap_or((who, ""));
        let mut call = json!({"session_id": session, "cwd": self.w.root, "tool_name": "Bash",
            "hook_event_name": "PreToolUse", "tool_input": {"command": typed(args)}});
        if !agent.is_empty() {
            call["agent_id"] = json!(agent);
            call["agent_type"] = json!("builder");
        }
        self.run(&["guard"], &call, &[]);
        let out = self.run(args, &Value::Null, &[("BF_SESSION", session)]);
        call["hook_event_name"] = json!("PostToolUse");
        self.run(&["hook", "post-tool"], &call, &[]);
        out
    }
}

#[test]
fn a_lead_tied_to_no_intent_sets_rules_and_its_agent_does_not() {
    let u = Untied { w: TwoIntents::new() };
    u.say("lead", "Please build the parser.");
    let set = ["hooks", "add", "pre-tool", "--refuse", "x", "--path", "src"];
    let o = u.act("lead/a1", &set);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = u.act("lead", &set);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = u.act("lead/a1", &["hooks", "remove", "H-1", "--why", "x"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = u.act("lead", &["hooks", "setter", "add", "conductor"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let list = u.act("lead", &["hooks", "list"]).stdout;
    assert!(list.contains("by session lead"), "{list}");
    // The line on a removal by nobody known reaches a lead with no intent, and ends a day after it did.
    let o = u.run(&["hooks", "remove", "H-1", "--why", "x"], &Value::Null, &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let next = |secs: u64| {
        let at = (bf::util::now_secs() + secs).to_string();
        let env = [("BF_SESSION", "lead"), ("BF_TEST_NOW", at.as_str())];
        u.run(&["next"], &Value::Null, &env).stdout
    };
    assert!(next(0).contains("could not tell: H-1"), "{}", next(0));
    assert!(next(60 * 60).contains("could not tell: H-1"));
    assert!(!next(25 * 60 * 60).contains("could not tell"));
}

#[test]
fn a_caller_tied_to_no_intent_is_named_in_a_project_with_one_intent_too() {
    let fx = Fx::light_intent();
    let env = |session: &'static str| [("BF_TEST_UNTIED", "1"), ("BF_SESSION", session)];
    let act = |agent: &str, args: &[&str]| {
        let mut call = json!({"session_id": "lead", "cwd": fx.root, "tool_name": "Bash",
            "hook_event_name": "PreToolUse", "tool_input": {"command": typed(args)}});
        if !agent.is_empty() {
            call["agent_id"] = json!(agent);
            call["agent_type"] = json!("builder");
        }
        let o = fx.bf_env(&fx.root, &["guard"], &call.to_string(), &env("lead"));
        assert_eq!(o.code, 0, "{}", o.all());
        let out = fx.bf_env(&fx.root, args, "", &env("lead"));
        call["hook_event_name"] = json!("PostToolUse");
        let hook = ["hook", "post-tool"];
        fx.bf_env(&fx.root, &hook, &call.to_string(), &env("lead"));
        out
    };
    let set = ["hooks", "add", "pre-tool", "--refuse", "x", "--path", "src"];
    assert_eq!(act("a1", &set).code, 2);
    let o = act("", &set);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = act("", &["hooks", "setter", "add", "conductor"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(act("a1", &["hooks", "remove", "H-1", "--why", "x"]).code, 2);
}

#[test]
fn a_project_takes_rules_off_in_its_own_language_once_its_policy_has_the_words() {
    let t = team();
    let id = t.limit(&["--path", "src"]);
    t.say("worker", "Bitte H-1 entfernen.");
    let off = ["hooks", "remove", &id, "--why", "x", "--quote", "H-1 entfernen"];
    let said = t.no("worker", &off);
    assert!(said.contains("`removal_words`"), "{said}");
    let own = "removal_words = [\"... entfernen\", ";
    policy_kept_by_the_human(&t.fx, "removal_words = [", own);
    t.ok("worker", &off);
}

/// A word that the project took out of its list still tells that a message is about two rules.
#[test]
fn a_word_that_was_taken_out_hides_no_second_rule() {
    let t = team();
    let one = t.limit(&["--path", "src"]);
    let two = t.limit(&["--path", "docs"]);
    t.fx.set_policy("\"drop ...\", ", "");
    let words = format!("Take {one} off. Drop {two}.");
    t.say("worker", &words);
    let quote = format!("Take {one} off.");
    t.no("worker", &["hooks", "remove", &one, "--why", "x", "--quote", &quote]);
    let quote = format!("Drop {two}.");
    t.no("worker", &["hooks", "remove", &two, "--why", "x", "--quote", &quote]);
}

#[test]
fn an_untold_removal_with_words_shows_to_the_lead_too() {
    let t = team();
    let id = t.limit(&["--path", "src"]);
    t.say("worker", "Take H-1 off.");
    // The guard saw no such line, so only the session is known, and an agent of it may be the one who asks.
    let off = ["hooks", "remove", &id, "--why", "x", "--quote", "Take H-1 off."];
    let o = t.fx.bf_env(&t.fx.root, &off, "", &[("BF_SESSION", "worker")]);
    assert_eq!(o.code, 0, "{}", o.all());
    let shown = t.checklist("lead");
    assert!(shown.contains("by someone the engine could not tell: H-1"), "{shown}");
}

#[test]
fn the_humans_word_is_found_after_the_session_moved_to_another_intent() {
    let w = TwoIntents::new();
    let tie = |session: &str, intent: &str| {
        let f = bf::session::files::SessionFile {
            space: Some("default".into()),
            intent: Some(intent.into()),
            ..Default::default()
        };
        bf::session::files::write(&w.project("default", intent), session, &f).unwrap();
    };
    // The fixture makes the folders of its intents and no line for them.
    let p = w.project("default", "alpha");
    for intent in ["alpha", "beta"] {
        let line = json!({"space": "default", "intent": intent});
        let line = bf::events::Event::new("intent.created", line);
        bf::context::record::append_to(&p, &bf::events::Scope::Workspace, line).unwrap();
    }
    tie("lead", "alpha");
    let payload = json!({"session_id": "lead", "cwd": w.root, "prompt": "Nobody writes below src/parser today.",
        "hook_event_name": "UserPromptSubmit"});
    assert_eq!(w.bf_stdin(&["human-turn"], &payload.to_string()).code, 0);
    let alpha = bf::events::load_log(&w.project("default", "alpha")).unwrap().events;
    assert!(alpha.iter().any(|l| l["kind"] == "human.turn" && l["session"] == "lead"), "{alpha:?}");
    tie("lead", "beta");
    let set = ["hooks", "add", "pre-tool", "--refuse", "x", "--path", "src/parser", "--quote",
        "Nobody writes below src/parser today"];
    let o = w.bf_env(&set, &[("BF_SESSION", "lead")]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn what_is_kept_of_a_caller_ends_with_the_next_line_of_a_log() {
    let t = team();
    t.limit(&["--tool", "Bash"]);
    let later = (bf::util::now_secs() + 600).to_string();
    let ls = json!({"session_id": "worker", "cwd": t.fx.root, "tool_name": "Bash",
        "hook_event_name": "PreToolUse", "tool_input": {"command": "ls"}})
    .to_string();
    let root = t.fx.root.to_string_lossy().to_string();
    let stopped = || {
        let args = ["guard", "--root", &root];
        let o = t.fx.bf_env(&t.fx.root, &args, &ls, &[("BF_TEST_NOW", &later)]);
        o.stdout.contains("\"deny\"")
    };
    assert!(stopped());
    assert!(t.fx.state_dir().join("placed/worker.json").exists());
    assert!(stopped());
    t.ok("lead", &["hooks", "setter", "add", "worker"]);
    assert!(!stopped());
    t.ok("lead", &["hooks", "setter", "drop", "worker"]);
    assert!(stopped());
}

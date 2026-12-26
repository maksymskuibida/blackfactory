//! The judge on rule changes: what the human's words ask for is accepted and put in force, and nothing else is. The
//! commands run with the guard before them, as the harness runs them.

use crate::common;
use crate::rule_files::{rules, Rules, OTHER, SESSION};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

pub const BRIEF: &str = "# Rules\n\nBe kind.\nWrite short sentences.\n";
pub const WORDS: &str = "From now on write short sentences, please.";

pub fn judged() -> Rules {
    let r = rules();
    install_judge(&r);
    r.starts();
    r
}

/// Ask the judge about the file as it is now, and have it answer `asked`.
pub fn the_judge_says_asked(r: &Rules, path: &str, quote: &str) {
    let t = token(&ask(r, &["--rule", path], quote));
    let o = give(r, JUDGE, &t, &asked(path));
    assert_eq!(o.code, 0, "{}", o.all());
}

pub fn install_judge(r: &Rules) {
    let agents = r.path(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    let judge = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents/judge.md");
    fs::copy(judge, agents.join("judge.md")).unwrap();
}

/// A command that the guard saw first, from the main session or from an agent of it.
pub fn seen(r: &Rules, agent: Option<(&str, &str)>, args: &[&str], stdin: &str) -> Out {
    let mut call = json!({"tool_name": "Bash", "session_id": SESSION,
        "tool_input": {"command": format!("bf {}", args.join(" "))}, "cwd": r.fx.root.to_string_lossy()});
    if let Some((id, kind)) = agent {
        call["agent_id"] = json!(id);
        call["agent_type"] = json!(kind);
    }
    let o = r.fx.bf_stdin(&r.fx.root, &["guard"], &call.to_string());
    assert!(o.code == 0 && !o.stdout.contains("deny"), "{}", o.all());
    r.fx.bf_env(&r.fx.root, args, stdin, &[("BF_SESSION", SESSION)])
}

pub fn ask(r: &Rules, what: &[&str], quote: &str) -> Out {
    let mut args = vec!["verdict", "ask", "--json"];
    args.extend(what);
    args.extend(["--quote", quote]);
    seen(r, None, &args, "")
}

pub fn token(o: &Out) -> String {
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()["token"].as_str().unwrap().to_string()
}

pub fn give(r: &Rules, agent: Option<(&str, &str)>, token: &str, text: &str) -> Out {
    let args = ["verdict", "give", "--token", token, "--file", "-"];
    seen(r, agent, &args, text)
}

pub const JUDGE: Option<(&str, &str)> = Some(("judge-1", "judge"));

pub fn asked(path: &str) -> String {
    format!("- {path} | asked | The words ask for it.")
}

pub fn no(o: Out) -> String {
    assert_eq!(o.code, 2, "{}", o.all());
    for part in ["refused", "because", "do_this", "it_worked_when"] {
        let words = o.all().replace([' ', '"'], "_");
        assert!(words.contains(part), "{part}: {}", o.all());
    }
    o.all()
}

#[test]
fn an_asked_change_is_accepted() {
    let r = judged();
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    let t = token(&ask(&r, &["--rule", "CLAUDE.md"], "write short sentences"));
    let o = give(&r, JUDGE, &t, &asked("CLAUDE.md"));
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(BRIEF));
    let line = r.lines("rulefile.accepted").pop().unwrap();
    let judged = r.lines("rulefile.judged").pop().unwrap();
    assert_eq!(line["from"], "verdict");
    assert_eq!(line["judged"], judged["seq"]);
    assert_eq!(judged["ask"], r.lines("rulefile.asked")[0]["seq"]);
    assert!(r.ends().is_null());
    assert_eq!(r.read("CLAUDE.md"), BRIEF);
    // One message may carry several edits: it is not used up.
    let policy = "# Policy\n\nWrite short sentences.\n";
    r.write("factory/policy.md", policy);
    let t = token(&ask(&r, &["--rule", "factory/policy.md"], WORDS));
    assert_eq!(
        give(&r, JUDGE, &t, &asked("factory/policy.md")).code,
        0
    );
    assert_eq!(r.accepted("factory/policy.md").as_deref(), Some(policy));
}

#[test]
fn the_token_of_the_ask_is_in_no_file() {
    let r = judged();
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    let t = token(&ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    let mut dirs = vec![r.fx.root.clone(), r.fx.state_dir()];
    while let Some(d) = dirs.pop() {
        for e in fs::read_dir(d).unwrap().flatten() {
            let kind = e.file_type().unwrap();
            if kind.is_dir() {
                dirs.push(e.path());
            } else if kind.is_file() {
                let text = fs::read(e.path()).unwrap();
                let text = String::from_utf8_lossy(&text);
                assert!(!text.contains(&t), "{}", e.path().display());
            }
        }
    }
}

#[test]
fn an_asked_change_of_the_settings_takes_effect_and_shows_on_the_list() {
    let r = judged();
    let policy = r.read("factory/policy.toml");
    let newer = format!("{policy}\n[human]\nname_same_wait = true\n");
    // The policy of the fixture may hold the table already.
    let newer = match policy.contains("[human]") {
        true => policy.replacen("[human]\n", "[human]\nname_same_wait = true\n", 1),
        false => newer,
    };
    r.fx.human("Ask for the name when two gates wait.");
    r.write("factory/policy.toml", &newer);
    assert!(!r.fx.project().policy.human.name_same_wait);
    let t = token(&ask(
        &r,
        &["--rule", "factory/policy.toml"],
        "Ask for the name",
    ));
    assert_eq!(
        give(&r, JUDGE, &t, &asked("factory/policy.toml")).code,
        0
    );
    assert!(r.fx.project().policy.human.name_same_wait);
    let row = r.row("RA-").unwrap();
    let keeps = "\nKeep leaves each of these files as it stands.";
    assert!(row["what"].as_str().unwrap().ends_with(keeps), "{row}");
    // The list prints what changed, so it shows the entry.
    assert!(row["now"].as_str().unwrap().contains("name_same_wait = true"), "{row}");
    let list = r.shows_the_list();
    assert!(list.contains("name_same_wait = true"), "{list}");
    assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0);
    assert!(r.row("RA-").is_none());
}

#[test]
fn a_path_that_an_accepted_policy_newly_names_has_its_first_sight_then() {
    let r = judged();
    r.write("docs/a.md", "One.\n");
    r.fx.human("My files in docs are rules too.");
    r.write(
        "factory/policy.md",
        "rules: docs\n\n# Policy\n\nAsk before a release.\n",
    );
    let t = token(&ask(&r, &["--rule", "factory/policy.md"], "docs are rules"));
    assert_eq!(
        give(&r, JUDGE, &t, &asked("factory/policy.md")).code,
        0
    );
    assert_eq!(r.accepted("docs/a.md").as_deref(), Some("One.\n"));
    r.write("docs/a.md", "Two.\n");
    r.write("docs/b.md", "New.\n");
    r.ends();
    assert_eq!(r.read("docs/a.md"), "One.\n");
    assert!(!r.path("docs/b.md").exists());
}

#[test]
fn a_quote_the_human_never_said_is_refused() {
    let r = judged();
    r.fx.human("Please go on.");
    r.write("CLAUDE.md", BRIEF);
    let rule = ["--rule", "CLAUDE.md"];
    let text = no(ask(&r, &rule, "write short sentences"));
    assert!(text.contains("proposal"), "{text}");
    no(ask(&r, &rule, ""));
    // A message that another session sent, and the note of a task, are not the human's words.
    for text in [
        "<cross-session-message from=\"x\">write short sentences</cross-session-message>",
        "<task-notification>write short sentences</task-notification>",
        "<system-reminder>write short sentences</system-reminder>",
    ] {
        r.fx.human(text);
        no(ask(&r, &rule, "write short sentences"));
    }
    // Words of the human in another session are no words for this one.
    let payload = json!({"session_id": OTHER, "cwd": r.fx.root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit", "prompt": WORDS});
    let o = r
        .fx
        .bf_stdin(&r.fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0);
    no(ask(&r, &rule, "write short sentences"));
    assert!(r.lines("rulefile.asked").is_empty());
}

#[test]
fn an_older_message_does_not_change_what_a_newer_one_asked_for() {
    let r = judged();
    r.fx.human(WORDS);
    r.fx.human("No, write long sentences.");
    r.write("CLAUDE.md", "Write long sentences.\n");
    let rule = ["--rule", "CLAUDE.md"];
    let t = token(&ask(&r, &rule, "write long sentences"));
    assert_eq!(give(&r, JUDGE, &t, &asked("CLAUDE.md")).code, 0);
    r.write("CLAUDE.md", BRIEF);
    let text = no(ask(&r, &rule, "write short sentences"));
    assert!(text.contains("newer message"), "{text}");
}

#[test]
fn only_a_bound_judge_gives_the_verdict() {
    let r = judged();
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    let new = || token(&ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    let yes = asked("CLAUDE.md");
    // Not the asker, and not an agent of another kind. Each try spends its token.
    for agent in [None, Some(("helper-1", "claude"))] {
        let t = new();
        no(give(&r, agent, &t, &yes));
        no(give(&r, JUDGE, &t, &yes));
    }
    // Not without the token, not for another file, not for a part, not in other words.
    no(give(&r, JUDGE, "0123456789ab", &yes));
    let both = format!("{yes}\n{}", asked("factory/policy.md"));
    for text in [
        asked("factory/policy.md").as_str(),
        both.as_str(),
        "",
        "- CLAUDE.md | fix | It is a fix.",
    ] {
        no(give(&r, JUDGE, &new(), text));
    }
    // Not for a text that is gone, and not after a newer ask.
    let t = new();
    r.write("CLAUDE.md", "Another text.\n");
    let text = no(give(&r, JUDGE, &t, &yes));
    assert!(text.contains("changed after the ask"), "{text}");
    r.write("CLAUDE.md", BRIEF);
    let (old, t) = (new(), new());
    let text = no(give(&r, JUDGE, &old, &yes));
    assert!(text.contains("a newer ask about the same file ended it"), "{text}");
    assert_ne!(r.accepted("CLAUDE.md").as_deref(), Some(BRIEF));
    // Once, and not twice.
    assert_eq!(give(&r, JUDGE, &t, &yes).code, 0);
    no(give(&r, JUDGE, &t, &yes));
    let refused = r.lines("rulefile.judged").into_iter();
    assert_eq!(refused.filter(|e| e["refused"].is_string()).count(), 7);
}

/// A pass that a call did not use serves nobody else, for the judge of rule files too.
#[test]
fn a_pass_left_behind_names_nobody_else() {
    let r = judged();
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    // The judge's call stops at its file, and then the asker answers.
    let t = token(&ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    let missing = ["verdict", "give", "--token", &t, "--file", "missing.md"];
    assert_ne!(seen(&r, JUDGE, &missing, "").code, 0);
    let text = no(give(&r, None, &t, &asked("CLAUDE.md")));
    assert!(text.contains("no pass"), "{text}");
    // The asker's ask is refused, and then the judge asks inside another program.
    no(ask(&r, &["--rule", "OTHER.md"], WORDS));
    let args = ["verdict", "ask", "--json", "--rule", "CLAUDE.md", "--quote", WORDS];
    let text = no(r.fx.bf_env(&r.fx.root, &args, "", &[("BF_SESSION", SESSION)]));
    assert!(text.contains("no pass"), "{text}");
    assert_ne!(r.accepted("CLAUDE.md").as_deref(), Some(BRIEF));
}

#[test]
fn a_late_verdict_puts_the_text_in() {
    let r = judged();
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    let t = token(&ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    // The asker's own turn ends before the judge answers.
    r.ends();
    assert_ne!(r.read("CLAUDE.md"), BRIEF);
    assert!(r.row("RP-1").is_some());
    assert_eq!(give(&r, JUDGE, &t, &asked("CLAUDE.md")).code, 0);
    assert_eq!(r.read("CLAUDE.md"), BRIEF);
    assert!(r.row("RP-1").is_none());
    // The text of a proposal goes the same way, also after the human closed the entry.
    r.starts();
    let longer = format!("{BRIEF}Use no dashes.\n");
    r.write("CLAUDE.md", &longer);
    r.ends();
    r.shows_the_list();
    assert_eq!(r.word("I do not want RP-2.", &["--decline", "RP-2"]).code, 0);
    r.fx.human("Use no dashes in the text.");
    let o = ask(&r, &["--proposal", "RP-2"], "Use no dashes");
    let t = token(&o);
    assert_eq!(o.json()["items"][0]["now"], longer);
    assert_eq!(give(&r, JUDGE, &t, &asked("CLAUDE.md")).code, 0);
    assert_eq!(r.read("CLAUDE.md"), longer);
}

#[test]
fn an_open_ask_is_left_alone_by_another_session() {
    let r = judged();
    r.hook("prompt", OTHER, &[]);
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    token(&ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    assert!(r.hook("stop", OTHER, &[]).is_null());
    assert_eq!(r.read("CLAUDE.md"), BRIEF);
    r.ends();
    assert_ne!(r.read("CLAUDE.md"), BRIEF);
    // With no ask open, the end of any turn takes a change back that its own start did not find.
    r.write("CLAUDE.md", "Another text.\n");
    r.hook("stop", OTHER, &[]);
    assert_ne!(r.read("CLAUDE.md"), "Another text.\n");
}

#[test]
fn the_judge_sees_the_whole_message() {
    let r = judged();
    let words = "Do not write short sentences.\nI like long ones.";
    r.fx.human(words);
    r.write("CLAUDE.md", BRIEF);
    let args = ["verdict", "ask", "--rule", "CLAUDE.md", "--quote"];
    let args: Vec<&str> = args.into_iter().chain(["write short sentences"]).collect();
    let o = seen(&r, None, &args, "");
    assert_eq!(o.code, 0, "{}", o.all());
    let head = o.stdout.lines().find(|l| l.contains("holds the word "));
    let mark = head.unwrap().split("holds the word ").nth(1).unwrap();
    let mark = mark.split('.').next().unwrap();
    let marked = format!(">>>{mark} write short sentences {mark}<<<");
    let marked = words.replace("write short sentences", &marked);
    for part in [
        marked.as_str(),
        &format!("# Rules\n\nBe kind.\n--- {mark}"),
        &format!("Write short sentences.\n--- {mark}"),
    ] {
        assert!(o.stdout.contains(part), "{part}: {}", o.stdout);
    }
    let line = o.stdout.lines().find(|l| l.contains("Judge token: "));
    let line = line.unwrap();
    let t = line.rsplit(' ').next().unwrap();
    // The words forbid it. The judge says so, and the change goes back with the judge's sentence.
    let text = "- CLAUDE.md | not asked | The sentence forbids it.";
    assert_eq!(give(&r, JUDGE, t, text).code, 0);
    r.ends();
    assert_ne!(r.read("CLAUDE.md"), BRIEF);
    let kept: Value = r.lines("rulefile.proposed").pop().unwrap();
    assert_eq!(kept["why"], "The sentence forbids it.");
    // The role file of the judge says how to read such a message.
    let role = r.read(".claude/agents/judge.md");
    assert!(role.contains("not asked") && role.contains("whole message"));
    assert!(role.lines().count() <= 200);
}

#[test]
fn a_running_session_is_told_once() {
    let r = judged();
    r.hook("start", SESSION, &[]);
    r.hook("start", OTHER, &[]);
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    let t = token(&ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    assert_eq!(give(&r, JUDGE, &t, &asked("CLAUDE.md")).code, 0);
    let tool = |session: &str, agent: &str| {
        let call = json!({"tool_name": "Read", "session_id": session, "agent_id": agent,
            "tool_input": {"file_path": "README.md"}, "cwd": r.fx.root.to_string_lossy()});
        r.fx.bf_stdin(&r.fx.root, &["guard"], &call.to_string())
            .stdout
    };
    // Its agent leaves the line to it, it hears once, and no call is held for it.
    assert!(!tool(OTHER, "helper-1").contains("The rules changed"));
    let said = tool(OTHER, "");
    assert!(said.contains("The rules changed: CLAUDE.md."), "{said}");
    assert!(!said.contains("deny"));
    assert!(!tool(OTHER, "").contains("The rules changed"));
    assert!(r.hook("prompt", OTHER, &[]).is_null());
    // The session that asked, and one that starts later, are not told.
    assert!(!tool(SESSION, "").contains("The rules changed"));
    let later = "0b6f1c3e-9999-bbbb-cccc-1234567890ab";
    r.hook("start", later, &[]);
    assert!(!tool(later, "").contains("The rules changed"));
}

#[test]
fn a_picked_answer_is_the_humans_word_and_its_question_is_not() {
    let r = judged();
    let question = "May I write short sentences into your rules?";
    let questions = json!([{"question": question, "header": "Rules", "multiSelect": false,
        "options": [{"label": "Yes, do that", "description": ""}, {"label": "No", "description": ""}]}]);
    let payload = json!({"session_id": SESSION, "cwd": r.fx.root.to_string_lossy(),
        "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion", "tool_use_id": "toolu_1",
        "tool_input": {"questions": questions.clone()},
        "tool_response": {"questions": questions, "answers": {question: "Yes, do that"}}});
    let o = r
        .fx
        .bf_stdin(&r.fx.root, &["hook", "ask-answer"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    r.write("CLAUDE.md", BRIEF);
    let rule = ["--rule", "CLAUDE.md"];
    // The question is Claude's text. The judge reads it with the answer.
    no(ask(&r, &rule, "write short sentences"));
    let o = ask(&r, &rule, "Yes, do that");
    token(&o);
    let message = o.json()["message"].as_str().unwrap().to_string();
    assert!(message.contains(question), "{message}");
    assert!(message.contains(" Yes, do that "), "{message}");
}

#[test]
fn a_late_verdict_leaves_an_edit_by_hand_in_the_file() {
    let r = judged();
    r.by_hand("CLAUDE.md", "By hand.\n");
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    let t = token(&ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), "By hand.\n");
    let o = give(&r, JUDGE, &t, &asked("CLAUDE.md"));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("not put in: CLAUDE.md"), "{}", o.stdout);
    assert_eq!(r.read("CLAUDE.md"), "By hand.\n");
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(BRIEF));
}

#[test]
fn words_from_before_a_keep_do_not_put_the_proposal_in_force() {
    let r = judged();
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    r.ends();
    r.shows_the_list();
    assert_eq!(r.word("I do not want RP-1.", &["--decline", "RP-1"]).code, 0);
    let text = no(ask(&r, &["--proposal", "RP-1"], WORDS));
    assert!(text.contains("closed a proposal"), "{text}");
    r.write("CLAUDE.md", BRIEF);
    no(ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    r.fx.human("Now do write short sentences.");
    token(&ask(&r, &["--rule", "CLAUDE.md"], "Now do write"));
}

#[test]
fn a_change_is_judged_once_on_one_message() {
    let r = judged();
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    let rule = ["--rule", "CLAUDE.md"];
    let t = token(&ask(&r, &rule, WORDS));
    let text = "- CLAUDE.md | not asked | It does more.";
    assert_eq!(give(&r, JUDGE, &t, text).code, 0);
    let text = no(ask(&r, &rule, "short sentences"));
    assert!(text.contains("It does more."), "{text}");
}

/// Another session leaves the change alone for one hour after the ask, and not longer.
#[test]
fn an_ask_older_than_an_hour_holds_nobody_back() {
    for (minutes, holds) in [(58, true), (62, false), (120, false)] {
        let r = judged();
        r.hook("prompt", OTHER, &[]);
        r.fx.human(WORDS);
        r.write("CLAUDE.md", BRIEF);
        token(&ask(&r, &["--rule", "CLAUDE.md"], WORDS));
        // The quick copy gets the time of an ask from that long ago.
        let file = r.fx.state_dir().join("rulefiles.json");
        let mut copy: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let old = bf::util::rfc3339(bf::util::now_secs() - minutes * 60);
        copy["asks"][0]["at"] = json!(old);
        fs::write(&file, copy.to_string()).unwrap();
        r.hook("stop", OTHER, &[]);
        assert_eq!(r.read("CLAUDE.md") == BRIEF, holds, "after {minutes} minutes");
    }
}

#[test]
fn a_text_accepted_during_the_turn_is_the_one_that_goes_back() {
    let r = judged();
    r.by_hand("CLAUDE.md", "By hand.\n");
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    the_judge_says_asked(&r, "CLAUDE.md", WORDS);
    r.write("CLAUDE.md", "Unasked.\n");
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), BRIEF);
    // The edit by hand is kept too.
    let kept = r.lines("rulefile.proposed").into_iter();
    let kept: Vec<Value> = kept.map(|e| e["new"].clone()).collect();
    assert_eq!(kept, ["Unasked.\n", "By hand.\n"]);
}

#[test]
fn a_proposal_is_judged_whatever_the_file_holds() {
    let r = judged();
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    r.ends();
    r.by_hand("CLAUDE.md", "By hand.\n");
    let t = token(&ask(&r, &["--proposal", "RP-1"], WORDS));
    let o = give(&r, JUDGE, &t, &asked("CLAUDE.md"));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("not put in: CLAUDE.md"), "{}", o.stdout);
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some(BRIEF));
    assert_eq!(r.read("CLAUDE.md"), "By hand.\n");
}

#[test]
fn words_from_before_the_list_was_seen_do_not_put_a_change_by_hand_in_force() {
    let r = judged();
    r.fx.human(WORDS);
    // The log counts in seconds.
    std::thread::sleep(std::time::Duration::from_millis(1_100));
    r.by_hand("CLAUDE.md", BRIEF);
    r.shows_the_list();
    assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0);
    let text = no(ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    assert!(text.contains("closed a proposal"), "{text}");
}

#[test]
fn in_a_log_that_no_sync_joined_the_numbers_decide_whatever_the_clock_did() {
    let r = judged();
    r.fx.human(WORDS);
    let p = r.fx.project();
    let old = r.accepted("CLAUDE.md");
    let (was, now) = (old.as_deref(), Some(BRIEF));
    let shas = (bf::rulefiles::sha_of(was), bf::rulefiles::sha_of(now));
    // The Keep that closed the text came after these words, on a clock that had been set back.
    let lines = vec![
        ("rulefile.proposed".to_string(), json!({"id": "RP-1", "path": "CLAUDE.md", "old": old,
            "new": BRIEF, "old_sha256": shas.0, "new_sha256": shas.1, "session": "s"})),
        ("rulefile.closed".to_string(), json!({"ids": ["RP-1"], "word": 99, "message": 98,
            "word_log": "default/first", "message_log": "default/first",
            "message_at": "2020-01-01T00:00:00Z"})),
    ];
    bf::context::record::append_many_at(&p, bf::events::Place::Workspace, lines).unwrap();
    r.write("CLAUDE.md", BRIEF);
    let text = no(ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    assert!(text.contains("closed a proposal"), "{text}");
}

#[test]
fn a_message_that_waited_counts_from_when_it_was_typed() {
    let r = judged();
    let held = bf::lock::intent_log(&r.fx.project(), "hold the log").unwrap();
    let payload = json!({"session_id": SESSION, "cwd": r.fx.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": WORDS});
    let o = r.fx.bf_stdin(&r.fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    std::thread::sleep(std::time::Duration::from_millis(1_100));
    drop(held);
    r.fx.must(&["next"]);
    r.write("CLAUDE.md", BRIEF);
    token(&ask(&r, &["--rule", "CLAUDE.md"], WORDS));
    let q = bf::rulefiles::quick::fresh(&r.fx.project()).unwrap();
    let typed = &q.asks.last().unwrap().message;
    let lines = bf::events::load_whole(&r.fx.project(), bf::events::Place::Intent).unwrap().events;
    let line = lines.iter().find(|l| l["seq"].as_u64() == Some(typed.seq)).unwrap();
    assert_eq!(line["text"], WORDS);
    assert!(typed.at.as_str() < line["at"].as_str().unwrap(), "{line}");
}

#[test]
fn a_text_accepted_again_in_the_same_turn_is_the_one_that_goes_back() {
    let r = judged();
    let first = r.read("CLAUDE.md");
    r.by_hand("CLAUDE.md", "By hand.\n");
    r.fx.human(WORDS);
    r.write("CLAUDE.md", BRIEF);
    the_judge_says_asked(&r, "CLAUDE.md", WORDS);
    r.fx.human("I would rather have it as it was.");
    r.write("CLAUDE.md", &first);
    the_judge_says_asked(&r, "CLAUDE.md", "as it was");
    r.write("CLAUDE.md", "Unasked.\n");
    r.ends();
    assert_eq!(r.read("CLAUDE.md"), first);
}

const RULES_OF: &str = "factory/spaces/default/rules.md";
const MIXED: &str = "Keep RP-1 and RP-3. I do not want RP-2.";

/// Three proposed rules of one space, and what each writes into its file.
fn three_proposed() -> Rules {
    let r = judged();
    for rule in ["Run the tests before each push.", "Names are lower case.", "Use tabs."] {
        r.fx.must(&["rule", "propose", "--level", "space", "--space", "default", "--text", rule, "--why", "It helps."]);
    }
    r.shows_the_list();
    r
}

/// "Keep RP-1 and RP-3. I do not want RP-2.": the file with the two wanted rules and nothing else is asked about at once.
#[test]
fn a_message_that_keeps_some_rules_and_declines_one_asks_for_the_kept_ones() {
    for declined_first in [true, false] {
        let r = three_proposed();
        r.fx.human(MIXED);
        if declined_first {
            assert_eq!(r.fx.bf(&["word", "--quote", MIXED, "--decline", "RP-2"]).code, 0);
        }
        let two = "- Run the tests before each push.\n- Use tabs.\n";
        r.write(RULES_OF, two);
        the_judge_says_asked(&r, RULES_OF, MIXED);
        let text = r.accepted(RULES_OF).unwrap();
        assert!(text.contains("Use tabs.") && !text.contains("lower case"), "{text}");
        assert!(r.ends().is_null(), "nothing goes back");
        assert!(r.row("RP-4").is_none());
    }
}

/// The rule that was turned down is in the file too, as proposed or in other words. The refusal names the way that works, and what
/// becomes of the text that was written.
#[test]
fn a_file_that_holds_more_than_the_kept_rules_is_refused_and_the_way_out_is_named() {
    for more in ["- Names are lower case.\n", "- Write names in small letters.\n"] {
        let r = three_proposed();
        r.fx.human(MIXED);
        r.write(RULES_OF, &format!("- Run the tests before each push.\n- Use tabs.\n{more}"));
        let said = no(ask(&r, &["--rule", RULES_OF], MIXED));
        for part in ["--decline RP-2", "--proposal ID", "What this turn wrote still stands in", "waits as a new proposal"] {
            assert!(said.contains(part), "{more} {part}: {said}");
        }
        assert!(!r.lines("rulefile.accepted").iter().any(|l| l["path"] == RULES_OF && l["from"] == "verdict"));
    }
    // The named way: the no first, the text out of the file, and one ask for each.
    let r = three_proposed();
    r.fx.human(MIXED);
    assert_eq!(r.fx.bf(&["word", "--quote", MIXED, "--decline", "RP-2"]).code, 0);
    for id in ["RP-1", "RP-3"] {
        let t = token(&ask(&r, &["--proposal", id], MIXED));
        assert_eq!(give(&r, JUDGE, &t, &asked(RULES_OF)).code, 0);
    }
    let text = r.accepted(RULES_OF).unwrap();
    assert!(text.contains("before each push") && text.contains("Use tabs.") && !text.contains("lower case"), "{text}");
}

/// Ids behind one option can stand with spaces. Behind two nobody knows whose they are.
#[test]
fn ids_behind_an_option_can_stand_with_spaces() {
    let r = three_proposed();
    let words = "I do not want RP-1, RP-2 and RP-3.";
    r.fx.human(words);
    let two = ["word", "--quote", words, "--keep", "D-1", "--decline", "RP-1", "RP-2", "RP-3"];
    assert!(no(r.fx.bf(&two)).contains("RP-2 RP-3"));
    r.fx.must(&["word", "--quote", words, "--decline", "RP-1", "RP-2", "RP-3"]);
    for id in ["RP-1", "RP-2", "RP-3"] {
        assert!(r.row(id).is_none(), "{id}");
    }
}

/// The human changed the file by hand between two turns. The refusal calls that no text of the session, and the file keeps it.
#[test]
fn a_refused_ask_says_of_a_change_by_hand_that_it_stays() {
    let r = three_proposed();
    let by_hand = "- Run the tests before each push.\n- My own rule.\n";
    r.by_hand(RULES_OF, by_hand);
    r.fx.human("I do not want RP-2.");
    let said = no(ask(&r, &["--rule", RULES_OF], "I do not want RP-2."));
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    for part in ["was there before this turn", "do not take it out", id.as_str()] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("What this turn wrote still stands"), "{said}");
    r.ends();
    assert_eq!(r.read(RULES_OF), by_hand);
    // More written in the turn goes, and the edit by hand is there again.
    r.starts();
    r.write(RULES_OF, &format!("{by_hand}- Names are lower case.\n"));
    let said = no(ask(&r, &["--rule", RULES_OF], "I do not want RP-2."));
    assert!(said.contains("Leave an edit that was there before the turn"), "{said}");
    r.ends();
    assert_eq!(r.read(RULES_OF), by_hand);
}

/// Words behind an option that takes none were passed over without a word.
#[test]
fn words_behind_no_option_are_refused() {
    let r = judged();
    r.fx.human("I am away now.");
    let said = no(r.fx.bf(&["word", "--quote", "I am away now.", "--absent", "now"]));
    assert!(said.contains("`now` stands behind no option"), "{said}");
}

//! An id that is an entry of the engine and an item of the records at once. An entry that was shown nowhere is not closed by
//! it, and a word never goes to another thing than the command names.

use crate::common::Fx;
use crate::rule_files::{rules, Rules};
use bf::facts::gather::append;
use bf::statecache::Cx;
use serde_json::{json, Value};
use std::fs;

const POLICY: &str = "# Policy\n\nAsk before a release.\n\n## The way of building\n\nOne.\n";

const OLD: &str = "- D-1 | promise | It works.\n- P-2 | promise | It is fast.\n- RP-1 | promise | It is small.\n- N-1 | promise | It is there.\n";

fn record(fx: &Fx, text: &str) {
    let records = fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), format!("# A\n\n{text}")).unwrap();
}

/// An intent whose promises are approved on a page that showed no entry.
pub fn approved() -> Rules {
    let r = rules();
    r.starts();
    record(&r.fx, OLD);
    r.fx.must(&["gate", "open", "plan", "--kind", "design"]);
    r.fx.must(&["page", "set", "gate-plan", "https://example.com/p"]);
    assert_eq!(r.word("Approved.", &["--gate", "plan"]).code, 0);
    r
}

/// The records lose the promise of this id, so that its removal waits for the human.
pub fn removes(r: &Rules, id: &str) {
    let left = OLD.split_inclusive('\n').filter(|l| !l.starts_with(&format!("- {id} ")));
    record(&r.fx, &left.collect::<String>());
}

/// An entry of each kind that a word can close: the engine gave it an id that the records use.
fn files(r: &Rules, id: &str) {
    if id == "P-2" {
        r.write("factory/policy.md", "# Policy\n\nAsk first.\n\n## The way of building\n\nOne.\n");
        r.fx.must(&["next"]);
        return;
    }
    let line = json!({"id": id, "important": true, "what": "Chose blue.", "why": "w", "undo": "u", "redo_cost": "c", "who": ""});
    append(&mut Cx::new(&r.fx.project()), vec![("decision.added".to_string(), line)]).unwrap();
}

/// The main session prints what is open, with its text, and shows it to the human.
pub fn shows(r: &Rules) {
    r.fx.shows(&["next"]);
}

/// The entry and the change of this id that are still open.
fn open(r: &Rules, id: &str) -> (bool, bool) {
    let list = r.fx.must(&["decision", "list", "--json"]).json()["open"].clone();
    let rows: Vec<Value> = list.as_array().unwrap().clone();
    let change = format!("chg-{id}");
    let has = |id: &str| rows.iter().any(|e| e["id"] == id);
    let waiting = r.fx.must(&["ledger", "--json"]).json()["engine"]["open_changes"].to_string();
    (has(id), has(&change) || waiting.contains(&format!("\"{id}\"")))
}

fn refused(r: &Rules, words: &str, acts: &[&str], says: &[&str]) {
    let o = r.word(words, acts);
    assert_eq!(o.code, 2, "{words}: {}", o.all());
    for part in says {
        assert!(o.all().contains(part), "{words}: {part}\n{}", o.all());
    }
}

const WORDS: [(&str, &str); 2] = [("D-1", "the decision D-1"), ("P-2", "the change of the policy, P-2")];

#[test]
fn an_entry_that_nobody_was_shown_is_not_closed_and_both_are_named() {
    for (id, entry) in WORDS {
        for promise_shown in [true, false] {
            let r = approved();
            removes(&r, id);
            if promise_shown {
                shows(&r);
            }
            files(&r, id);
            let says = [entry, &format!("the promise {id}"), "`bf next`"];
            for words in [format!("Keep {id}."), format!("Keep list.{id}.")] {
                refused(&r, &words, &["--keep", id], &says);
                assert_eq!(open(&r, id), (true, true), "{words}");
            }
            // The list that it asks for makes the same words count, for the entry that the option names.
            shows(&r);
            let o = r.word(&format!("Keep {id}."), &["--keep", id]);
            assert_eq!(o.code, 0, "{}", o.all());
            assert_eq!(open(&r, id), (false, true), "{}", o.all());
        }
    }
}

/// `bf decision list` names an edit of the policy without its text, and that is a list too.
#[test]
fn a_plain_yes_to_an_entry_that_was_shown_closes_it_whatever_else_was() {
    for (id, _) in WORDS {
        for list in [&["next"][..], &["decision", "list"]] {
            for promise_gone in [true, false] {
                let r = approved();
                files(&r, id);
                if promise_gone {
                    removes(&r, id);
                }
                r.fx.shows(list);
                let o = r.word(&format!("Keep {id}."), &["--keep", id]);
                assert_eq!(o.code, 0, "{list:?}: {}", o.all());
                assert_eq!(open(&r, id), (false, promise_gone), "{list:?}: {}", o.all());
            }
        }
    }
}

#[test]
fn the_page_of_a_gate_shows_an_entry_once_it_has_a_link() {
    let r = approved();
    files(&r, "D-1");
    r.fx.must(&["gate", "open", "again", "--kind", "design"]);
    refused(&r, "Keep D-1.", &["--keep", "D-1"], &["the promise D-1"]);
    r.fx.must(&["page", "set", "gate-again", "https://example.com/q"]);
    let o = r.word("Keep D-1.", &["--keep", "D-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// A message reaches another session of the same intent, as its hook hands it over.
pub fn arrives(r: &Rules, session: &str, text: &str) {
    let payload = json!({"session_id": session, "cwd": r.fx.root.to_string_lossy(), "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit", "prompt": text});
    let o = r.fx.bf_stdin(&r.fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

/// Another session prints what is open, as the main session does in [`shows`].
pub fn prints(r: &Rules, session: &str) {
    let root = r.fx.root.to_string_lossy().to_string();
    let args = ["next", "--space", "default", "--intent", "first"];
    let call = json!({"session_id": session, "cwd": root, "hook_event_name": "PreToolUse", "tool_name": "Bash",
        "tool_use_id": "t-9", "tool_input": {"command": format!("bf {}", args.join(" "))}});
    assert_eq!(r.fx.bf_stdin(&r.fx.root, &["guard", "--root", &root], &call.to_string()).code, 0);
    let o = r.fx.bf(&args);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The sessions whose lists named the entry, in the order of the log.
fn listed_by(r: &Rules, id: &str) -> Vec<String> {
    let lines = r.fx.intent_log_lines().into_iter().filter(|l| l["kind"] == "list.shown");
    let lines = lines.filter(|l| l["entries"].as_array().unwrap().iter().any(|x| x == id));
    lines.map(|l| l["session"].as_str().unwrap().to_string()).collect()
}

/// The human reads in one session and answers in another. Where nobody had typed, nobody read.
#[test]
fn a_list_of_another_session_counts_when_the_human_had_typed_there_before() {
    for (id, _) in WORDS {
        for (message, counts) in [
            (Some("Show me what is open."), true),
            (None, false),
            (Some("<task-notification>\n<status>completed</status>\n</task-notification>"), false),
        ] {
            let r = approved();
            files(&r, id);
            if let Some(text) = message {
                arrives(&r, "another", text);
            }
            prints(&r, "another");
            assert_eq!(listed_by(&r, id), ["another"], "{message:?}");
            let keep = format!("Keep {id}.");
            let o = r.word(&keep, &["--keep", id]);
            assert_eq!(o.code, if counts { 0 } else { 2 }, "{message:?}: {}", o.all());
            assert_eq!(open(&r, id).0, !counts, "{message:?}: {}", o.all());
            if !counts {
                // The step that is printed works, also where the log has a line on the entry already.
                shows(&r);
                assert_eq!(r.word(&keep, &["--keep", id]).code, 0, "{message:?}");
            }
        }
    }
}

#[test]
fn a_message_after_the_list_does_not_say_that_it_was_read_and_a_new_list_does() {
    let r = approved();
    files(&r, "D-1");
    prints(&r, "another");
    prints(&r, "another");
    assert_eq!(listed_by(&r, "D-1"), ["another"], "one line is enough while nobody typed");
    // The logs give whole seconds.
    std::thread::sleep(std::time::Duration::from_millis(1_100));
    arrives(&r, "another", "What is open?");
    refused(&r, "Keep D-1.", &["--keep", "D-1"], &["`bf next`"]);
    prints(&r, "another");
    assert_eq!(r.word("Keep D-1.", &["--keep", "D-1"]).code, 0);
}

/// `bf decision list` prints an edit of the policy without its text and writes nothing down for it while no record has its id.
/// One more list is asked for then.
#[test]
fn a_promise_that_takes_the_id_of_an_edit_after_a_list_without_its_text_needs_one_more_list() {
    let r = approved();
    removes(&r, "P-3");
    r.write("factory/policy.md", "# Policy\n\nAsk first.\n\n## The way of building\n\nOne.\n");
    r.fx.must(&["next"]);
    r.write("factory/policy.md", "# Policy\n\nAsk first.\n\n## The way of building\n\nTwo.\n");
    r.fx.must(&["next"]);
    r.fx.shows(&["decision", "list"]);
    record(&r.fx, &[OLD, "- P-3 | promise | It is new.\n"].concat());
    refused(&r, "Keep P-3.", &["--keep", "P-3"], &["the promise P-3", "`bf next`"]);
    r.fx.shows(&["decision", "list"]);
    let o = r.word("Keep P-3.", &["--keep", "P-3"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_no_to_a_rule_never_approves_the_change_of_a_promise_with_its_id() {
    for words in ["Drop RP-1.", "Decline RP-1.", "Leave RP-1 out.", "No to RP-1."] {
        for rule_shown in [false, true] {
            let r = approved();
            removes(&r, "RP-1");
            shows(&r);
            r.fx.must(&["rule", "propose", "--level", "factory", "--text", "Be brief.", "--why", "x"]);
            if rule_shown {
                shows(&r);
            }
            let o = r.word(words, &["--decline", "RP-1"]);
            let (rule, change) = open(&r, "RP-1");
            assert!(change, "{words}: {}", o.all());
            assert!(o.code == 2 || rule_shown, "{words}: {}", o.all());
            assert_eq!(rule, o.code == 2, "{words}: {}", o.all());
            let words_taken: Vec<Value> = r.fx.intent_log_lines().into_iter().filter(|l| l["kind"] == "word.recorded").collect();
            // The first is the yes to the gate, so the log that is read is the right one.
            assert!(words_taken[0]["acts"].to_string().contains("approve_gate"), "{words_taken:?}");
            let approved = words_taken.iter().any(|l| l["acts"].to_string().contains("approve_changes"));
            assert!(!approved, "{words}: {}", o.all());
        }
    }
}

/// The question names the entry as a page does. The answer is about it and about nothing else.
#[test]
fn a_picked_answer_goes_to_the_entry_that_the_option_names_or_nowhere() {
    for shown in [false, true] {
        let r = approved();
        removes(&r, "D-1");
        shows(&r);
        files(&r, "D-1");
        if shown {
            shows(&r);
        }
        let question = "Keep list.D-1, the blue colour?";
        let ask = json!({"questions": [{"question": question, "header": "Colour", "multiSelect": false, "options": [
            {"label": "Yes", "description": "Keep it."}, {"label": "No", "description": "Change it."}]}]});
        let mut answer = ask.clone();
        answer["answers"] = json!({question: "Yes"});
        let payload = json!({
            "session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab", "cwd": r.fx.root.to_string_lossy(),
            "transcript_path": r.fx.transcript_root().join("transcript.jsonl").to_string_lossy(),
            "permission_mode": "default", "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
            "tool_input": ask, "tool_response": answer, "tool_use_id": "toolu_1",
        });
        assert_eq!(r.fx.bf_stdin(&r.fx.root, &["hook", "ask-answer"], &payload.to_string()).code, 0);
        let o = r.fx.bf(&["word", "--quote", "Yes", "--keep", "list.D-1"]);
        assert_eq!(o.code, if shown { 0 } else { 2 }, "{}", o.all());
        assert_eq!(open(&r, "D-1"), (!shown, true), "{}", o.all());
    }
}

#[test]
fn an_id_that_only_the_entry_has_closes_it_unseen_as_before() {
    let r = approved();
    let add = ["decision", "add", "--important", "--what", "Chose red.", "--why", "w", "--undo", "u", "--redo-cost", "c", "--json"];
    for _ in 0..2 {
        r.fx.must(&add);
    }
    let o = r.word("Keep D-2.", &["--keep", "D-2"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn page(fx: &Fx, gate: &str) -> Value {
    let opened = fx.must(&["gate", "open", gate, "--kind", "design", "--json"]).json();
    fx.must(&["page", "set", &format!("gate-{gate}"), "https://example.com/p"]);
    serde_json::from_str(&fs::read_to_string(opened["data_json"].as_str().unwrap()).unwrap()).unwrap()
}

fn open_list(page: &Value) -> Vec<Value> {
    let list = &page["sections"].as_array().unwrap()[0]["groups"];
    let groups = list.as_array().unwrap().iter();
    groups.flat_map(|g| g["items"].as_array().unwrap().clone()).collect()
}

/// A promise that is gone, and an edit of the policy that the engine gave the same id: the first gate noted `P-1`.
fn with_a_shared_id() -> Rules {
    let r = rules();
    r.starts();
    record(&r.fx, "- P-1 | promise | It works.\n- P-2 | promise | It is fast.\n");
    page(&r.fx, "plan");
    assert_eq!(r.word("Approved.", &["--gate", "plan"]).code, 0);
    r.write("factory/policy.md", POLICY);
    record(&r.fx, "- P-1 | promise | It works.\n");
    r
}

#[test]
fn a_gate_page_shows_a_gone_promise_by_its_own_words_beside_an_entry_of_its_id() {
    let r = with_a_shared_id();
    let page = page(&r.fx, "plan");
    let names = &page["glossary"]["ids"];
    assert_eq!(names["P-2"]["title"], "It is fast.", "{names}");
    assert_eq!(names["list.P-2"]["label"], "Policy edit", "{names}");
    let rows = open_list(&page);
    let edit = rows.iter().find(|e| e["kind"] == "policy").unwrap();
    assert_eq!(edit["id"], "list.P-2", "{edit}");
    let id = json!({"k": "id", "value": "P-2"});
    assert!(edit["facts"].as_array().unwrap().contains(&id), "{edit}");
}

/// A refusal says what the entry is.
#[test]
fn an_entry_that_nobody_asked_to_redo_is_named_in_words() {
    let r = approved();
    files(&r, "D-1");
    let o = r.fx.bf(&["decision", "redone", "D-1"]);
    assert!(o.code == 2 && o.all().contains("record the decision D-1 as redone"), "{}", o.all());
}

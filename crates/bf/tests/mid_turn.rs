//! What the human types while Claude works. Claude Code gives the prompt hook the id of the prompt that runs for each such
//! message, and the row it writes for one names no prompt. Every message is recorded once and counts like any other.

use crate::common::*;
use serde_json::{json, Value};
use std::fs;

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
/// The id of the prompt that runs.
const RUNS: &str = "p-1";
const YES: &str = "Yes, I approve the plan.";

/// An intent whose gate "plan" waits for the human, in a turn that runs.
struct Turn {
    fx: Fx,
    /// The second at which the turn began.
    began: u64,
}

impl Turn {
    fn new() -> Turn {
        let fx = Fx::light_intent();
        let dir = fx.project().records_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("design.md"), "# Design\n\n- N-1 | promise | The page loads.\n").unwrap();
        fx.must(&["gate", "open", "plan", "--kind", "design"]);
        fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
        let t = Turn { fx, began: bf::util::now_secs() };
        t.told(RUNS, "Build the parser.", 0);
        t.row(json!({"type": "user", "promptId": RUNS, "origin": {"kind": "human"},
            "message": {"role": "user", "content": "Build the parser."}}));
        t
    }

    /// One prompt hook is told of the words, so many seconds after the turn began.
    fn told(&self, id: &str, text: &str, after: u64) {
        let payload = json!({"session_id": SESSION, "prompt_id": id, "cwd": self.fx.root.to_string_lossy(),
            "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": text});
        let now = (self.began + after).to_string();
        let o = self.fx.bf_env(&self.fx.root, &["human-turn"], &payload.to_string(), &[("BF_TEST_NOW", &now)]);
        assert_eq!(o.code, 0, "{}", o.all());
    }

    /// The human types while Claude works: two settings files name the hook, and then the row is written.
    fn types(&self, text: &str, after: u64) {
        self.told(RUNS, text, after);
        self.told(RUNS, text, after);
        self.waited(text, json!({}));
    }

    fn waited(&self, text: &str, more: Value) {
        let mut a = json!({"type": "queued_command", "prompt": text, "commandMode": "prompt", "source_uuid": "w-1",
            "delivery_id": "d-1", "origin": {"kind": "human"}});
        for (k, v) in more.as_object().unwrap() {
            a[k] = v.clone();
        }
        self.row(json!({"type": "attachment", "attachment": a}));
    }

    fn row(&self, mut row: Value) {
        row["sessionId"] = json!(SESSION);
        row["version"] = json!("2.1.358");
        let folder = self.fx.transcript_root().join("rows");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("{SESSION}.jsonl"));
        let before = fs::read_to_string(&file).unwrap_or_default();
        fs::write(file, format!("{before}{row}\n")).unwrap();
    }

    fn picks(&self, question: &str, answer: &str) {
        let payload = json!({"session_id": SESSION, "cwd": self.fx.root.to_string_lossy(), "prompt_id": RUNS,
            "permission_mode": "default", "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
            "tool_input": {"questions": [{"question": question}]},
            "tool_response": {"answers": {question: answer}}, "tool_use_id": "toolu_1"});
        let o = self.fx.bf_stdin(&self.fx.root, &["hook", "ask-answer"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    }

    /// The words recorded since the turn began, in order.
    fn recorded(&self) -> Vec<String> {
        let all = bf::events::load_log(&self.fx.project()).unwrap().events;
        let all = all.iter().filter(|e| e["kind"] == "human.turn");
        let all: Vec<String> = all.map(|e| e["text"].as_str().unwrap().to_string()).collect();
        let first = all.iter().position(|t| t == "Build the parser.").unwrap();
        all[first..].to_vec()
    }

    fn approves(&self) -> Out {
        self.fx.bf(&["gate", "approve", "plan", "--quote", YES])
    }
}

#[test]
fn every_message_of_a_turn_is_recorded_once_and_counts() {
    let t = Turn::new();
    t.types("Use short names.", 5);
    assert_eq!(t.recorded(), ["Build the parser.", "Use short names."]);
    t.types(YES, 6);
    t.types("Then go on.", 7);
    assert_eq!(t.recorded(), ["Build the parser.", "Use short names.", YES, "Then go on."]);
    let o = t.approves();
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn messages_that_wait_in_the_spool_together_are_told_apart() {
    let t = Turn::new();
    t.types("Use short names.", 5);
    let held = bf::lock::intent_log(&t.fx.project(), "hold the log as a long reader would").unwrap();
    // A late copy of a line of the log, and two new messages.
    t.told(RUNS, "Use short names.", 5);
    t.types(YES, 6);
    t.types("Then go on.", 6);
    drop(held);
    t.fx.must(&["next"]);
    assert_eq!(t.recorded(), ["Build the parser.", "Use short names.", YES, "Then go on."]);
}

#[test]
fn the_same_words_typed_again_in_one_turn_are_two_messages() {
    let t = Turn::new();
    t.types("Go on.", 5);
    t.types("Go on.", 60);
    assert_eq!(t.recorded(), ["Build the parser.", "Go on.", "Go on."]);
}

/// Without an id nothing tells a second delivery from words said again, so none is dropped.
#[test]
fn messages_without_the_id_of_a_prompt_are_all_recorded() {
    let t = Turn::new();
    for text in ["Go on.", "Go on.", "Use short names."] {
        t.told("", text, 5);
    }
    assert_eq!(t.recorded(), ["Build the parser.", "Go on.", "Go on.", "Use short names."]);
}

#[test]
fn a_no_after_a_yes_in_one_turn_takes_the_yes_back() {
    let t = Turn::new();
    t.types(YES, 5);
    t.types("Wait, not yet.", 6);
    let o = t.approves();
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("Wait, not yet."), "{}", o.all());
}

#[test]
fn a_pick_in_a_question_box_and_a_typed_message_of_one_turn_both_stand() {
    let t = Turn::new();
    t.types("Use short names.", 5);
    // Two hooks tell of the one answer.
    t.picks("Do you approve the gate plan?", "Yes");
    t.picks("Do you approve the gate plan?", "Yes");
    t.types("Then go on.", 6);
    assert_eq!(t.recorded(), ["Build the parser.", "Use short names.", "Yes", "Then go on."]);
    let o = t.fx.bf(&["gate", "approve", "plan", "--quote", "Yes"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// What the Done button of a question page sends arrives as a comment, with the app's own words around it.
#[test]
fn a_done_press_in_the_middle_of_a_turn_is_a_message_beside_the_typed_ones() {
    let t = Turn::new();
    t.types("Use short names.", 5);
    let done = "[Artifact comment sent to Claude]\nArtifact: https://example.com/a\nComment thread: t\n\
        Sent to Claude at: 2026-01-12T00:00:00Z\n\n=== BEGIN ARTIFACT COMMENT 0123456789abcdef ===\n\
        > Questions answered. Picks:\n> 1: A\n=== END ARTIFACT COMMENT 0123456789abcdef ===";
    t.told(RUNS, done, 6);
    t.told(RUNS, done, 6);
    t.waited(done, json!({"mayNotBeTyped": true}));
    t.types(YES, 7);
    let all = t.recorded();
    assert_eq!(all.len(), 4, "{all:?}");
    assert!(all[2].contains("1: A"), "{all:?}");
    let o = t.approves();
    assert_eq!(o.code, 0, "{}", o.all());
}

/// Without a terminal Claude Code tells the hook of all waiting messages at one moment, when Claude takes them up.
#[test]
fn a_no_said_again_after_a_yes_at_one_moment_is_not_lost() {
    let t = Turn::new();
    for text in ["No.", YES, "No."] {
        t.types(text, 5);
    }
    assert_eq!(t.recorded(), ["Build the parser.", "No.", YES, "No."]);
    let o = t.approves();
    assert_eq!(o.code, 2, "{}", o.all());
}

/// The same with all of them in the spool, as when a reader holds the log.
#[test]
fn a_no_said_again_after_a_yes_is_kept_from_the_spool_too() {
    let t = Turn::new();
    let held = bf::lock::intent_log(&t.fx.project(), "hold the log as a long reader would").unwrap();
    for text in ["No.", YES, "No."] {
        t.types(text, 5);
    }
    drop(held);
    t.fx.must(&["next"]);
    assert_eq!(t.recorded(), ["Build the parser.", "No.", YES, "No."]);
}

/// A message typed near the end of a turn starts the next one: the hook had the old id, and the row has a new one.
#[test]
fn a_message_that_starts_the_next_turn_counts_once() {
    let t = Turn::new();
    t.told(RUNS, YES, 5);
    t.told(RUNS, YES, 5);
    t.row(json!({"type": "user", "promptId": "p-2", "promptSource": "queued", "origin": {"kind": "human"},
        "message": {"role": "user", "content": YES}}));
    assert_eq!(t.recorded(), ["Build the parser.", YES]);
    let o = t.approves();
    assert_eq!(o.code, 0, "{}", o.all());
}

/// A session that a session started has rows with `humanTurn` and no origin.
#[test]
fn a_waiting_message_without_the_origin_of_a_human_approves_nothing() {
    let t = Turn::new();
    t.told(RUNS, YES, 5);
    t.waited(YES, json!({"origin": null, "humanTurn": true}));
    let o = t.approves();
    assert_eq!(o.code, 2, "{}", o.all());
}

/// The pick stands between the two, so the second no is no copy of the first.
#[test]
fn a_no_said_again_after_a_picked_yes_is_not_lost() {
    let no = "Stop, I do not approve this.";
    let t = Turn::new();
    t.types(no, 5);
    t.picks("Do you approve the gate plan?", "Yes");
    t.picks("Do you approve the gate plan?", "Yes");
    t.types(no, 5);
    assert_eq!(t.recorded(), ["Build the parser.", no, "Yes", no]);
    let o = t.fx.bf(&["word", "--gate", "plan", "--quote", "Yes"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains(no), "{}", o.all());
}

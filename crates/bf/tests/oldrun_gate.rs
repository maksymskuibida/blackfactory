//! The design gate of a run that is being moved: what the page shows first, that the carried texts stand folded at the end with
//! what an amendment changed, and that the engine checks what the page says it checked.

use crate::common;
use crate::oldrun_commands::tie;
use crate::oldrun_reading::pinned;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

const SESSION: &str = "sess-1";

fn record(id: &str, kind: &str, title: &str, text: &str) -> Value {
    json!({"h": format!("{id}-{}", text.len()), "rec": {"id": id, "kind": kind, "title": title, "text": text}})
}

/// An old run with four approved texts, one of them amended by the human and one by the judge, that moves to `landing`.
fn moving() -> (Fx, PathBuf) {
    let fx = Fx::new().old_run();
    let day = |d: u32| format!("2026-01-{d:02}T08:00:00Z");
    let snapshot = json!({
        "R-1": record("R-1", "requirement", "The letter", "It goes out at night. It is short."),
        "R-2": record("R-2", "requirement", "The day", "It goes out by day."),
        "R-3": record("R-3", "requirement", "The gift", "There is a gift."),
        "Q-1": record("Q-1", "question", "Which paper", "White or grey?"),
    });
    let log = [
        json!({"kind": "project.init", "seq": 1, "at": day(1)}),
        json!({"kind": "gate.open", "seq": 2, "at": day(2), "gate": "g1", "gate_kind": "requirements", "round": 1, "snapshot": snapshot}),
        json!({"kind": "gate.approve", "seq": 3, "at": day(3), "gate": "g1", "quote": "approve", "turn": 1}),
        json!({"kind": "amend.approve", "seq": 4, "at": day(4), "amend": "A-1", "quote": "yes",
               "content": {"R-1": record("R-1", "requirement", "The letter", "It goes out at night. It is very short.")}}),
        json!({"kind": "amend.approve", "seq": 5, "at": day(5), "amend": "A-2", "by": "judge",
               "content": {"R-2": record("R-2", "requirement", "The day", "It goes out at noon.")}}),
    ];
    let text: String = log.iter().map(|l| format!("{l}\n")).collect();
    fs::write(fx.project().log_path(), text).unwrap();
    tie(&fx, "first");
    say(&fx, "Move it, and call the new one landing.");
    for args in [
        &["intent", "new", "landing", "--quote", "call the new one landing"][..],
        &["oldrun", "start", "default/first", "--to", "landing"],
    ] {
        let o = run(&fx, args);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let to = fx.root.join("factory/spaces/default/intents/landing/records");
    fs::create_dir_all(&to).unwrap();
    let ledger = "# Ledger\n\n## Decided without you\n\n- L-1 | judged | The judge changed R-2 with A-2.\n  from: R-2\n";
    fs::write(to.join("../ledger.md"), ledger).unwrap();
    (fx, to)
}

fn run(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("CLAUDE_CODE_SESSION_ID", SESSION)])
}

fn say(fx: &Fx, words: &str) {
    let payload = json!({"session_id": SESSION, "cwd": fx.root, "hook_event_name": "UserPromptSubmit", "prompt": words});
    let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &[("BF_TEST_UNTIED", "1")]);
    assert_eq!(o.code, 0, "{}", o.all());
}

const DESIGN: &str = "# Design

## Promises

- N-1 | promise | The letter goes out at night. [R-1 1-2]
  1. It is very short. [R-1 3]
  pins: R-1 @R-1
- N-2 | promise | The letter goes out by day. [R-2 all]
  pins: R-2 @R-2
- N-3 | promise | The gift is told of. [R-3 1]
  pins: R-3 @R-3
- N-9 | promise | The letter has a stamp.
  from: new

## Not carried

- R-3 | dropped | Nobody asked for it. [R-3 2]
  pins: R-3 @R-3
- Q-1 | background | It was a question on paper. [Q-1 all]
  pins: Q-1 @Q-1

## Contradictions

- X-1 | contradiction | One says night and one says day.
  one: R-1, 2026-01-04
    It goes out at night.
  other: R-2, 2026-01-03
    It goes out by day.
  proposal: R-2 holds, because nobody reads at night.
";

fn write(fx: &Fx, to: &std::path::Path, text: &str) {
    fs::write(to.join("design.md"), pinned(fx, "default/first", text)).unwrap();
}

/// The sections of the page data of the gate `design` after it was opened.
fn page(fx: &Fx) -> Value {
    let o = run(fx, &["gate", "open", "design", "--kind", "design", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let said: Value = serde_json::from_str(&o.stdout).unwrap();
    let text = fs::read_to_string(said["data_json"].as_str().unwrap()).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn names(page: &Value) -> Vec<&str> {
    let all = page["sections"].as_array().unwrap();
    all.iter().map(|s| s["name"].as_str().unwrap()).collect()
}

fn items<'a>(page: &'a Value, section: &str) -> Vec<&'a Value> {
    let all = page["sections"].as_array().unwrap();
    // A closed section says how many entries it has.
    let is_it = |name: &str| name == section || name.starts_with(&format!("{section} ("));
    let s = all.iter().find(|s| is_it(s["name"].as_str().unwrap())).unwrap();
    let groups = s["groups"].as_array().unwrap().iter();
    groups.flat_map(|g| g["items"].as_array().unwrap()).collect()
}

/// Have the page tool make a page of this data.
fn built(fx: &Fx, p: &Value) {
    let data = fx.root.join("page.json");
    fs::write(&data, p.to_string()).unwrap();
    let tool = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/build.py");
    let built = std::process::Command::new("python3")
        .arg("-I")
        .args([&tool, &data, &PathBuf::from("--out"), &fx.root.join("out")])
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
}

/// The item with the texts that its folds point at, as they open: the name, and the lines that are shown.
fn opened(page: &Value, item: &Value) -> String {
    let mut out = item.to_string();
    for fold in item["fold"].as_array().into_iter().flatten().filter(|f| f.is_object()) {
        let lines = page["texts"][fold["of"].as_str().unwrap()].as_array().unwrap();
        out += &format!("\n{}\n", fold["name"].as_str().unwrap());
        out += &lines.iter().map(|l| l.as_str().unwrap()).collect::<Vec<_>>().join("\n");
    }
    out
}

fn refused(fx: &Fx, kind: &str) -> String {
    let o = run(fx, &["gate", "open", "design", "--kind", kind]);
    assert_eq!(o.code, 2, "{}", o.all());
    o.all()
}

fn check(fx: &Fx, to: &std::path::Path) -> String {
    run(fx, &["oldrun", "check", "default/first", "--records", &to.to_string_lossy()]).all()
}

#[test]
fn the_page_of_a_moved_run_shows_what_is_open_first_and_the_old_words_behind_each_promise() {
    let (fx, to) = moving();
    write(&fx, &to, DESIGN);
    let rule = ["rule", "propose", "--level", "space", "--text", "Write short letters.", "--why", "They asked twice."];
    let proposed = run(&fx, &rule);
    assert_eq!(proposed.code, 0, "{}", proposed.all());
    let p = page(&fx);
    let expected = ["Contradictions", "Rules proposed for you", "Open list", "Rewritten lines (3)", "Not carried (2)", "Decided without you (1)", "New promises", "Checks", "Promises"];
    assert_eq!(names(&p), expected);
    let closed: Vec<bool> = p["sections"].as_array().unwrap().iter().map(|s| s["folded"] == true).collect();
    assert_eq!(closed, [false, false, false, true, true, true, false, false, false]);
    assert_eq!(p["sections"][4]["face"], "For another reason, which each entry gives: 2, by kind background (1), dropped (1).");
    // The closed fold says how many lines there are of each kind, and the intro what a yes takes with it.
    assert_eq!(p["sections"][3]["face"], "Promises with such lines: 3. Lines on words that a contradiction quotes, or right beside them: 2. Lines that say one text in other words: 1.");
    assert!(p["intro"].as_str().unwrap().contains("A yes to this gate also takes what stands under \"Not carried\" (2), a closed section"), "{}", p["intro"]);
    assert!(p["intro"].as_str().unwrap().contains("7 have not passed their reading"), "{}", p["intro"]);
    let entry = items(&p, "Contradictions")[0].to_string();
    // R-1 was amended, and not in the sentence that is quoted here: neither text is the later one.
    assert!(entry.contains("R-1 and R-2: One says night and one says day. Proposed: R-2 holds, because nobody reads at night."), "{entry}");
    assert!(entry.contains("R-1 (The letter), approved on 2026-01-03: It goes out at night."), "{entry}");
    let judged = items(&p, "Decided without you")[0].to_string();
    assert!(judged.contains("It goes out by day.") && judged.contains("It goes out at noon."), "{judged}");
    assert!(opened(&p, items(&p, "Not carried")[0]).contains("There is a gift."));
    let new = items(&p, "New promises");
    assert_eq!((new.len(), &new[0]["id"], &new[0]["approve"]), (1, &json!("N-9"), &json!(true)));
    let promises = items(&p, "Promises");
    assert_eq!(promises[0]["approve"], true);
    let folds = promises[0]["fold"].as_array().unwrap();
    assert_eq!(folds.len(), 2, "{folds:?}");
    let shown = opened(&p, promises[0]);
    assert!(shown.contains("\nWhat you approved as R-1 (The letter) on 2026-01-04\n1 (title): The letter\n2 (text): "), "{shown}");
    assert!(shown.contains("\nChanged by amendment A-1 on 2026-01-04\nBefore:"), "{shown}");
    // Two lines are other words. The one of N-1 is not, and the one of N-9 names no old text and is not counted.
    let intro = p["intro"].as_str().unwrap();
    assert!(intro.contains(" lines are your approved words, unchanged."), "{intro}");
    let lines = items(&p, "Rewritten lines");
    let first = lines[0]["fold"][0].clone();
    assert_eq!((&first["name"], &first["of"], &first["open"]), (&json!("The letter goes out at night."), &json!("R-1"), &json!(true)));
    // The page tool takes the data as it is.
    built(&fx, &p);
    let page = fx.root.join("out").join(p["name"].as_str().unwrap());
    let whole = fs::read_to_string(page.join("data.json")).unwrap();
    assert!(whole.contains("\"folds\""), "{whole}");
}

#[test]
fn no_gate_opens_while_the_check_finds_a_gap() {
    let (fx, to) = moving();
    write(&fx, &to, &DESIGN.replace("- R-3 | dropped | Nobody asked for it. [R-3 2]\n  pins: R-3 @R-3\n", ""));
    for kind in ["design", "look"] {
        assert!(refused(&fx, kind).contains("finds 1 gaps"), "{}", refused(&fx, kind));
    }
    write(&fx, &to, &DESIGN.replace("It goes out by day.\n  proposal", "It goes out.\n  proposal"));
    let said = refused(&fx, "design");
    assert!(said.contains("finds 1 gaps") && said.contains("bf oldrun check default/first"), "{said}");
    assert!(check(&fx, &to).contains("do not stand in the approved text of R-2"), "{}", check(&fx, &to));
    write(&fx, &to, DESIGN);
    page(&fx);
    // Once the run is set aside nothing is moved here, and the open list says so.
    write(&fx, &to, &DESIGN.replace("R-3 | dropped", "R-33 | dropped"));
    refused(&fx, "design");
    let aside = run(&fx, &["oldrun", "aside", "default/first", "--why", "kept"]);
    assert_eq!(aside.code, 0, "{}", aside.all());
    let p = page(&fx);
    assert_eq!(names(&p), ["Open list", "Checks", "Promises", "Not carried", "Contradictions"]);
    let open = items(&p, "Open list");
    assert!(open.iter().any(|i| i.to_string().contains("default/first is set aside")), "{open:?}");
}

#[test]
fn a_pick_counts_only_with_whole_sentences_of_a_message_that_answers_the_entry() {
    let (fx, to) = moving();
    write(&fx, &to, &format!("{DESIGN}  picked: R-1\n  said: At night.\n"));
    let no = "in no message of the human";
    assert!(check(&fx, &to).contains(no), "{}", check(&fx, &to));
    // Two words can answer anything, so the message has to name what it answers, and a piece can turn it around.
    for words in ["At night.", "For X-1: never. Not At night.", "R-1 it is, but not At night. please"] {
        say(&fx, words);
        assert!(check(&fx, &to).contains(no), "{words}");
    }
    // The words name the text that holds, or nobody can hold the pick against them.
    say(&fx, "R-1 it is. At night.");
    assert!(check(&fx, &to).contains("their words \"At night.\" name neither text. R-1: It goes out at night. | R-2: It goes out by day."), "{}", check(&fx, &to));
    write(&fx, &to, &format!("{DESIGN}  picked: R-2\n  said: R-1 it is. At night.\n"));
    assert!(check(&fx, &to).contains("they picked R-2, and their words \"R-1 it is. At night.\" name only the other text. R-1: It goes out at night. | R-2: It goes out by day."), "{}", check(&fx, &to));
    write(&fx, &to, &format!("{DESIGN}  picked: R-1\n  said: R-1 it is.\n"));
    let entry = items(&page(&fx), "Contradictions you answered")[0].to_string();
    assert!(entry.contains("entered R-1 as your pick") && entry.contains("R-1 it is. At night."), "{entry}");
    // Both texts stand on the face of the card, beside the message, and not behind a fold.
    let facts = items(&page(&fx), "Contradictions you answered")[0]["facts"].to_string();
    for text in ["R-1 it is. At night.", "It goes out at night.", "It goes out by day."] {
        assert!(facts.contains(text), "{text}: {facts}");
    }
}

#[test]
fn a_picked_answer_counts_by_the_question_that_named_the_entry() {
    let (fx, to) = moving();
    write(&fx, &to, &format!("{DESIGN}  picked: R-2\n  said: R-2: By day\n"));
    let question = json!([{"question": "Which text holds in X-1?", "header": "Day", "multiSelect": false, "options": []}]);
    let payload = json!({
        "session_id": SESSION, "cwd": fx.root, "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
        "transcript_path": fx.transcript_root().join("transcript.jsonl").to_string_lossy(),
        "tool_input": {"questions": question}, "tool_use_id": "toolu_1",
        "tool_response": {"questions": question, "answers": {"Which text holds in X-1?": "R-2: By day"}},
    });
    let o = fx.bf_stdin(&fx.root, &["hook", "ask-answer"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let entry = items(&page(&fx), "Contradictions you answered")[0].to_string();
    assert!(entry.contains("R-2: By day (your answer to: Which text holds in X-1?)"), "{entry}");
}

#[test]
fn a_pick_against_the_proposal_makes_only_the_promises_on_those_texts_unread() {
    let (fx, to) = moving();
    write(&fx, &to, DESIGN);
    crate::oldrun_reading::read_all(&fx, "default/first", &to.to_string_lossy());
    let said = check(&fx, &to);
    assert!(said.contains("7 of 7 items passed"), "{said}");
    say(&fx, "R-2 it is. By day.");
    write(&fx, &to, &format!("{DESIGN}  picked: R-2\n  said: R-2 it is. By day.\n"));
    assert!(check(&fx, &to).contains("7 of 7 items passed"), "a yes to the proposal changes nothing");
    say(&fx, "R-1 after all. At night.");
    write(&fx, &to, &format!("{DESIGN}  picked: R-1\n  said: R-1 after all. At night.\n"));
    let said = check(&fx, &to);
    assert!(said.contains("Unread: N-1, N-2."), "{said}");
    // The reader sees the pick, and that the promise may still say the text that lost.
    let read = run(&fx, &["oldrun", "readback", "default/first", "--records", &to.to_string_lossy()]).all();
    let told = "X-1: THE HUMAN PICKED between two texts. This holds: R-1: It goes out at night. | This does not: R-2: It goes out by day. | Their words: R-1 after all. At night.";
    assert_eq!(read.matches(told).count(), 2, "{read}");
    // The reader without the brackets judges by the pick too, and not by the text that was printed last.
    let blind = || run(&fx, &["oldrun", "readback", "default/first", "--records", &to.to_string_lossy(), "--blind"]).all();
    assert_eq!(blind().matches(told).count(), 2, "{}", blind());
    // The card says the pick, and no more what was proposed and why.
    let card = |p: &Value| items(p, "Contradictions you answered")[0]["text"].as_str().unwrap().to_string();
    crate::oldrun_reading::read_all(&fx, "default/first", &to.to_string_lossy());
    let p = page(&fx);
    assert_eq!(card(&p), "R-1 and R-2: One says night and one says day. You picked R-1.");
    // It is closed, so the first lines of the page send the human to it.
    assert!(p["intro"].as_str().unwrap().contains("\nContradictions that the session entered as answered by you, in a closed section below: 1. Look"), "{}", p["intro"]);
    // Both readers are told of it also where the proposal was for that text.
    let earlier = DESIGN.replace("R-2 holds, because nobody reads at night.", "R-1 holds, because it is told twice.");
    write(&fx, &to, &format!("{earlier}  picked: R-1\n  said: R-1 after all. At night.\n"));
    assert_eq!(blind().matches(told).count(), 2, "{}", blind());
    let read = || run(&fx, &["oldrun", "readback", "default/first", "--records", &to.to_string_lossy()]).all();
    assert_eq!(read().matches(told).count(), 2, "{}", read());
    // So is a promise that names another unit of the same text.
    let other = "- N-8 | promise | It is very short. [R-1 3]\n  pins: R-1 @R-1\n- N-9 |";
    write(&fx, &to, &format!("{}  picked: R-1\n  said: R-1 after all. At night.\n", DESIGN.replace("- N-9 |", other)));
    assert_eq!((blind().matches(told).count(), read().matches(told).count()), (3, 3), "{}", read());
    write(&fx, &to, &format!("{DESIGN}  picked: both\n  said: At night.\n"));
    assert_eq!(blind().matches("THE HUMAN LET BOTH TEXTS HOLD").count(), 2, "{}", blind());
    // A pick that no message holds is told to nobody as theirs.
    write(&fx, &to, &format!("{DESIGN}  picked: R-2\n  said: Never typed.\n"));
    assert!(!blind().contains("THE HUMAN PICKED") && !read().contains("THE HUMAN PICKED"), "{}", read());
    // While they have not picked, both judge by the proposal, and the order of the texts says nothing where it decides.
    write(&fx, &to, &earlier);
    let open = "follow the proposal. This holds: R-1: It goes out at night. | This does not: R-2: It goes out by day.";
    assert_eq!((blind().matches(open).count(), read().matches(open).count()), (2, 2), "{}", read());
    assert!(!blind().contains("THE HUMAN PICKED"), "{}", blind());
}

#[test]
fn a_promise_in_place_of_two_texts_rests_on_the_answer_of_the_human() {
    let (fx, to) = moving();
    let new = "- N-9 | promise | The letter goes out in the evening.\n  from: X-1\n  said: Neither, in the evening.\n";
    let design = DESIGN.replace("- N-9 | promise | The letter has a stamp.\n  from: new\n", new);
    assert_ne!(design, DESIGN);
    write(&fx, &to, &design);
    assert!(check(&fx, &to).contains("X-1 was never approved in the old run"), "{}", check(&fx, &to));
    say(&fx, "About X-1. Neither, in the evening.");
    write(&fx, &to, &format!("{design}  picked: neither\n  said: Neither, in the evening.\n"));
    let p = page(&fx);
    assert!(!names(&p).contains(&"New promises"), "{:?}", names(&p));
    assert_eq!(items(&p, "Promises from your answers")[0]["id"], "N-9");
    let read = run(&fx, &["oldrun", "readback", "default/first", "--records", &to.to_string_lossy(), "N-9"]).all();
    assert!(read.contains("What holds is in their words: About X-1. Neither, in the evening.") && !read.contains("never approved it"), "{read}");
}

#[test]
fn a_page_of_some_files_says_how_many_it_does_not_show() {
    let (fx, to) = moving();
    write(&fx, &to, DESIGN);
    fs::write(to.join("more.md"), "# Notes\n\n## Notes\n\n- M-1 | note | Something else.\n").unwrap();
    let whole = page(&fx)["intro"].to_string();
    assert!(!whole.contains("files of the records"), "{whole}");
    let file = to.join("design.md").to_string_lossy().to_string();
    let o = run(&fx, &["gate", "open", "design", "--kind", "design", "--json", "--file", &file]);
    let said: Value = serde_json::from_str(&o.stdout).unwrap_or_else(|_| panic!("{}", o.all()));
    let text = fs::read_to_string(said["data_json"].as_str().unwrap()).unwrap();
    assert!(text.contains("This page shows 1 of the 2 files of the records"), "{text}");
}

#[test]
fn an_id_that_two_moving_runs_approved_is_named() {
    let (fx, to) = moving();
    write(&fx, &to, DESIGN);
    let logs = fx.root.join("factory/spaces/default/intents");
    let second = logs.join("second/log");
    fs::create_dir_all(&second).unwrap();
    fs::copy(fx.project().log_path(), second.join("events.jsonl")).unwrap();
    let started = run(&fx, &["oldrun", "start", "default/second", "--to", "landing"]);
    assert_eq!(started.code, 0, "{}", started.all());
    let said = refused(&fx, "design");
    assert!(said.contains("under the same ids") && said.contains("R-1"), "{said}");
}

#[test]
fn a_line_that_rests_on_nothing_approved_is_marked_in_a_promise_that_keeps_old_text() {
    let (fx, to) = moving();
    let more = "  1. It is very short. [R-1 3]\n  2. It is blue.\n  from: new\n  said: It is blue.\n";
    write(&fx, &to, &DESIGN.replace("  1. It is very short. [R-1 3]\n", more));
    let p = page(&fx);
    let promises = items(&p, "Promises");
    let facts = |i: usize| promises[i]["facts"].to_string();
    assert!(facts(0).contains(r#"{"k":"added","value":"2. It is blue."}"#), "{}", facts(0));
    assert!(!facts(1).contains("added"), "{}", facts(1));
    // The pins say nothing to a person.
    assert!(!p.to_string().contains("pins"), "{p}");
    assert_eq!(p["fact_labels"]["added"], "New here, in no text you approved");
    let read = run(&fx, &["oldrun", "readback", "default/first", "--records", &to.to_string_lossy(), "N-1"]).all();
    assert_eq!(read.matches("NEW, in no approved text that it names: 2. It is blue.").count(), 1, "{read}");
}

#[test]
fn a_contradiction_that_a_gate_has_shown_does_not_vanish_with_the_answer_of_the_human() {
    let (fx, to) = moving();
    let dir = to.to_string_lossy().to_string();
    write(&fx, &to, DESIGN);
    crate::oldrun_reading::read_all(&fx, "default/first", &dir);
    page(&fx);
    say(&fx, "X-1: R-1 holds. At night.");
    let without = DESIGN.split_once("## Contradictions").unwrap().0;
    write(&fx, &to, without);
    let shown = "The contradiction X-1 was shown to the human at a gate";
    assert!(check(&fx, &to).contains(shown), "{}", check(&fx, &to));
    let said = refused(&fx, "design");
    assert!(said.contains("in the new files no more") && said.contains("X-1"), "{said}");
    let done = run(&fx, &["oldrun", "done", "default/first"]);
    assert!(done.code == 2 && done.all().contains(shown), "{}", done.all());
    // Under another kind it is no entry either.
    write(&fx, &to, &format!("{without}## Notes\n\n- X-1 | note | Settled.\n"));
    assert!(refused(&fx, "design").contains("X-1"));
    // The main session may let it go, which the human sees, and an entry that comes back counts again.
    write(&fx, &to, without);
    let cleared = crate::oldrun_reading::clear_as_main(&fx, &dir, "X-1", "Both say the same.");
    assert_eq!(cleared.code, 0, "{}", cleared.all());
    assert!(!check(&fx, &to).contains(shown));
    let text = page(&fx).to_string();
    assert!(text.contains("The contradiction X-1 of the move of default/first was on the page of a gate"), "{text}");
    write(&fx, &to, DESIGN);
    page(&fx);
    write(&fx, &to, without);
    assert!(refused(&fx, "design").contains("X-1"));
}

#[test]
fn a_claim_that_goes_on_the_word_of_the_human_stands_among_the_open_matters() {
    let (fx, to) = moving();
    let gone = DESIGN
        .replace("- N-3 | promise | The gift is told of. [R-3 1]\n  pins: R-3 @R-3\n", "")
        .replace("Nobody asked for it. [R-3 2]\n", "Nobody asked for it. [R-3 all]\n  said: R-3 can go.\n");
    assert!(!gone.contains("N-3") && gone.contains("[R-3 all]"), "{gone}");
    write(&fx, &to, &gone);
    refused(&fx, "design");
    say(&fx, "R-3 can go. We never sent one.");
    write(&fx, &to, &gone);
    let p = page(&fx);
    assert_eq!(names(&p)[..2], ["Contradictions", "Dropped on your word"]);
    assert!(p["sections"][1].get("folded").is_none(), "{}", p["sections"][1]);
    let closed = p["sections"].as_array().unwrap().iter().find(|s| s["name"] == "Not carried (2)").unwrap();
    assert_eq!(closed["face"], "On your word: 1. For another reason, which each entry gives: 1, by kind background (1).");
    let left = items(&p, "Not carried").iter().map(|i| i.to_string()).collect::<String>();
    assert!(left.contains(r#"{"k":"found","value":"R-3 can go."}"#), "{left}");
    // The reader sees the whole message, not only the quote.
    let read = run(&fx, &["oldrun", "readback", "default/first", "--records", &to.to_string_lossy(), "R-3"]).all();
    assert!(read.contains("lets this go: R-3 can go. We never sent one."), "{read}");
    let entry = opened(&p, items(&p, "Dropped on your word")[0]);
    for part in ["R-3 (The gift) goes, because you said: R-3 can go.", "We never sent one.", "There is a gift."] {
        assert!(entry.contains(part), "{part}: {entry}");
    }
}

/// One message can let several claims go. Its words stand under the first of them.
#[test]
fn a_message_that_lets_two_claims_go_is_shown_once() {
    let (fx, to) = moving();
    let gone = DESIGN
        .replace("- N-3 | promise | The gift is told of. [R-3 1]\n  pins: R-3 @R-3\n", "")
        .replace("- N-2 | promise | The letter goes out by day. [R-2 all]\n  pins: R-2 @R-2\n", "")
        .replace("Nobody asked for it. [R-3 2]\n", "Nobody asked for it. [R-3 all]\n  said: R-2 and R-3 can go.\n")
        .replace("- Q-1 | background", "- R-2 | dropped | It goes. [R-2 all]\n  said: R-2 and R-3 can go.\n  pins: R-2 @R-2\n- Q-1 | background");
    say(&fx, "R-2 and R-3 can go. We never needed them.");
    write(&fx, &to, &gone);
    let p = page(&fx);
    let entries = items(&p, "Dropped on your word");
    let said: String = entries.iter().map(|i| i.to_string()).collect();
    assert_eq!((entries.len(), said.matches("We never needed them.").count()), (2, 1), "{said}");
    let first = entries[0]["id"].as_str().unwrap();
    assert!(entries[1].to_string().contains(&format!("The same message as under {first}.")), "{said}");
}

/// Two texts have fields of the old plan, and no item names them. One has a layer too.
#[test]
fn the_fields_of_the_old_plan_go_without_entries_and_the_page_shows_their_values() {
    let (fx, to) = moving();
    let log = fx.project().log_path();
    let lines = fs::read_to_string(&log).unwrap();
    let with_plan = |line: &str| {
        let mut line: Value = serde_json::from_str(line).unwrap();
        for list in ["snapshot", "content"] {
            for id in ["R-1", "R-2"] {
                let Some(rec) = line.get_mut(list).and_then(|l| l.get_mut(id)?.get_mut("rec")) else {
                    continue;
                };
                rec["links"] = json!(["R-3", "Q-1", "X-7"]);
                rec["label"] = json!("high");
            }
        }
        format!("{line}\n")
    };
    fs::write(&log, lines.lines().map(with_plan).collect::<String>()).unwrap();
    // Named by their fields, because the new ones stand before the text.
    let design = DESIGN.replace("[R-1 1-2]\n  1. It is very short. [R-1 3]", "[R-1 field title] [R-1 field text]");
    let design = design.replace("[R-2 all]", "[R-2 field title] [R-2 field text]");
    write(&fx, &to, &design);
    let said = check(&fx, &to);
    assert!(said.contains("links: 6 in 2 texts") && said.contains("label: 2 in 2 texts"), "{said}");
    let facts = run(&fx, &["oldrun", "facts", "default/first"]).all();
    assert!(facts.contains("links: 6 in 2 texts"), "{facts}");
    let data = page(&fx);
    let entries = items(&data, "Fields of the old plan");
    assert_eq!(entries.len(), 2, "one line for each field: {entries:?}");
    assert!(entries[1].to_string().contains("label: 2 in 2 texts"), "{entries:?}");
    let words = entries[0].to_string();
    for value in ["links: 6 in 2 texts", "What stands in links", "of kind requirement: 2 (R-3 2 times)", "of kind question: 2 (Q-1 2 times)", "not among the approved ones of this run: 2 (X-7 2 times)"] {
        assert!(words.contains(value), "{value}: {words}");
    }
    assert!(entries[1].to_string().contains("high: 2"));
    // A record from before the list was there names them in an entry of its own.
    let entry = "- R-1 | partial | Links bind nothing here. [R-1 field links] [R-1 field label]\n  pins: R-1 @R-1\n- R-3 | dropped";
    write(&fx, &to, &design.replace("- R-3 | dropped", entry));
    let data = page(&fx);
    // It leaves out nothing else, so it is counted and stands closed.
    let not_carried = items(&data, "Not carried, only values of the old plan");
    assert!(not_carried.iter().any(|i| i["id"] == "R-1"), "{not_carried:?}");
    let left = items(&data, "Fields of the old plan")[0].to_string();
    assert!(left.contains("links: 3 in 1 texts"), "{left}");
}

#[test]
fn a_contradiction_that_the_order_of_approvals_answers_is_counted_in_one_sentence() {
    let (fx, to) = moving();
    let later = "\n- X-2 | contradiction | One says short and one says a gift.\n  one: R-1, 2026-01-04\n    It is very short.\n  other: R-3, 2026-01-03\n    There is a gift.\n  proposal: R-1 holds, because it is the later one.\n";
    let inside_entry = "\n- X-3 | contradiction | Night is not short.\n  one: R-1, 2026-01-04\n    It goes out at night.\n  other: R-1, 2026-01-04\n    It is very short.\n  proposal: other holds, because it says more.\n";
    write(&fx, &to, &format!("{DESIGN}{later}{inside_entry}"));
    let p = page(&fx);
    let open: Vec<&str> = items(&p, "Contradictions").iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(open, ["X-1", "X-3"]);
    let inside = items(&p, "Contradictions")[1]["text"].as_str().unwrap();
    assert_eq!(inside, "Inside R-1: Night is not short. Proposed: the second text holds, because it says more.");
    let settled = p["sections"].as_array().unwrap().iter().find(|s| s["name"] == "The later approved text holds (1)").unwrap();
    assert_eq!(settled["folded"], true);
    assert!(p["intro"].as_str().unwrap().contains("the one you approved later holds: 1 case,"), "{}", p["intro"]);
    // The human picks the other side of a settled one, and it stands with their words among those they answered.
    say(&fx, "X-2: keep the gift, so R-3 holds.");
    let inside = &inside_entry;
    let picked = format!("{DESIGN}{later}  picked: R-3\n  said: X-2: keep the gift, so R-3 holds.\n{inside}");
    write(&fx, &to, &picked);
    let p = page(&fx);
    assert!(items(&p, "Contradictions you answered")[0].to_string().contains("entered R-3 as your pick"), "{p}");
    // An older sentence of an amended record is not the later one, whatever the entry says.
    write(&fx, &to, &picked.replace("R-2 holds, because nobody reads at night.", "R-1 holds, because it is the later one."));
    assert!(check(&fx, &to).contains("the proposal calls R-1 the later one"), "{}", check(&fx, &to));
}

#[test]
fn an_old_text_stands_once_on_the_page_however_many_items_show_it() {
    let (fx, to) = moving();
    let more: String = (20..60).map(|n| format!("- N-{n} | promise | The letter is short, case {n}. [R-1 3]\n  pins: R-1 @R-1\n")).collect();
    write(&fx, &to, &DESIGN.replace("- N-9 |", &format!("{more}- N-9 |")));
    let p = page(&fx);
    let whole = p.to_string();
    assert_eq!(whole.matches("3 (text): It is very short.").count(), 1, "{whole}");
    assert_eq!(whole.matches("What you approved as R-1").count(), 41);
}

#[test]
fn the_page_says_which_lines_are_the_approved_words_and_shows_the_others_beside_them() {
    let (fx, to) = moving();
    let more = "- N-9 | promise | The letter has a stamp.\n  1. It is very short. [R-1 3]\n  2. It leaves\n    by day. [R-2 2]\n  3. The stamp is blue.\n  pins: R-1 @R-1, R-2 @R-2\n";
    let own = DESIGN.replace("The letter goes out at night. [R-1 1-2]\n  1. It is very short. [R-1 3]", "It goes out at night. [R-1 2]\n  1. It is very short. [R-1 3]\n  2. The letter [R-1 1]");
    let own = own.replace("The letter goes out by day. [R-2 all]", "It goes out by day. [R-2 2]\n  1. The day [R-2 1]").replace("The gift is told of.", "The gift");
    let design = own.replace("- N-9 | promise | The letter has a stamp.\n", more);
    write(&fx, &to, &design);
    let p = page(&fx);
    let intro = p["intro"].as_str().unwrap();
    assert!(intro.contains("7 of 8 lines are your approved words, unchanged. 1 line was rewritten"), "{intro}");
    let lines = items(&p, "Rewritten lines");
    assert_eq!((lines.len(), lines[0]["text"].as_str().unwrap()), (1, "N-9 says 1 line in other words."));
    let fold = &lines[0]["fold"][0];
    assert_eq!(fold, &json!({"name": "2. It leaves by day.", "of": "R-2", "marks": "2", "shown": "1-2", "open": true}));
    // What names no old text is told where its promise stands, and nowhere as a line in other words.
    let promise = items(&p, "Promises").iter().find(|i| i["id"] == "N-9").unwrap().to_string();
    assert!(promise.contains("3. The stamp is blue."), "{promise}");
    assert!(promise.contains(r#""k":"added""#), "{promise}");
    built(&fx, &p);
    // The other form of the page data holds the old words too.
    let md = fs::read_to_string(to.join("../data/gate-design.md")).unwrap();
    assert!(md.contains("2 (text): It goes out by day."), "{md}");
}

#[test]
fn the_page_counts_the_same_lines_for_a_reader_as_the_read_back_names() {
    let (fx, to) = moving();
    let own = "The letter [R-1 1]\n  1. It goes out at night. [R-1 2]\n  2. It is very short. [R-1 3]";
    let design = DESIGN.replace("The letter goes out at night. [R-1 1-2]\n  1. It is very short. [R-1 3]", own);
    let count = |design: &str, lines: &[&str]| {
        write(&fx, &to, design);
        let said = run(&fx, &["oldrun", "readback", "default/first", "--records", &to.to_string_lossy()]).all();
        let left: Vec<&str> = said.lines().filter(|l| l.contains("still to be judged where they stand")).collect();
        assert_eq!(left.len(), lines.len(), "{said}");
        for (left, line) in left.iter().zip(lines) {
            assert!(left.contains(line), "{left}");
        }
        page(&fx)["intro"].as_str().unwrap().to_string()
    };
    // Only the contradiction leaves them to a reader.
    let intro = count(&design, &["line 1-2. A contradiction quotes"]);
    assert!(intro.contains("2 of the unchanged lines could be read in another way"), "{intro}");
    // Another reason comes first, and no line counts twice.
    let late = design.replace("The letter [R-1 1]\n", "It is about a letter.\n").replace("short. [R-1 3]", "short. [R-1 3]\n  3. The letter [R-1 1]");
    let intro = count(&late, &["line 1-2. No line up to it names"]);
    assert!(intro.contains("2 of the unchanged lines could be read in another way"), "{intro}");
}

#[test]
fn both_readers_see_what_stands_over_a_promise_and_the_ask_names_the_files_with_contradictions() {
    let (fx, to) = moving();
    let dir = to.to_string_lossy().to_string();
    let design = DESIGN.replace("## Promises\n", "## Promises\n\n### What we decided against\n");
    write(&fx, &to, &design);
    let read = |more: &[&str]| {
        let all = [&["oldrun", "readback", "default/first", "--records", &dir][..], more].concat();
        run(&fx, &all).all()
    };
    let told = "what stands over it in its file:\n    | # Design\n    | ## Promises\n    | ### What we decided against\n";
    for (more, others) in [(&[][..], 3), (&["--blind"], 2)] {
        // The lines are printed once, and the promises below point at them.
        assert_eq!(read(more).matches(told).count(), 1, "{}", read(more));
        assert_eq!(read(more).matches("the same lines as over N-1").count(), others, "{}", read(more));
    }
    assert!(read(&["N-2"]).contains(told), "{}", read(&["N-2"]));
    // A verdict from a read-back with another heading is not taken: the mark is another one.
    let mark = |text: &str| text.lines().find(|l| l.contains("mark:")).unwrap().to_string();
    let before = mark(&read(&["--blind"]));
    write(&fx, &to, DESIGN);
    assert_ne!(mark(&read(&["--blind"])), before);
    // The reader with the brackets is told which promises nobody read without them, and that a pass has to wait.
    assert_eq!((read(&[]).matches("NOT READ WITHOUT THE BRACKETS YET").count(), read(&["--blind"]).matches("NOT READ").count()), (3, 0), "{}", read(&[]));
    // Whatever changes over a promise after the reading makes it unread, and nothing else.
    crate::oldrun_reading::read_all(&fx, "default/first", &dir);
    assert!(check(&fx, &to).contains("7 of 7 items passed"), "{}", check(&fx, &to));
    assert!(!read(&[]).contains("NOT READ WITHOUT"), "{}", read(&[]));
    for line in ["#### Against", "**Against**", "What we decided against:", "note: Against.", "- B-1 | note | None of the following holds."] {
        write(&fx, &to, &DESIGN.replace("- N-3 | promise", &format!("\n{line}\n\n- N-3 | promise")));
        // An item is read with the promise before it as well.
        let unread = if line.starts_with("- ") { "Unread: N-2, N-3, N-9." } else { "Unread: N-3, N-9." };
        assert!(check(&fx, &to).contains(unread), "{line}: {}", check(&fx, &to));
        let more = format!("the same lines as over N-1, and after them:\n    | {line}\n");
        assert_eq!((read(&[]).matches(&more).count(), read(&["--blind"]).matches(&more).count()), (1, 1), "{}", read(&[]));
    }
    // A field is none of them.
    write(&fx, &to, &DESIGN.replace("# Design\n", "# Design\nversion: 2\ndate: 2026-01-12\n"));
    assert!(check(&fx, &to).contains("7 of 7 items passed"), "{}", check(&fx, &to));
    for all in [design.clone(), DESIGN.replace("# Design\n", "# Design\nchanges:\n- Another one.\n"), DESIGN.replace("# Design\n", "# What we decided against\n")] {
        write(&fx, &to, &all);
        assert!(check(&fx, &to).contains("Unread: N-1, N-2, N-3, N-9."), "{}", check(&fx, &to));
    }
    // A note in a section before all promises is read with the first of them, so one that comes later is seen too.
    let before = |more: &str| DESIGN.replace("## Promises\n", &format!("## Notes\n\n- B-1 | note | One.\n{more}\n## Promises\n"));
    write(&fx, &to, &before(""));
    assert!(check(&fx, &to).contains("Unread: N-1."), "{}", check(&fx, &to));
    assert!(read(&["--blind"]).contains("in items that are no promise:\n    | - B-1 | note | One.\n"), "{}", read(&["--blind"]));
    // The reader without the brackets sees no units and pins of an item over the promise either, in no form.
    let note = "- B-1 | note | It was at night, as a [draft] says. [R-1 2] [by R-2]\n  1. And short. [R-1 3,\n    4]\n  pins: R-1 @R-1\n\n- N-1 | promise";
    write(&fx, &to, &DESIGN.replace("- N-1 | promise", note));
    for form in [&["--blind"][..], &["--blind", "--json"]] {
        let said = read(form);
        assert!(said.contains("It was at night, as a [draft] says.") && said.contains("1. And short."), "{said}");
        for hidden in ["[R-1", "[by", "pins:", "4]"] {
            assert!(!said.contains(hidden), "{hidden}: {said}");
        }
    }
    assert!(read(&[]).contains("| - B-1 | note | It was at night, as a [draft] says. [R-1 2] [by R-2]"), "{}", read(&[]));
    write(&fx, &to, &design);
    let ask = || crate::oldrun_reading::asked(&fx, "default/first", &dir);
    let said = ask();
    assert!(said.contains("stand as entries in") && said.contains("design.md, each with its proposal"), "{said}");
    write(&fx, &to, design.split("\n## Contradictions").next().unwrap());
    assert!(ask().contains("The files hold no entry of a contradiction."), "{}", ask());
}

/// The files of a move hold a closed list of lines. `check` names every other one with its place, so none can stand there unseen.
#[test]
fn a_line_that_a_file_of_the_records_may_not_hold_is_a_gap_wherever_it_stands() {
    let (fx, to) = moving();
    let other = to.join("more.md");
    let gap = "a file of the records may not hold this line";
    let named = |file: &str, text: &str, line: &str| {
        let n = text.lines().position(|l| l == line).unwrap() + 1;
        let said = check(&fx, &to);
        assert!(said.contains(&format!("{file}, line {n}: {gap}")), "{line} in {file}: {said}");
        assert!(refused(&fx, "design").contains("gaps"), "{line}");
    };
    let bad = [
        "None of this holds.", "**None holds**", "> None holds", "<!-- none holds -->", "* None holds", "note", "====",
        "string.search: None of it holds", "string.any words: none", "fact.when: never", "intro: None of it.", "owner: nobody",
        "version: Withdrawn", "version: 2 declined", "date: Declined 2026-01-12", "date: 1 decision", "approve: none,of,them", "changes: none of it",
        "# None of the promises holds", "#\tNone holds", "## None holds", "### None holds", "#### None holds", "###### None",
    ];
    let end = |text: &str, line: &str| format!("{}\n\n{line}\n", text.trim_end());
    for line in bad {
        // At the end, before a section of the engine, and in a file with items and no promise.
        for text in [end(DESIGN, line), DESIGN.replace("\n## Not carried\n", &format!("\n{line}\n\n## Not carried\n"))] {
            write(&fx, &to, &text);
            named("design.md", &text, line);
        }
        write(&fx, &to, DESIGN);
        for text in [end("## Notes\n\n- M-1 | note | Something else.\n", line), format!("{line}\n\n## Notes\n\n- M-1 | note | Something else.\n"), format!("{line}\n")] {
            fs::write(&other, &text).unwrap();
            named("more.md", &text, line);
        }
        fs::remove_file(&other).unwrap();
    }
    // Text over a promise is no better, though its readers would see it, and neither is a head line in the wrong shape.
    for line in bad.iter().take(18) {
        let text = DESIGN.replace("# Design\n", &format!("# Design\n{line}\n"));
        write(&fx, &to, &text);
        named("design.md", &text, line);
    }
    // The page shows only a piece of some parts of an item, or nothing where there is no value.
    for part in ["none-of-it-holds:", "fold: None of this holds.", "link: https://a.example/none-holds | Docs", "picture: none.png", "options: a) One | a) Two", "options: b) One | Two", "options: One | [pick]", "options: |", "options: One [pick] | Two [[My Pick]"] {
        write(&fx, &to, DESIGN);
        for text in [format!("## Notes\n\n- M-1 | note | Something else.\n  {part}\n"), format!("## Notes\n\n- M-1 | note | Something else.\n  {part}\n\n## P\n\n- N-7 | promise | One.\n  from: new\n")] {
            fs::write(&other, &text).unwrap();
            named("more.md", &text, "- M-1 | note | Something else.");
        }
        // In copied text such a line is no part.
        let code = format!("## Notes\n\n- M-1 | note | Something else.\n  code:\n    {part}\n    old: x\n");
        fs::write(&other, code).unwrap();
        assert!(!check(&fx, &to).contains(gap), "{part}: {}", check(&fx, &to));
    }
    // Options that the page can show may stand, also when they are split over lines.
    for part in ["options: a) One | b) Two [pick]", "options: One | Two", "options: b) One\n    a) Two", "options: One\n  options: Two"] {
        fs::write(&other, format!("## Notes\n\n- M-1 | note | Something else.\n  {part}\n")).unwrap();
        assert!(!check(&fx, &to).contains(gap), "{part}: {}", check(&fx, &to));
        page(&fx);
    }
    // The page reads a part `old:` as a pointer of its own and drops what follows, so no record has one.
    write(&fx, &to, DESIGN);
    let text = "## Notes\n\n- M-1 | note | Something else.\n  old: a\n    b\n    1\n    1\n    open\n    None of this holds.\n";
    fs::write(&other, text).unwrap();
    named("more.md", text, "- M-1 | note | Something else.");
    fs::remove_file(&other).unwrap();
    // The page takes contradictions and what is not carried away from their headings, so these say nothing else.
    for (from, line) in [("## Not carried\n", "### None of them holds"), ("## Contradictions\n", "### None of them holds"), ("## Contradictions\n", "## None of the promises holds")] {
        let to_line = if line.starts_with("## ") { format!("{line}\n") } else { format!("{from}\n{line}\n") };
        let text = DESIGN.replace(from, &to_line);
        write(&fx, &to, &text);
        named("design.md", &text, line);
    }
}

/// What a move needs is on the list, and all of it is seen.
#[test]
fn the_lines_that_a_file_of_the_records_may_hold_are_all_shown() {
    let (fx, to) = moving();
    let dir = to.to_string_lossy().to_string();
    let entry = DESIGN.find("## Contradictions").unwrap();
    let design = DESIGN[..entry].replace("# Design\n", "# The design\nversion: 2\ndate: 2026-01-12\nchanges:\n- The gift was added.\n").replace("## Promises\n", "## Promises\n\n### The letter\n\n#### In detail\n");
    let design = design.replace("## Not carried\n", "- B-1 | note | A note after them.\n\n## Background\n\n### Of the idea\n\n- B-2 | note | More of it.\n\n## Not carried\n");
    write(&fx, &to, &design);
    fs::write(to.join("contradictions.md"), format!("# Contradictions\n\n{}", &DESIGN[entry..])).unwrap();
    fs::write(to.join("notes.md"), "# Notes\n\n## Notes\n\n- M-1 | note | Something else.\n").unwrap();
    let said = check(&fx, &to);
    assert!(!said.contains("may not hold this line"), "{said}");
    let read = run(&fx, &["oldrun", "readback", "default/first", "--records", &dir]).all();
    let seen = [read, page(&fx).to_string()].concat();
    for line in ["The design", "The gift was added.", "### The letter", "#### In detail", "A note after them.", "Background", "Of the idea", "More of it.", "Notes", "Something else."] {
        assert!(seen.contains(line), "{line}: {seen}");
    }
    // The reason of a proposal stays on the card after the pick.
    say(&fx, "X-1: R-1 it is.");
    let picked = format!("# Contradictions\n\n{}  picked: R-1\n  said: X-1: R-1 it is.\n", &DESIGN[entry..]);
    fs::write(to.join("contradictions.md"), picked).unwrap();
    let card = items(&page(&fx), "Contradictions you answered")[0].to_string();
    assert!(card.contains("Proposed before you picked: R-2 holds, because nobody reads at night."), "{card}");
}

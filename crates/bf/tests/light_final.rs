//! The human's word for a final gate covers exactly what the page of the gate showed: that content and those
//! promises. When something moved, the word is recorded and covers what it can, and the intent is not finished.

use crate::common;
use bf::flowcmd::gate;
use bf::context::caller::Caller;
use bf::statecache::Cx;
use bf::store::Project;
use bf::verify::record::{record, Handed};
use bf::verify::start::start;
use common::*;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n";

fn who(session: &str) -> Caller {
    Caller {
        session: session.into(),
        agent: String::new(),
        agent_type: String::new(),
    }
}

/// An intent with an approved design and an important decision that no page has shown.
pub fn designed() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), DESIGN).unwrap();
    // The factory's own files are no part of the content.
    git(&fx.root, &["add", "-A"]);
    git(&fx.root, &["commit", "-q", "-m", "start"]);
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
    fx.must(&[
        "decision", "add", "--important", "--what", "One table.", "--why", "Less code.", "--undo",
        "Split it.", "--redo-cost", "An hour.",
    ]);
    fx
}

/// Verify what stands in `dirs` (the main checkout when there is none) with a passing result.
pub fn verify(fx: &Fx, p: &Project, dirs: &[String]) {
    let s = start(&mut Cx::new(p), &who("asker"), dirs).unwrap();
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, "- N-1 | pass | It loads.\n  steps: Opened it.\n").unwrap();
    let here = [fx.root.display().to_string()];
    let handed = Handed {
        token: &s.token,
        file: &file,
        dirs: if dirs.is_empty() { &here } else { dirs },
    };
    let done = record(&mut Cx::new(p), &who("verifier"), &handed).unwrap();
    assert!(done.passing && done.current, "{done:?}");
}

/// Open the final gate on what stands in `dirs` and record the link of its page.
pub fn open_final(p: &Project, dirs: &[String]) {
    gate::open_at(&mut Cx::new(p), "done", "final", None, dirs).unwrap();
    bf::run::page_set(p, "gate-done", "https://example.com/pages/done").unwrap();
}

/// The human approves the final gate. The command never refuses it for what moved.
fn yes(fx: &Fx) -> Value {
    fx.human("Yes, it is done.");
    let args = ["gate", "approve", "done", "--quote", "it is done", "--json"];
    fx.must(&args).json()
}

fn status(fx: &Fx) -> Value {
    fx.must(&["status", "--json"]).json()
}

/// The word is recorded and covers the entry the page showed. The gate, the status, the checklist and the status
/// line say that it does not count, and why.
fn does_not_count(fx: &Fx, answer: &Value, why: &str) {
    assert!(answer["outdated"].as_str().unwrap().contains(why), "{answer}");
    let lines = fx.intent_log_lines();
    assert_eq!(lines.iter().filter(|l| l["kind"] == "word.recorded").count(), 2);
    let v = status(fx);
    assert_eq!((&v["final_approved"], &v["finished"]), (&false.into(), &false.into()), "{v}");
    let list = v["checklist"].to_string();
    assert!(list.contains("does not count") && list.contains(why), "{list}");
    assert!(!list.contains("open list"), "the entry the page showed is covered: {list}");
    assert!(v["progress"].as_str().unwrap().contains("final gate does not count"), "{v}");
    // It waits for Claude, who opens it again, and not for the human.
    let waiting = fx.must(&["waiting"]).stdout;
    assert!(!waiting.contains("done"), "{waiting}");
    assert!(!v["waiting"].to_string().contains("done"), "{v}");
    let intents = fx.must(&["intent", "list", "--json"]).json().to_string();
    assert!(!intents.contains("\"gate\""), "{intents}");
    let show = fx.must(&["gate", "show", "done"]).stdout;
    assert!(show.contains("does not count") && show.contains(why), "{show}");
    assert!(show.contains("\"it is done\""), "{show}");
}

fn commit(dir: &Path, file: &str, text: &str) {
    fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", file]);
}

#[test]
fn an_approval_of_what_the_page_showed_finishes_and_a_later_change_takes_nothing_back() {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    // A commit of the records alone is the same content.
    git(&fx.root, &["add", "-A"]);
    git(&fx.root, &["commit", "-q", "-m", "records"]);
    let answer = yes(&fx);
    assert!(answer.get("outdated").is_none(), "{answer}");
    assert_eq!(status(&fx)["finished"], true);
    commit(&fx.root, "later.txt", "more\n");
    fs::write(p.records_dir().join("design.md"), DESIGN.replace("second", "minute")).unwrap();
    let v = status(&fx);
    assert_eq!((&v["final_approved"], &v["finished"]), (&true.into(), &true.into()), "{v}");
    // A new thing to clean up does take "finished" away, and only that.
    let copy = fx.root.parent().unwrap().join("copy");
    fs::create_dir_all(&copy).unwrap();
    fx.must(&["cleanup", "add", "copy", copy.to_str().unwrap(), "--why", "to compare"]);
    let v = status(&fx);
    assert_eq!((&v["final_approved"], &v["finished"]), (&true.into(), &false.into()), "{v}");
}

#[test]
fn code_that_changed_after_the_page_was_written_is_not_approved_by_it() {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    commit(&fx.root, "late.txt", "nobody verified this\n");
    does_not_count(&fx, &yes(&fx), "the files are not the ones");
    // Verified again and opened again, the next word finishes the intent.
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    assert_eq!(status(&fx)["final_approved"], false);
    let answer = yes(&fx);
    assert!(answer.get("outdated").is_none(), "{answer}");
    assert_eq!(status(&fx)["finished"], true);
}

/// What stands at the top of the page of the final gate, opened again on what is there now.
fn top_of_the_next_page(p: &Project) -> String {
    let opened = gate::open_at(&mut Cx::new(p), "done", "final", None, &[]).unwrap();
    bf::run::page_set(p, "gate-done", "https://example.com/pages/done").unwrap();
    let page: Value = serde_json::from_str(&fs::read_to_string(&opened.data_json).unwrap()).unwrap();
    page["intro"].as_str().unwrap_or("").to_string()
}

/// Each page after a yes that did not count says why in one line, also when it is opened again without a new message, until a
/// yes counts.
#[test]
fn the_next_page_says_that_the_yes_does_not_count_because_the_files_changed() {
    let says = "Not approved yet: your last yes on this gate does not count, because the files changed after its page was made.";
    for is_committed in [true, false] {
        let fx = designed();
        let p = fx.project();
        verify(&fx, &p, &[]);
        assert!(!top_of_the_next_page(&p).contains("Not approved yet"));
        match is_committed {
            true => commit(&fx.root, "late.txt", "nobody verified this\n"),
            false => fs::write(fx.root.join("late.txt"), "not committed\n").unwrap(),
        }
        does_not_count(&fx, &yes(&fx), "the files are not the ones");
        if !is_committed {
            commit(&fx.root, "late.txt", "not committed\n");
        }
        verify(&fx, &p, &[]);
        for _ in 0..2 {
            let top = top_of_the_next_page(&p);
            assert_eq!(top.lines().filter(|l| l.starts_with(says)).count(), 1, "{top}");
        }
        assert!(yes(&fx).get("outdated").is_none());
        let top = top_of_the_next_page(&p);
        assert!(!top.contains("Not approved yet"), "{top}");
    }
}

/// Files that did not change are not blamed, and a no after the yes is the last word.
#[test]
fn the_next_page_names_the_other_reasons_and_only_the_last_word() {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    let design = p.records_dir().join("design.md");
    fs::write(&design, DESIGN.replace("in a second", "in a minute")).unwrap();
    does_not_count(&fx, &yes(&fx), "the promises are not the ones");
    fs::write(&design, DESIGN).unwrap();
    let top = top_of_the_next_page(&p);
    assert!(top.contains("your last yes on this gate does not count. The reason at that time: the promises are not"), "{top}");
    assert!(!top.contains("files changed"), "{top}");
    fx.human("Yes, but rename the button.");
    assert_eq!(fx.bf(&["gate", "approve", "done", "--quote", "Yes, but rename the button."]).code, 2);
    let top = top_of_the_next_page(&p);
    assert!(top.contains("asked for a change") && !top.contains("does not count"), "{top}");
}

#[test]
fn a_later_final_gate_under_another_name_ends_the_talk_of_the_older_one() {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    commit(&fx.root, "late.txt", "nobody verified this\n");
    does_not_count(&fx, &yes(&fx), "the files are not the ones");
    verify(&fx, &p, &[]);
    fx.must(&["gate", "open", "again", "--kind", "final"]);
    fx.must(&["page", "set", "gate-again", "https://example.com/pages/again"]);
    fx.human("Yes, now it is done.");
    fx.must(&["gate", "approve", "again", "--quote", "now it is done"]);
    let v = status(&fx);
    assert_eq!(v["finished"], true, "{v}");
    assert!(!v["checklist"].to_string().contains("does not count"), "{v}");
    assert!(!v["progress"].as_str().unwrap().contains("does not count"), "{v}");
    assert!(!v["waiting"].to_string().contains("done"), "{v}");
}

#[test]
fn a_verification_that_was_given_up_takes_keep_and_redo_like_any_entry() {
    let fx = designed();
    let p = fx.project();
    for (n, flag) in [(1, "--keep"), (2, "--redo")] {
        start(&mut Cx::new(&p), &who("asker"), &[]).unwrap();
        let id = format!("V-{n}");
        let abandon = ["verify", "abandon", &id, "--why", "The machine was needed."];
        fx.must(&abandon);
        let list = fx.must(&["decision", "list"]).stdout;
        assert!(list.contains(&id), "{list}");
        let words = format!("About {id}: that is how I want it.");
        fx.human(&words);
        fx.must(&["word", flag, &id, "--quote", &words]);
        let v = status(&fx)["checklist"].to_string();
        assert_eq!(v.contains("asked to redo V-2"), n == 2, "{v}");
    }
}

#[test]
fn an_uncommitted_edit_counts_as_other_files() {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    fs::write(fx.root.join("loose.txt"), "not committed\n").unwrap();
    does_not_count(&fx, &yes(&fx), "the files are not the ones");
}

/// The lists and the status say the same of an intent that is finished, also when only a line of a machine without the
/// key keeps it from being finished.
#[test]
fn the_lists_say_finished_when_the_status_does_and_not_before() {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    yes(&fx);
    let listed = || {
        let row = fx.must(&["intent", "list", "--json"]).json()["intents"][0].clone();
        let spaces = fx.must(&["space", "list", "--json"]).json()["spaces"][0]["complete"].clone();
        (row["state"].clone(), row["waits"].clone(), spaces)
    };
    assert_eq!(status(&fx)["finished"], true);
    assert_eq!(listed(), ("complete".into(), Value::Array(vec![]), 1.into()));
    let dir = p.layout.intent_git().join("from");
    fs::create_dir_all(&dir).unwrap();
    let line = serde_json::json!({
        "v": 1, "act": "cleanup.added", "at": "2026-01-01T00:00:00Z", "who": "s1", "machine": "m1",
        "data": {"thing": "build", "target": "/tmp/b", "why": "a build folder"},
    });
    fs::write(dir.join("s1.m1.jsonl"), format!("{line}\n")).unwrap();
    assert_eq!(status(&fx)["finished"], false);
    assert_eq!(listed(), ("building".into(), Value::Array(vec![]), 0.into()));
}

/// The files on disk are the ones the page showed. The branch stands on a commit that holds others.
#[test]
fn a_checkout_that_is_not_clean_is_not_approved_though_its_files_are_the_ones_of_the_page() {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    commit(&fx.root, "later.txt", "nobody verified this\n");
    fs::remove_file(fx.root.join("later.txt")).unwrap();
    let answer = yes(&fx);
    does_not_count(&fx, &answer, "not committed");
    let why = answer["outdated"].as_str().unwrap();
    assert!(!why.contains("the files are not the ones"), "{why}");
    // Once the deletion is committed, the verification is of what is there, and the gate can be opened again.
    git(&fx.root, &["commit", "-q", "-am", "without it"]);
    open_final(&p, &[]);
    let answer = yes(&fx);
    assert!(answer.get("outdated").is_none(), "{answer}");
    assert_eq!(status(&fx)["finished"], true);
}

#[test]
fn a_promise_that_changed_after_the_page_was_written_is_not_approved_by_it() {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    let edited = DESIGN.replace("in a second", "in a minute");
    fs::write(p.records_dir().join("design.md"), edited).unwrap();
    does_not_count(&fx, &yes(&fx), "the promises are not the ones");
}

/// A worktree with work the main checkout does not have.
fn side(fx: &Fx) -> PathBuf {
    let tree = fx.root.parent().unwrap().join("side");
    let path = tree.to_str().unwrap();
    git(&fx.root, &["worktree", "add", "-q", "-b", "side", path]);
    commit(&tree, "work.txt", "the work\n");
    tree
}

#[test]
fn the_checkout_the_gate_was_opened_from_is_the_one_that_is_read_again() {
    let fx = designed();
    let p = fx.project();
    let tree = side(&fx);
    let dirs = [tree.display().to_string()];
    verify(&fx, &p, &dirs);
    open_final(&p, &dirs);
    // The word is recorded from the main checkout, which has other files and gets still others.
    commit(&fx.root, "elsewhere.txt", "another line of work\n");
    let answer = yes(&fx);
    assert!(answer.get("outdated").is_none(), "{answer}");
    assert_eq!(status(&fx)["finished"], true);
}

#[test]
fn a_checkout_that_is_gone_cannot_be_compared_so_the_gate_does_not_count() {
    let fx = designed();
    let p = fx.project();
    let tree = side(&fx);
    let dirs = [tree.display().to_string()];
    verify(&fx, &p, &dirs);
    open_final(&p, &dirs);
    git(&fx.root, &["worktree", "remove", "--force", tree.to_str().unwrap()]);
    does_not_count(&fx, &yes(&fx), "could not be compared");
}

/// The final gate opened in a second checkout that has the same files as the main one, and is gone when the human
/// says yes.
fn opened_on_a_copy_that_is_gone() -> Fx {
    let fx = designed();
    let p = fx.project();
    let tree = fx.root.parent().unwrap().join("copy");
    let path = tree.to_str().unwrap();
    git(&fx.root, &["worktree", "add", "-q", "-b", "copy", path]);
    let dirs = [path.to_string()];
    verify(&fx, &p, &dirs);
    open_final(&p, &dirs);
    git(&fx.root, &["worktree", "remove", "--force", path]);
    fx
}

#[test]
fn a_clean_checkout_with_the_same_files_stands_for_the_one_that_is_gone() {
    let fx = opened_on_a_copy_that_is_gone();
    let answer = yes(&fx);
    assert!(answer.get("outdated").is_none(), "{answer}");
    assert_eq!(status(&fx)["finished"], true);
}

#[test]
fn a_checkout_with_other_files_does_not_stand_for_the_one_that_is_gone() {
    let fx = opened_on_a_copy_that_is_gone();
    commit(&fx.root, "later.txt", "more work\n");
    does_not_count(&fx, &yes(&fx), "could not be compared");
}

#[test]
fn a_checkout_that_is_not_clean_does_not_stand_for_the_one_that_is_gone() {
    let fx = opened_on_a_copy_that_is_gone();
    // The files on disk are the ones the page showed, and the commit here holds others.
    commit(&fx.root, "later.txt", "more work\n");
    fs::remove_file(fx.root.join("later.txt")).unwrap();
    does_not_count(&fx, &yes(&fx), "could not be compared");
}

/// The final gate opened in a second checkout with the same files as the main one, which holds an edit that is not
/// committed when the human says yes.
fn opened_on_a_copy_that_is_not_clean() -> Fx {
    let fx = designed();
    let p = fx.project();
    let tree = fx.root.parent().unwrap().join("copy");
    let path = tree.to_str().unwrap();
    git(&fx.root, &["worktree", "add", "-q", "-b", "copy", path]);
    let dirs = [path.to_string()];
    verify(&fx, &p, &dirs);
    open_final(&p, &dirs);
    fs::write(tree.join("draft.txt"), "a try\n").unwrap();
    fx
}

#[test]
fn a_clean_checkout_with_the_same_files_stands_for_the_one_that_is_not_clean() {
    let fx = opened_on_a_copy_that_is_not_clean();
    let answer = yes(&fx);
    assert!(answer.get("outdated").is_none(), "{answer}");
    assert_eq!(status(&fx)["finished"], true);
}

#[test]
fn a_checkout_with_other_files_does_not_stand_for_the_one_that_is_not_clean() {
    let fx = opened_on_a_copy_that_is_not_clean();
    commit(&fx.root, "later.txt", "more work\n");
    does_not_count(&fx, &yes(&fx), "not committed");
}

#[test]
fn a_checkout_that_is_there_and_does_not_read_is_not_replaced() {
    let fx = designed();
    let p = fx.project();
    let tree = fx.root.parent().unwrap().join("copy");
    let path = tree.to_str().unwrap();
    git(&fx.root, &["worktree", "add", "-q", "-b", "copy", path]);
    let dirs = [path.to_string()];
    verify(&fx, &p, &dirs);
    open_final(&p, &dirs);
    // The checkout stands there, and git finds no commit in it.
    git(&fx.root, &["update-ref", "-d", "refs/heads/copy"]);
    does_not_count(&fx, &yes(&fx), "could not be compared");
}

/// The final gate is open. A yes that leaves something out or has something redone is a no to the whole page: it finishes
/// nothing, it is recorded as a no, and it waits for Claude and not for the human.
#[test]
fn a_yes_that_leaves_something_out_or_has_it_redone_is_a_no_to_the_final_gate() {
    for (words, args) in [
        ("Approved, except N-1.", ["--except", "N-1"]),
        ("Approved, but redo D-1.", ["--redo", "D-1"]),
    ] {
        let fx = designed();
        let p = fx.project();
        verify(&fx, &p, &[]);
        open_final(&p, &[]);
        fx.human("Yes, I like it.");
        fx.human(words);
        let o = fx.bf(&[&["word", "--gate", "done", "--quote", words][..], &args].concat());
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains("recorded as a no"), "{}", o.stderr);
        let v = status(&fx);
        assert_eq!((&v["final_approved"], &v["finished"]), (&false.into(), &false.into()), "{v}");
        let list = v["checklist"].to_string();
        assert!(list.contains("asked for a change at the gate done"), "{list}");
        assert_eq!(list.contains("asked to redo D-1"), words.contains("D-1"), "{list}");
        assert!(!fx.must(&["waiting"]).stdout.contains("done"));
        // The yes from before the no is worth nothing.
        let older = fx.bf(&["word", "--gate", "done", "--quote", "Yes, I like it."]);
        assert_eq!(older.code, 2, "{}", older.all());
        assert_eq!(status(&fx)["finished"], false);
        if words.contains("N-1") {
            // Opened again, a new yes finishes the intent.
            open_final(&p, &[]);
            yes(&fx);
            assert_eq!(status(&fx)["finished"], true);
        }
    }
}

/// The human asks for a redo, then writes yes, and the redo is recorded done before the word is.
#[test]
fn a_yes_written_while_the_human_waits_for_a_redo_finishes_nothing() {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    fx.human("Redo D-1.");
    fx.must(&["word", "--redo", "D-1", "--quote", "Redo D-1"]);
    fx.human("Yes, it is done.");
    fx.must(&["decision", "redone", "D-1"]);
    let done = fx.must(&["gate", "approve", "done", "--quote", "it is done"]).stdout;
    assert!(done.contains("asked for a redo before") && done.contains("after the page was made: D-1"), "{done}");
    assert_eq!(status(&fx)["finished"], false);
    // The next page shows the entry as it is now, and a yes to it counts.
    open_final(&p, &[]);
    yes(&fx);
    let v = status(&fx);
    assert_eq!(v["finished"], true, "{v}");
    assert!(standing_list(&v).is_empty(), "{v}");
}

fn standing_list(status: &Value) -> Vec<Value> {
    status["open"].as_array().cloned().unwrap_or_default()
}

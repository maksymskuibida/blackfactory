//! Files that lie in the working copy of another intent, and the answer of the human for a place, when the move of an old
//! run ends.

use crate::common;
use crate::oldrun_reading::{ask_for_files, done_as, done_refuses, put_file, ready_with, word};
use common::*;
use std::path::{Path, PathBuf};

const RUN: &str = "default/first";

fn commit(dir: &Path, file: &str, text: &str) {
    put_file(dir, file, text);
    git(dir, &["add", "-f", file]);
    git(dir, &["-c", "user.name=O", "-c", "user.email=o@example.invalid", "commit", "-q", "-m", file]);
}

/// A clone of the project beside it.
fn clone(fx: &Fx) -> PathBuf {
    let clone = fx.root.parent().unwrap().canonicalize().unwrap().join("second");
    git(&fx.root, &["clone", "-q", ".", clone.to_str().unwrap()]);
    clone
}

/// The run of `ready_with` whose session is tied to the new intent, as `word` needs it.
fn ready(context: &str) -> Fx {
    let fx = ready_with(context);
    let session = [("CLAUDE_CODE_SESSION_ID", "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab")];
    let start = fx.bf_env(&fx.root, &["oldrun", "start", RUN, "--to", "next"], "", &session);
    assert_eq!(start.code, 0, "{}", start.all());
    std::fs::create_dir_all(fx.root.join("factory/spaces/default/intents/other")).unwrap();
    fx
}

/// Put a place on the cleanup list of an intent.
fn list(fx: &Fx, intent: &str, copy: &Path) {
    fx.must(&["cleanup", "add", "clone", copy.to_str().unwrap(), "--why", "w", "--intent", intent]);
}

fn on_the_list(fx: &Fx) -> String {
    fx.must(&["decision", "list", "--intent", "next"]).stdout
}

/// How many entries and notes the new intent holds about files.
fn entries(fx: &Fx) -> usize {
    let log = fx.root.join("factory/spaces/default/intents/next/log/events.jsonl");
    let log = std::fs::read_to_string(log).unwrap();
    log.lines().filter(|l| l.contains("\"outside_git\"")).count()
}

const LOOKS: &str = "All of looks/ is approved.";

#[test]
fn a_clone_of_another_intent_that_goes_on_committing_never_holds_the_move() {
    let fx = ready(LOOKS);
    let copy = clone(&fx);
    list(&fx, "other", &copy);
    for n in 1..4 {
        commit(&copy, &format!("looks/{n}.html"), "x");
        let look = fx.must(&["oldrun", "outside", RUN]).stdout;
        let line = format!("{} belongs to default/other.", copy.display());
        assert_eq!(look.matches(&line).count(), 1, "{look}");
        assert!(look.contains(&format!("no branch of the project has: {n}.")), "{look}");
        let v = fx.must(&["oldrun", "outside", RUN, "--json"]).json();
        assert_eq!(v["outside_git"]["of_others"][0]["files"], n, "{v}");
        let asked = ask_for_files(&fx).all();
        assert!(asked.contains("There is nothing to ask") && asked.contains(&line), "{asked}");
        let done = fx.must(&["oldrun", "done", RUN]).stdout;
        assert!(done.contains(&line), "{done}");
    }
    put_file(&copy, "looks/loose.html", "x");
    fx.must(&["oldrun", "done", RUN]);
    assert_eq!(entries(&fx), 0);
    // Who cleans up is warned as before, and nothing is gone.
    let warned = fx.must(&["cleanup", "list", "--no-size", "--intent", "other"]).stdout;
    assert!(warned.contains("looks/3.html") && warned.contains("loses these files"), "{warned}");
    assert!(copy.join("looks/loose.html").exists() && copy.join("looks/1.html").exists());
}

#[test]
fn a_place_that_the_move_has_a_claim_to_or_whose_nobody_can_tell_is_asked_about() {
    let fx = ready(LOOKS);
    let copy = clone(&fx);
    commit(&copy, "looks/1.html", "x");
    list(&fx, "other", &copy);
    fx.must(&["oldrun", "done", RUN]);
    // Both intents name it.
    list(&fx, "next", &copy);
    done_refuses(&fx, "looks/1.html, committed only in the clone");
    // A worktree on no list may be of anybody.
    let fx = ready(LOOKS);
    let tree = fx.root.join(".claude/worktrees/look");
    git(&fx.root, &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    commit(&tree, "looks/1.html", "x");
    done_refuses(&fx, "looks/1.html, committed only in the worktree");
    list(&fx, "other", &tree.canonicalize().unwrap());
    fx.must(&["oldrun", "done", RUN]);
    // The same content in a place of the move's own is a question again.
    let copy = clone(&fx);
    list(&fx, "next", &copy);
    commit(&copy, "looks/1.html", "x");
    done_refuses(&fx, "looks/1.html, committed only in the clone");
    // An intent that is not there any more keeps nothing.
    let fx = ready(LOOKS);
    let copy = clone(&fx);
    commit(&copy, "looks/1.html", "x");
    list(&fx, "other", &copy);
    std::fs::remove_dir_all(fx.root.join("factory/spaces/default/intents/other")).unwrap();
    done_refuses(&fx, "looks/1.html, committed only in the clone");
}

#[test]
fn a_worktree_of_another_old_run_that_waits_is_no_question_of_this_move() {
    let fx = ready(LOOKS);
    older(&fx);
    let tree = fx.root.join(".bf/work/default/older/U-1");
    git(&fx.root, &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    commit(&tree, "looks/1.html", "x");
    let done = fx.must(&["oldrun", "done", RUN]).stdout;
    assert!(done.contains("U-1 belongs to default/older."), "{done}");
}

#[test]
fn one_answer_for_a_place_holds_for_every_later_file_there_and_for_no_other_place() {
    let fx = ready(LOOKS);
    let copy = clone(&fx);
    list(&fx, "next", &copy);
    commit(&copy, "looks/1.html", "x");
    done_refuses(&fx, "looks/1.html, committed only");
    let asked = ask_for_files(&fx);
    assert!(asked.code == 0 && asked.stdout.contains("as D-1"), "{}", asked.all());
    // A later file waits for the same answer.
    commit(&copy, "looks/2.html", "x");
    done_refuses(&fx, "the human has not answered yet");
    assert!(ask_for_files(&fx).stdout.contains("already: D-1"));
    word(&fx, "Keep D-1 as it is.", &["--keep", "D-1"]);
    for (file, text) in [("looks/3.html", "x"), ("looks/1.html", "later")] {
        commit(&copy, file, text);
        fx.must(&["oldrun", "done", RUN]);
    }
    put_file(&copy, "looks/loose.html", "x");
    fx.must(&["oldrun", "done", RUN]);
    assert_eq!(entries(&fx), 1);
    // The project's main checkout and another worktree are other places.
    put_file(&fx.root, "looks/here.html", "x");
    done_refuses(&fx, "proj (looks/here.html)");
    std::fs::remove_file(fx.root.join("looks/here.html")).unwrap();
    let tree = fx.root.join(".claude/worktrees/look");
    git(&fx.root, &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    put_file(&tree, "looks/tree.html", "x");
    done_refuses(&fx, "look (looks/tree.html)");
}

#[test]
fn an_open_entry_closes_itself_when_its_place_turns_out_to_be_of_another() {
    let fx = ready(LOOKS);
    let tree = fx.root.join(".claude/worktrees/look");
    git(&fx.root, &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    commit(&tree, "looks/1.html", "x");
    assert_eq!(ask_for_files(&fx).code, 0);
    done_refuses(&fx, "the human has not answered yet");
    list(&fx, "other", &tree.canonicalize().unwrap());
    // A file of the move's own is asked about in an entry of its own.
    put_file(&fx.root, "looks/here.html", "x");
    let asked = ask_for_files(&fx).stdout;
    assert!(asked.contains("D-1 on the human's list asks nothing any more"), "{asked}");
    assert!(asked.contains("look belongs to default/other, so its files are no question"), "{asked}");
    let list = on_the_list(&fx);
    assert!(list.contains("the engine closed it"), "{list}");
    let note = list.lines().find(|l| l.contains("the engine closed it")).unwrap();
    assert!(!note.contains("D-1"), "{note}");
    done_refuses(&fx, "not answered yet what is to happen with the approved files that git does not keep (D-3)");
    std::fs::remove_file(fx.root.join("looks/here.html")).unwrap();
    fx.must(&["oldrun", "done", RUN]);
    assert!(tree.join("looks/1.html").exists());
}

#[test]
fn an_open_entry_whose_files_lie_in_an_answered_place_closes_itself_with_the_reason() {
    let fx = ready(LOOKS);
    let copy = clone(&fx);
    list(&fx, "next", &copy);
    commit(&copy, "looks/1.html", "x");
    assert_eq!(ask_for_files(&fx).code, 0);
    word(&fx, "Keep D-1 as it is.", &["--keep", "D-1"]);
    let tree = fx.root.join(".claude/worktrees/look");
    git(&fx.root, &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    commit(&tree, "looks/2.html", "y");
    assert!(ask_for_files(&fx).stdout.contains("as D-2"));
    done_refuses(&fx, "the human has not answered yet");
    // The same file is in the answered clone now, and nowhere else.
    commit(&copy, "looks/2.html", "y");
    git(&fx.root, &["worktree", "remove", "--force", tree.to_str().unwrap()]);
    // Only the main session closes an entry of the human.
    let agent = done_as(&fx, "agent-1");
    assert!(agent.code == 2 && agent.all().contains("only the main session does that"), "{}", agent.all());
    done_refuses(&fx, "cannot tell who you are");
    assert_eq!(entries(&fx), 2);
    let done = done_as(&fx, "").stdout;
    assert!(done.contains("D-2 on the human's list asks nothing any more") && done.contains("answer to another entry holds"), "{done}");
    // It counts for nothing from then on: the place of the closed entry has no answer.
    git(&fx.root, &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    commit(&tree, "looks/3.html", "z");
    done_refuses(&fx, "looks/3.html, committed only in the worktree");
}

#[test]
fn an_entry_about_a_place_that_cannot_be_read_closes_itself_when_the_place_is_of_another() {
    let fx = ready(LOOKS);
    // Inside the main checkout a worktree without its `.git` is a folder of ignored files there, and is asked about as that.
    let tree = fx.root.parent().unwrap().join("look");
    git(&fx.root, &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    std::fs::remove_file(tree.join(".git")).unwrap();
    assert!(ask_for_files(&fx).stdout.contains("as D-1"));
    done_refuses(&fx, "the human has not answered yet");
    // An answer for a place that could not be read is none for the files that are found there later.
    word(&fx, "Keep D-1 as it is.", &["--keep", "D-1"]);
    put_file(&tree, "looks/1.html", "x");
    done_refuses(&fx, "looks/1.html");
    assert!(ask_for_files(&fx).stdout.contains("as D-2"));
    list(&fx, "other", &tree.canonicalize().unwrap());
    let done = done_as(&fx, "").stdout;
    assert!(done.contains("belongs to default/other. Not all of it could be read"), "{done}");
    assert!(done.contains("D-2 on the human's list asks nothing any more"), "{done}");
}

#[test]
fn a_redo_of_the_human_holds_the_move_also_in_a_place_of_another_or_an_answered_one() {
    let fx = ready(LOOKS);
    let tree = fx.root.join(".claude/worktrees/look");
    git(&fx.root, &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    commit(&tree, "looks/1.html", "x");
    assert_eq!(ask_for_files(&fx).code, 0);
    list(&fx, "other", &tree.canonicalize().unwrap());
    // The engine closes D-1, and the human wants the file all the same.
    assert_eq!(done_as(&fx, "").code, 0);
    fx.must(&["oldrun", "done", RUN]);
    word(&fx, "Please redo D-1.", &["--redo", "D-1"]);
    done_refuses(&fx, "looks/1.html, committed only");
    let asked = ask_for_files(&fx).stdout;
    assert!(asked.contains("as D-3"), "{asked}");
    word(&fx, "Keep D-3 as it is.", &["--keep", "D-3"]);
    fx.must(&["oldrun", "done", RUN]);
    // An older answer for the place does not stand against a later wish for it.
    word(&fx, "Please redo D-3.", &["--redo", "D-3"]);
    done_refuses(&fx, "looks/1.html, committed only");
    git(&fx.root, &["branch", "kept", git(&tree, &["rev-parse", "HEAD"]).trim()]);
    fx.must(&["oldrun", "done", RUN]);
}

/// Another old run that waits.
fn older(fx: &Fx) {
    let log = "factory/spaces/default/intents/older/log/events.jsonl";
    put_file(&fx.root, log, "{\"kind\":\"project.init\",\"seq\":1}\n{\"kind\":\"gate.open\",\"seq\":2,\"gate\":\"g\"}\n");
}

fn worktree(fx: &Fx, path: &str) -> PathBuf {
    let tree = fx.root.join(path);
    git(&fx.root, &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    tree.canonicalize().unwrap()
}

#[test]
fn a_worktree_of_a_session_that_holds_copies_of_both_runs_is_a_question_of_this_one_too() {
    for in_log in [true, false] {
        let fx = ready(LOOKS);
        older(&fx);
        let session = worktree(&fx, ".claude/worktrees/session");
        commit(&session, "looks/1.html", "x");
        let layout = |intent: &str| {
            let layout = bf::store::layout::Layout::new(fx.root.clone());
            layout.with_intent("default", intent).unwrap()
        };
        let copies = |intent: &str, unit: &str| {
            let file = layout(intent).intent_state(&fx.state_dir()).join("copies.json");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let text = serde_json::json!({unit: session.join("work").join(unit)}).to_string();
            std::fs::write(file, text).unwrap();
        };
        copies("older", "U-9");
        // Nothing of this run lies there yet.
        let done = fx.must(&["oldrun", "done", RUN]).stdout;
        assert!(done.contains("session belongs to default/older."), "{done}");
        if in_log {
            let log = layout("first").log_file();
            let start = serde_json::json!({"kind": "unit.start", "seq": 900, "unit": "U-1", "path": session.join("work/U-1")});
            let text = std::fs::read_to_string(&log).unwrap() + &format!("{start}\n");
            std::fs::write(&log, text).unwrap();
        } else {
            copies("first", "U-1");
        }
        let look = fx.must(&["oldrun", "outside", RUN]).stdout;
        assert!(look.contains("Approved and on no main branch") && !look.contains("belongs to"), "{in_log}: {look}");
        // A unit that is new in the log is a gap of the check, which `done` names before it looks at files.
        if !in_log {
            done_refuses(&fx, "looks/1.html, committed only");
        }
    }
}

#[test]
fn the_work_folder_of_the_first_run_is_its_own_but_for_the_folders_of_others() {
    let fx = ready(LOOKS);
    older(&fx);
    let theirs = worktree(&fx, ".bf/work/default/older/U-1");
    commit(&theirs, "looks/theirs.html", "x");
    let done = fx.must(&["oldrun", "done", RUN]).stdout;
    assert!(done.contains("U-1 belongs to default/older."), "{done}");
    // The log of the run does not name this one, and another intent lists it.
    let own = worktree(&fx, ".bf/work/K-1");
    commit(&own, "looks/own.html", "x");
    list(&fx, "other", &own);
    done_refuses(&fx, "looks/own.html, committed only in the worktree");
}

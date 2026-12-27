//! `bf init` where no branch is checked out: it says so, names the branch it wrote and why, and never writes the name
//! of a branch that is not there without saying that.

use crate::common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};

/// A repository on the branch `trunk` with two commits, in a temporary folder.
fn repo(tmp: &Path) -> PathBuf {
    let root = tmp.join("code");
    fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "trunk"]);
    for n in ["one", "two"] {
        fs::write(root.join("a.txt"), n).unwrap();
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", n]);
    }
    root
}

/// Set the folder up, and give the name in its settings with what the command printed after its answer.
fn init(root: &Path, more: &[&str]) -> (String, Vec<String>) {
    let fx = Fx::new();
    let o = fx.bf_in(root, &[&["init", "--name", "x"], more].concat());
    assert_eq!(o.code, 0, "{}", o.all());
    let text = fs::read_to_string(root.join("factory/config.toml")).unwrap();
    let cfg: toml::Value = toml::from_str(&text).unwrap();
    assert!(cfg.get("state_branch").is_none(), "{text}");
    let name = cfg["main_branch"].as_str().unwrap().to_string();
    // The space in hand may stand above the answer.
    let (_, after) = o.stdout.split_once("initialised x\n").unwrap();
    (name, after.lines().map(|l| l.to_string()).collect())
}

/// The one line that a detached head gets, with what every such line says checked.
fn detached(root: &Path, more: &[&str], main: &str) -> String {
    let (name, lines) = init(root, more);
    assert_eq!(name, main, "{lines:?}");
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = lines[0].clone();
    for part in [
        "The head is detached",
        &format!("`main_branch` is `{main}`, because "),
        "no `state_branch` is written, because",
        "To change them",
        "`factory/config.toml`",
    ] {
        assert!(line.contains(part), "{part}: {line}");
    }
    line
}

#[test]
fn a_checked_out_branch_is_written_without_a_word() {
    let tmp = tempfile::tempdir().unwrap();
    let root = repo(tmp.path());
    assert_eq!(init(&root, &[]), ("trunk".to_string(), vec![]));
}

#[test]
fn the_branch_at_this_commit_is_written_and_named() {
    let tmp = tempfile::tempdir().unwrap();
    let root = repo(tmp.path());
    git(&root, &["checkout", "-q", "--detach"]);
    let line = detached(&root, &[], "trunk");
    assert!(line.contains("that branch points at this commit, and"), "{line}");
    assert!(!line.contains("no local branch"), "{line}");
}

#[test]
fn of_several_branches_main_is_written_and_the_others_are_named() {
    let tmp = tempfile::tempdir().unwrap();
    let root = repo(tmp.path());
    git(&root, &["branch", "main"]);
    git(&root, &["branch", "a/b"]);
    git(&root, &["checkout", "-q", "--detach"]);
    let line = detached(&root, &[], "main");
    assert!(line.contains("(like `a/b`, `trunk`)"), "{line}");
}

#[test]
fn main_without_a_branch_at_this_commit_says_whether_it_exists() {
    for there in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        if there {
            git(&root, &["branch", "main"]);
        }
        git(&root, &["checkout", "-q", "--detach", "HEAD~1"]);
        let line = detached(&root, &[], "main");
        assert!(line.contains("no branch points at this commit"), "{line}");
        let missing = line.contains("there is no local branch `main` here");
        assert_eq!(missing, !there, "{line}");
        let elsewhere = line.contains("a local branch `main` exists");
        assert_eq!(elsewhere, there, "{line}");
    }
}

#[test]
fn a_branch_of_the_remote_alone_is_written_with_a_word_about_the_missing_one() {
    for kept in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        repo(tmp.path());
        git(tmp.path(), &["clone", "-q", "code", "copy"]);
        let root = tmp.path().join("copy");
        git(&root, &["checkout", "-q", "--detach"]);
        match kept {
            true => git(&root, &["branch", "-q", "-f", "trunk", "HEAD~1"]),
            false => git(&root, &["branch", "-q", "-D", "trunk"]),
        };
        let line = detached(&root, &[], "trunk");
        assert!(line.contains("`origin/trunk` points at this commit"), "{line}");
        assert!(!line.contains("HEAD"), "{line}");
        let missing = line.contains("there is no local branch `trunk` yet");
        assert_eq!(missing, !kept, "{line}");
        let moved = line.contains("the local branch `trunk` points at another one");
        assert_eq!(moved, kept, "{line}");
    }
}

#[test]
fn main_of_the_remote_comes_before_another_local_branch() {
    let tmp = tempfile::tempdir().unwrap();
    let from = repo(tmp.path());
    git(&from, &["branch", "-q", "-m", "main"]);
    git(tmp.path(), &["clone", "-q", "code", "copy"]);
    let root = tmp.path().join("copy");
    git(&root, &["branch", "-q", "-m", "claude/x"]);
    git(&root, &["checkout", "-q", "--detach"]);
    let line = detached(&root, &[], "main");
    let why = "`origin/main` points at this commit (like `claude/x`), but there is no local branch `main` yet";
    assert!(line.contains(why), "{line}");
}

#[test]
fn of_two_remotes_without_origin_none_is_taken_and_the_line_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let from = repo(tmp.path());
    git(&from, &["branch", "-q", "-m", "main"]);
    git(tmp.path(), &["clone", "-q", "-o", "one", "code", "copy"]);
    let root = tmp.path().join("copy");
    git(&root, &["remote", "add", "two", from.to_str().unwrap()]);
    git(&root, &["fetch", "-q", "two"]);
    git(&root, &["checkout", "-q", "--detach"]);
    git(&root, &["branch", "-q", "-D", "main"]);
    let line = detached(&root, &[], "main");
    assert!(line.contains("only `one/main`, `two/main` can be found at this commit"), "{line}");
    assert!(line.contains("cannot tell which remote counts"), "{line}");
    assert!(line.contains("there is no local branch `main` here"), "{line}");
    assert!(!line.contains("no branch points"), "{line}");
}

#[test]
fn a_workspace_gets_main_with_or_without_a_branch_checked_out() {
    for there in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        if there {
            git(&root, &["branch", "main"]);
        }
        git(&root, &["checkout", "-q", "--detach"]);
        let line = detached(&root, &["--workspace"], "main");
        assert!(line.contains("nothing is built on a workspace's own branch"), "{line}");
        let missing = line.contains("there is no local branch `main` here");
        assert_eq!(missing, !there, "{line}");
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = repo(tmp.path());
    assert_eq!(init(&root, &["--workspace"]), ("main".to_string(), vec![]));
}

#[test]
fn the_json_answer_says_it_too() {
    let tmp = tempfile::tempdir().unwrap();
    let root = repo(tmp.path());
    git(&root, &["checkout", "-q", "--detach"]);
    let o = Fx::new().bf_in(&root, &["init", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert_eq!(v["detached"]["main_branch"], "trunk", "{v}");
    let says = v["detached"]["says"].as_str().unwrap();
    assert!(says.starts_with("The head is detached"), "{v}");
}

/// A work branch that is checked out is not taken for the main one when the clone knows the default of the remote.
#[test]
fn on_a_work_branch_the_default_of_the_remote_is_written() {
    let tmp = tempfile::tempdir().unwrap();
    let root = repo(tmp.path());
    git(tmp.path(), &["clone", "-q", root.to_str().unwrap(), "here"]);
    let here = tmp.path().join("here");
    git(&here, &["switch", "-q", "-c", "work"]);
    let (name, lines) = init(&here, &[]);
    assert_eq!((name.as_str(), lines.len()), ("trunk", 1), "{lines:?}");
    assert!(lines[0].contains("`main_branch` is `trunk`") && lines[0].contains("not `work`"), "{lines:?}");

    // On the default branch nothing is said, and without a known default the checked-out branch counts.
    git(tmp.path(), &["clone", "-q", root.to_str().unwrap(), "there"]);
    assert_eq!(init(&tmp.path().join("there"), &[]), ("trunk".to_string(), vec![]));
    git(tmp.path(), &["clone", "-q", root.to_str().unwrap(), "blind"]);
    let blind = tmp.path().join("blind");
    git(&blind, &["remote", "set-head", "origin", "--delete"]);
    git(&blind, &["switch", "-q", "-c", "work"]);
    assert_eq!(init(&blind, &[]), ("work".to_string(), vec![]));
}

//! `bf repo sync` brings a main branch in by a fast-forward only, and refuses what could lose work.

use crate::common;
use common::{git, Fx, Out};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const SESSION: &str = "sess-repo-sync";

/// A bare repository beside the workspace, made the repository's `origin` and filled from its main
/// branch. Returns the bare repository and a second clone that commits to it.
fn add_remote(fx: &Fx, repo: &str) -> (PathBuf, PathBuf) {
    let base = fx.root.parent().unwrap().to_path_buf();
    let bare = base.join(format!("{repo}-remote.git"));
    git(&base, &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()]);
    let code = fx.repo_dir(repo);
    git(&code, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&code, &["push", "-q", "origin", "main"]);
    git(&code, &["fetch", "-q", "origin"]);
    let other = base.join(format!("{repo}-other"));
    git(
        &base,
        &["clone", "-q", bare.to_str().unwrap(), other.to_str().unwrap()],
    );
    (bare, other)
}

/// A commit on the remote's main branch, made from the second clone. Returns its id.
pub fn remote_commit(other: &Path, file: &str) -> String {
    fs::write(other.join(file), "from the remote\n").unwrap();
    git(other, &["add", file]);
    git(other, &["commit", "-q", "-m", &format!("remote {file}")]);
    git(other, &["push", "-q", "origin", "main"]);
    git(other, &["rev-parse", "HEAD"])
}

fn local_commit(code: &Path, file: &str) {
    fs::write(code.join(file), "local\n").unwrap();
    git(code, &["add", file]);
    git(code, &["commit", "-q", "-m", &format!("local {file}")]);
}

fn tip(dir: &Path, rev: &str) -> String {
    git(dir, &["rev-parse", rev])
}

fn ws_events(fx: &Fx, kind: &str) -> Vec<Value> {
    bf::events::load_workspace_log(&fx.project())
        .unwrap()
        .events
        .iter()
        .filter(|e| e["kind"] == kind)
        .cloned()
        .collect()
}

fn sbf(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

fn say(fx: &Fx, text: &str) {
    use std::io::Write;
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": SESSION,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let line = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

/// The workspace with the space `docs` and one intent in it, none started, the repository `app` with a
/// remote. Commands go through the session of the helpers above.
pub fn world() -> (Fx, PathBuf, PathBuf) {
    let fx = Fx::workspace(&["app"]);
    let (bare, other) = add_remote(&fx, "app");
    let words = "Make a new space called docs.";
    say(&fx, words);
    let o = sbf(&fx, &["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Start the work one in space docs.";
    say(&fx, words);
    let o = sbf(
        &fx,
        &["--space", "docs", "intent", "new", "one", "--quote", words],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    (fx, bare, other)
}

/// The sync command as the space's session runs it.
fn sync_in_space(fx: &Fx, extra: &[&str]) -> Out {
    let mut a = vec!["--space", "docs", "--intent", "one", "repo", "sync", "app"];
    a.extend_from_slice(extra);
    a.push("--json");
    sbf(fx, &a)
}

// ---------------------------------------------------------------------------------------------
// The command.

#[test]
fn it_fast_forwards_main_from_the_remote_and_records_one_event_with_both_commits() {
    let fx = Fx::workspace(&["app"]);
    let (bare, other) = add_remote(&fx, "app");
    let code = fx.repo_dir("app");
    let before = tip(&code, "main");
    remote_commit(&other, "one.txt");
    let want = remote_commit(&other, "two.txt");
    let o = fx.must(&["repo", "sync", "app", "--json"]);
    let r = &o.json()["repos"][0];
    assert_eq!(r["updated"], true, "{}", o.all());
    assert_eq!(r["from"], before.as_str());
    assert_eq!(r["to"], want.as_str());
    assert_eq!(r["commits"], 2);
    assert_eq!(tip(&code, "main"), want);
    assert!(code.join("two.txt").exists(), "the tree follows main");
    assert_eq!(tip(&bare, "main"), want, "nothing is pushed");
    let ev = ws_events(&fx, "repo.synced");
    assert_eq!(ev.len(), 1, "one event: {ev:?}");
    assert_eq!(ev[0]["from"], before.as_str());
    assert_eq!(ev[0]["to"], want.as_str());
    assert_eq!(ev[0]["repo"], "app");
    assert_eq!(ev[0]["moved"], true);
}

#[test]
fn it_says_so_and_changes_nothing_when_main_is_already_the_remotes() {
    let fx = Fx::workspace(&["app"]);
    add_remote(&fx, "app");
    let code = fx.repo_dir("app");
    let before = tip(&code, "main");
    let o = fx.must(&["repo", "sync", "app"]);
    assert!(o.stdout.contains("up to date"), "{}", o.all());
    assert_eq!(tip(&code, "main"), before);
    let ev = ws_events(&fx, "repo.synced");
    assert_eq!((ev.len(), ev[0]["moved"].clone()), (1, json!(false)));
    assert_eq!(ev[0]["from"], ev[0]["to"]);
}

#[test]
fn a_main_branch_ahead_of_the_remote_is_left_alone_and_nothing_is_pushed() {
    let fx = Fx::workspace(&["app"]);
    let (bare, _other) = add_remote(&fx, "app");
    let code = fx.repo_dir("app");
    local_commit(&code, "mine.txt");
    let (mine, theirs) = (tip(&code, "main"), tip(&bare, "main"));
    let o = fx.must(&["repo", "sync", "app", "--json"]);
    assert_eq!(o.json()["repos"][0]["updated"], false);
    assert_eq!(o.json()["repos"][0]["ahead_of_remote"], 1);
    assert_eq!(tip(&code, "main"), mine);
    assert_eq!(tip(&bare, "main"), theirs);
}

#[test]
fn a_main_branch_that_is_not_a_straight_line_is_refused_and_named() {
    let fx = Fx::workspace(&["app"]);
    let (_bare, other) = add_remote(&fx, "app");
    let code = fx.repo_dir("app");
    remote_commit(&other, "theirs.txt");
    local_commit(&code, "mine.txt");
    remote_commit(&other, "theirs2.txt");
    let before = tip(&code, "main");
    let o = fx.refused(&["repo", "sync", "app"]);
    let text = o.stderr.clone();
    assert!(text.contains("not a straight line"), "{text}");
    assert!(
        text.contains("holds 1 commit(s) the remote lacks"),
        "what the local line has: {text}"
    );
    assert!(
        text.contains("holds 2 commit(s) the local branch lacks"),
        "what the remote line has: {text}"
    );
    assert!(text.contains("Nothing was changed"), "{text}");
    assert_eq!(tip(&code, "main"), before);
    assert!(!code.join("theirs.txt").exists());
    assert!(ws_events(&fx, "repo.synced").is_empty());
}

#[test]
fn a_tree_with_uncommitted_changes_on_main_is_refused() {
    let fx = Fx::workspace(&["app"]);
    let (_bare, other) = add_remote(&fx, "app");
    let code = fx.repo_dir("app");
    remote_commit(&other, "theirs.txt");
    fs::write(code.join("README.md"), "edited by hand\n").unwrap();
    let before = tip(&code, "main");
    let o = fx.refused(&["repo", "sync", "app"]);
    assert!(o.stderr.contains("not committed"), "{}", o.stderr);
    assert_eq!(tip(&code, "main"), before);
    assert_eq!(
        fs::read_to_string(code.join("README.md")).unwrap(),
        "edited by hand\n",
        "the changes are untouched"
    );
}

#[test]
fn changes_on_another_branch_do_not_stop_the_move_of_main() {
    let fx = Fx::workspace(&["app"]);
    let (_bare, other) = add_remote(&fx, "app");
    let code = fx.repo_dir("app");
    let want = remote_commit(&other, "theirs.txt");
    git(&code, &["checkout", "-q", "-b", "side"]);
    fs::write(code.join("README.md"), "edited by hand\n").unwrap();
    fx.must(&["repo", "sync", "app"]);
    assert_eq!(tip(&code, "main"), want);
    assert_eq!(
        git(&code, &["symbolic-ref", "--short", "HEAD"]),
        "side",
        "the checked out branch stays"
    );
    assert_eq!(
        fs::read_to_string(code.join("README.md")).unwrap(),
        "edited by hand\n"
    );
}

#[test]
fn a_repository_with_no_remote_is_refused() {
    let fx = Fx::workspace(&["app"]);
    let o = fx.refused(&["repo", "sync", "app"]);
    assert!(o.stderr.contains("no remote"), "{}", o.stderr);
}

#[test]
fn a_remote_that_cannot_be_read_is_refused_and_changes_nothing() {
    let fx = Fx::workspace(&["app"]);
    let (bare, _other) = add_remote(&fx, "app");
    let code = fx.repo_dir("app");
    let before = tip(&code, "main");
    fs::remove_dir_all(&bare).unwrap();
    let o = fx.refused(&["repo", "sync", "app"]);
    assert!(o.stderr.contains("could not be read"), "{}", o.stderr);
    assert_eq!(tip(&code, "main"), before);
}

#[test]
fn with_no_name_every_repository_is_brought_in() {
    let fx = Fx::workspace(&["app", "api"]);
    let (_b1, o1) = add_remote(&fx, "app");
    let (_b2, o2) = add_remote(&fx, "api");
    let (w1, w2) = (remote_commit(&o1, "a.txt"), remote_commit(&o2, "b.txt"));
    let o = fx.must(&["repo", "sync", "--json"]);
    assert_eq!(o.json()["repos"].as_array().unwrap().len(), 2);
    assert_eq!(tip(&fx.repo_dir("app"), "main"), w1);
    assert_eq!(tip(&fx.repo_dir("api"), "main"), w2);
}

#[test]
fn an_unknown_repository_is_refused() {
    let fx = Fx::workspace(&["app"]);
    let o = fx.refused(&["repo", "sync", "nope"]);
    assert!(o.stderr.contains("bf repo list"), "{}", o.stderr);
}

#[test]
fn with_auto_no_word_is_ever_asked_for() {
    let (fx, _bare, other) = world();
    let want = remote_commit(&other, "one.txt");
    let o = sync_in_space(&fx, &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(tip(&fx.repo_dir("app"), "main"), want);
    assert!(ws_events(&fx, "repo.sync.allowed").is_empty());
}

#[test]
fn a_repository_that_cannot_be_brought_in_does_not_keep_back_the_ones_after_it() {
    let fx = Fx::workspace(&["app", "api"]);
    // `app` has no remote; `api` has one with a newer commit.
    let (_b2, o2) = add_remote(&fx, "api");
    let w2 = remote_commit(&o2, "b.txt");
    let o = fx.refused(&["repo", "sync"]);
    assert!(o.all().contains("has no remote"), "{}", o.all());
    assert_eq!(tip(&fx.repo_dir("api"), "main"), w2, "api is brought in all the same");
}

/// Write `[repo] sync = "<word>"` into the space's policy file.
pub fn set_sync(fx: &Fx, word: &str) {
    let file = fx.root.join("factory/spaces/docs/policy.toml");
    let mut t = fs::read_to_string(&file).unwrap();
    if t.contains("sync = \"auto\"") {
        t = t.replace("sync = \"auto\"", &format!("sync = \"{word}\""));
    } else {
        t.push_str(&format!("\n[repo]\nsync = \"{word}\"\n"));
    }
    fs::write(&file, t).unwrap();
}

#[test]
fn with_ask_the_human_is_asked_once_and_not_again() {
    let (fx, _bare, other) = world();
    set_sync(&fx, "ask");
    let code = fx.repo_dir("app");
    let before = tip(&code, "main");
    remote_commit(&other, "one.txt");
    // No words: refused, nothing moved, and the refusal says how.
    let o = sync_in_space(&fx, &[]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("the human's word is taken once"), "{}", o.all());
    assert_eq!(tip(&code, "main"), before);
    // Words that are not the human's: refused too.
    let o = sync_in_space(&fx, &["--quote", "yes please, bring it in"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(tip(&code, "main"), before);
    // The human's words: taken once, and the sync runs.
    let words = "Yes, the engine may bring main in from the remote by itself in docs.";
    say(&fx, words);
    let o = sync_in_space(&fx, &["--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_ne!(tip(&code, "main"), before);
    assert_eq!(ws_events(&fx, "repo.sync.allowed").len(), 1);
    // The next one needs none.
    let want = remote_commit(&other, "two.txt");
    let o = sync_in_space(&fx, &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(tip(&code, "main"), want);
    assert_eq!(ws_events(&fx, "repo.sync.allowed").len(), 1, "the word is taken once");
}

#[test]
fn the_policy_names_a_bad_word_and_the_default_is_auto() {
    let fx = Fx::workspace(&["app"]);
    assert!(
        fs::read_to_string(fx.root.join("factory/policy.toml"))
            .unwrap()
            .contains("[repo]\n"),
        "the shipped policy has the section"
    );
    assert_eq!(fx.project().policy.repo.sync, "auto");
    let pol = fx.root.join("factory/policy.toml");
    let t = fs::read_to_string(&pol).unwrap();
    fs::write(&pol, t.replace("sync = \"auto\"", "sync = \"sometimes\"")).unwrap();
    let doctor = fx.bf(&["doctor"]);
    assert!(
        doctor.all().contains("repo.sync is sometimes"),
        "bf doctor names it: {}",
        doctor.all()
    );
    // A bad word reads as the careful one: the human's word is asked for.
    let bad = bf::policy::RepoPol {
        sync: "sometimes".into(),
    };
    assert!(bad.asks());
    assert!(!bf::policy::RepoPol::default().asks());
}

/// The human's "Yes" to a question in a question box.
fn pick_yes(fx: &Fx, session: &str, question: &str, id: &str) {
    let payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy(),
        "transcript_path": fx.transcript_root().join("transcript.jsonl").to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
        "tool_input": {"questions": [{"question": question}]},
        "tool_response": {"answers": {question: "Yes"}}, "tool_use_id": id});
    let o = fx.bf_stdin(&fx.root, &["hook", "ask-answer"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_picked_yes_allows_the_sync_only_when_its_question_asks_for_it() {
    let (fx, _bare, other) = world();
    set_sync(&fx, "ask");
    remote_commit(&other, "one.txt");
    pick_yes(&fx, SESSION, "Shall I also tidy the README?", "toolu_1");
    let o = sync_in_space(&fx, &["--quote", "Yes"]);
    assert_eq!(o.code, 2, "{}", o.all());
    pick_yes(&fx, SESSION, "May I run repo sync by myself from now on?", "toolu_2");
    let o = sync_in_space(&fx, &["--quote", "Yes"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The repository on a branch of its own, with main checked out in a linked worktree. Gives that worktree.
fn main_in_a_worktree(fx: &Fx) -> PathBuf {
    let code = fx.repo_dir("app");
    let tree = fx.root.parent().unwrap().join("app-main");
    git(&code, &["checkout", "-q", "-b", "side"]);
    git(&code, &["worktree", "add", "-q", tree.to_str().unwrap(), "main"]);
    tree
}

#[test]
fn a_worktree_that_has_main_checked_out_moves_with_it() {
    let fx = Fx::workspace(&["app"]);
    let (_bare, other) = add_remote(&fx, "app");
    let tree = main_in_a_worktree(&fx);
    let want = remote_commit(&other, "theirs.txt");
    fx.must(&["repo", "sync", "app"]);
    assert_eq!(tip(&tree, "HEAD"), want);
    assert_eq!(git(&tree, &["status", "--porcelain"]), "");
    assert!(tree.join("theirs.txt").exists());
    assert!(!fx.repo_dir("app").join("theirs.txt").exists(), "the other branch stays");
}

#[test]
fn a_worktree_of_main_with_changes_or_out_of_reach_stops_the_move() {
    let fx = Fx::workspace(&["app"]);
    let (_bare, other) = add_remote(&fx, "app");
    let code = fx.repo_dir("app");
    let tree = main_in_a_worktree(&fx);
    remote_commit(&other, "theirs.txt");
    let before = tip(&code, "main");
    let refused = |word: &str| {
        let o = fx.refused(&["repo", "sync", "app"]);
        assert!(o.stderr.contains(word) && o.stderr.contains("app-main"), "{}", o.stderr);
        assert_eq!(tip(&code, "main"), before);
    };
    fs::write(tree.join("README.md"), "edited by hand\n").unwrap();
    refused("not committed");
    assert_eq!(fs::read_to_string(tree.join("README.md")).unwrap(), "edited by hand\n");
    git(&tree, &["checkout", "-q", "README.md"]);

    git(&code, &["checkout", "-q", "--ignore-other-worktrees", "main"]);
    refused("more than one folder");
    git(&code, &["checkout", "-q", "side"]);

    // Locked, as for a disk that is not there all the time.
    git(&code, &["worktree", "lock", tree.to_str().unwrap()]);
    let away = tree.with_file_name("away");
    fs::rename(&tree, &away).unwrap();
    refused("not there now");
    // Once unlocked, a folder that is gone has no files that could stay behind.
    git(&code, &["worktree", "unlock", tree.to_str().unwrap()]);
    fx.must(&["repo", "sync", "app"]);
    assert_ne!(tip(&code, "main"), before);
}

#[test]
fn an_ignored_file_that_the_remote_brings_is_not_written_over() {
    let fx = Fx::workspace(&["app"]);
    let (_bare, other) = add_remote(&fx, "app");
    let code = fx.repo_dir("app");
    remote_commit(&other, "my.env");
    fs::write(code.join(".git/info/exclude"), "*.env\n").unwrap();
    fs::write(code.join("my.env"), "mine\n").unwrap();
    let before = tip(&code, "main");
    let o = fx.refused(&["repo", "sync", "app"]);
    assert!(o.stderr.contains("my.env"), "{}", o.stderr);
    assert_eq!(fs::read_to_string(code.join("my.env")).unwrap(), "mine\n");
    assert_eq!(tip(&code, "main"), before);
}

#[test]
fn a_command_in_the_name_of_a_repository_is_quoted() {
    let (fx, _, _) = world();
    git(&fx.repo_dir("app"), &["remote", "remove", "origin"]);
    // Somebody wrote the name into the list by hand: `bf repo add` takes no such one.
    let file = fx.root.join("factory/workspace.toml");
    let config = fs::read_to_string(&file).unwrap();
    assert_eq!(config.matches("\"app\"").count(), 1, "{config}");
    let name = "app$(touch PWNED)";
    fs::write(&file, config.replace("\"app\"", &format!("\"{name}\""))).unwrap();
    let o = sbf(&fx, &["--space", "docs", "--intent", "one", "repo", "sync", name]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("`bf repo sync 'app$(touch PWNED)'`"), "{}", o.all());
}

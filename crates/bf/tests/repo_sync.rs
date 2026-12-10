//! `bf repo sync`: the engine brings a code repository's main branch in from its remote by fast-forward,
//! so the human never runs `git merge --ff-only` by hand. The remote is a local bare repository, so no
//! network is needed.

mod common;
use common::{git, Fx, Out};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const SESSION: &str = "sess-repo-sync";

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
fn remote_commit(other: &Path, file: &str) -> String {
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
fn world() -> (Fx, PathBuf, PathBuf) {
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

fn next(fx: &Fx) -> Value {
    let o = sbf(
        fx,
        &["--space", "docs", "--intent", "one", "next", "--json"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()
}

fn action<'a>(v: &'a Value, a: &str) -> Option<&'a Value> {
    v["directives"]
        .as_array()?
        .iter()
        .find(|d| d["action"] == a)
}

fn role<'a>(v: &'a Value, r: &str) -> Option<&'a Value> {
    v["directives"].as_array()?.iter().find(|d| d["role"] == r)
}

/// The sync command as the space's session runs it.
fn sync_in_space(fx: &Fx, extra: &[&str]) -> Out {
    let mut a = vec!["--space", "docs", "--intent", "one", "repo", "sync", "app"];
    a.extend_from_slice(extra);
    a.push("--json");
    sbf(fx, &a)
}

/// Write `[repo] sync = "<word>"` into the space's policy file and accept it.
fn set_sync(fx: &Fx, word: &str) {
    let file = fx.root.join("factory/spaces/docs/policy.toml");
    let mut t = fs::read_to_string(&file).unwrap();
    if t.contains("sync = \"auto\"") {
        t = t.replace("sync = \"auto\"", &format!("sync = \"{word}\""));
    } else {
        t.push_str(&format!("\n[repo]\nsync = \"{word}\"\n"));
    }
    fs::write(&file, t).unwrap();
    let o = sbf(fx, &["--space", "docs", "policy", "diff"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Yes, accept the policy of docs.";
    say(fx, words);
    let o = sbf(fx, &["--space", "docs", "policy", "accept", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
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
fn it_is_refused_while_a_landing_is_under_way() {
    let fx = Fx::workspace(&["app"]);
    let (_bare, other) = add_remote(&fx, "app");
    let code = fx.repo_dir("app");
    remote_commit(&other, "theirs.txt");
    let r = fx.put(
        "checkpoint",
        "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[]\nproves=[]\nchecks=[]\n",
    );
    assert_eq!(r.code, 0, "{}{}", r.stdout, r.stderr);
    let before = tip(&code, "main");
    // A landing turn holds the lock of its checkpoint while it runs.
    let turn = bf::lock::turn(&fx.project(), "K-1").unwrap();
    assert!(turn.is_some());
    let o = fx.refused(&["repo", "sync", "app"]);
    assert!(o.stderr.contains("landing is under way"), "{}", o.stderr);
    assert_eq!(tip(&code, "main"), before);
    drop(turn);
    fx.must(&["repo", "sync", "app"]);
    assert_ne!(tip(&code, "main"), before, "the landing is over");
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

// ---------------------------------------------------------------------------------------------
// The policy.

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
    let diff = fx.must(&["policy", "diff"]);
    assert!(
        diff.all().contains("repo.sync is sometimes; its range is one of auto, ask"),
        "{}",
        diff.all()
    );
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
fn with_auto_no_word_is_ever_asked_for() {
    let (fx, _bare, other) = world();
    let want = remote_commit(&other, "one.txt");
    let o = sync_in_space(&fx, &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(tip(&fx.repo_dir("app"), "main"), want);
    assert!(ws_events(&fx, "repo.sync.allowed").is_empty());
}

// ---------------------------------------------------------------------------------------------
// What `bf next` gives.

#[test]
fn next_gives_the_sync_before_the_design_and_the_note_and_never_to_the_human() {
    let (fx, _bare, other) = world();
    let code = fx.repo_dir("app");
    let want = remote_commit(&other, "one.txt");
    let v = next(&fx);
    let d = action(&v, "sync-main").unwrap_or_else(|| panic!("a sync directive: {v}"));
    assert_eq!(d["role"], "conductor", "never a step for the human: {d}");
    assert_eq!(d["repo"], "app");
    assert_eq!(d["command"], "bf repo sync app --for design");
    assert!(d["info"].is_null(), "it is a step, not information: {d}");
    // The stage waits: no writer of the note and no designer yet, so none reads the old commit.
    assert!(role(&v, "knowledge-writer").is_none(), "{v}");
    assert_eq!(v["directives"].as_array().unwrap().len(), 1, "{v}");
    // The conductor runs the command; the stage goes on with the newer commit.
    let o = sync_in_space(&fx, &["--for", "design"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(tip(&code, "main"), want);
    let v = next(&fx);
    assert!(action(&v, "sync-main").is_none(), "given once: {v}");
    let w = role(&v, "knowledge-writer").unwrap_or_else(|| panic!("the writer goes on: {v}"));
    assert_eq!(w["commit"], want.as_str(), "the note reads the newer commit");
}

#[test]
fn next_gives_nothing_when_the_repository_has_no_remote() {
    let fx = Fx::workspace(&["app"]);
    let words = "Make a new space called docs.";
    say(&fx, words);
    assert_eq!(
        sbf(&fx, &["space", "new", "docs", "--quote", words]).code,
        0
    );
    let words = "Start the work one in space docs.";
    say(&fx, words);
    assert_eq!(
        sbf(
            &fx,
            &["--space", "docs", "intent", "new", "one", "--quote", words]
        )
        .code,
        0
    );
    let v = next(&fx);
    assert!(action(&v, "sync-main").is_none(), "{v}");
    assert!(role(&v, "knowledge-writer").is_some(), "{v}");
}

#[test]
fn next_does_not_give_the_step_again_after_a_sync_that_stopped() {
    let (fx, _bare, other) = world();
    let code = fx.repo_dir("app");
    remote_commit(&other, "theirs.txt");
    local_commit(&code, "mine.txt");
    let v = next(&fx);
    let d = action(&v, "sync-main").unwrap_or_else(|| panic!("{v}"));
    let cmd = d["command"].as_str().unwrap().to_string();
    assert_eq!(cmd, "bf repo sync app --for design");
    let o = sync_in_space(&fx, &["--for", "design"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("not a straight line"), "{}", o.all());
    assert_eq!(ws_events(&fx, "repo.sync.stopped").len(), 1);
    assert_eq!(ws_events(&fx, "repo.sync.stopped")[0]["why"], "diverged");
    // The engine named it and stopped: the stage goes on, and the step is not given in a loop.
    let v = next(&fx);
    assert!(action(&v, "sync-main").is_none(), "{v}");
    assert!(role(&v, "knowledge-writer").is_some(), "{v}");
}

#[test]
fn with_ask_next_gives_information_and_the_stage_goes_on() {
    let (fx, _bare, _other) = world();
    set_sync(&fx, "ask");
    let v = next(&fx);
    let d = action(&v, "sync-main").unwrap_or_else(|| panic!("{v}"));
    assert_eq!(d["info"], true, "{d}");
    assert_eq!(d["needs_word"], true);
    assert!(d["command"].as_str().unwrap().contains("--quote"), "{d}");
    assert!(role(&v, "knowledge-writer").is_some(), "the stage is not held: {v}");
}

#[test]
fn a_sync_a_manual_command_made_does_not_satisfy_a_point() {
    let (fx, _bare, _other) = world();
    let o = sync_in_space(&fx, &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let v = next(&fx);
    assert!(action(&v, "sync-main").is_some(), "{v}");
}

#[test]
fn before_the_last_checkpoint_is_merged_the_sync_comes_first_and_only_the_merge_waits() {
    let fx = Fx::workspace(&["app"]);
    let (_bare, other) = add_remote(&fx, "app");
    remote_commit(&other, "one.txt");
    for k in ["K-1", "K-2"] {
        let after = "after = []\n";
        let o = fx.put(
            "checkpoint",
            &format!("id = \"{k}\"\nkind = \"checkpoint\"\ntitle = \"{k}\"\n{after}proves = []\nchecks = []\nstop_why = \"A stop.\"\n"),
        );
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let p = fx.project();
    let close = json!({"role": "engine", "action": "close-checkpoint", "checkpoint": "K-1",
        "command": "bf checkpoint close K-1"});
    let close_last = json!({"role": "engine", "action": "close-checkpoint", "checkpoint": "K-2",
        "command": "bf checkpoint close K-2"});
    let merge = json!({"role": "human", "action": "decide-gate", "gate_kind": "checkpoint-step",
        "checkpoint": "K-2", "decides_merge": true});
    let work = json!({"role": "builder", "action": "build", "unit": "U-5"});
    // The close of an earlier checkpoint does not touch main: nothing is owed for it.
    let mut v = json!({"directives": [close, work], "waiting": []});
    assert!(!bf::reposync::before_stage(&p, true, false, &mut v).unwrap());
    assert_eq!(v["directives"].as_array().unwrap().len(), 2, "{v}");
    // The close of the last checkpoint and the human's step on it wait, the build goes on.
    let mut v = json!({"directives": [close, close_last, merge, work], "waiting": []});
    let held = bf::reposync::before_stage(&p, true, false, &mut v).unwrap();
    assert!(!held, "only a design start holds the whole answer");
    let ds = v["directives"].as_array().unwrap();
    let acts: Vec<String> = ds
        .iter()
        .map(|d| d["action"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        acts,
        vec!["sync-main", "close-checkpoint", "build"],
        "the last checkpoint's merge waits, the rest goes on: {v}"
    );
    let cmds: Vec<&str> = ds.iter().filter_map(|d| d["command"].as_str()).collect();
    assert_eq!(cmds[0], "bf repo sync app --for land-K-2");
    // After the sync the merge is offered again, and nothing more is owed.
    fx.must(&["repo", "sync", "app", "--for", "land-K-2"]);
    let mut v = json!({"directives": [close_last, work], "waiting": []});
    bf::reposync::before_stage(&fx.project(), true, false, &mut v).unwrap();
    let acts: Vec<String> = v["directives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["action"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(acts, vec!["close-checkpoint", "build"], "{v}");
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

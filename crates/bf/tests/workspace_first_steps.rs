//! The first steps of a new workspace as `docs/first-run.md` writes them: `bf init --workspace`, then
//! `bf repo add` with nothing between, and the same once an intent of its own folder is in hand.

use crate::common;
use common::*;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

const SESSION: &str = "5e1f0a77-aaaa-bbbb-cccc-1234567890ab";

fn code_repo(at: &Path) {
    fs::create_dir_all(at).unwrap();
    git(at, &["init", "-q", "-b", "main"]);
    fs::write(at.join("README.md"), "# code\n").unwrap();
    git(at, &["add", "-A"]);
    git(at, &["commit", "-q", "-m", "init"]);
}

/// A new workspace beside the fixture's project, right after `bf init --workspace`, with two code
/// repositories inside it that it does not list yet. The policy is the fixture's: no sandbox around git.
fn new_workspace(fx: &Fx) -> PathBuf {
    let ws = fx.root.parent().unwrap().join("new-ws");
    fs::create_dir_all(ws.join("factory")).unwrap();
    fs::copy(
        fx.root.join("factory/policy.toml"),
        ws.join("factory/policy.toml"),
    )
    .unwrap();
    let o = fx.bf_in(&ws, &["init", "--workspace", "--name", "ws"]);
    assert_eq!(o.code, 0, "{}", o.all());
    code_repo(&ws.join("app"));
    code_repo(&ws.join("web"));
    ws
}

fn in_session(fx: &Fx, ws: &Path, args: &[&str]) -> Out {
    fx.bf_env(ws, args, "", &[("BF_SESSION", SESSION)])
}

fn say(fx: &Fx, ws: &Path, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": SESSION,
        "transcript_path": tr.to_string_lossy(),
        "cwd": ws.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(ws, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let line = json!({"type": "user", "message": {"role": "user", "content": text}});
    let mut t = fs::read_to_string(&tr).unwrap_or_default();
    t.push_str(&format!("{line}\n"));
    fs::write(&tr, t).unwrap();
}

fn listed(o: &Out) -> Vec<String> {
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    v.as_array()
        .or_else(|| v["items"].as_array())
        .unwrap()
        .iter()
        .map(|r| {
            assert_eq!(r["tip"].as_str().unwrap().len(), 40, "{r}");
            r["name"].as_str().unwrap().to_string()
        })
        .collect()
}

#[test]
fn a_repository_is_added_right_after_init_with_no_intent() {
    let fx = Fx::new();
    let ws = new_workspace(&fx);
    // From the human's own terminal, and from a session that is tied to nothing.
    let o = fx.bf_in(&ws, &["repo", "add", "app", "./app"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = in_session(&fx, &ws, &["repo", "add", "web", "./web"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        listed(&fx.bf_in(&ws, &["repo", "list", "--json"])),
        ["app", "web"]
    );
    assert_eq!(
        listed(&in_session(&fx, &ws, &["repo", "list", "--json"])),
        ["app", "web"]
    );
    // The workspace's git leaves the code out.
    git(&ws, &["init", "-q", "-b", "main"]);
    let o = fx.bf_in(&ws, &["init"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let seen = git(&ws, &["status", "--porcelain", "-uall"]);
    assert!(!seen.contains("app/") && !seen.contains("web/"), "{seen}");
    // It made no intent.
    let o = fx.bf_in(&ws, &["intent", "list", "--all", "--json"]);
    assert_eq!(o.json()["intents"].as_array().unwrap().len(), 0);
}

#[test]
fn a_repository_is_added_with_an_intent_of_its_own_folder_in_hand() {
    let fx = Fx::new();
    let ws = new_workspace(&fx);
    say(&fx, &ws, "Start the shop work.");
    let o = in_session(
        &fx,
        &ws,
        &["intent", "new", "shop", "--quote", "Start the shop work."],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let o = in_session(&fx, &ws, &["repo", "add", "app", "./app"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        listed(&in_session(&fx, &ws, &["repo", "list", "--json"])),
        ["app"]
    );
}

#[test]
fn a_repository_that_is_refused_leaves_the_workspace_as_it_was() {
    let fx = Fx::new();
    let ws = new_workspace(&fx);
    let file = ws.join("factory/workspace.toml");
    let before = fs::read_to_string(&file).unwrap();
    for bad in [
        vec!["repo", "add", "app", "./nowhere"],
        vec!["repo", "add", "app", "./app", "--branch", "none"],
        vec!["repo", "add", "app", "."],
    ] {
        let o = fx.bf_in(&ws, &bad);
        assert_eq!(o.code, 2, "{bad:?}: {}", o.all());
        assert_eq!(fs::read_to_string(&file).unwrap(), before, "{bad:?}");
    }
    // Bringing a repository up to date is written into an intent's log, so it still asks for one.
    let o = fx.bf_in(&ws, &["repo", "add", "app", "./app"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_in(&ws, &["repo", "sync"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("bf intent new"), "{}", o.all());
}

/// A step after the write fails: the list is as it was, so the next try is not told that the entry is there.
#[test]
fn an_addition_that_fails_half_way_leaves_no_entry() {
    let fx = Fx::new();
    let ws = new_workspace(&fx);
    let file = ws.join("factory/workspace.toml");
    let before = fs::read_to_string(&file).unwrap();
    let table = ws.join(".bf/guard.json");
    fs::remove_file(&table).unwrap();
    fs::create_dir_all(table.join("in-the-way")).unwrap();
    let o = fx.bf_in(&ws, &["repo", "add", "app", "./app"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    fs::remove_dir_all(&table).unwrap();
    let o = fx.bf_in(&ws, &["repo", "add", "app", "./app"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // One folder has one name.
    let o = fx.bf_in(&ws, &["repo", "add", "again", "app"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("as `app`"), "{}", o.all());
}

#[test]
fn a_machine_without_the_key_adds_no_repository() {
    let fx = Fx::new();
    let ws = new_workspace(&fx);
    let file = ws.join("factory/workspace.toml");
    let before = fs::read_to_string(&file).unwrap();
    let empty = tempfile::tempdir().unwrap();
    let at = empty.path().to_string_lossy().to_string();
    let o = fx.bf_env(&ws, &["repo", "add", "app", "./app"], "", &[("BF_STATE_HOME", &at)]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    assert_eq!(fs::read_dir(empty.path()).unwrap().count(), 0);
}

/// Nothing is written to a run of the old flow: the branch is noted for the workspace alone.
#[test]
fn an_addition_beside_an_old_run_leaves_the_run_as_it_is() {
    let fx = Fx::workspace(&["app"]).old_run();
    let head = fx.state_dir().join("head.json");
    let before = fs::read_to_string(&head).unwrap();
    code_repo(&fx.root.join("web"));
    let o = fx.bf(&["repo", "add", "web", "./web"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fs::read_to_string(&head).unwrap(), before);
    assert_eq!(listed(&fx.bf(&["repo", "list", "--json"])), ["app", "web"]);
}

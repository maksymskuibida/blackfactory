//! The interfaces of the intent core with today's behaviour behind them: the context of a command
//! from the two flags, the append to a scope, the workspace count and the one judge of the human's words.

mod common;
use bf::decisions::{judge_words as judge, Decide};
use bf::events::{self, Event, Scope, NEW_KINDS};
use bf::session::{Ctx, SessionSource};
use common::*;
use serde_json::json;

#[test]
fn context_without_flags_is_no_intent_until_the_human_names_one() {
    // U-146 (D-51): the flat first intent of an old project is never the current intent by itself, so
    // the context of a command with no flag and no session id names none (was: the flat first intent).
    let fx = Fx::new();
    let c = Ctx::resolve(Some(&fx.root), None, None).unwrap();
    assert_eq!(c.space, "default");
    assert_eq!(c.intent, None);
    assert_eq!(c.source, SessionSource::None);
    assert!(!c.conductor && !c.from_flags());
    let c = Ctx::resolve(Some(&fx.root), None, Some("first")).unwrap();
    assert_eq!(c.intent.as_deref(), Some("first"));
}

#[test]
fn context_takes_the_flags_and_checks_the_names() {
    let fx = Fx::new();
    let c = Ctx::resolve(Some(&fx.root), Some("docs"), Some("site")).unwrap();
    assert_eq!(c.space, "docs");
    assert_eq!(c.intent.as_deref(), Some("site"));
    assert!(c.from_flags());
    let c = Ctx::resolve(Some(&fx.root), Some("docs"), None).unwrap();
    assert_eq!(c.intent, None);
    assert!(Ctx::resolve(Some(&fx.root), Some("Bad Name"), None).is_err());
    assert!(Ctx::resolve(Some(&fx.root), Some("log"), None).is_err());
}

#[test]
fn a_bad_flag_name_is_refused_by_the_command() {
    let fx = Fx::new();
    let o = fx.bf(&["status", "--space", "Bad Name"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn the_flag_naming_the_first_intent_acts_on_it() {
    let fx = Fx::new();
    let plain = fx.bf(&["status"]);
    let named = fx.bf(&["status", "--intent", "first", "--space", "default"]);
    assert_eq!(plain.code, 0, "{}", plain.all());
    assert_eq!(plain.stdout, named.stdout);
}

#[test]
fn append_to_takes_only_the_new_kinds_and_routes_to_the_workspace_or_the_intent_log() {
    let fx = Fx::new();
    let p = fx.project();
    let before = events::workspace_count(&p).unwrap();
    let intent_before = events::load_log(&p).unwrap().events.len();
    for k in NEW_KINDS {
        events::append_to(&p, &Scope::Workspace, Event::new(k, json!({"n": 1}))).unwrap();
    }
    // The intent in hand is named by its flag: no intent is current by itself (U-146).
    let ctx = Ctx::resolve(Some(&fx.root), None, Some("first")).unwrap();
    events::append_to(&p, &Scope::of(&ctx), Event::new("cost.recorded", json!({}))).unwrap();
    // The workspace events lie in the workspace log; the event of the intent in hand lies in its own.
    assert_eq!(
        events::workspace_count(&p).unwrap(),
        before + NEW_KINDS.len() as u64
    );
    assert_eq!(
        events::load_log(&p).unwrap().events.len(),
        intent_before + 1
    );
    assert!(events::append_to(&p, &Scope::Workspace, Event::new("gate.open", json!({}))).is_err());
    let st = events::require_chain(&p).unwrap();
    assert!(st.chain_ok);
    assert!(events::load_workspace_log(&p).unwrap().chain_ok);
}

#[test]
fn the_kinds_of_the_list_are_unique_and_named_by_c4() {
    let mut v: Vec<&str> = NEW_KINDS.to_vec();
    v.sort();
    v.dedup();
    assert_eq!(v.len(), NEW_KINDS.len());
    for k in [
        "space.edit.listed",
        "space.edit.accepted",
        "space.edit.dropped",
        "space.edit.put_back",
    ] {
        assert!(NEW_KINDS.contains(&k));
    }
}

#[test]
fn the_one_judge_keeps_today_s_rules() {
    assert!(judge("yes, go on", Decide::Approve, "go on").is_ok());
    assert!(judge("yes", Decide::Approve, "no such").is_err());
    assert!(judge("really?", Decide::Approve, "really?").is_err());
    assert!(judge("is it ready?", Decide::Approve, "is it ready").is_err());
    assert!(judge("no", Decide::Reject, "no").is_ok());
    assert!(judge("yes", Decide::Grant, "yes").is_err());
    assert!(judge("yes, test run", Decide::Grant, "yes").is_ok());
    // The old entry of the log's module is the same judge.
    let w = events::Words::default();
    assert_eq!(
        events::check_decision("yes", "yes", Decide::Approve, &w),
        judge("yes", Decide::Approve, "yes")
    );
}

#[test]
fn a_repository_inside_a_workspace_with_its_own_factory_folder_does_not_hide_the_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let ws = std::fs::canonicalize(dir.path()).unwrap();
    let repo = ws.join("code");
    for root in [&ws, &repo] {
        std::fs::create_dir_all(root.join("factory")).unwrap();
        std::fs::write(root.join("factory/config.toml"), "").unwrap();
    }
    std::fs::write(ws.join("factory/workspace.toml"), "").unwrap();
    let deep = repo.join("src");
    std::fs::create_dir_all(&deep).unwrap();
    assert_eq!(bf::store::layout::project_root(&deep), Some(ws.clone()));
    assert_eq!(bf::store::layout::project_root(&repo), Some(ws.clone()));
    // With no workspace file anywhere, the nearest config file is the root.
    std::fs::remove_file(ws.join("factory/workspace.toml")).unwrap();
    assert_eq!(bf::store::layout::project_root(&deep), Some(repo));
}

#[test]
fn inside_a_worktree_of_a_flat_project_the_root_is_the_main_repository() {
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let main = base.join("main");
    let wt = base.join("wt");
    let gitdir = main.join(".git/worktrees/wt");
    std::fs::create_dir_all(&gitdir).unwrap();
    std::fs::write(gitdir.join("commondir"), "../..\n").unwrap();
    for root in [&main, &wt] {
        std::fs::create_dir_all(root.join("factory")).unwrap();
        std::fs::write(root.join("factory/config.toml"), "").unwrap();
    }
    std::fs::write(wt.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
    let deep = wt.join("src");
    std::fs::create_dir_all(&deep).unwrap();
    let root = std::fs::canonicalize(&main).unwrap();
    assert_eq!(bf::store::layout::project_root(&deep), Some(root.clone()));
    assert_eq!(bf::store::layout::project_root(&wt), Some(root.clone()));
    let (found, top) = bf::store::layout::find_roots(&deep).unwrap();
    assert_eq!(found, root);
    assert_eq!(top, wt);
}

#[test]
fn a_space_flag_without_an_intent_is_refused_and_changes_nothing() {
    let fx = Fx::new();
    let before = events::workspace_count(&fx.project()).unwrap();
    let o = fx.bf(&["status", "--space", "docs"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("--intent"), "{}", o.all());
    assert_eq!(events::workspace_count(&fx.project()).unwrap(), before);
    let named = fx.bf(&["status", "--space", "default"]);
    assert_eq!(named.code, 0, "{}", named.all());
}

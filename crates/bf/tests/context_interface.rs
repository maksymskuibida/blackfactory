//! The interfaces of the intent core with today's behaviour behind them: the context of a command
//! from the two flags, the append to a scope, the workspace count and the one judge of the human's words.

use bf::decisions::{judge_words as judge, Decide};
use bf::events::NEW_KINDS;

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
fn the_one_judge_keeps_today_s_rules() {
    assert!(judge("yes, go on", Decide::Approve, "go on").is_ok());
    assert!(judge("yes", Decide::Approve, "no such").is_err());
    assert!(judge("really?", Decide::Approve, "really?").is_err());
    assert!(judge("is it ready?", Decide::Approve, "is it ready").is_err());
    assert!(judge("no", Decide::Reject, "no").is_ok());
}

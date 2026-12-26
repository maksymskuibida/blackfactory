//! A project folder whose `.git` is a file, because git keeps its own folder elsewhere (`git init --separate-git-dir`). It
//! is a project like any other. A linked worktree has such a file too, and the engine goes on to the main checkout.

use crate::common::*;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

/// Moves git's own folder of the project out of it, and gives the place.
fn moved_out(fx: &Fx) -> PathBuf {
    let elsewhere = fx.root.parent().unwrap().join("the-git-folder");
    let to = format!("--separate-git-dir={}", elsewhere.display());
    git(&fx.root, &["init", "-q", &to]);
    assert!(fx.root.join(".git").is_file() && elsewhere.join("HEAD").is_file());
    elsewhere
}

#[test]
fn a_project_whose_git_folder_lies_elsewhere_answers_as_before() {
    let fx = Fx::light_intent();
    fs::create_dir_all(fx.root.join("src/deep")).unwrap();
    fx.commit_all("all");
    let commands = [&["status", "--json"][..], &["next", "--json"], &["repo", "list", "--json"], &["intent", "list"]];
    let before = commands.map(|args| fx.must(args).stdout);
    moved_out(&fx);
    for (args, before) in commands.iter().zip(before) {
        for dir in [fx.root.clone(), fx.root.join("src/deep")] {
            let o = fx.bf_in(&dir, args);
            assert_eq!(o.code, 0, "{args:?}: {}", o.all());
            assert_eq!(o.stdout, before, "{args:?}");
        }
    }
}

#[test]
fn a_new_project_whose_git_folder_lies_elsewhere_is_found_after_init() {
    let fx = Fx::new_real();
    let there = fx.root.parent().unwrap().join("another");
    let data = fx.root.parent().unwrap().join("another-git-folder");
    let to = format!("--separate-git-dir={}", data.display());
    git(fx.root.parent().unwrap(), &["init", "-q", &to, "another"]);
    for _ in 0..2 {
        let o = fx.bf_in(&there, &["init", "--name", "another"]);
        assert_eq!(o.code, 0, "{}", o.all());
        let o = fx.bf_in(&there, &["intent", "list"]);
        assert_eq!(o.code, 0, "{}", o.all());
    }
}

/// The same commands write and sync, and the guard keeps the engine's own files.
#[test]
fn a_project_whose_git_folder_lies_elsewhere_syncs_opens_a_gate_and_is_guarded() {
    let fx = Fx::light_intent();
    let beside = fx.root.parent().unwrap().to_path_buf();
    git(&beside, &["init", "-q", "--bare", "bare.git"]);
    git(&fx.root, &["branch", "-M", "main"]);
    git(&fx.root, &["remote", "add", "origin", beside.join("bare.git").to_str().unwrap()]);
    let records = fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n\n- N-1 | promise | It works.\n").unwrap();
    fx.commit_all("all");
    git(&fx.root, &["push", "-q", "-u", "origin", "main"]);
    moved_out(&fx);
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["sync"]);
    let tip = |dir: &Path| git(dir, &["rev-parse", "main"]);
    assert_eq!(tip(&fx.root), tip(&beside.join("bare.git")));
    fx.must(&["log", "--verify"]);
    assert!(writes_the_log(&fx, &fx.root, &fx.root).contains("\"deny\""));
}

/// What the guard says of a write into the log of the project copy in `copy`, by a session in `cwd`.
fn writes_the_log(fx: &Fx, cwd: &Path, copy: &Path) -> String {
    let call = json!({"tool_name": "Write", "cwd": cwd, "session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab",
        "tool_input": {"file_path": copy.join("factory/log/events.jsonl"), "content": "x"}});
    fx.bf_stdin(cwd, &["guard"], &call.to_string()).stdout
}

fn root_of(dir: &Path) -> Option<PathBuf> {
    bf::store::layout::project_root(dir)
}

#[test]
fn a_linked_worktree_still_leads_to_the_main_checkout() {
    let fx = Fx::light_intent();
    fx.commit_all("all");
    for at in ["inside", "../beside"] {
        git(&fx.root, &["worktree", "add", "-q", at, "-b", at.trim_start_matches("../")]);
        let tree = fs::canonicalize(fx.root.join(at)).unwrap();
        assert!(tree.join("factory/config.toml").is_file());
        assert_eq!(root_of(&tree), Some(fx.root.clone()), "{at}");
    }
    // The file of a worktree that was pruned leads to no git folder. Its copy of the project is none of its own.
    let beside = fs::canonicalize(fx.root.join("../beside")).unwrap();
    fs::remove_dir_all(fx.root.join(".git/worktrees/beside")).unwrap();
    assert_eq!(root_of(&beside), None);
}

/// A project folder or a workspace, with its files committed.
fn one(workspace: bool) -> Fx {
    let fx = match workspace {
        true => Fx::workspace(&["app"]),
        false => Fx::light_intent(),
    };
    fs::write(fx.root.join("note.txt"), "A note.\n").unwrap();
    fx.commit_all("all");
    fx
}

fn add_worktree(fx: &Fx, at: &str) -> PathBuf {
    let branch = at.trim_start_matches("../");
    git(&fx.root, &["worktree", "add", "-q", at, "-b", branch]);
    let tree = fs::canonicalize(fx.root.join(at)).unwrap();
    assert!(tree.join("factory/config.toml").is_file());
    tree
}

/// git does not record where the main checkout of such a repository lies. So a worktree inside it finds the project above
/// it, and one beside it finds none and is told why. Neither ever takes its own copy for the project: the copy would write
/// another log beside the one state folder. Where git's settings
/// name the main checkout already, both lead there.
#[test]
fn a_linked_worktree_whose_git_folder_lies_elsewhere_never_takes_its_own_copy() {
    for workspace in [true, false] {
        let fx = one(workspace);
        let elsewhere = moved_out(&fx);
        let adds = ["decision", "add", "--note", "--what", "Chose A.", "--why", "w", "--undo", "u", "--redo-cost", "c"];
        let trees = ["inside", "../beside"].map(|at| add_worktree(&fx, at));
        fx.must(&adds);
        for tree in &trees {
            let own = fs::read(tree.join("factory/log/events.jsonl")).ok();
            let o = fx.bf_in(tree, &adds);
            fx.must(&["log", "--verify"]);
            assert_eq!(fs::read(tree.join("factory/log/events.jsonl")).ok(), own);
            for cwd in [tree, &fx.root] {
                assert!(writes_the_log(&fx, cwd, tree).contains("\"deny\""), "{}", tree.display());
            }
            if tree == &trees[0] {
                assert_eq!(o.code, 0, "{}", o.all());
                assert_eq!(root_of(tree), Some(fx.root.clone()));
                continue;
            }
            assert_eq!(o.code, 2, "{}", o.all());
            assert_eq!(root_of(tree), None);
            assert!(o.all().contains("git does not record where the main checkout"), "{}", o.all());
            assert!(o.all().contains("Work in the project folder."), "{}", o.all());
            // The setting can apply to every worktree, and git then resets the files of the main checkout from any of them.
            assert!(!o.all().contains("core.worktree"), "{}", o.all());
        }
        let to = format!("--git-dir={}", elsewhere.display());
        git(&fx.root, &[&to, "config", "core.worktree", fx.root.to_str().unwrap()]);
        for tree in &trees {
            assert_eq!(root_of(tree), Some(fx.root.clone()));
            let o = fx.bf_in(tree, &adds);
            assert_eq!(o.code, 0, "{}", o.all());
            // As in any other worktree, the guard keeps the copy of a workspace.
            for cwd in [tree, &fx.root].into_iter().filter(|_| workspace) {
                assert!(writes_the_log(&fx, cwd, tree).contains("\"deny\""), "{}", tree.display());
            }
        }
        fx.must(&["log", "--verify"]);
    }
}

/// Such a worktree takes no new project either, and nothing of one is left behind.
#[test]
fn init_in_a_linked_worktree_whose_main_checkout_is_unknown_writes_nothing() {
    let fx = Fx::new_real();
    let beside = fx.root.parent().unwrap().to_path_buf();
    let data = format!("--separate-git-dir={}", beside.join("plain-git-folder").display());
    git(&beside, &["init", "-q", &data, "plain"]);
    let plain = beside.join("plain");
    git(&plain, &["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "-m", "first"]);
    git(&plain, &["worktree", "add", "-q", "../tree", "-b", "tree"]);
    let tree = beside.join("tree");
    for args in [&["init", "--name", "x"][..], &["init", "--workspace", "--name", "x"]] {
        let o = fx.bf_in(&tree, args);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains("Run `bf init` in the main checkout."), "{}", o.all());
        let left: Vec<_> = fs::read_dir(&tree).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, [".git"], "{args:?}");
    }
    let o = fx.bf_in(&plain, &["init", "--name", "x"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The git folder may lie in the project folder under another name. Its main checkout is known then.
#[test]
fn a_git_folder_inside_the_project_under_another_name_leads_its_worktrees_there() {
    for workspace in [false, true] {
        let fx = one(workspace);
        git(&fx.root, &["init", "-q", "--separate-git-dir=the-git-folder"]);
        let tree = add_worktree(&fx, "../beside");
        assert_eq!(root_of(&tree), Some(fx.root.clone()), "{workspace}");
    }
}

/// A bare repository has no main checkout, so a workspace in one of its worktrees is one of its own.
#[test]
fn a_workspace_in_a_worktree_of_a_bare_repository_is_its_own() {
    let fx = one(true);
    let beside = fx.root.parent().unwrap().to_path_buf();
    git(&beside, &["clone", "-q", "--bare", fx.root.to_str().unwrap(), "hub.git"]);
    git(&beside.join("hub.git"), &["worktree", "add", "-q", "../tree", "-b", "tree"]);
    let tree = beside.join("tree");
    assert_eq!(root_of(&tree), Some(tree));
}

/// A submodule has such a file as well. Work in it belongs to the project around it, also when it holds a project itself.
#[test]
fn a_submodule_still_belongs_to_the_project_around_it() {
    for elsewhere in [false, true] {
        let fx = Fx::light_intent();
        fx.commit_all("all");
        let beside = fx.root.parent().unwrap().to_path_buf();
        git(&beside, &["clone", "-q", "proj", "part"]);
        if elsewhere {
            moved_out(&fx);
        }
        let part = beside.join("part");
        let add = ["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", part.to_str().unwrap(), "part"];
        git(&fx.root, &add);
        let inner = fx.root.join("part");
        assert!(inner.join(".git").is_file() && inner.join("factory/config.toml").is_file());
        assert_eq!(root_of(&inner), Some(fx.root.clone()), "{elsewhere}");
    }
}

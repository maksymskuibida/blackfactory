//! The code repositories of a workspace: where they may lie, and that the workspace never commits them.

use crate::common;
use common::*;
use std::fs;
use std::path::PathBuf;

#[test]
fn a_project_that_is_not_a_workspace_cannot_add_repositories() {
    let fx = Fx::new();
    let o = fx.refused(&["repo", "add", "x", "/tmp"]);
    assert!(o.stderr.contains("not a workspace"), "{}", o.stderr);
    let l = fx.must(&["repo", "list", "--json"]).items();
    assert_eq!(l.as_array().unwrap().len(), 1);
}

/// A code repository that lives inside the workspace folder: `ws/code`, with its own `.git`.
fn nested_repo(fx: &Fx, files: &[(&str, &str)]) -> PathBuf {
    let d = fx.root.join("code");
    fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    fs::write(d.join("README.md"), "# code\n").unwrap();
    for (f, t) in files {
        fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
        fs::write(d.join(f), t).unwrap();
    }
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "init"]);
    d
}

#[test]
fn a_code_repository_inside_the_workspace_is_excluded_locally_and_never_committed_into_it() {
    let fx = Fx::workspace_real(&["app"]);
    let code = nested_repo(&fx, &[]);
    let o = fx.must(&["repo", "add", "code", "code", "--json"]).json();
    assert_eq!(o["excluded"][0], "/code/", "{o}");
    let wsf = fs::read_to_string(fx.root.join("factory/workspace.toml")).unwrap();
    assert!(wsf.contains("path = \"code\""), "{wsf}");
    // The line is in the local exclude file once, and not in .gitignore.
    let exclude = fs::read_to_string(fx.root.join(".git/info/exclude")).unwrap();
    assert_eq!(exclude.matches("/code/").count(), 1, "{exclude}");
    assert!(!fs::read_to_string(fx.root.join(".gitignore"))
        .unwrap()
        .contains("code"));
    // Running init again and doctor do not add it twice.
    fx.must(&["init"]);
    assert!(fx
        .bf(&["doctor"])
        .stdout
        .contains("nested repositories: ok"));
    assert_eq!(
        fs::read_to_string(fx.root.join(".git/info/exclude"))
            .unwrap()
            .matches("/code/")
            .count(),
        1
    );
    // Nothing of it reaches the workspace's repository.
    fx.commit_all("with the nested repository beside");
    let tracked = git(&fx.root, &["ls-files"]);
    assert!(!tracked.lines().any(|l| l.starts_with("code")), "{tracked}");
    assert_eq!(git(&fx.root, &["status", "--porcelain"]), "");
    assert!(code.join(".git").exists());
    // A fresh clone has no exclude file: doctor puts the line back and says so.
    fs::remove_file(fx.root.join(".git/info/exclude")).unwrap();
    let d = fx.bf(&["doctor"]);
    assert!(
        d.stdout
            .contains("was missing from .git/info/exclude and has been put back"),
        "{}",
        d.stdout
    );
    assert!(fs::read_to_string(fx.root.join(".git/info/exclude"))
        .unwrap()
        .contains("/code/"));
    fs::remove_file(fx.root.join(".git/info/exclude")).unwrap();
    fx.must(&["init"]);
    assert!(fs::read_to_string(fx.root.join(".git/info/exclude"))
        .unwrap()
        .contains("/code/"));
}

#[test]
fn a_nested_repository_must_be_its_own_git_repository_outside_the_factorys_folders() {
    let fx = Fx::workspace(&["app"]);
    for inside in ["factory/x", ".bf/x", ".claude/x"] {
        let d = fx.root.join(inside);
        fs::create_dir_all(&d).unwrap();
        git(&d, &["init", "-q", "-b", "main"]);
        let o = fx.refused(&["repo", "add", "x", inside]);
        assert!(
            o.stderr.contains("where the factory keeps its own files"),
            "{}",
            o.stderr
        );
    }
    // A folder that is not the top of a repository.
    let plain = fx.root.join("plain");
    fs::create_dir_all(&plain).unwrap();
    let o = fx.refused(&["repo", "add", "plain", "plain"]);
    assert!(
        o.stderr.contains("not the top of a git repository"),
        "{}",
        o.stderr
    );
}

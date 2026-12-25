//! Which folders a verification reads: the worktree a command stands in, the folder a caller names, and a
//! code repository that has a `factory/` folder of its own.

use crate::common;
use bf::flowcmd::gate;
use bf::context::caller::Caller;
use bf::refusal::Fail;
use bf::statecache::Cx;
use bf::store::Project;
use bf::verify::record::{record, Handed, Recorded};
use bf::verify::start::{start, Started};
use bf::verify::summary;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n";
const RESULTS: &str = "- N-1 | pass | It loads.\n  steps: Opened it.\n";

fn who(session: &str) -> Caller {
    Caller {
        session: session.into(),
        agent: String::new(),
        agent_type: String::new(),
    }
}

fn with_design(fx: Fx) -> Fx {
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), DESIGN).unwrap();
    fx
}

/// The project as a command that stands in `dir` sees it.
fn seen_from(fx: &Fx, dir: &Path) -> Project {
    let mut p = Project::discover(dir).unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    p
}

fn started(p: &Project, dirs: &[String]) -> Started {
    start(&mut Cx::new(p), &who("asker"), dirs).unwrap()
}

fn recorded(p: &Project, token: &str, dirs: &[String]) -> Result<Recorded, Fail> {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, RESULTS).unwrap();
    record(
        &mut Cx::new(p),
        &who("verifier"),
        &Handed {
            token,
            file: &file,
            dirs,
        },
    )
}

fn approve_design(fx: &Fx, p: &Project) {
    gate::open(&mut Cx::new(p), "plan", "design", None).unwrap();
    bf::run::page_set(p, "gate-plan", "https://example.com/pages/plan").unwrap();
    assert_eq!(fx.human("Yes, I approve the plan.").code, 0);
    let word = bf::flowcmd::word::WordIn {
        quote: "I approve the plan".into(),
        gate: Some(("plan".into(), vec![])),
        ..Default::default()
    };
    bf::flowcmd::word::record(&mut Cx::new(p), &word).unwrap();
}

/// A worktree of `repo` on a branch of its own with one commit that the main checkout does not have.
fn branch_worktree(fx: &Fx, repo: &Path) -> PathBuf {
    let tree = fx.root.parent().unwrap().join("side");
    git(
        repo,
        &["worktree", "add", "-q", "-b", "side", tree.to_str().unwrap()],
    );
    fs::write(tree.join("work.txt"), "the work\n").unwrap();
    git(&tree, &["add", "work.txt"]);
    git(&tree, &["commit", "-q", "-m", "the work"]);
    tree
}

fn is_current(p: &Project) -> bool {
    summary::current(&mut Cx::new(p)).unwrap().unwrap().current
}

#[test]
fn work_on_a_branch_in_a_worktree_is_verified_and_its_final_gate_opens_there() {
    let fx = with_design(Fx::light_intent());
    let main = fx.project();
    approve_design(&fx, &main);
    let tree = branch_worktree(&fx, &fx.root);
    let head = git(&tree, &["rev-parse", "HEAD"]);
    let there = seen_from(&fx, &tree);
    let s = started(&there, &[]);
    assert!(s.brief.contains(&head), "{}", s.brief);
    assert!(!s.dirty);
    let done = recorded(&there, &s.token, &[]).unwrap();
    assert!(done.passing && done.current, "{done:?}");
    assert!(is_current(&there));
    assert!(!is_current(&main), "the main checkout does not hold the work");
    let refused = gate::open(&mut Cx::new(&main), "done", "final", None);
    assert!(matches!(refused, Err(Fail::Refused(_))), "{refused:?}");
    gate::open(&mut Cx::new(&there), "done", "final", None).unwrap();
}

#[test]
fn a_folder_named_with_dir_is_the_one_that_is_read() {
    let fx = with_design(Fx::light_intent());
    let main = fx.project();
    approve_design(&fx, &main);
    let tree = branch_worktree(&fx, &fx.root);
    let head = git(&tree, &["rev-parse", "HEAD"]);
    let bare = vec![tree.display().to_string()];
    let named = vec![format!("{}={}", main.repos[0].name, tree.display())];
    let s = started(&main, &named);
    assert!(s.brief.contains(&head), "{}", s.brief);
    assert!(recorded(&main, &s.token, &bare).unwrap().passing);
    gate::open_at(&mut Cx::new(&main), "done", "final", None, &named).unwrap();
    let two = [bare[0].clone(), bare[0].clone()];
    let r = start(&mut Cx::new(&main), &who("asker"), &two);
    assert!(matches!(r, Err(Fail::Refused(_))), "one repository has one folder");
}

#[test]
fn a_worktree_of_a_workspaces_repository_is_read_and_the_other_repositories_stay_where_they_are() {
    let fx = with_design(Fx::workspace(&["app", "api"]).light());
    let main = fx.project();
    let tree = branch_worktree(&fx, &fx.repo_dir("app"));
    let head = git(&tree, &["rev-parse", "HEAD"]);
    let api = git(&fx.repo_dir("api"), &["rev-parse", "HEAD"]);
    let old = git(&fx.repo_dir("app"), &["rev-parse", "HEAD"]);
    let s = started(&main, &[]);
    assert!(s.brief.contains(&old) && s.brief.contains(&api), "{}", s.brief);
    // The command stands in the worktree, as a session does that works below the workspace's folder.
    let mut there = main.clone();
    there.top = tree.clone();
    let s = started(&there, &[]);
    assert!(s.brief.contains(&head) && s.brief.contains(&api), "{}", s.brief);
    assert!(!s.brief.contains(&old), "{}", s.brief);
    let s = started(&main, &[format!("app={}", tree.display())]);
    assert!(s.brief.contains(&head) && s.brief.contains(&api), "{}", s.brief);
    let r = start(
        &mut Cx::new(&main),
        &who("asker"),
        &[tree.display().to_string()],
    );
    assert!(matches!(r, Err(Fail::Refused(_))), "a bare folder names no repository");
}

#[test]
fn a_repository_of_a_workspace_with_its_own_factory_folder_is_verified_whole() {
    let fx = with_design(Fx::workspace(&["app"]).light());
    // A command of the one flow writes the first line of the log, as in a real run.
    assert_eq!(fx.human("a first word").code, 0);
    let app = fx.repo_dir("app");
    fs::create_dir_all(app.join("factory")).unwrap();
    fs::write(app.join("factory/belt.txt"), "one\n").unwrap();
    git(&app, &["add", "-A"]);
    git(&app, &["commit", "-q", "-m", "a folder of its own"]);
    let p = fx.project();
    let s = started(&p, &[]);
    fx.must(&[
        "verify",
        "run",
        "--token",
        &s.token,
        "belt",
        "--",
        "test",
        "-f",
        "factory/belt.txt",
    ]);
    let id = bf::evidence::load_receipts(&p).unwrap()[0].id().to_string();
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(
        &file,
        format!("- N-1 | pass | It loads.\n  receipts: {id}\n"),
    )
    .unwrap();
    let dirs = vec![format!("app={}", app.display())];
    let done = record(
        &mut Cx::new(&p),
        &who("verifier"),
        &Handed {
            token: &s.token,
            file: &file,
            dirs: &dirs,
        },
    )
    .unwrap();
    assert!(done.passing, "the receipt is for the same content: {done:?}");
    assert!(is_current(&p));
    // An edit below that folder is an edit of the code: not clean, not current, and so is its commit.
    fs::write(app.join("factory/belt.txt"), "two\n").unwrap();
    assert!(!is_current(&p));
    assert!(
        !bf::flowcmd::gather::content_now(&p, &[]).unwrap().clean,
        "the folder holds an edit that is not committed"
    );
    git(&app, &["commit", "-qam", "another belt"]);
    assert!(!is_current(&p));
}

#[test]
fn a_relative_folder_is_read_from_where_the_command_runs() {
    let fx = with_design(Fx::light_intent());
    let p = fx.project();
    let s = started(&p, &[]);
    let copy = fx.root.parent().unwrap().join("copy");
    git(
        &fx.root,
        &["worktree", "add", "-q", "--detach", copy.to_str().unwrap()],
    );
    // A run takes no folder: the engine makes the checkout.
    let o = fx.refused(&[
        "verify", "run", "--token", &s.token, "here", "--dir", "../copy", "--", "true",
    ]);
    assert!(o.stderr.contains("Leave `--dir` out"), "{}", o.stderr);
    let sd = fx.state_dir();
    bf::context::caller::write_pass_in(
        &fx.project().read_key().unwrap(),
        &sd,
        &format!("verify record {}", s.token),
        &who("verifier"),
    )
    .unwrap();
    let file = fx.root.parent().unwrap().join("results.md");
    fs::write(&file, RESULTS).unwrap();
    let o = fx.must(&[
        "verify",
        "record",
        "--token",
        &s.token,
        "--file",
        file.to_str().unwrap(),
        "--dir",
        "../copy",
    ]);
    assert!(o.stdout.contains("V-1"), "{}", o.all());
}

#[test]
fn starts_at_the_same_time_get_numbers_of_their_own_and_one_token_is_left() {
    let fx = with_design(Fx::light_intent());
    let p = fx.project();
    // Each start stands in a worktree of its own, as sessions side by side do.
    let seen: Vec<Project> = (0..4)
        .map(|n| {
            let tree = fx.root.parent().unwrap().join(format!("tree-{n}"));
            git(
                &fx.root,
                &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()],
            );
            seen_from(&fx, &tree)
        })
        .collect();
    let mut got: Vec<(u64, String)> = std::thread::scope(|sc| {
        let runs: Vec<_> = seen
            .iter()
            .map(|p| sc.spawn(|| started(p, &[])))
            .collect();
        runs.into_iter()
            .map(|r| r.join().unwrap())
            .map(|s| (s.n, s.token))
            .collect()
    });
    got.sort();
    assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), [1, 2, 3, 4]);
    let held: Vec<bool> = got
        .iter()
        .map(|(n, token)| bf::verify::tokens::n_of(&p, token) == Some(*n))
        .collect();
    assert_eq!(held, [false, false, false, true], "only the newest token counts");
}

fn clean_and_current(p: &Project) -> (bool, bool) {
    let clean = bf::flowcmd::gather::content_now(p, &[]).unwrap().clean;
    (clean, is_current(p))
}

#[test]
fn an_edit_that_git_does_not_look_at_is_no_clean_checkout_and_not_the_verified_content() {
    let fx = with_design(Fx::light_intent());
    let p = fx.project();
    let sub = fx.root.parent().unwrap().join("part");
    fs::create_dir_all(&sub).unwrap();
    git(&sub, &["init", "-q", "-b", "main"]);
    fs::write(sub.join("part.txt"), "one\n").unwrap();
    git(&sub, &["add", "-A"]);
    git(&sub, &["commit", "-q", "-m", "part"]);
    git(
        &fx.root,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            sub.to_str().unwrap(),
            "part",
        ],
    );
    fs::write(fx.root.join("a.txt"), "a\n").unwrap();
    fs::write(fx.root.join("b.txt"), "b\n").unwrap();
    git(&fx.root, &["add", "a.txt", "b.txt"]);
    git(&fx.root, &["commit", "-q", "-m", "files and a part"]);
    let s = started(&p, &[]);
    assert!(recorded(&p, &s.token, &[]).unwrap().passing);
    assert_eq!(clean_and_current(&p), (true, true));

    // Inside the submodule: an edit, then a file nobody added.
    let inner = fx.root.join("part");
    fs::write(inner.join("part.txt"), "two\n").unwrap();
    assert_eq!(clean_and_current(&p), (false, false));
    fs::write(inner.join("part.txt"), "one\n").unwrap();
    assert_eq!(clean_and_current(&p), (true, true));
    fs::write(inner.join("new.txt"), "new\n").unwrap();
    assert_eq!(clean_and_current(&p), (false, false));
    fs::remove_file(inner.join("new.txt")).unwrap();

    // Files marked so that git does not look at them: the mark alone is no edit.
    for (mark, file) in [("--assume-unchanged", "a.txt"), ("--skip-worktree", "b.txt")] {
        git(&fx.root, &["update-index", mark, file]);
        assert_eq!(clean_and_current(&p), (true, true), "{mark}");
        let was = fs::read_to_string(fx.root.join(file)).unwrap();
        fs::write(fx.root.join(file), "edited\n").unwrap();
        assert_eq!(clean_and_current(&p), (false, false), "{mark}");
        let s = started(&p, &[]);
        assert!(s.dirty, "{mark}");
        let r = recorded(&p, &s.token, &[]);
        assert!(matches!(r, Err(Fail::Refused(_))), "{mark}: {r:?}");
        fs::write(fx.root.join(file), was).unwrap();
        assert_eq!(clean_and_current(&p), (true, true), "{mark}");
    }
    // A file that a sparse checkout leaves out is no edit.
    fs::remove_file(fx.root.join("b.txt")).unwrap();
    assert_eq!(clean_and_current(&p), (true, true));
}

#[test]
fn a_folder_of_another_repository_is_refused_under_the_name_of_this_one() {
    let fx = with_design(Fx::workspace(&["app", "api"]).light());
    let p = fx.project();
    let wrong = vec![format!("app={}", fx.repo_dir("api").display())];
    let r = start(&mut Cx::new(&p), &who("asker"), &wrong);
    match r {
        Err(Fail::Refused(r)) => assert!(r.because.contains("no commit"), "{r:?}"),
        other => panic!("{other:?}"),
    }
    // A clone of the repository is a checkout of it.
    let clone = fx.root.parent().unwrap().join("clone");
    git(
        &fx.root,
        &[
            "clone",
            "-q",
            fx.repo_dir("app").to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    started(&p, &[format!("app={}", clone.display())]);
}

#[test]
fn two_records_with_one_token_at_the_same_time_are_one_record() {
    let fx = with_design(Fx::light_intent());
    let p = fx.project();
    let s = started(&p, &[]);
    // Each record reads a checkout of its own.
    let trees: Vec<Vec<String>> = (0..3)
        .map(|n| {
            let tree = fx.root.parent().unwrap().join(format!("check-{n}"));
            git(
                &fx.root,
                &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()],
            );
            vec![tree.display().to_string()]
        })
        .collect();
    let went: usize = std::thread::scope(|sc| {
        let runs: Vec<_> = trees
            .iter()
            .map(|t| sc.spawn(|| recorded(&p, &s.token, t).is_ok()))
            .collect();
        runs.into_iter().map(|r| usize::from(r.join().unwrap())).sum()
    });
    let written = bf::events::load_log(&p)
        .unwrap()
        .events
        .iter()
        .filter(|e| e["kind"] == "verify.recorded")
        .count();
    assert_eq!((went, written), (1, 1));
    assert_eq!(bf::verify::tokens::n_of(&p, &s.token), None);
}

/// A repository with one commit that holds `files`.
fn repo_with(dir: &Path, files: &[(&str, &str)]) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    for (name, text) in files {
        let f = dir.join(name);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, text).unwrap();
    }
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "files"]);
}

fn verified_now(p: &Project) {
    let s = started(p, &[]);
    assert!(recorded(p, &s.token, &[]).unwrap().passing);
    assert_eq!(clean_and_current(p), (true, true));
}

#[test]
fn in_a_sparse_checkout_an_edit_outside_its_folders_is_an_edit() {
    let fx = with_design(Fx::light_intent());
    let p = fx.project();
    for (dir, file) in [("in", "in/a.txt"), ("out", "out/b.txt")] {
        fs::create_dir_all(fx.root.join(dir)).unwrap();
        fs::write(fx.root.join(file), "one\n").unwrap();
    }
    git(&fx.root, &["add", "in", "out"]);
    git(&fx.root, &["commit", "-q", "-m", "two folders"]);
    git(&fx.root, &["sparse-checkout", "set", "in", "factory"]);
    assert!(!fx.root.join("out/b.txt").exists());
    verified_now(&p);
    // The file comes back by hand: the same text is no edit, another text is.
    fs::create_dir_all(fx.root.join("out")).unwrap();
    fs::write(fx.root.join("out/b.txt"), "one\n").unwrap();
    assert_eq!(clean_and_current(&p), (true, true));
    fs::write(fx.root.join("out/b.txt"), "two\n").unwrap();
    assert_eq!(clean_and_current(&p), (false, false));
    fs::remove_file(fx.root.join("out/b.txt")).unwrap();
    fs::write(fx.root.join("out/new.txt"), "new\n").unwrap();
    assert_eq!(clean_and_current(&p), (false, false));
    fs::remove_dir_all(fx.root.join("out")).unwrap();
    assert_eq!(clean_and_current(&p), (true, true));
    fs::remove_file(fx.root.join("in/a.txt")).unwrap();
    assert_eq!(clean_and_current(&p), (false, false));
}

#[test]
fn a_marked_submodule_and_one_without_git_are_looked_at_and_marked_junk_is_not() {
    let fx = with_design(Fx::light_intent());
    let p = fx.project();
    let part = fx.root.parent().unwrap().join("part");
    repo_with(&part, &[("part.txt", "one\n")]);
    let part = part.to_str().unwrap();
    let allow = "protocol.file.allow=always";
    git(&fx.root, &["-c", allow, "submodule", "add", "-q", part, "part"]);
    fs::write(fx.root.join(".DS_Store"), "junk\n").unwrap();
    fs::write(fx.root.join("gone.txt"), "here\n").unwrap();
    git(&fx.root, &["add", "-f", ".DS_Store", "gone.txt"]);
    git(&fx.root, &["commit", "-q", "-m", "a part and junk"]);
    git(&fx.root, &["update-index", "--assume-unchanged", ".DS_Store"]);
    fs::write(fx.root.join(".DS_Store"), "other junk\n").unwrap();
    verified_now(&p);

    // Another commit of a submodule that git was told to pass over.
    let inner = fx.root.join("part");
    git(&fx.root, &["update-index", "--assume-unchanged", "part"]);
    let was = git(&inner, &["rev-parse", "HEAD"]);
    git(&inner, &["commit", "-q", "--allow-empty", "-m", "another"]);
    assert_eq!(clean_and_current(&p), (false, false));
    git(&inner, &["reset", "-q", "--hard", &was]);
    assert_eq!(clean_and_current(&p), (true, true));

    // A marked file that is gone.
    git(&fx.root, &["update-index", "--assume-unchanged", "gone.txt"]);
    fs::remove_file(fx.root.join("gone.txt")).unwrap();
    assert_eq!(clean_and_current(&p), (false, false));
    fs::write(fx.root.join("gone.txt"), "here\n").unwrap();
    assert_eq!(clean_and_current(&p), (true, true));

    // The folder of a submodule never checked out is empty; files in it belong to no commit.
    git(&fx.root, &["submodule", "deinit", "-q", "-f", "part"]);
    assert_eq!(clean_and_current(&p), (true, true));
    fs::write(inner.join("part.txt"), "one\n").unwrap();
    assert!(!clean_and_current(&p).0);
}

#[test]
fn a_factory_folder_that_is_a_submodule_is_left_out_like_any_other() {
    let fx = with_design(Fx::light_intent());
    let p = fx.project();
    // The commit names `factory` as a submodule; on disk it is the engine's folder without a git of its own.
    git(&fx.root, &["rm", "-r", "-q", "--cached", "factory"]);
    let head = git(&fx.root, &["rev-parse", "HEAD"]);
    let entry = format!("160000,{head},factory");
    git(&fx.root, &["update-index", "--add", "--cacheinfo", &entry]);
    git(&fx.root, &["commit", "-q", "-m", "the factory lives in a repository of its own"]);
    verified_now(&p);
}

#[test]
fn a_shallow_clone_that_is_ahead_is_a_checkout_of_the_repository_it_came_from() {
    let fx = with_design(Fx::workspace(&["app", "api"]).light());
    let p = fx.project();
    let base = fx.root.parent().unwrap().to_path_buf();
    // A clone goes ahead by two commits, and a shallow one of it holds the last alone.
    let ahead = base.join("ahead");
    let app = fx.repo_dir("app");
    git(&base, &["clone", "-q", app.to_str().unwrap(), "ahead"]);
    for n in ["one", "two"] {
        git(&ahead, &["commit", "-q", "--allow-empty", "-m", n]);
    }
    let bare = base.join("hub");
    git(&base, &["clone", "-q", "--bare", ahead.to_str().unwrap(), "hub"]);
    let hub = format!("file://{}", bare.display());
    git(&base, &["clone", "-q", "--depth", "1", &hub, "shallow"]);
    let named = vec![format!("app={}", base.join("shallow").display())];
    let r = start(&mut Cx::new(&p), &who("asker"), &named);
    assert!(matches!(r, Err(Fail::Refused(_))), "nothing ties the two yet");
    git(&app, &["remote", "add", "origin", &hub]);
    // The checks run in a checkout that is made from the project's own repository.
    match start(&mut Cx::new(&p), &who("asker"), &named) {
        Err(Fail::Refused(r)) => assert!(r.because.contains("does not hold the commit"), "{r:?}"),
        other => panic!("{other:?}"),
    }
    git(&app, &["fetch", "-q", "origin"]);
    started(&p, &named);
    let r = start(
        &mut Cx::new(&p),
        &who("asker"),
        &[format!("api={}", base.join("shallow").display())],
    );
    assert!(matches!(r, Err(Fail::Refused(_))), "it is no checkout of the other one");
}

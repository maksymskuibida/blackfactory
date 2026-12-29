//! An ordinary `bf sync` sends no commit with a product file to the main branch of the code. The "no" sends nothing at all, loses nothing, and prints the
//! push that sends the commits on purpose and the command that keeps them back.

use crate::common;
use crate::sync_no_branch::{net, put, rev, Clone, Net};
use crate::sync_remote::{printed, run_printed};
use common::*;
use std::fs;

/// The commands of a "no": the push on purpose, and the one that keeps the commits back.
struct Ways {
    push: String,
    keep: String,
}

/// Every ref of the remote.
fn refs(n: &Net) -> String {
    git(&n.bare(), &["for-each-ref", "--format=%(refname) %(objectname)"])
}

/// The sync is refused over product files. Nothing went, and no file here is another one.
fn refused(c: &Clone, args: &[&str], what: &str) -> (Out, Ways) {
    let (was, files) = (refs(c.net), c.files());
    let o = c.run(args, "");
    assert_eq!(o.code, 2, "{what}: {}", o.all());
    assert_four_parts(&o.all());
    assert!(o.stderr.contains("Nothing was pushed"), "{what}: {}", o.all());
    assert!(o.stderr.contains("files that are not the factory's"), "{what}: {}", o.all());
    assert!(!o.stderr.contains("Beside this") && !o.all().contains("force"), "{what}: {}", o.all());
    assert_eq!(refs(c.net), was, "{what}: something went");
    let now: std::collections::BTreeMap<_, _> = c.files().into_iter().collect();
    for (file, text) in files {
        // A log grows by what came and by the sync's own line, and a join gives lines new numbers.
        let is_kept = match file.ends_with(".jsonl") {
            true => now.get(&file).is_some_and(|n| n.lines().count() >= text.lines().count()),
            false => now.get(&file) == Some(&text),
        };
        assert!(is_kept, "{what}: {file} changed");
    }
    let push = printed(&o.stderr, "git -C").into_iter().find(|p| p.contains(" push "));
    let keep = printed(&o.stderr, "test ").into_iter().next();
    let ways = Ways { push: push.unwrap_or_default(), keep: keep.unwrap_or_default() };
    (o, ways)
}

fn runs(c: &Clone, command: &str) {
    c.the_guard_lets_it(command);
    run_printed(&c.root, command);
}

fn goes(c: &Clone, args: &[&str], what: &str) -> Out {
    let o = c.run(args, "");
    assert_eq!(o.code, 0, "{what}: {}", o.all());
    o
}

fn at_remote(n: &Net, file: &str) -> Option<String> {
    let all = git(&n.bare(), &["ls-tree", "-r", "--name-only", "main"]);
    let is_there = all.lines().any(|l| l == file);
    is_there.then(|| git(&n.bare(), &["show", &format!("main:{file}")]))
}

/// A record beside a product file, in one commit or in two.
fn mixed(c: &Clone, in_one: bool) {
    let mine = c.net.record("mine.md");
    put(&c.root, &mine, "# Mine\n");
    c.git(&["add", &mine]);
    if !in_one {
        c.git(&["commit", "-q", "-m", "My record"]);
    }
    c.commit("private.txt", "mine\n", "Private work");
}

#[test]
fn a_product_commit_is_refused_and_goes_on_purpose() {
    for (key, in_one) in [(false, false), (true, true)] {
        let what = format!("key {key}, in one {in_one}");
        let n = net();
        let c = n.clone("c", key, &[]);
        mixed(&c, in_one);
        let check = goes(&c, &["sync", "--check"], &what);
        assert!(check.stdout.contains("A sync sends nothing while these commits are here"), "{what}: {}", check.all());
        let (no, ways) = refused(&c, &["sync"], &what);
        assert!(no.stderr.contains("Private work") && no.stderr.contains("private.txt"), "{what}: {}", no.all());
        assert!(!no.stderr.contains("My record"), "{what}: {}", no.all());
        assert!(!no.all().contains("These commits are pushed too"), "{what}: {}", no.all());
        let head = rev(&c.root, "HEAD");
        runs(&c, &ways.push);
        assert_eq!(n.tip(), head, "{what}");
        goes(&c, &["sync"], &what);
        assert_eq!(at_remote(&n, "private.txt").as_deref(), Some("mine"), "{what}");
        assert_eq!(at_remote(&n, &n.record("mine.md")).as_deref(), Some("# Mine"), "{what}");
    }
}

#[test]
fn a_product_commit_that_is_kept_back_lets_the_records_go() {
    for (key, in_one) in [(false, true), (true, false), (true, true)] {
        let what = format!("key {key}, in one {in_one}");
        let n = net();
        let c = n.clone("c", key, &[]);
        mixed(&c, in_one);
        let (_, ways) = refused(&c, &["sync"], &what);
        let (head, files) = (rev(&c.root, "HEAD"), c.files());
        runs(&c, &ways.keep);
        assert_eq!(c.files(), files, "{what}: the command changed a file");
        assert!(c.git(&["branch", "--contains", &head]).contains("kept-"), "{what}");
        goes(&c, &["sync"], &what);
        assert_eq!(at_remote(&n, "private.txt"), None, "{what}");
        assert!(!git(&n.bare(), &["log", "--format=%s", "main"]).contains("Private work"), "{what}");
        assert_eq!(at_remote(&n, &n.record("mine.md")).as_deref(), Some("# Mine"), "{what}");
        assert_eq!(fs::read_to_string(c.root.join("private.txt")).unwrap(), "mine\n", "{what}");
    }
}

/// The factory's own files go as before, also in commits made by hand, and so does the ignore file that `bf init` writes.
#[test]
fn commits_without_a_product_file_go() {
    let n = net();
    let c = n.clone("c", true, &[]);
    c.commit(&n.record("mine.md"), "# Mine\n", "My record");
    let ignore = fs::read_to_string(c.root.join(".gitignore")).unwrap_or_default();
    c.commit(".gitignore", &format!("{ignore}target/\n"), "What git ignores");
    put(&c.root, &n.record("late.md"), "# Late\n");
    let said = goes(&c, &["sync"], "records").stdout;
    assert!(said.contains("My record") && said.contains("What git ignores"), "{said}");
    assert_eq!(n.tip(), rev(&c.root, "HEAD"));
    assert!(at_remote(&n, &n.record("late.md")).is_some());
    // One in a folder is a product file like any other.
    c.commit("src/.gitignore", "out/\n", "Another one");
    refused(&c, &["sync"], "src/.gitignore");
}

/// A push sends the history, so a file that a later commit took back is sent too.
#[test]
fn a_product_file_that_was_taken_back_is_still_in_a_commit() {
    let n = net();
    let c = n.clone("c", false, &[]);
    c.commit("private.txt", "mine\n", "Private work");
    c.git(&["rm", "-q", "private.txt"]);
    c.git(&["commit", "-q", "-m", "Not here"]);
    let (no, ways) = refused(&c, &["sync"], "taken back");
    assert!(no.stderr.contains("Private work") && no.stderr.contains("Not here"), "{}", no.all());
    put(&c.root, &n.record("mine.md"), "# Mine\n");
    runs(&c, &ways.keep);
    goes(&c, &["sync"], "taken back");
    assert!(!git(&n.bare(), &["log", "--format=%s", "main"]).contains("Private work"));
}

/// What the remote had comes in before the "no", which says so, and the push stands on top of it. When the remote moves once
/// more, git rejects that push whole, and the next "no" prints one that goes.
#[test]
fn a_remote_that_moved_comes_in_before_the_no() {
    let n = net();
    let c = n.clone("c", true, &[]);
    c.commit("private.txt", "mine\n", "Private work");
    // Both sides wrote the log, so the lines here get new numbers, and only this sync can say it.
    let line = ["cleanup", "add", "copy", "/tmp/x", "--why", "x", "--space", "default", "--intent", "first"];
    n.fx.must(&line);
    goes(&c, &line, "a line here");
    n.first_writes("three.md");
    let (no, first) = refused(&c, &["sync"], "moved");
    assert!(c.root.join(n.record("three.md")).is_file());
    for part in ["1. Take note first of what this sync did here", "after the lines of the other machine"] {
        assert!(no.stderr.contains(part), "{part}: {}", no.all());
    }
    c.git(&["merge-base", "--is-ancestor", &n.tip(), "HEAD"]);

    n.first_writes("four.md");
    let was = refs(&n);
    let done = std::process::Command::new("sh").args(["-c", &first.push]).output().unwrap();
    assert!(!done.status.success(), "{}", first.push);
    assert_eq!(refs(&n), was);
    let (_, again) = refused(&c, &["sync"], "moved again");
    runs(&c, &again.push);
    goes(&c, &["sync"], "moved again");
    assert_eq!(n.tip(), rev(&c.root, "HEAD"));
    for name in ["three.md", "four.md"] {
        assert!(at_remote(&n, &n.record(name)).is_some(), "{name}");
    }
}

/// The branch tracks one that the remote does not hold yet.
#[test]
fn a_fresh_upstream_gets_a_history_of_the_factory_alone() {
    let n = net();
    let c = n.clone("c", true, &[]);
    git(&n.bare(), &["update-ref", "-d", "refs/heads/main"]);
    // The remote holds nothing of the factory any more, so the human is asked first.
    c.yes_to_the_first_push();
    let (no, ways) = refused(&c, &["sync"], "fresh");
    assert!(no.stderr.contains("sends the whole history") && no.stderr.contains("before the factory"), "{}", no.all());
    assert!(ways.keep.is_empty(), "there is nothing to go back to: {}", no.all());
    runs(&c, &ways.push);
    goes(&c, &["sync"], "fresh");
    assert_eq!(n.tip(), rev(&c.root, "HEAD"));

    // The same without the product, in a repository of the factory alone.
    git(&n.bare(), &["update-ref", "-d", "refs/heads/main"]);
    let root = &n.fx.root;
    git(root, &["update-ref", "-d", "HEAD"]);
    git(root, &["rm", "-q", "-r", "--cached", "."]);
    git(root, &["add", "factory", ".gitignore"]);
    git(root, &["commit", "-q", "-m", "The factory alone"]);
    n.fx.must(&["sync"]);
    assert_eq!(at_remote(&n, "app.txt"), None);
    assert!(at_remote(&n, &n.record("one.md")).is_some());
}

/// The remote that the state branch tracks is the one that counts and the one that a printed push names.
#[test]
fn with_two_remotes_only_the_one_of_the_state_branch_counts() {
    let n = net();
    let c = n.clone("c", false, &["--origin", "upstream"]);
    git(n.tmp.path(), &["clone", "-q", "--bare", "bare.git", "fork.git"]);
    let fork = n.tmp.path().join("fork.git");
    c.git(&["remote", "add", "origin", fork.to_str().unwrap()]);
    c.commit("private.txt", "mine\n", "Private work");
    // That the fork has it does not make it one that the other may get.
    c.git(&["push", "-q", "origin", "main"]);
    let at_fork = rev(&fork, "main");
    let (_, ways) = refused(&c, &["sync"], "two remotes");
    assert!(ways.push.contains(" push --no-follow-tags upstream "), "{}", ways.push);
    runs(&c, &ways.push);
    goes(&c, &["sync"], "two remotes");
    assert_eq!((n.tip(), rev(&fork, "main")), (rev(&c.root, "HEAD"), at_fork));
}

/// A waiting branch is no main branch, so it takes the commits. The machine with the key does not bring them to main: it names
/// the branch, and its own records go. What the text says to do there sends the records.
#[test]
fn a_waiting_branch_with_a_product_file_does_not_reach_main() {
    let n = net();
    let c = n.clone("c", false, &[]);
    mixed(&c, true);
    let check = goes(&c, &["sync", "--check", "--waiting"], "waiting").stdout;
    assert!(!check.contains("A sync sends nothing"), "{check}");
    let said = goes(&c, &["sync", "--waiting"], "waiting").stdout;
    assert!(said.contains("These commits are pushed too") && said.contains("Private work"), "{said}");
    assert!(refs(&n).contains("bf-waiting/"));
    put(&n.fx.root, &n.record("three.md"), "# Three\n");
    let said = n.fx.must(&["sync"]).stdout;
    assert!(said.contains("Left the waiting branch bf-waiting/main/") && said.contains("Private work"), "{said}");
    assert_eq!(at_remote(&n, "private.txt"), None);
    assert!(at_remote(&n, &n.record("three.md")).is_some());

    let (_, ways) = refused(&c, &["sync"], "on its machine");
    runs(&c, &ways.keep);
    goes(&c, &["sync", "--waiting"], "the rest");
    let said = n.fx.must(&["sync"]).stdout;
    assert!(said.contains("Took in the waiting branch"), "{said}");
    assert_eq!(at_remote(&n, "private.txt"), None);
    assert!(at_remote(&n, &n.record("mine.md")).is_some());
}

/// The first machine carries its state on this branch, from the remote's main on.
fn carries_on(n: &Net, branch: &str) {
    let root = &n.fx.root;
    git(root, &["switch", "-q", "-c", branch]);
    let config = fs::read_to_string(root.join("factory/config.toml")).unwrap();
    let on_main = "state_branch = \"main\"";
    assert!(config.contains(on_main), "{config}");
    put(root, "factory/config.toml", &config.replace(on_main, &format!("state_branch = \"{branch}\"")));
    git(root, &["push", "-q", "-u", "origin", branch]);
}

/// The configuration names this main branch, or none.
fn main_is(n: &Net, name: Option<&str>) {
    let file = n.fx.root.join("factory/config.toml");
    let config = fs::read_to_string(&file).unwrap();
    let mut lines: Vec<String> =
        config.lines().filter(|l| !l.starts_with("main_branch")).map(str::to_string).collect();
    lines.splice(0..0, name.map(|name| format!("main_branch = \"{name}\"")));
    fs::write(file, lines.join("\n") + "\n").unwrap();
}

fn works_on_the_app(n: &Net) {
    put(&n.fx.root, "app.txt", "better\n");
    git(&n.fx.root, &["add", "app.txt"]);
    git(&n.fx.root, &["commit", "-q", "-m", "Better app"]);
}

/// The branch of the remote that gets the commits counts: it is the main one when the settings name it or when it is the
/// default of the remote, and the text says which. Without a default that can be read only the settings count.
#[test]
fn only_the_main_branch_of_the_code_is_refused() {
    let (setting, default) = (Some("settings name"), Some("is the default branch of origin"));
    let rows = [
        // The branch here, the one of the remote that it goes to, the name in the settings, the default, and why it is refused.
        ("main", "main", Some("main"), Some("main"), setting),
        ("main", "main", Some("main"), None, setting),
        ("main", "main", Some("trunk"), Some("main"), default),
        ("main", "main", Some("trunk"), None, None),
        ("main", "main", None, None, setting),
        ("state", "state", Some("main"), Some("main"), None),
        ("state", "state", Some("main"), None, None),
        ("state", "state", Some("main"), Some("state"), default),
        ("state", "state", None, Some("main"), None),
        ("main", "state", Some("main"), Some("main"), None),
        ("main", "trunk", Some("main"), Some("trunk"), default),
        ("state", "main", Some("main"), Some("main"), setting),
    ];
    for (here, there, named, first, why) in rows {
        let what = format!("{here} to {there}, named {named:?}, default {first:?}");
        let n = net();
        let root = &n.fx.root;
        if here != "main" {
            carries_on(&n, here);
        }
        if here != there {
            if there != "main" {
                git(root, &["push", "-q", "origin", &format!("{here}:{there}")]);
            }
            git(root, &["branch", "-q", &format!("--set-upstream-to=origin/{there}"), here]);
        }
        main_is(&n, named);
        match first {
            Some(first) => drop(git(&n.bare(), &["symbolic-ref", "HEAD", &format!("refs/heads/{first}")])),
            None => {
                let tip = rev(&n.bare(), "main");
                git(&n.bare(), &["update-ref", "--no-deref", "HEAD", &tip]);
            }
        }
        n.fx.must(&["sync"]);
        works_on_the_app(&n);
        // A look asks no remote. It says that nothing goes only where the settings tell.
        let check = n.fx.must(&["sync", "--check"]).stdout;
        assert_eq!(check.contains("A sync sends nothing"), named == Some(there), "{what}: {check}");
        let asks = check.contains("asks the remote for its default branch");
        assert_eq!(asks, named != Some(there), "{what}: {check}");
        let was = refs(&n);
        let o = n.fx.bf(&["sync"]);
        if let Some(why) = why {
            assert_eq!(o.code, 2, "{what}: {}", o.all());
            assert!(o.stderr.contains("Better app") && o.stderr.contains(why), "{what}: {}", o.all());
            assert_eq!(refs(&n), was, "{what}");
        } else {
            assert_eq!(o.code, 0, "{what}: {}", o.all());
            assert!(o.stdout.contains("These commits are pushed too") && o.stdout.contains("Better app"), "{what}: {}", o.all());
            assert_eq!(rev(&n.bare(), there), rev(root, "HEAD"), "{what}");
        }
    }
}

/// A repository with the factory's state alone, on a branch that is the default of the remote and not the main one of the
/// settings. It syncs without a word, and a file beside the factory goes and is listed.
#[test]
fn a_repository_of_the_state_alone_syncs_on_its_default_branch() {
    let n = net();
    let root = &n.fx.root;
    git(root, &["switch", "-q", "--orphan", "alone"]);
    git(root, &["checkout", "-q", "main", "--", "factory", ".gitignore"]);
    main_is(&n, Some("trunk"));
    let config = fs::read_to_string(root.join("factory/config.toml")).unwrap();
    put(root, "factory/config.toml", &config.replace("state_branch = \"main\"", "state_branch = \"alone\""));
    git(root, &["add", "factory", ".gitignore"]);
    git(root, &["commit", "-q", "-m", "The state"]);
    git(root, &["push", "-q", "-u", "origin", "alone"]);
    git(&n.bare(), &["symbolic-ref", "HEAD", "refs/heads/alone"]);
    put(root, &n.record("mine.md"), "# Mine\n");
    put(root, "README.md", "# What this is\n");
    git(root, &["add", "README.md"]);
    git(root, &["commit", "-q", "-m", "A readme"]);
    let check = n.fx.must(&["sync", "--check"]).stdout;
    assert!(!check.contains("not the factory's"), "{check}");
    let said = n.fx.must(&["sync"]).stdout;
    assert!(said.contains("A readme"), "{said}");
    assert_eq!(rev(&n.bare(), "alone"), rev(root, "HEAD"));
}

/// The copies that the installer keeps beside what it changed are no product files, and neither is anything below `factory/`.
#[test]
fn a_copy_of_the_installer_goes() {
    let n = net();
    let c = n.clone("c", false, &[]);
    c.commit(".claude/settings.json.bak", "{}\n", "The harness");
    let said = goes(&c, &["sync"], "copy").stdout;
    assert!(said.contains("The harness"), "{said}");
    c.commit("factory/README.md", "# Ours\n", "What this folder is");
    goes(&c, &["sync"], "below factory/");
    c.commit("notes.bak", "x\n", "Notes");
    refused(&c, &["sync"], "a copy elsewhere");
}

/// A person's setting to send tags along does not make the printed push send one.
#[test]
fn the_push_on_purpose_sends_no_tag() {
    let n = net();
    let c = n.clone("c", false, &[]);
    c.commit("private.txt", "mine\n", "Private work");
    c.git(&["config", "push.followTags", "true"]);
    c.git(&["tag", "-a", "v1", "-m", "not yet"]);
    let (_, ways) = refused(&c, &["sync"], "tags");
    runs(&c, &ways.push);
    assert!(!refs(&n).contains("refs/tags/"), "{}", refs(&n));
}

/// A workspace holds no code, so what lies beside its factory goes along, on its main branch too.
#[test]
fn a_workspace_sends_what_lies_beside_its_factory() {
    let fx = Fx::workspace(&["app"]);
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "-b", "main", "bare.git"]);
    let bare = tmp.path().join("bare.git");
    git(&fx.root, &["branch", "-M", "main"]);
    git(&fx.root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&fx.root, &["push", "-q", "-u", "origin", "main"]);
    fx.must(&["sync"]);
    put(&fx.root, "README.md", "# What this is\n");
    fx.commit_all("A readme");
    let said = fx.must(&["sync"]).stdout;
    assert!(said.contains("A readme"), "{said}");
    assert_eq!(git(&bare, &["show", "main:README.md"]).trim(), "# What this is");
}

/// A waiting branch that was taken in here stays on the remote until the commits went.
#[test]
fn a_no_deletes_no_waiting_branch() {
    let n = net();
    let (a, b) = (n.clone("a", true, &[]), n.clone("b", false, &[]));
    put(&b.root, &n.record("b.md"), "# B\n");
    goes(&b, &["sync", "--waiting"], "b");
    a.commit("private.txt", "mine\n", "Private work");
    let (_, ways) = refused(&a, &["sync"], "a");
    assert!(a.root.join(n.record("b.md")).is_file());
    assert!(refs(&n).contains("bf-waiting/"));
    runs(&a, &ways.push);
    goes(&a, &["sync"], "a");
    assert!(!refs(&n).contains("bf-waiting/"), "{}", refs(&n));
    assert!(at_remote(&n, &n.record("b.md")).is_some());
}

/// From another branch only the lines of the logs go, so a product commit there is in the way of nothing.
#[test]
fn the_lines_go_from_another_branch_with_a_product_commit() {
    let n = net();
    let c = n.clone("c", true, &[]);
    c.git(&["switch", "-q", "-c", "work"]);
    c.commit("private.txt", "mine\n", "Private work");
    goes(&c, &["sync"], "work");
    assert_eq!(at_remote(&n, "private.txt"), None);
}

/// The end of a turn says the "no" once for the same commits, to the human and to Claude, though each sync makes a commit and
/// gives the others new hashes. Another commit is said again.
#[test]
fn the_end_of_a_turn_says_the_no_once_for_the_same_commits() {
    let n = net();
    let c = n.clone("c", true, &[]);
    c.commit("private.txt", "mine\n", "Private work");
    let first = c.stop();
    assert_eq!(first["decision"], "block", "{first}");
    assert!(first["reason"].as_str().unwrap().contains(" push --no-follow-tags origin "), "{first}");
    assert!(first["systemMessage"].as_str().unwrap().contains("Private work"), "{first}");
    put(&c.root, &n.record("mine.md"), "# Mine\n");
    n.first_writes("three.md");
    let head = rev(&c.root, "HEAD");
    for _ in 0..2 {
        let next = c.stop();
        assert!(next["decision"].is_null() && !next.to_string().contains("Private work"), "{next}");
    }
    assert_ne!(rev(&c.root, "HEAD"), head, "the sync ran");
    // Another "no" in between, and a sync of the lines alone from another branch, change nothing about that.
    let away = n.tmp.path().join("away.git");
    fs::rename(n.bare(), &away).unwrap();
    assert_eq!(c.stop()["decision"], "block");
    fs::rename(&away, n.bare()).unwrap();
    let next = c.stop();
    assert!(next["decision"].is_null() && !next.to_string().contains("Private work"), "{next}");
    c.git(&["switch", "-q", "-c", "side"]);
    goes(&c, &["cleanup", "add", "copy", "/tmp/y", "--why", "y", "--space", "default", "--intent", "first"], "a line");
    c.stop();
    c.git(&["stash", "-q", "-u"]);
    c.git(&["switch", "-q", "main"]);
    let next = c.stop();
    assert!(!next.to_string().contains("Private work"), "{next}");
    let was_now = refs(&n);
    c.commit("private.txt", "more\n", "More private work");
    let again = c.stop();
    assert!(again["reason"].as_str().unwrap().contains("More private work"), "{again}");
    assert_eq!(refs(&n), was_now);
}

/// Many files are counted, not listed.
#[test]
fn only_the_first_of_many_files_are_named() {
    let n = net();
    let c = n.clone("c", false, &[]);
    for i in 0..25 {
        put(&c.root, &format!("app/{i:02}.txt"), "x\n");
    }
    c.git(&["add", "app"]);
    c.git(&["commit", "-q", "-m", "Many"]);
    let (no, _) = refused(&c, &["sync"], "many");
    assert!(no.stderr.contains("app/19.txt and 5 more"), "{}", no.all());
    assert!(!no.stderr.contains("app/20.txt"), "{}", no.all());
}

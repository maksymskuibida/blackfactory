//! What the engine prints about a state branch sends no commit with a product file, sends nothing to another remote than the
//! branch's own, and sends no empty commit. Each test runs the printed commands as they stand.

use crate::common;
use crate::parts::{in_parts, Part};
use crate::sync_no_branch::{net, put, rev, Clone};
use crate::sync_remote::{printed, run_printed};
use common::*;
use std::fs;
use std::path::Path;

const LINE: &[&str] =
    &["cleanup", "add", "copy", "/tmp/x", "--why", "x", "--space", "default", "--intent", "first"];

/// Every commit that the remote got since `was` holds files, and only the factory's.
fn only_the_factorys_went(bare: &Path, was: &str, what: &str) {
    for commit in git(bare, &["rev-list", &format!("{was}..main")]).lines() {
        let files = git(bare, &["show", "--format=", "--name-only", commit]);
        assert!(!files.trim().is_empty(), "{what}: {commit} is empty");
        for file in files.lines() {
            assert!(file.starts_with("factory/") || file == "CLAUDE.md", "{what}: {file}");
        }
    }
}

/// Run a printed command as a session would: the guard has to let it.
fn runs(c: &Clone, command: &str) {
    c.the_guard_lets_it(command);
    run_printed(&c.root, command);
}

/// The "no" of a sync, its first git command run as printed, and the sync behind it. That one may name a product file that is
/// in the way of what the remote brings, and then its way is the last one.
fn as_printed(c: &Clone, what: &str) -> Out {
    let first = c.run(&["sync"], "");
    let mut no = first.all();
    assert_eq!(first.code, 2, "{what}: {no}");
    for _ in 0..2 {
        let was = rev(&c.net.bare(), "main");
        assert_four_parts(&no);
        let command = printed(&no, "git -C").first().cloned().unwrap_or_else(|| panic!("{what}: {no}"));
        assert!(!command.contains("push") && !command.contains("force"), "{what}: {no}");
        runs(c, &command);
        assert_eq!(rev(&c.net.bare(), "main"), was, "{what}: the command sent something");
        let o = c.run(&["sync"], "");
        no = o.all();
        if o.code == 0 {
            return first;
        }
    }
    panic!("{what}: {}: {no}", first.all());
}

/// A sync that goes through, behind the printed way past the product files that a command before left in the files here.
fn goes_through(c: &Clone, before: &Out, what: &str) {
    let mut o = c.run(&["sync"], "");
    if o.code == 2 {
        assert!(o.stderr.contains("have changes that no commit holds"), "{what}: {}: {}", before.all(), o.all());
        runs(c, &printed(&o.stderr, "git -C")[0]);
        o = c.run(&["sync"], "");
    }
    assert_eq!(o.code, 0, "{what}: {}: {}", before.all(), o.all());
}

fn kept(c: &Clone) -> String {
    c.git(&["for-each-ref", "--format=%(refname:short)", "refs/heads/kept-*"]).trim().to_string()
}

const HOWS: &[&str] = &["changed", "staged", "staged and back", "staged and changed", "removed", "untracked", "new"];

in_parts! {
    a_product_file_in_the_way [a b c d] => check_a_file_in_the_way;
}

/// The state branch is checked out, the remote moved and a product file is changed. The branch may hold a private commit.
fn check_a_file_in_the_way(part: Part) {
    let mut rows = Vec::new();
    for key in [false, true] {
        for private in [false, true] {
            rows.extend(HOWS.iter().map(|how| (key, private, *how)));
        }
    }
    for (key, private, how) in part.cells(rows) {
        let what = format!("key {key}, private {private}, {how}");
        let n = net();
        let c = n.clone("c", key, &[]);
        if private {
            c.commit("private.txt", "mine\n", "Private work");
        }
        let file = c.root.join("app.txt");
        match how {
            "changed" => put(&c.root, "app.txt", "half done\n"),
            "removed" => fs::remove_file(&file).unwrap(),
            "untracked" => drop(c.git(&["rm", "-q", "--cached", "app.txt"])),
            "new" => {
                put(&c.root, "own.txt", "half done\n");
                c.git(&["add", "own.txt"]);
            }
            _ => {
                put(&c.root, "app.txt", "half done\n");
                c.git(&["add", "app.txt"]);
                match how {
                    "staged and back" => put(&c.root, "app.txt", "app\n"),
                    "staged and changed" => put(&c.root, "app.txt", "nearly done\n"),
                    _ => {}
                }
            }
        }
        let mine = n.record("mine.md");
        put(&c.root, &mine, "# Mine\n");
        if key {
            assert_eq!(c.run(LINE, "").code, 0);
        }
        n.first_writes("three.md");
        let tip = n.tip();
        let no = as_printed(&c, &what);
        assert!(no.stderr.contains(if how == "new" { "own.txt" } else { "app.txt" }), "{what}: {}", no.all());
        assert_eq!(no.stderr.contains("Private work"), private, "{what}: {}", no.all());
        only_the_factorys_went(&n.bare(), &tip, &what);
        assert_eq!(git(&n.bare(), &["show", &format!("main:{mine}")]), "# Mine", "{what}");
        if key {
            assert!(git(&n.bare(), &["grep", "-c", "/tmp/x", "main"]).contains("events.jsonl"), "{what}");
        }
        // Each text that was here is still here: in the file, or in the branch that was set aside.
        let texts: &[&str] = match how {
            "staged and changed" => &["half done", "nearly done"],
            "removed" | "untracked" => &[],
            _ => &["half done"],
        };
        for text in texts {
            let all = c.git(&["log", "--all", "--format=%h", &format!("-S{text}")]);
            let staged = c.git(&["diff", "--cached"]).contains(text);
            let held = staged || fs::read_to_string(&file).unwrap_or_default().contains(text);
            assert!(held || !all.trim().is_empty(), "{what}: {text}");
        }
        assert!(!private || !kept(&c).is_empty(), "{what}");
        assert_eq!(c.run(&["sync"], "").code, 0, "{what}");
        only_the_factorys_went(&n.bare(), &tip, &what);
    }
}

/// A commit with nothing but the factory's files goes, and the text says so.
#[test]
fn a_commit_of_the_factorys_files_goes_past_a_file_that_is_set_aside() {
    let n = net();
    let c = n.clone("c", false, &[]);
    let mine = n.record("mine.md");
    c.commit(&mine, "# Mine\n", "My record");
    put(&c.root, "app.txt", "half done\n");
    n.first_writes("three.md");
    let no = as_printed(&c, "");
    assert!(no.stderr.contains("the next sync sends them") && no.stderr.contains("My record"), "{}", no.all());
    assert_eq!((c.on(), rev(&c.root, "main")), ("main".to_string(), n.tip()));
    assert_eq!(git(&n.bare(), &["show", &format!("main:{mine}")]), "# Mine");
}

/// The state branch of this clone tracks nothing any more, and its configuration may name none.
fn tracks_nothing(c: &Clone, named: bool) {
    c.git(&["branch", "--unset-upstream"]);
    if !named {
        let file = c.root.join("factory/config.toml");
        let text = fs::read_to_string(&file).unwrap();
        let rest: Vec<&str> = text.lines().filter(|l| !l.starts_with("state_branch")).collect();
        fs::write(&file, rest.join("\n") + "\n").unwrap();
    }
}

fn write_the_name(c: &Clone) {
    let file = c.root.join("factory/config.toml");
    let text = fs::read_to_string(&file).unwrap();
    let rest: Vec<&str> = text.lines().filter(|l| !l.starts_with("state_branch")).collect();
    fs::write(&file, format!("state_branch = \"main\"\n{}\n", rest.join("\n"))).unwrap();
}

in_parts! {
    a_branch_that_the_remote_has_is_tracked_and_not_pushed [a b c d] => check_what_tracks_nothing;
}

fn check_what_tracks_nothing(part: Part) {
    let mut rows = Vec::new();
    for key in [false, true] {
        for named in [false, true] {
            for moved in [false, true] {
                rows.extend(["private", "empty", "factory", "none"].map(|own| (key, named, moved, own)));
            }
        }
    }
    for (key, named, moved, own) in part.cells(rows) {
        let what = format!("key {key}, named {named}, moved {moved}, {own}");
        let n = net();
        let c = n.clone("c", key, &[]);
        let mine = n.record("mine.md");
        match own {
            "private" => drop(c.commit("private.txt", "mine\n", "Private work")),
            "empty" => drop(c.git(&["commit", "-q", "--allow-empty", "-m", "Private work"])),
            "factory" => drop(c.commit(&mine, "# Mine\n", "My record")),
            _ => {}
        }
        if key {
            assert_eq!(c.run(LINE, "").code, 0);
        }
        tracks_nothing(&c, named);
        if moved {
            // This clone has not heard of it.
            n.first_writes("three.md");
        }
        let tip = n.tip();
        // With no commit of its own there is nothing to decide: the sync has the branch track the remote's and goes on.
        if own == "none" {
            let o = c.run(&["sync"], "");
            assert_eq!(o.code, 0, "{what}: {}", o.all());
            only_the_factorys_went(&n.bare(), &tip, &what);
            assert_eq!(c.git(&["config", "branch.main.remote"]).trim(), "origin", "{what}");
            assert!(git(&n.bare(), &["show", "main:factory/config.toml"]).contains("state_branch = \"main\""), "{what}");
            assert!(!key || git(&n.bare(), &["grep", "-c", "/tmp/x", "main"]).contains("events.jsonl"), "{what}");
            continue;
        }
        let no = c.no(&["sync"]);
        let command = &printed(&no.stderr, "git -C")[0];
        assert!(!command.contains("push"), "{what}: {}", no.all());
        runs(&c, command);
        assert_eq!(n.tip(), tip, "{what}: the command sent something");
        goes_through(&c, &no, &what);
        only_the_factorys_went(&n.bare(), &tip, &what);
        assert_eq!(c.git(&["config", "branch.main.remote"]).trim(), "origin", "{what}");
        if own == "factory" {
            assert!(no.stderr.contains("the next sync sends them"), "{what}: {}", no.all());
            assert_eq!(git(&n.bare(), &["show", &format!("main:{mine}")]), "# Mine", "{what}");
        }
        if key {
            assert!(git(&n.bare(), &["grep", "-c", "/tmp/x", "main"]).contains("events.jsonl"), "{what}");
        }
    }
}

/// The remote has a branch from before the factory, and the factory was committed here together with a product file.
#[test]
fn the_factory_goes_to_a_remote_from_before_it_and_the_product_file_does_not() {
    for key in [false, true] {
        let n = net();
        let c = n.clone("c", key, &[]);
        git(&n.bare(), &["update-ref", "refs/heads/main", &n.before]);
        c.git(&["checkout", "-q", "--orphan", "new"]);
        put(&c.root, "private.txt", "mine\n");
        c.git(&["add", "-A"]);
        c.git(&["reset", "-q", "--soft", &n.before]);
        c.git(&["commit", "-q", "-m", "All at once"]);
        c.git(&["branch", "-M", "main"]);
        c.git(&["config", "--remove-section", "branch.main"]);
        // The remote holds nothing of the factory any more, so the human is asked before anything goes. Then the state
        // begins with a commit of its own.
        c.yes_to_the_first_push();
        only_the_factorys_went(&n.bare(), &n.before, &format!("key {key}"));
        let no = as_printed(&c, "");
        assert!(no.stderr.contains("All at once"), "{}", no.all());
        only_the_factorys_went(&n.bare(), &n.before, &format!("key {key}"));
        assert!(git(&n.bare(), &["show", "main:factory/config.toml"]).contains("state_branch"));
        assert!(git(&n.bare(), &["show", &format!("main:{}", n.record("one.md"))]).contains("There"));
    }
}

/// Beside the remote of the state there is a fork called `origin`. The human is asked, and nothing goes to the fork.
#[test]
fn with_two_remotes_the_human_is_asked_which() {
    for (key, own) in [(false, "private"), (true, "private"), (false, "none"), (true, "none")] {
        let what = format!("key {key}, {own}");
        let n = net();
        let c = n.clone("c", key, &["--origin", "upstream"]);
        let fork = n.tmp.path().join("fork.git");
        git(n.tmp.path(), &["clone", "-q", "--bare", "bare.git", "fork.git"]);
        c.git(&["remote", "add", "origin", fork.to_str().unwrap()]);
        if own == "private" {
            c.commit("private.txt", "mine\n", "Private work");
        }
        put(&c.root, &n.record("mine.md"), "# Mine\n");
        tracks_nothing(&c, true);
        let (tip, at_fork) = (n.tip(), rev(&fork, "main"));
        let check = c.no(&["sync", "--check"]);
        assert!(check.stderr.contains("Ask the human which of these remotes"), "{what}: {}", check.all());
        let no = c.no(&["sync"]);
        let steps: Vec<&str> = no.stderr.lines().filter(|l| l.contains("When it is ")).collect();
        assert_eq!(steps.len(), 2, "{what}: {}", no.all());
        let step = steps.iter().find(|l| l.contains("When it is upstream")).unwrap();
        runs(&c, &printed(step, "git -C")[0]);
        goes_through(&c, &no, &what);
        only_the_factorys_went(&n.bare(), &tip, &what);
        assert_ne!(n.tip(), tip, "{what}");
        assert_eq!(rev(&fork, "main"), at_fork, "{what}");
    }
}

/// The first push of a branch cannot avoid publishing. The text says so plainly and names each commit.
#[test]
fn a_first_push_says_that_it_publishes() {
    let n = net();
    let c = n.clone("c", false, &[]);
    c.commit("private.txt", "mine\n", "Private work");
    git(&n.bare(), &["branch", "-m", "main", "old"]);
    tracks_nothing(&c, true);
    // A look opens no connection. The copy of the last fetch says that the remote has the branch.
    c.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
    let check = c.run(&["sync", "--check"], "");
    assert_eq!(check.code, 0, "{}", check.all());
    assert!(check.stdout.contains("`bf sync` asks origin for it"), "{}", check.all());
    assert!(printed(&check.stdout, "git").is_empty(), "{}", check.all());
    // The records lie on another branch there, so the human is asked about this one first.
    c.yes_to_the_first_push();
    let no = c.no(&["sync"]);
    for part in ["cannot avoid publishing", "Private work", "Show them to the human"] {
        assert!(no.stderr.contains(part), "{part}: {}", no.all());
    }
    runs(&c, &printed(&no.stderr, "git -C")[0]);
    assert_eq!(c.run(&["sync"], "").code, 0);
    assert_eq!(rev(&c.root, "main"), n.tip());
    // A remote that is out of reach is said to be so, and no command is guessed.
    c.git(&["branch", "--unset-upstream"]);
    fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap();
    let no = c.no(&["sync"]);
    assert!(no.stderr.contains("git could not reach origin") && printed(&no.stderr, "git -C").is_empty(), "{}", no.all());
}

/// The configuration of a cloud machine with the key names another branch than the sealed line, so its state folder is not
/// made. The way back leads to a state branch with a private commit, and the end of a turn syncs.
#[test]
fn the_way_back_to_the_sealed_branch_publishes_no_private_commit() {
    for on_main in [false, true] {
        for lines in [false, true] {
            for unnamed in [false, true] {
                let what = format!("on main {on_main}, lines {lines}, unnamed {unnamed}");
                let n = net();
                let other = n.clone("other", true, &[]);
                assert_eq!(other.run(LINE, "").code, 0);
                assert_eq!(other.run(&["sync"], "").code, 0);
                let c = n.clone("c", true, &[]);
                // Lines that were written and committed here, beside a private commit.
                if lines {
                    let more: Vec<&str> = LINE.iter().map(|w| if *w == "/tmp/x" { "/tmp/y" } else { w }).collect();
                    assert_eq!(c.run(&more, "").code, 0);
                    c.git(&["add", "factory"]);
                    c.git(&["commit", "-q", "-m", "Lines"]);
                }
                c.commit("private.txt", "mine\n", "Private work");
                if !on_main {
                    c.git(&["switch", "-q", "-c", "other", "origin/main"]);
                }
                let config = c.root.join("factory/config.toml");
                let text = fs::read_to_string(&config).unwrap();
                let name = if unnamed { "" } else { "state_branch = \"other\"" };
                fs::write(&config, text.replace("state_branch = \"main\"", name)).unwrap();
                if !on_main {
                    c.git(&["commit", "-q", "-am", "Another name"]);
                }
                // A new machine: nothing but the clone is left of it.
                fs::remove_dir_all(format!("{}-state", c.root.display())).ok();
                n.first_writes("three.md");
                c.git(&["fetch", "-q"]);
                let tip = n.tip();
                let no = c.run(&["hooks", "add", "stop", "--reminder", "x"], "");
                assert_eq!(no.code, 2, "{what}: {}", no.all());
                assert!(no.stderr.contains("newest sealed line about it says main"), "{what}: {}", no.all());
                assert!(no.stderr.contains("Private work"), "{what}: {}", no.all());
                assert!(!no.stderr.contains("`git switch "), "{what}: {}", no.all());
                let command = &printed(&no.stderr, "git -C")[0];
                runs(&c, command);
                write_the_name(&c);
                let o = c.run(&["hooks", "add", "stop", "--reminder", "x"], "");
                assert_eq!(o.code, 0, "{what}: {}: {}", no.all(), o.all());
                c.stop();
                goes_through(&c, &no, &what);
                only_the_factorys_went(&n.bare(), &tip, &what);
                assert_ne!(n.tip(), tip, "{what}: the lines went");
                if lines {
                    let there = git(&n.bare(), &["grep", "-c", "/tmp/y", "main"]);
                    assert!(there.contains("events.jsonl"), "{what}: {}", no.all());
                }
            }
        }
    }
}

/// The machine that records a wanted change goes to the remote's copy of the branch, and the private commit on its own
/// branch of that name stays here.
#[test]
fn the_machine_that_records_a_new_state_branch_sends_no_private_commit() {
    let n = net();
    let (a, b) = (n.clone("a", true, &[]), n.clone("b", true, &[]));
    assert_eq!(a.run(&["sync"], "").code, 0);
    a.git(&["switch", "-q", "-c", "wanted"]);
    let config = a.root.join("factory/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(&config, text.replace("state_branch = \"main\"", "state_branch = \"wanted\"")).unwrap();
    a.git(&["commit", "-q", "-am", "The state moves"]);
    a.git(&["push", "-q", "-u", "origin", "wanted"]);
    a.commit("private.txt", "mine\n", "Private work");
    a.git(&["switch", "-q", "main"]);
    b.git(&["fetch", "-q"]);
    b.git(&["switch", "-q", "wanted"]);
    let no = b.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(no.code, 2, "{}", no.all());
    runs(&a, &printed(&no.stderr, "git fetch origin")[0]);
    let mut o = a.run(&["sync"], "");
    if o.code == 2 {
        runs(&a, &printed(&o.stderr, "git -C")[0]);
        o = a.run(&["sync"], "");
    }
    assert_eq!(o.code, 0, "{}", o.all());
    let files = git(&n.bare(), &["ls-tree", "-r", "--name-only", "wanted"]);
    assert!(!files.contains("private.txt"), "{files}");
    b.git(&["pull", "-q", "--ff-only"]);
    let o = b.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 0, "{}", o.all());
}


/// A merge made by hand that the rebase would take apart. One with nothing but the factory's files goes as printed, and one
/// with a product file is kept on a branch of its own.
#[test]
fn a_merge_is_sent_only_with_the_factorys_files() {
    for (key, product) in [(false, false), (false, true), (true, false), (true, true)] {
        let what = format!("key {key}, product {product}");
        let n = net();
        let c = n.clone("c", key, &[]);
        let (mine, only) = (n.record("mine.md"), n.record("only.md"));
        c.git(&["switch", "-q", "-c", "feature"]);
        c.commit(if product { "private.txt" } else { &mine }, "# Mine\n", "My work");
        c.git(&["switch", "-q", "main"]);
        c.git(&["merge", "-q", "--no-ff", "--no-commit", "feature"]);
        put(&c.root, &only, "# Only in the merge\n");
        c.git(&["add", &only]);
        c.git(&["commit", "-q", "-m", "The merge"]);
        n.first_writes("three.md");
        let tip = n.tip();
        let no = as_printed(&c, &what);
        assert!(no.stderr.contains("hold a merge") && no.stderr.contains("The merge"), "{what}: {}", no.all());
        only_the_factorys_went(&n.bare(), &tip, &what);
        assert_eq!(git(&n.bare(), &["show", &format!("main:{only}")]), "# Only in the merge", "{what}");
        assert_eq!(kept(&c).is_empty(), !product, "{what}");
    }
}

/// With a fork beside the remote of the state, a printed push names no remote that was guessed.
#[test]
fn a_push_that_brings_the_state_branch_back_goes_to_no_guessed_remote() {
    let n = net();
    let c = n.clone("c", true, &["--origin", "upstream"]);
    let fork = n.tmp.path().join("fork.git");
    git(n.tmp.path(), &["clone", "-q", "--bare", "bare.git", "fork.git"]);
    c.git(&["remote", "add", "origin", fork.to_str().unwrap()]);
    c.git(&["switch", "-q", "-c", "work"]);
    c.git(&["branch", "-q", "-D", "main"]);
    c.git(&["update-ref", "-d", "refs/remotes/upstream/main"]);
    let no = c.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(no.stderr.contains("Ask the human which"), "{}", no.all());
    assert!(!no.stderr.contains(" push "), "{}", no.all());
    let ways = printed(&no.stderr, "git -C");
    runs(&c, ways.iter().find(|w| w.contains("branch.main.remote upstream")).unwrap());
    // The remote that the human said is the one that is named from then on.
    let no = c.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(no.stderr.contains("push upstream") && !no.stderr.contains("push origin"), "{}", no.all());
    runs(&c, &printed(&no.stderr, "git -C").into_iter().find(|w| w.contains(" fetch ")).unwrap());
    let o = c.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 0, "{}", o.all());
}

/// What is staged of other files stays as it is, or is kept, when one file has two texts.
#[test]
fn the_way_past_a_file_with_two_texts_loses_nothing_that_is_staged() {
    let n = net();
    put(&n.fx.root, "other.txt", "other\n");
    n.fx.push_all("another file");
    n.fx.must(&["sync"]);
    let c = n.clone("c", false, &[]);
    for (file, texts) in [("app.txt", ["app one", "app two"]), ("other.txt", ["other one", "other two"])] {
        put(&c.root, file, texts[0]);
        c.git(&["add", file]);
        put(&c.root, file, texts[1]);
    }
    n.first_writes("three.md");
    let tip = n.tip();
    as_printed(&c, "two texts");
    only_the_factorys_went(&n.bare(), &tip, "two texts");
    for text in ["app one", "app two", "other one", "other two"] {
        let held = c.git(&["log", "--branches=kept-*", "--format=%h", &format!("-S{text}")]);
        assert!(!held.trim().is_empty(), "{text}");
    }
}

/// No command brings the folder of a submodule back, so the "no" says it in words, and no branch is made for it.
#[test]
fn a_changed_submodule_in_the_way_is_said_in_words() {
    for (detached, staged) in [(false, false), (false, true), (true, false)] {
        let what = format!("detached {detached}, staged {staged}");
        let n = net();
        let sub = n.fx.root.join("sub");
        git(&n.fx.root, &["init", "-q", "-b", "main", "sub"]);
        git(&sub, &["commit", "-q", "--allow-empty", "-m", "one"]);
        git(&n.fx.root, &["add", "sub"]);
        git(&n.fx.root, &["commit", "-q", "-m", "a submodule"]);
        git(&n.fx.root, &["push", "-q"]);
        n.fx.must(&["sync"]);
        let c = n.clone("c", false, &[]);
        git(n.tmp.path(), &["clone", "-q", sub.to_str().unwrap(), "c/sub"]);
        let was = rev(&c.root.join("sub"), "HEAD");
        git(&c.root.join("sub"), &["commit", "-q", "--allow-empty", "-m", "two"]);
        if staged {
            c.git(&["add", "sub"]);
        }
        if detached {
            c.git(&["checkout", "-q", "--detach"]);
        }
        put(&c.root, "app.txt", "half done\n");
        n.first_writes("three.md");
        for _ in 0..2 {
            let no = c.no(&["sync"]);
            assert!(no.stderr.contains("these submodules are changed here: sub."), "{what}: {}", no.all());
            assert!(printed(&no.stderr, "git").is_empty(), "{what}: {}", no.all());
            assert!(kept(&c).is_empty(), "{what}");
        }
        // Put back by hand, the way past the other file ends.
        git(&c.root.join("sub"), &["checkout", "-q", &was]);
        c.git(&["reset", "-q", "--", "sub"]);
        as_printed(&c, &what);
    }
}

const ELSEWHERE: &[&str] = &["conflict", "written over", "merge", "merge ended", "rebase", "away", "refused"];

in_parts! {
    a_no_about_something_else_names_the_commits_that_go [a b c d] => check_what_still_goes;
}

/// Put the clone into a state in which a sync says "no" about something else than its commits.
fn into_a_no(c: &Clone, how: &str, one: &str) {
    let n = c.net;
    match how {
        "conflict" => {
            put(&n.fx.root, one, "# Theirs\n");
            n.fx.must(&["sync"]);
            put(&c.root, one, "# Mine\n");
        }
        "written over" => {
            put(&n.fx.root, "new.txt", "theirs\n");
            n.fx.push_all("new");
            n.fx.must(&["sync"]);
            put(&c.root, "new.txt", "mine too\n");
        }
        "merge" | "merge ended" => {
            c.git(&["checkout", "-q", "-b", "side", "HEAD~1"]);
            c.commit("side.txt", "side\n", "Side");
            c.git(&["checkout", "-q", "main"]);
            c.git(&["merge", "-q", "--no-ff", "--no-commit", "side"]);
        }
        "rebase" => {
            c.git(&["checkout", "-q", "-b", "side", "HEAD~1"]);
            c.commit("private.txt", "another\n", "Side");
            c.git(&["checkout", "-q", "main"]);
            let mut rebase = std::process::Command::new("git");
            let done = rebase.args(["-c", "user.name=T", "-c", "user.email=t@t", "rebase", "-q", "side"]);
            assert!(!done.current_dir(&c.root).output().unwrap().status.success());
        }
        "away" => fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap(),
        "refused" => {
            use std::os::unix::fs::PermissionsExt;
            let hook = n.bare().join("hooks/pre-receive");
            fs::create_dir_all(hook.parent().unwrap()).unwrap();
            fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        }
        other => panic!("{other}"),
    }
}

/// The steps of that "no". Gives the words of the sync behind them.
fn out_of_it(c: &Clone, how: &str, one: &str) -> Vec<String> {
    let n = c.net;
    match how {
        "conflict" => {
            put(&c.root, one, "# Both\n");
            return vec!["sync".into(), "--solved".into(), n.tip()];
        }
        "written over" => fs::rename(c.root.join("new.txt"), c.root.join("own.txt")).unwrap(),
        "merge" => drop(c.git(&["merge", "--abort"])),
        "merge ended" => drop(c.git(&["commit", "-q", "-m", "Merged"])),
        "rebase" => drop(c.git(&["rebase", "--abort"])),
        "away" => fs::rename(n.tmp.path().join("away.git"), n.bare()).unwrap(),
        _ => fs::remove_file(n.bare().join("hooks/pre-receive")).unwrap(),
    }
    vec!["sync".into()]
}

/// The "no" is about something else, and its last step sends the commits of the branch. It names the one with a product file
/// and prints how to keep it back. With that command nothing of it goes, and nothing of it is lost.
fn check_what_still_goes(part: Part) {
    let mut rows = Vec::new();
    for key in [false, true] {
        for private in [true, false] {
            rows.extend(ELSEWHERE.iter().map(|how| (key, private, *how)));
        }
    }
    for (key, private, how) in part.cells(rows) {
        if !private && how == "rebase" {
            continue;
        }
        let what = format!("key {key}, private {private}, {how}");
        let n = net();
        let c = n.clone("c", key, &[]);
        let (one, mine) = (n.record("one.md"), n.record("mine.md"));
        match private {
            true => {
                put(&c.root, &mine, "# Mine\n");
                c.git(&["add", &mine]);
                c.commit("private.txt", "mine\n", "Private work")
            }
            false => c.commit(&mine, "# Mine\n", "My record"),
        };
        into_a_no(&c, how, &one);
        let no = c.run(&["sync"], "");
        assert_eq!(no.code, 2, "{what}: {}", no.all());
        assert_four_parts(&no.all());
        // Each case has its own text. Where nothing else stops the sync before the push, the commit itself does.
        let itself = "and these commits hold files that are not the factory's";
        let ends = "which bring files that are not the factory's, and a sync sends nothing while they are there";
        let beside = "Beside this, the next sync sends nothing while main has these commits, which bring files that are not the factory's";
        let text = match how {
            "refused" => itself,
            "merge" | "merge ended" | "rebase" => ends,
            _ => beside,
        };
        for part in [itself, ends, beside] {
            assert_eq!(no.stderr.contains(part), private && part == text, "{what}, {part}: {}", no.all());
        }
        assert_eq!(no.stderr.contains("files that are not the factory's"), private, "{what}: {}", no.all());
        if !private {
            assert!(!no.stderr.contains("My record"), "{what}: {}", no.all());
            continue;
        }
        assert!(no.stderr.contains("Private work"), "{what}: {}", no.all());
        if how.starts_with("merge") || how == "rebase" {
            // Nothing says yet what the branch will hold, so no command is printed, and a look names the commits.
            assert!(!no.stderr.contains("reset --soft"), "{what}: {}", no.all());
            assert!(no.stderr.contains("run `bf sync --check` before"), "{what}: {}", no.all());
            out_of_it(&c, how, &one);
            let look = c.run(&["sync", "--check"], "");
            assert!(look.code == 0 && look.stdout.contains("Private work"), "{what}: {}", look.all());
            continue;
        }
        let command = printed(&no.stderr, "test ").into_iter().find(|p| p.contains("reset --soft"));
        let command = command.unwrap_or_else(|| panic!("{what}: {}", no.all()));
        let again = out_of_it(&c, how, &one);
        assert!(command.contains("merge-base --is-ancestor"), "{what}: {command}");
        let tip = n.tip();
        let (head, files) = (rev(&c.root, "HEAD"), c.files());
        runs(&c, &command);
        assert_eq!(c.files(), files, "{what}: the command changed a file");
        assert!(c.git(&["branch", "--contains", &head]).contains("kept-"), "{what}");
        let mut o = c.run(&again.iter().map(String::as_str).collect::<Vec<_>>(), "");
        for _ in 0..2 {
            if o.code == 0 {
                break;
            }
            assert!(o.stderr.contains("have changes that no commit holds"), "{what}: {}", o.all());
            runs(&c, &printed(&o.stderr, "git -C")[0]);
            o = c.run(&again.iter().map(String::as_str).collect::<Vec<_>>(), "");
        }
        assert_eq!(o.code, 0, "{what}: {}", o.all());
        only_the_factorys_went(&n.bare(), &tip, &what);
        assert_eq!(git(&n.bare(), &["show", &format!("main:{mine}")]), "# Mine", "{what}");
        if how == "conflict" {
            assert_eq!(git(&n.bare(), &["show", &format!("main:{one}")]), "# Both", "{what}");
        }
    }
}

/// A "no" whose own steps set the commit aside says it once, and a look says the same as the sync.
#[test]
fn the_commits_that_go_are_not_said_beside_the_way_past_them() {
    let n = net();
    let c = n.clone("c", false, &[]);
    c.commit("private.txt", "mine\n", "Private work");
    c.git(&["checkout", "-q", "-b", "side", "HEAD~1"]);
    c.commit("side.txt", "side\n", "Side");
    c.git(&["checkout", "-q", "main"]);
    c.git(&["merge", "-q", "--no-ff", "--no-commit", "side"]);
    assert_eq!(c.no(&["sync"]).stderr, c.no(&["sync", "--check"]).stderr);
    c.git(&["merge", "--abort"]);
    put(&c.root, "app.txt", "half done\n");
    n.first_writes("three.md");
    let no = c.no(&["sync"]);
    assert_eq!(no.stderr.matches("Private work").count(), 1, "{}", no.all());
    assert!(!no.stderr.contains("Beside this"), "{}", no.all());
}

/// The command acts on the branch that is checked out, so nothing is printed while that is another one than the state branch.
#[test]
fn no_command_is_printed_that_would_move_another_branch() {
    for how in ["rebase of side", "merge on side", "merge on none"] {
        let n = net();
        let c = n.clone("c", false, &[]);
        c.git(&["checkout", "-q", "-b", "up", "main"]);
        c.commit("app.txt", "up\n", "Up");
        c.git(&["checkout", "-q", "-b", "side", "main"]);
        c.commit("app.txt", "side\n", "Side");
        c.git(&["checkout", "-q", "main"]);
        c.commit("private.txt", "mine\n", "Private work");
        c.git(&["checkout", "-q", if how == "merge on none" { "--detach" } else { "side" }]);
        let mut words = vec!["-c", "user.name=T", "-c", "user.email=t@t"];
        words.extend(if how == "rebase of side" { ["rebase", "up"] } else { ["merge", "up"] });
        if how == "merge on none" {
            c.commit("app.txt", "none\n", "None");
        }
        let done = std::process::Command::new("git").args(&words).current_dir(&c.root).output().unwrap();
        assert!(!done.status.success(), "{how}");
        let no = c.no(&["sync"]);
        assert!(no.stderr.contains("is not finished"), "{how}: {}", no.all());
        assert!(!no.stderr.contains("Beside this") && !no.stderr.contains("reset --soft"), "{how}: {}", no.all());
    }
}

/// A commit that brings no file which is not the factory's is not named as one that does.
#[test]
fn a_commit_without_a_product_file_of_its_own_is_not_named() {
    for how in ["log", "empty", "pull", "pull and more", "pull that drops"] {
        let n = net();
        let c = n.clone("c", false, &[]);
        match how {
            "log" => {
                let log = n.fx.project().log_path();
                let log = log.strip_prefix(&n.fx.root).unwrap().to_str().unwrap().to_string();
                let text = fs::read_to_string(c.root.join(&log)).unwrap();
                c.commit(&log, &format!("{text}{{}}\n"), "Own work");
            }
            "empty" => drop(c.git(&["commit", "-q", "--allow-empty", "-m", "Own work"])),
            _ => {
                c.commit(&n.record("mine.md"), "# Mine\n", "My record");
                put(&n.fx.root, "theirs.txt", "theirs\n");
                n.fx.push_all("theirs");
                n.fx.must(&["sync"]);
                c.git(&["fetch", "-q"]);
                c.git(&["merge", "-q", "--no-ff", "--no-commit", "origin/main"]);
                if how == "pull and more" {
                    put(&c.root, "private.txt", "mine\n");
                    c.git(&["add", "private.txt"]);
                }
                if how == "pull that drops" {
                    c.git(&["rm", "-q", "-f", "theirs.txt"]);
                }
                c.git(&["commit", "-q", "-m", "Own work"]);
            }
        }
        fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap();
        let no = c.no(&["sync"]);
        assert_eq!(no.stderr.contains("Own work"), how.starts_with("pull "), "{how}: {}", no.all());
        assert_eq!(no.stderr.contains("Beside this"), how.starts_with("pull "), "{how}: {}", no.all());
    }
}

/// After the "no" another branch was checked out, or the branch went on without the commit that the command goes back to.
#[test]
fn the_command_does_nothing_when_the_branch_has_moved() {
    let n = net();
    let c = n.clone("c", false, &[]);
    c.commit("private.txt", "mine\n", "Private work");
    fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap();
    let no = c.no(&["sync"]);
    let command = printed(&no.stderr, "test ").into_iter().find(|p| p.contains("reset --soft")).unwrap();
    for moved in [false, true] {
        match moved {
            true => drop(c.git(&["reset", "-q", "--hard", "HEAD~2"])),
            // Another branch that holds that commit too is not the one that is meant.
            false => drop(c.git(&["checkout", "-q", "-b", "side"])),
        }
        let (head, branches) = (rev(&c.root, "HEAD"), c.git(&["branch"]));
        let done = std::process::Command::new("sh").args(["-c", &command]).output().unwrap();
        assert!(!done.status.success(), "{moved}");
        assert_eq!((rev(&c.root, "HEAD"), c.git(&["branch"])), (head, branches), "{moved}");
        c.git(&["checkout", "-q", "main"]);
    }
}

/// The state branch is rebased onto an older commit: a command that goes back to the remote's would delete what that brought.
#[test]
fn no_command_is_printed_while_the_state_branch_is_rebased() {
    let n = net();
    let c = n.clone("c", false, &[]);
    c.commit("app.txt", "mine\n", "Private work");
    c.git(&["checkout", "-q", "-b", "up", "HEAD~2"]);
    c.commit("app.txt", "up\n", "Up");
    c.git(&["checkout", "-q", "main"]);
    let words = ["-c", "user.name=T", "-c", "user.email=t@t", "rebase", "--onto", "up", "main~1", "main"];
    let done = std::process::Command::new("git").args(words).current_dir(&c.root).output().unwrap();
    assert!(!done.status.success());
    let no = c.no(&["sync"]);
    assert!(no.stderr.contains("Private work") && no.stderr.contains("`bf sync --check`"), "{}", no.all());
    assert!(!no.stderr.contains("reset"), "{}", no.all());
}

/// The new commit of a submodule is no file of the factory's, also when git is told to look away from it.
#[test]
fn a_submodule_that_git_ignores_is_named() {
    let n = net();
    let sub = n.fx.root.join("sub");
    git(&n.fx.root, &["init", "-q", "-b", "main", "sub"]);
    git(&sub, &["commit", "-q", "--allow-empty", "-m", "one"]);
    put(&n.fx.root, ".gitmodules", "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n\tignore = all\n");
    git(&n.fx.root, &["add", "-f", "sub", ".gitmodules"]);
    git(&n.fx.root, &["commit", "-q", "-m", "a submodule"]);
    git(&n.fx.root, &["push", "-q"]);
    n.fx.must(&["sync"]);
    let c = n.clone("c", false, &[]);
    let head = rev(&c.root, "HEAD");
    c.git(&["update-index", "--cacheinfo", &format!("160000,{head},sub")]);
    c.git(&["commit", "-q", "-m", "Own work"]);
    c.git(&["config", "submodule.sub.ignore", "all"]);
    fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap();
    let no = c.no(&["sync"]);
    assert!(no.stderr.contains("Beside this") && no.stderr.contains("Own work"), "{}", no.all());
}

/// `n` commits with a product file each, made in one call.
fn many(c: &Clone, n: usize) {
    use std::io::Write;
    let mut text = String::new();
    for i in 0..n {
        let from = if i == 0 { "from refs/heads/main^0\n" } else { "" };
        let of = format!("commit refs/heads/main\ncommitter T <t@t> {} +0000\n", 1_800_000_000 + i);
        text += &format!("{of}data 4\nMine\n{from}M 100644 inline private.txt\ndata {}\n{i}\n", i.to_string().len());
    }
    let mut git = std::process::Command::new("git");
    git.args(["fast-import", "--quiet"]).current_dir(&c.root).stdin(std::process::Stdio::piped());
    let mut child = git.spawn().unwrap();
    child.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success());
    c.git(&["reset", "-q", "--hard"]);
}

#[test]
fn only_the_newest_of_many_commits_are_named() {
    let n = net();
    let c = n.clone("c", false, &[]);
    many(&c, 30);
    fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap();
    let no = c.no(&["sync"]);
    assert_eq!(no.stderr.matches(" Mine").count(), 20, "{}", no.all());
    assert!(no.stderr.contains("and 10 older ones"), "{}", no.all());
}

/// One call of git looks at all the commits, so that many of them hold up no end of a turn.
#[test]
fn timing_many_commits_do_not_hold_up_a_no() {
    let n = net();
    let c = n.clone("c", false, &[]);
    many(&c, 1500);
    fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap();
    let start = std::time::Instant::now();
    let no = c.run(&["sync"], "");
    let took = start.elapsed();
    println!("{} ms", took.as_millis());
    assert!(no.stderr.contains("and 1480 older ones"), "{}", no.all());
    assert!(took.as_millis() < 2000, "{took:?}");
}

/// Only the index holds another text of a file of the factory. The way past it writes no file, so a session may run it for a
/// log and a receipt too, and the text is kept.
#[test]
fn the_way_past_a_text_that_is_only_staged_writes_no_file() {
    for (which, app) in [("log", false), ("log", true), ("record", false), ("new", false)] {
        let what = format!("{which}, a product file too {app}");
        let n = net();
        let c = n.clone("c", true, &[]);
        let log = n.fx.project().log_path();
        let log = log.strip_prefix(&n.fx.root).unwrap().to_str().unwrap().to_string();
        let file = match which {
            "log" => log,
            "record" => n.record("one.md"),
            _ => n.record("new.md"),
        };
        let was = fs::read_to_string(c.root.join(&file)).ok();
        put(&c.root, &file, "{\"only\":\"staged\"}\n");
        c.git(&["add", &file]);
        match &was {
            Some(was) => put(&c.root, &file, was),
            None => fs::remove_file(c.root.join(&file)).unwrap(),
        }
        if app {
            put(&c.root, "app.txt", "half done\n");
        }
        n.first_writes("three.md");
        let tip = n.tip();
        let no = c.no(&["sync"]);
        let command = printed(&no.stderr, "git -C").remove(0);
        assert!(!command.contains("checkout-index"), "{what}: {command}");
        assert_eq!(no.stderr.contains("the command commits them"), app, "{what}: {}", no.all());
        runs(&c, &command);
        assert_eq!(fs::read_to_string(c.root.join(&file)).ok(), was, "{what}");
        assert_eq!(c.on(), "main", "{what}");
        assert!(kept(&c).lines().any(|name| c.git(&["show", &format!("{name}:{file}")]).contains("only")), "{what}");
        let o = c.run(&["sync"], "");
        assert_eq!(o.code, 0, "{what}: {}", o.all());
        only_the_factorys_went(&n.bare(), &tip, &what);
    }
}

/// Without the key a log goes back in the index and on the disk. A text that is only in the index is kept first.
#[test]
fn a_staged_text_of_a_log_is_kept_before_the_log_goes_back() {
    for how in ["staged alone", "staged and another", "left out", "committed", "new"] {
        let n = net();
        let c = n.clone("c", false, &[]);
        let log = n.fx.project().log_path();
        let log = log.strip_prefix(&n.fx.root).unwrap().to_str().unwrap().to_string();
        let log = match how {
            "new" => log.replace("log/events.jsonl", "spaces/default/intents/two/log/events.jsonl"),
            _ => log,
        };
        let was = fs::read_to_string(c.root.join(&log)).unwrap_or_default();
        if how == "committed" {
            c.commit(&log, &format!("{was}{{\"by\":\"hand\"}}\n"), "By hand");
        }
        put(&c.root, &log, &format!("{was}{{\"only\":\"staged\"}}\n"));
        c.git(&["add", &log]);
        match how {
            "staged alone" => put(&c.root, &log, &was),
            _ => put(&c.root, &log, &format!("{was}{{\"on\":\"disk\"}}\n")),
        }
        if how == "staged alone" {
            n.first_writes("three.md");
        }
        let o = c.run(&["sync"], "");
        let all = o.all();
        let command = all.split('`').skip(1).step_by(2).find(|p| p.contains("commit-tree"));
        let command = command.unwrap_or_else(|| panic!("{how}: {all}"));
        assert!(all.contains("first keeps everything that is staged on the branch kept-"), "{how}: {all}");
        run_printed(&c.root, command);
        let held = kept(&c);
        assert!(c.git(&["show", &format!("{held}:{log}")]).contains("\"only\":\"staged\""), "{how}: {all}");
        assert!(!c.git(&["diff", "--cached", "--", &log]).contains("only"), "{how}: {all}");
        if how != "committed" {
            let now = fs::read_to_string(c.root.join(&log)).unwrap_or_default();
            assert_eq!(now, was, "{how}: {all}");
            let again = c.run(&["sync"], "");
            assert!(again.code == 0 && !again.all().contains("cannot write the log"), "{how}: {}", again.all());
        }
    }
}

/// git would read such a name as a pattern, and the command would act on other files or on none.
#[test]
fn a_file_name_that_reads_as_a_pattern_is_taken_as_it_is_written() {
    for name in [":(top)own.txt", "own*.txt", "o[w]n.txt"] {
        for staged in [false, true] {
            let n = net();
            put(&n.fx.root, name, "ours\n");
            put(&n.fx.root, "own-other.txt", "other\n");
            n.fx.push_all("odd names");
            n.fx.must(&["sync"]);
            let c = n.clone("c", false, &[]);
            put(&c.root, name, "half done\n");
            if staged {
                c.git(&["add", "-A"]);
                put(&c.root, name, "ours\n");
            }
            n.first_writes("three.md");
            as_printed(&c, name);
            let held = c.git(&["log", "--branches=kept-*", "--format=%h", "-Shalf done"]);
            assert!(!held.trim().is_empty(), "{name} {staged}");
        }
    }
}

/// Between the "no" and its command another text is staged. The command keeps that one too, or changes nothing.
#[test]
fn a_text_that_is_staged_after_the_no_is_not_lost() {
    for (new, disk_too) in [(false, false), (false, true), (true, false), (true, true)] {
        let what = format!("new {new}, on the disk too {disk_too}");
        let n = net();
        let c = n.clone("c", false, &[]);
        let log = log_of(&n, new);
        let was = fs::read_to_string(c.root.join(&log)).unwrap_or_default();
        let text = |word: &str| format!("{was}{{\"text\":\"{word}\"}}\n");
        // What is staged is what lies on the disk, so nothing would be lost now.
        put(&c.root, &log, &text("first"));
        c.git(&["add", &log]);
        let all = c.run(&["sync"], "").all();
        let command = all.split('`').skip(1).step_by(2).find(|p| p.contains("restore"));
        let command = command.unwrap_or_else(|| panic!("{what}: {all}")).to_string();
        put(&c.root, &log, &text("second"));
        c.git(&["add", &log]);
        put(&c.root, &log, &text(if disk_too { "third" } else { "first" }));
        let _ = std::process::Command::new("sh").args(["-c", &command]).output().unwrap();
        let everywhere = [
            c.git(&["log", "--all", "--format=%h", "-Ssecond"]),
            c.git(&["diff", "--cached"]).lines().filter(|l| l.contains("second")).collect(),
        ];
        assert!(everywhere.iter().any(|x| !x.trim().is_empty()), "{what}: {command}");
        // A text that came on the disk meanwhile is there still, or in the copy that the command makes first.
        if disk_too {
            let copies = fs::read_dir(c.root.join(".git")).unwrap().flatten().map(|e| e.path());
            let mut held: Vec<_> = copies.filter(|p| p.to_string_lossy().contains("bf-kept-")).collect();
            held.push(c.root.join(&log));
            let has = |p: &std::path::PathBuf| fs::read_to_string(p).unwrap_or_default().contains("third");
            assert!(held.iter().any(has), "{what}: {command}");
        }
    }
}

fn log_of(n: &crate::sync_no_branch::Net, new: bool) -> String {
    let log = n.fx.project().log_path();
    let log = log.strip_prefix(&n.fx.root).unwrap().to_str().unwrap().to_string();
    match new {
        true => log.replace("log/events.jsonl", "spaces/default/intents/two/log/events.jsonl"),
        false => log,
    }
}

/// Two logs are left out by one sync. Each command makes a branch of its own name, so both run.
#[test]
fn the_commands_for_two_logs_both_run() {
    let n = net();
    let c = n.clone("c", false, &[]);
    let logs = [log_of(&n, false), log_of(&n, true)];
    for log in &logs {
        let was = fs::read_to_string(c.root.join(log)).unwrap_or_default();
        put(&c.root, log, &format!("{was}{{\"only\":\"staged\"}}\n"));
        c.git(&["add", log]);
        put(&c.root, log, &format!("{was}{{\"on\":\"disk\"}}\n"));
    }
    let all = c.run(&["sync"], "").all();
    let commands = all.split('`').skip(1).step_by(2).filter(|p| p.contains("commit-tree"));
    let commands: Vec<&str> = commands.collect();
    assert_eq!(commands.len(), 2, "{all}");
    for command in commands {
        run_printed(&c.root, command);
    }
    assert!(!c.run(&["sync"], "").all().contains("cannot write the log"), "{all}");
}

/// A new log was committed by hand, and something is staged of it before or after the "no".
#[test]
fn a_new_log_that_was_committed_goes_and_its_staged_text_does_not() {
    for (when, ignored) in
        [("never", false), ("before", false), ("after", false), ("never", true), ("before", true)]
    {
        let n = net();
        let c = n.clone("c", false, &[]);
        let log = log_of(&n, true);
        if ignored {
            fs::write(c.root.join(".git/info/exclude"), "events.jsonl\n").unwrap();
        }
        put(&c.root, &log, "{\"by\":\"hand\"}\n");
        c.git(&["add", "-f", &log]);
        c.git(&["commit", "-q", "-m", "By hand"]);
        let stage = || {
            put(&c.root, &log, "{\"only\":\"staged\"}\n");
            c.git(&["add", &log]);
            put(&c.root, &log, "{\"by\":\"hand\"}\n");
        };
        if when == "before" {
            stage();
        }
        let no = c.run(&["sync"], "");
        assert_eq!(no.code, 2, "{when}: {}", no.all());
        let command = no.stderr.split('`').skip(1).step_by(2).find(|p| p.contains("clean -f"));
        let command = command.unwrap_or_else(|| panic!("{when}: {}", no.all())).to_string();
        if when == "after" {
            stage();
        }
        let mut sh = std::process::Command::new("sh");
        for who in ["AUTHOR", "COMMITTER"] {
            sh.env(format!("GIT_{who}_NAME"), "T").env(format!("GIT_{who}_EMAIL"), "t@t");
        }
        let done = sh.args(["-c", &command]).output().unwrap();
        assert_eq!(done.status.success(), when != "after", "{when}: {command}: {done:?}");
        assert_eq!(c.root.join(&log).exists(), when == "after", "{when}");
        if when != "after" {
            assert_eq!(c.run(&["sync"], "").code, 0, "{when}, ignored {ignored}");
        }
        match when {
            "before" => assert!(c.git(&["show", &format!("{}:{log}", kept(&c))]).contains("only")),
            "after" => assert!(c.git(&["show", &format!(":{log}")]).contains("only")),
            _ => {}
        }
    }
}

/// What a command would write over changed after the "no", in a place that was as in the last commit, so that no copy and no
/// branch is printed for it. The command changes nothing then, and the text says what to do.
#[test]
fn a_change_after_the_no_in_a_place_that_had_none_stops_the_command() {
    for how in ["staged", "on the disk", "back on the disk", "cut on the disk"] {
        let n = net();
        let c = n.clone("c", false, &[]);
        let log = log_of(&n, false);
        let was = fs::read_to_string(c.root.join(&log)).unwrap();
        let (cut, _) = was.trim_end().rsplit_once('\n').unwrap();
        let more = |word: &str| format!("{was}{{\"text\":\"{word}\"}}\n");
        match how {
            "staged" => put(&c.root, &log, &more("first")),
            "on the disk" => {
                put(&c.root, &log, &more("first"));
                c.git(&["add", &log]);
                put(&c.root, &log, &was);
                n.first_writes("three.md");
            }
            "back on the disk" => fs::remove_file(c.root.join(&log)).unwrap(),
            _ => put(&c.root, &log, &format!("{cut}\n")),
        }
        let all = c.run(&["sync"], "").all();
        assert!(all.contains("If the command changes nothing, the file"), "{how}: {all}");
        let command = all.split('`').skip(1).step_by(2).find(|p| p.contains("restore --source"));
        let command = command.unwrap_or_else(|| panic!("{how}: {all}")).to_string();
        if how == "staged" {
            put(&c.root, &log, &more("second"));
            c.git(&["add", &log]);
            put(&c.root, &log, &more("first"));
        } else {
            put(&c.root, &log, &more("second"));
        }
        let index = || c.git(&["show", &format!(":{log}")]);
        let before = (fs::read_to_string(c.root.join(&log)).unwrap(), index());
        let done = std::process::Command::new("sh").args(["-c", &command]).output().unwrap();
        assert!(!done.status.success(), "{how}: {command}");
        assert_eq!((fs::read_to_string(c.root.join(&log)).unwrap(), index()), before, "{how}: {command}");
        // The next one leads on.
        let all = c.run(&["sync"], "").all();
        let command = all.split('`').skip(1).step_by(2).find(|p| p.contains("restore --source")).unwrap();
        run_printed(&c.root, command);
        assert_eq!(fs::read_to_string(c.root.join(&log)).unwrap(), was, "{how}");
    }
}

/// The printed command for a log that a sync without the key leaves out, run as it stands, and the sync behind it.
fn leads_on(sync: &dyn Fn() -> Out, root: &Path, what: &str) {
    let o = sync();
    assert!(o.code == 0 && o.all().contains("cannot write the log"), "{what}: {}", o.all());
    let all = o.all();
    let commands: Vec<&str> = all.split('`').skip(1).step_by(2).filter(|p| p.contains("git -C")).collect();
    assert!(!commands.is_empty(), "{what}: {all}");
    for command in commands {
        run_printed(root, command);
    }
    let again = sync();
    assert!(again.code == 0 && !again.all().contains("cannot write the log"), "{what}: {all}: {}", again.all());
}

/// The first sync of a repository without a commit, and no key: the logs are left out, and each command leads on.
#[test]
fn a_repository_without_a_commit_leaves_the_logs_out() {
    for staged in [false, true] {
        let fx = Fx::light_intent();
        let tmp = tempfile::tempdir().unwrap();
        git(tmp.path(), &["init", "--bare", "-q", "-b", "main", "bare.git"]);
        fs::remove_dir_all(fx.root.join(".git")).unwrap();
        git(&fx.root, &["init", "-q", "-b", "main"]);
        git(&fx.root, &["remote", "add", "origin", tmp.path().join("bare.git").to_str().unwrap()]);
        git(&fx.root, &["config", "branch.main.remote", "origin"]);
        git(&fx.root, &["config", "branch.main.merge", "refs/heads/main"]);
        if staged {
            git(&fx.root, &["add", "factory"]);
        }
        fs::remove_file(fx.state_dir().join("key")).unwrap();
        // The human is asked first. Words that nobody typed are no yes, also on a machine without the key.
        assert!(fx.bf(&["sync"]).stderr.contains("yes or no"));
        assert_eq!(fx.bf(&["sync", "--send", "yes", "--quote", "yes"]).code, 2);
        fx.may_go_to(tmp.path().join("bare.git").to_str().unwrap());
        leads_on(&|| fx.bf(&["sync"]), &fx.root, &format!("staged {staged}"));
    }
}

/// `git add -N` announces a new log and stages no text of it. Another mode alone is staged too.
#[test]
fn an_announced_log_and_one_with_another_mode_go_back() {
    for announced in [true, false] {
        let n = net();
        let c = n.clone("c", false, &[]);
        let log = log_of(&n, announced);
        let was = fs::read_to_string(c.root.join(&log)).unwrap_or_default();
        put(&c.root, &log, &format!("{was}{{\"mine\":1}}\n"));
        match announced {
            true => drop(c.git(&["add", "-N", &log])),
            false => drop(c.git(&["update-index", "--chmod=+x", &log])),
        }
        leads_on(&|| c.run(&["sync"], ""), &c.root, &format!("announced {announced}"));
        assert_eq!(fs::read_to_string(c.root.join(&log)).unwrap_or_default(), was, "{announced}");
    }
}

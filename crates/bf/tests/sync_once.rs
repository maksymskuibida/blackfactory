//! A receipt or a piece of evidence that was changed or removed after the engine wrote it: `bf sync` sends nothing until
//! it is back, or until the human let it go.

use crate::common;
use crate::parts::{in_parts, Part};
use common::*;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

pub struct Net {
    pub fx: Fx,
    _tmp: tempfile::TempDir,
    /// Dropped last: the place of the kept start.
    _place: Option<std::sync::Arc<Flock>>,
}

/// A project with a remote, a failed run as a receipt, and a kept file. `sent` tells whether a sync carried them.
pub fn net(sent: bool) -> Net {
    let name = if sent { "sync_once::net, sent" } else { "sync_once::net" };
    let (fx, tmp) = kept_start(name, &|| {
        let n = new_net(sent);
        (n.fx, Some(n._tmp))
    });
    Net { _place: fx.place(), fx, _tmp: tmp.unwrap() }
}

/// The same, built through every call.
fn new_net(sent: bool) -> Net {
    let fx = Fx::light_intent();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "bare.git"]);
    git(&fx.root, &["add", "-A"]);
    git(&fx.root, &["commit", "-q", "-m", "all"]);
    git(&fx.root, &["branch", "-M", "main"]);
    let bare = tmp.path().join("bare.git");
    git(&bare, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    git(&fx.root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&fx.root, &["push", "-q", "-u", "origin", "main"]);
    let n = Net { fx, _tmp: tmp, _place: None };
    n.ok(&["sync"]);
    registered(&n.fx.project(), "false", &["false"]);
    n.ok(&["duty", "add", "tests", "--for", "everyone", "--proof", "check", "--why", "They pass", "--check", "false"]);
    n.ok(&["duty", "run", "tests"]);
    n.ok(&["duty", "add", "shot", "--for", "everyone", "--proof", "evidence", "--why", "It is seen"]);
    fs::write(n.fx.root.join("shot.txt"), "seen\n").unwrap();
    n.ok(&["duty", "prove", "shot", "--file", "shot.txt"]);
    if sent {
        n.ok(&["sync"]);
    }
    n
}

impl Net {
    /// The product file that the evidence was made of. No sync sends it.
    fn push_the_shot(&self) {
        git(&self.fx.root, &["add", "shot.txt"]);
        git(&self.fx.root, &["commit", "-q", "-m", "the shot"]);
        git(&self.fx.root, &["push", "-q", "origin", "HEAD:main"]);
    }

    fn ok(&self, args: &[&str]) -> Out {
        let o = self.fx.bf(args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        o
    }

    fn no(&self, args: &[&str]) -> String {
        let o = self.fx.bf(args);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert_four_parts(&o.all());
        o.all()
    }

    /// In the session in which the human writes.
    fn let_go(&self, quote: &str) -> Out {
        self.let_go_of("first/rc-00001", quote)
    }

    fn let_go_of(&self, name: &str, quote: &str) -> Out {
        let args = ["sync", "--let-go", name, "--quote", quote];
        let session = ("BF_SESSION", "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab");
        self.fx.bf_env(&self.fx.root, &args, "", &[session])
    }

    fn one(&self, folder: &str, ends: &str) -> PathBuf {
        let dir = self.fx.project().layout.intent_git().join(folder);
        let all = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path());
        let mut all = all.filter(|p| p.to_string_lossy().ends_with(ends));
        all.next().unwrap()
    }

    fn receipt(&self) -> PathBuf {
        self.one("receipts", "rc-00001.toml")
    }

    fn evidence(&self) -> PathBuf {
        self.one("evidence", "shot.txt")
    }

    fn remote_head(&self) -> String {
        git(&self.fx.root, &["ls-remote", "origin", "main"])
    }
}

/// The git command that the "no" prints for a name.
fn command_for(no: &str, name: &str) -> String {
    let line = no.lines().find(|l| l.contains(&format!("To put first/{name} back")));
    let line = line.unwrap_or_else(|| panic!("{no}"));
    line.split('`').nth(1).unwrap().to_string()
}

fn shell(line: &str) {
    let done = std::process::Command::new("sh").args(["-c", line]).output();
    let done = done.unwrap();
    assert!(done.status.success(), "{line}: {done:?}");
}

#[test]
fn a_receipt_that_was_changed_or_removed_stops_the_sync_until_it_is_back() {
    for gone in [false, true] {
        let n = net(true);
        let (file, before) = (n.receipt(), n.remote_head());
        let was = fs::read_to_string(&file).unwrap();
        match gone {
            true => fs::remove_file(&file).unwrap(),
            false => fs::write(&file, "x [").unwrap(),
        }
        let no = n.no(&["sync"]);
        assert!(no.contains("a failed run of `tests`"), "{no}");
        assert!(no.contains(if gone { "rc-00001 is gone" } else { "rc-00001 was changed" }), "{no}");
        assert_eq!(n.remote_head(), before);
        shell(&command_for(&no, "rc-00001"));
        assert_eq!(fs::read_to_string(&file).unwrap(), was);
        // The text that stood there is kept.
        let kept = crate::sync_remote::kept_copies(&n.fx.root);
        assert_eq!(kept.concat(), if gone { "" } else { "x [" });
        n.ok(&["sync"]);
    }
}

#[test]
fn a_kept_file_that_was_changed_stops_the_sync_and_both_kinds_are_named_at_once() {
    let n = net(true);
    let kept = n.evidence();
    let name = kept.file_name().unwrap().to_string_lossy().to_string();
    fs::write(&kept, "another\n").unwrap();
    fs::remove_file(n.receipt()).unwrap();
    let no = n.no(&["sync"]);
    assert!(no.contains(&format!("{name} was changed")), "{no}");
    assert!(no.contains("rc-00001 is gone"), "{no}");
    shell(&command_for(&no, &name));
    shell(&command_for(&no, "rc-00001"));
    n.ok(&["sync"]);
}

/// Somebody committed the change with plain git, before or after the file was sent.
#[test]
fn a_change_in_a_commit_that_was_not_sent_is_found_too() {
    for sent in [true, false] {
        let n = net(sent);
        n.push_the_shot();
        git(&n.fx.root, &["add", "-A"]);
        git(&n.fx.root, &["commit", "-q", "--allow-empty", "-m", "as it was"]);
        fs::write(n.receipt(), "x [").unwrap();
        git(&n.fx.root, &["commit", "-q", "-a", "-m", "changed"]);
        let before = n.remote_head();
        let no = n.no(&["sync"]);
        assert!(no.contains("a failed run of `tests`"), "{no}");
        assert_eq!(n.remote_head(), before);
        shell(&command_for(&no, "rc-00001"));
        n.ok(&["sync"]);
        assert_ne!(n.remote_head(), before);
    }
}

/// The name of the receipt with its intent, and the sentence that lets it go.
const RC: &str = "first/rc-00001";
const GO: &str = "first/rc-00001 can go.";

#[test]
fn a_file_goes_only_on_a_sentence_that_says_that_and_nothing_else() {
    let n = net(true);
    // Nothing is wrong with it yet.
    n.fx.human(GO);
    assert!(n.let_go(GO).all().contains("no receipt"));
    fs::remove_file(n.receipt()).unwrap();
    // The words are older than the loss, or than this machine's telling of it.
    let early = n.let_go(GO);
    assert_eq!(early.code, 2);
    assert!(early.all().contains("before this machine said"), "{}", early.all());
    n.no(&["sync"]);
    assert!(n.let_go(GO).all().contains("before this machine said"));
    for words in [
        "Go on.",
        "rc-00001 can go.",
        "Can first/rc-00001 go?",
        "first/rc-00001 can go, but not now",
        "Keep first/rc-00001",
        "first/rc-00001 should go in again.",
        "first/rc-00001 must go in the sync unchanged",
        "first/rc-00001 may go to production as the engine wrote it",
        "It is a mistake that first/rc-00001 can go",
        "I wonder why first/rc-00001 can go missing",
        "first/rc-00002 and first/rc-00001 can go.",
        "Drop first/rc-00001 and first/shot-1-a.txt",
        "It is false to say\nfirst/rc-00001 can go.",
        "Ask Sam first. first/rc-00001 can go.",
        "first/rc-00001 can go \u{1f44e}",
        "first/rc-00001 can go. \u{274c}",
        "\u{274c} first/rc-00001 can go",
        "> first/rc-00001 can go",
        "~~first/rc-00001 can go~~",
        "first/rc-00001 can go. That is what the other one wrote.",
    ] {
        n.fx.human(words);
        let o = n.let_go(words);
        assert_eq!(o.code, 2, "{words}: {}", o.all());
        assert_four_parts(&o.all());
        assert!(o.all().contains("let first/rc-00001 go with these words"), "{words}: {}", o.all());
    }
    assert_eq!(n.let_go("Nobody said this").code, 2);
    let before = n.remote_head();
    n.fx.human("Thank you. first/shot-1-a.txt can go. Drop first/rc-00001!");
    let o = n.let_go("Drop first/rc-00001!");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("a failed run of `tests`"), "{}", o.stdout);
    assert_ne!(n.remote_head(), before);
    // The word is a sealed line of the intent's log.
    let log = fs::read_to_string(n.fx.project().log_path()).unwrap();
    let line = log.lines().find(|l| l.contains("once.let_go")).unwrap();
    let line: Value = serde_json::from_str(line).unwrap();
    assert_eq!((&line["name"], &line["state"]), (&RC.into(), &"gone".into()));
    assert_eq!(line["word"]["quote"], "Drop first/rc-00001!");
    n.ok(&["log", "--verify"]);
    n.ok(&["sync"]);
}

#[test]
fn a_file_that_was_let_go_and_changes_again_needs_another_word() {
    let n = net(true);
    fs::write(n.receipt(), "x [").unwrap();
    n.no(&["sync"]);
    n.fx.human(GO);
    assert_eq!(n.let_go(GO).code, 0);
    for text in ["y [", "z ["] {
        let before = n.remote_head();
        fs::write(n.receipt(), text).unwrap();
        // The old word, before and after the sync said that the file is another one again.
        assert_eq!(n.let_go(GO).code, 2);
        let no = n.no(&["sync"]);
        assert!(no.contains("first/rc-00001 was changed"), "{no}");
        assert_eq!(n.let_go(GO).code, 2);
        assert_eq!(n.remote_head(), before);
        n.fx.human(GO);
        let o = n.let_go(GO);
        assert_eq!(o.code, 0, "{}", o.all());
    }
}

/// The word names the intent, so it lets nothing go of another one.
#[test]
fn two_receipts_of_one_number_have_two_names() {
    let n = net(true);
    n.fx.human("I want beta.");
    n.ok(&["intent", "new", "beta", "--quote", "I want beta."]);
    let beta = n.fx.project().with_intent("default", "beta").unwrap();
    registered(&beta, "true", &["true"]);
    n.ok(&["duty", "add", "lint", "--for", "everyone", "--proof", "check", "--why", "Clean", "--check", "true", "--intent", "beta"]);
    n.ok(&["duty", "run", "lint", "--intent", "beta"]);
    n.ok(&["sync"]);
    let beta = n.fx.root.join("factory/spaces/default/intents/beta/receipts/rc-00001.toml");
    fs::remove_file(&beta).unwrap();
    fs::remove_file(n.receipt()).unwrap();
    let no = n.no(&["sync"]);
    assert!(no.contains("beta/rc-00001 is gone. It held a run of `lint` that passed"), "{no}");
    n.fx.human("beta/rc-00001 can go");
    assert_eq!(n.let_go("beta/rc-00001 can go").code, 2);
    // It lets the one go, and the sync still stops for the other.
    let o = n.let_go_of("beta/rc-00001", "beta/rc-00001 can go");
    assert_eq!(o.code, 2);
    assert!(o.stdout.contains("beta/rc-00001 is let go"), "{}", o.all());
    assert!(o.stderr.contains("first/rc-00001 is gone"), "{}", o.all());
    assert!(!o.stderr.contains("beta/rc-00001"), "{}", o.all());
}

/// A merge shows its own changes in no plain list of commits.
#[test]
fn a_change_that_a_merge_made_is_found() {
    for gone in [false, true] {
        let n = net(true);
        let root = &n.fx.root;
        git(root, &["checkout", "-q", "-b", "side"]);
        fs::write(root.join("side.txt"), "side").unwrap();
        git(root, &["add", "side.txt"]);
        git(root, &["commit", "-q", "-m", "side"]);
        git(root, &["checkout", "-q", "main"]);
        git(root, &["merge", "-q", "--no-ff", "--no-commit", "side"]);
        match gone {
            true => fs::remove_file(n.receipt()).unwrap(),
            false => fs::write(n.receipt(), "x [").unwrap(),
        }
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "merged"]);
        let before = n.remote_head();
        let no = n.no(&["sync"]);
        assert!(no.contains(RC), "{no}");
        assert_eq!(n.remote_head(), before);
    }
}

/// A merge of the remote's branch that leaves out a receipt which only the remote had.
#[test]
fn a_receipt_of_the_remote_that_a_merge_drops_is_found() {
    let n = net(false);
    let root = &n.fx.root;
    let file = n.receipt();
    let start = git(root, &["rev-parse", "HEAD"]).trim().to_string();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "from there"]);
    git(root, &["push", "-q", "origin", "main"]);
    git(root, &["branch", "-q", "there"]);
    // Here nobody has it yet, and the merge takes everything but the receipt.
    git(root, &["checkout", "-q", "-B", "main", &start]);
    git(root, &["branch", "-q", "--set-upstream-to=origin/main"]);
    fs::write(root.join("here.txt"), "here").unwrap();
    git(root, &["add", "here.txt"]);
    git(root, &["commit", "-q", "-m", "here"]);
    git(root, &["merge", "-q", "--no-ff", "--no-commit", "there"]);
    fs::remove_file(&file).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "merged"]);
    let no = n.no(&["sync"]);
    assert!(no.contains("first/rc-00001 is gone"), "{no}");
}

/// Two machines wrote a receipt under one name. One of the two is lost, and neither goes without a word.
#[test]
fn of_two_receipts_with_one_name_neither_is_lost_without_a_word() {
    for keep_theirs in [false, true] {
        let n = net(false);
        let root = &n.fx.root;
        let file = n.receipt();
        let ours = fs::read_to_string(&file).unwrap();
        let theirs = ours.replace("tests", "other");
        let other = n._tmp.path().join("other");
        git(n._tmp.path(), &["clone", "-q", n._tmp.path().join("bare.git").to_str().unwrap(), "other"]);
        let there = other.join(file.strip_prefix(root).unwrap());
        fs::create_dir_all(there.parent().unwrap()).unwrap();
        fs::write(&there, &theirs).unwrap();
        git(&other, &["add", "-A"]);
        git(&other, &["-c", "user.name=O", "-c", "user.email=o@example.invalid", "commit", "-q", "-m", "there"]);
        git(&other, &["push", "-q", "origin", "HEAD:main"]);
        let no = n.no(&["sync"]);
        assert!(no.contains("rc-00001.toml"), "{no}");
        let tip = git(root, &["rev-parse", "origin/main"]).trim().to_string();
        if keep_theirs {
            fs::write(&file, &theirs).unwrap();
        }
        let no = n.no(&["sync", "--solved", &tip]);
        let lost = if keep_theirs { "`tests`" } else { "`other`" };
        assert!(no.contains(RC) && no.contains(lost), "{keep_theirs}: {no}");
        n.fx.human(GO);
        n.let_go(GO);
        n.ok(&["sync", "--solved", &tip]);
        let kept = if keep_theirs { theirs } else { ours };
        let at = format!("origin/main:{}", file.strip_prefix(root).unwrap().display());
        assert_eq!(git(root, &["show", &at]).trim(), kept.trim());
    }
}

/// Without the key nobody can tell whether a line of the log is the engine's.
#[test]
fn a_line_that_nobody_can_check_lets_nothing_go() {
    let n = net(true);
    let p = n.fx.project();
    let rel = p.layout.root_relative(&n.receipt());
    fs::remove_file(n.receipt()).unwrap();
    let forged = format!("{{\"kind\":\"once.let_go\",\"path\":\"{rel}\",\"state\":\"gone\"}}\n");
    let mut log = fs::read_to_string(p.log_path()).unwrap();
    log.push_str(&forged);
    fs::write(p.log_path(), log).unwrap();
    let state = n._tmp.path().join("no-key");
    fs::create_dir_all(&state).unwrap();
    let state = state.to_string_lossy().to_string();
    let o = n.fx.bf_env(&n.fx.root, &["sync", "--intent", "first"], "", &[("BF_STATE_HOME", &state)]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("first/rc-00001 is gone"), "{}", o.all());
}

/// Only what a file says counts, and a link says nothing.
#[test]
fn another_mode_stops_nothing_and_a_link_does() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let n = net(true);
    let file = n.receipt();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    n.ok(&["sync"]);
    let copy = n._tmp.path().join("copy.toml");
    fs::copy(&file, &copy).unwrap();
    fs::remove_file(&file).unwrap();
    symlink(&copy, &file).unwrap();
    assert!(n.no(&["sync"]).contains(RC));
}

/// What a run writes anew beside the receipts is not written once.
#[test]
fn a_new_receipt_and_the_output_of_a_run_stop_nothing() {
    let n = net(true);
    n.ok(&["duty", "run", "tests"]);
    let output = n.one("receipts", ".txt");
    fs::remove_file(output).unwrap();
    n.ok(&["sync"]);
}

/// The engine writes the ignore file of the receipts, so a sync carries it and leaves nothing untracked behind.
#[test]
fn the_ignore_file_of_the_receipts_goes_with_a_sync() {
    let n = net(true);
    let file = n.fx.project().receipts_dir().join(".gitignore");
    let rel = file.strip_prefix(&n.fx.root).unwrap().to_str().unwrap().to_string();
    let sent = git(&n.fx.root, &["show", &format!("origin/main:{rel}")]);
    assert_eq!(sent.trim(), fs::read_to_string(&file).unwrap().trim());
    n.one("receipts", ".txt");
    assert_eq!(git(&n.fx.root, &["status", "--porcelain", "-uall", "factory"]), "");
}

/// The next run takes the number of a receipt that is gone. The word for the old one says nothing of the new one.
#[test]
fn a_new_receipt_with_the_number_of_one_that_was_let_go_needs_its_own_word() {
    let n = net(true);
    fs::remove_file(n.receipt()).unwrap();
    n.no(&["sync"]);
    n.fx.human(GO);
    assert_eq!(n.let_go(GO).code, 0);
    n.ok(&["duty", "run", "tests"]);
    let file = n.receipt();
    n.ok(&["sync"]);
    fs::remove_file(&file).unwrap();
    let before = n.remote_head();
    assert_eq!(n.let_go(GO).code, 2);
    assert!(n.no(&["sync"]).contains("first/rc-00001 is gone"));
    assert_eq!(n.let_go(GO).code, 2);
    assert_eq!(n.remote_head(), before);
    n.fx.human(GO);
    assert_eq!(n.let_go(GO).code, 0);
    assert_ne!(n.remote_head(), before);
}

/// A word counts once: for the change that this machine told of, and until the file is back.
#[test]
fn a_file_that_was_put_back_needs_a_new_word_to_go_again() {
    for used in [false, true] {
        let n = net(true);
        let was = fs::read_to_string(n.receipt()).unwrap();
        let file = n.receipt();
        fs::remove_file(&file).unwrap();
        n.no(&["sync"]);
        n.fx.human(GO);
        if used {
            assert_eq!(n.let_go(GO).code, 0);
        }
        fs::write(&file, &was).unwrap();
        n.ok(&["sync"]);
        fs::remove_file(&file).unwrap();
        let before = n.remote_head();
        assert_eq!(n.let_go(GO).code, 2, "{used}");
        assert!(n.no(&["sync"]).contains("first/rc-00001 is gone"), "{used}");
        assert_eq!(n.let_go(GO).code, 2, "{used}");
        assert_eq!(n.remote_head(), before);
        n.fx.human(GO);
        assert_eq!(n.let_go(GO).code, 0, "{used}");
    }
}

/// Neither branch was sent, and each wrote a receipt of one name before somebody merged them.
#[test]
fn of_two_branches_that_met_here_the_text_that_a_merge_left_out_is_found() {
    for keep_first in [true, false] {
        let n = net(true);
        n.push_the_shot();
        let root = &n.fx.root;
        let first = n.receipt();
        let second = first.with_file_name("rc-00002.toml");
        let text = |check: &str| fs::read_to_string(&first).unwrap().replace("tests", check);
        let commit = |check: &str| {
            fs::write(&second, text(check)).unwrap();
            git(root, &["add", "-A"]);
            git(root, &["commit", "-q", "-m", check]);
        };
        git(root, &["checkout", "-q", "-b", "side"]);
        commit("older");
        git(root, &["checkout", "-q", "main"]);
        fs::write(n.fx.project().records_dir().join("here.md"), "here").unwrap();
        commit("newer");
        let strategy = if keep_first { "theirs" } else { "ours" };
        git(root, &["merge", "-q", "--no-ff", "-X", strategy, "-m", "merged", "side"]);
        let kept = if keep_first { "older" } else { "newer" };
        assert_eq!(fs::read_to_string(&second).unwrap(), text(kept));
        let before = n.remote_head();
        let no = n.no(&["sync"]);
        let lost = if keep_first { "`newer`" } else { "`older`" };
        assert!(no.contains("first/rc-00002 was changed") && no.contains(lost), "{keep_first}: {no}");
        assert_eq!(n.remote_head(), before);
        let words = "first/rc-00002 can go";
        n.fx.human(words);
        let o = n.let_go_of("first/rc-00002", words);
        assert_eq!(o.code, 0, "{}", o.all());
    }
}

/// A machine with a commit of its own pulls what was let go elsewhere. It touched no receipt, so nobody is asked again.
#[test]
fn what_was_let_go_elsewhere_asks_nobody_after_a_pull() {
    for (gone, pull) in [(true, "--no-rebase"), (false, "--no-rebase"), (true, "--rebase")] {
        let n = net(false);
        let other = n._tmp.path().join("other");
        git(n._tmp.path(), &["clone", "-q", n._tmp.path().join("bare.git").to_str().unwrap(), "other"]);
        git(&other, &["config", "user.name", "O"]);
        git(&other, &["config", "user.email", "o@example.invalid"]);
        let app = n.fx.project().records_dir().join("app.md");
        let app = app.strip_prefix(&n.fx.root).unwrap().to_str().unwrap();
        fs::create_dir_all(other.join(app).parent().unwrap()).unwrap();
        fs::write(other.join(app), "app").unwrap();
        git(&other, &["add", app]);
        git(&other, &["commit", "-q", "-m", "app"]);
        n.ok(&["sync"]);
        git(&other, &["pull", "-q", pull]);
        match gone {
            true => fs::remove_file(n.receipt()).unwrap(),
            false => fs::write(n.receipt(), "x [").unwrap(),
        }
        n.no(&["sync"]);
        n.fx.human(GO);
        assert_eq!(n.let_go(GO).code, 0);
        git(&other, &["pull", "-q", pull]);
        let o = n.fx.bf_env(&other, &["sync", "--intent", "first"], "", &[]);
        assert!(!o.all().contains(RC), "{gone} {pull}: {}", o.all());
        assert_eq!(o.code, 0, "{gone} {pull}: {}", o.all());
    }
}

/// Another text in the index than on the disk, and git told not to look there.
fn staged(n: &Net, how: &str) {
    let (file, was) = (n.receipt(), fs::read_to_string(n.receipt()).unwrap());
    fs::write(&file, "x [").unwrap();
    git(&n.fx.root, &["add", "-A"]);
    fs::write(&file, was).unwrap();
    git(&n.fx.root, &["update-index", how, file.to_str().unwrap()]);
}

/// The folder of the receipts as a repository of its own, staged as one and not committed.
fn apart(n: &Net) {
    let folder = n.receipt().parent().unwrap().to_path_buf();
    git(&folder, &["init", "-q"]);
    git(&folder, &["add", "-A"]);
    git(&folder, &["-c", "user.name=O", "-c", "user.email=o@example.invalid", "commit", "-q", "-m", "apart"]);
    let folder = folder.to_str().unwrap();
    git(&n.fx.root, &["rm", "-r", "-q", "--cached", folder]);
    git(&n.fx.root, &["add", folder]);
}

/// The push sends what the commit holds, and not what lies on the disk.
fn finds_what_only_the_commit_has(part: Part) {
    type Harm = fn(&Net);
    let commit = |n: &Net| {
        git(&n.fx.root, &["commit", "-q", "-m", "by hand"]);
    };
    let ignored: Harm = |n| {
        git(&n.fx.root, &["rm", "-q", "--cached", n.receipt().to_str().unwrap()]);
        fs::write(n.fx.root.join(".git/info/exclude"), "rc-*.toml\n").unwrap();
    };
    let linked: Harm = |n| {
        let folder = n.receipt().parent().unwrap().to_path_buf();
        fs::rename(&folder, folder.with_file_name("receipts-real")).unwrap();
        std::os::unix::fs::symlink("receipts-real", &folder).unwrap();
        git(&n.fx.root, &["add", "-A"]);
    };
    let unseen: Harm = |n| {
        let (file, was) = (n.receipt(), fs::read_to_string(n.receipt()).unwrap());
        fs::write(&file, "x [").unwrap();
        git(&n.fx.root, &["commit", "-q", "-a", "-m", "changed"]);
        fs::write(&file, was).unwrap();
        git(&n.fx.root, &["update-index", "--assume-unchanged", file.to_str().unwrap()]);
    };
    let assumed: Harm = |n| staged(n, "--assume-unchanged");
    let skipped: Harm = |n| staged(n, "--skip-worktree");
    let nested: Harm = apart;
    for (name, harm, by_hand, said) in part.cells([
        ("assumed", assumed, false, "was changed"),
        ("skipped", skipped, false, "was changed"),
        ("nested", nested, false, "is gone"),
        ("ignored", ignored, true, "is gone"),
        ("ignored", ignored, false, "is gone"),
        ("linked", linked, true, "is gone"),
        ("linked", linked, false, "is gone"),
        ("unseen", unseen, false, "was changed"),
    ]) {
        let n = net(true);
        harm(&n);
        if by_hand {
            commit(&n);
        }
        let before = n.remote_head();
        let no = n.no(&["sync"]);
        assert!(no.contains(RC) && no.contains(said), "{name} {by_hand}: {no}");
        assert_eq!(n.remote_head(), before, "{name}");
        // The printed command puts it back.
        let m = net(true);
        harm(&m);
        if by_hand {
            commit(&m);
        }
        shell(&command_for(&m.no(&["sync"]), "rc-00001"));
        let after = m.fx.bf(&["sync"]);
        assert!(!after.all().contains(RC), "{name} {by_hand}: {}", after.all());
        let at = format!("origin/main:{}", m.receipt().strip_prefix(&m.fx.root).unwrap().display());
        assert!(git(&m.fx.root, &["show", &at]).contains("tests"), "{name}");
        // The human can let it go like any other.
        n.fx.human(GO);
        let o = n.let_go(GO);
        assert!(o.stdout.contains("first/rc-00001 is let go"), "{name} {by_hand}: {}", o.all());
        assert!(!o.stderr.contains(RC), "{name} {by_hand}: {}", o.all());
    }
}

in_parts! {
    a_change_that_only_the_commit_has_is_found [a b c d] => finds_what_only_the_commit_has;
}

#[test]
fn a_receipt_in_a_repository_of_its_own_comes_back_with_the_printed_command() {
    let n = net(true);
    apart(&n);
    let no = n.no(&["sync"]);
    shell(&command_for(&no, "rc-00001"));
    n.ok(&["sync"]);
}

/// Git is told to look away from a receipt that a commit changed, with the first text staged again. Whatever lies on the
/// disk, the receipt is named, and the printed command brings it back.
#[test]
fn a_receipt_that_git_looks_away_from_is_named_whatever_lies_here() {
    let texts: [Option<&str>; 4] = [Some("x ["), Some("z ["), None, Some("")];
    for how in ["--assume-unchanged", "--skip-worktree"] {
        for text in texts {
            let n = net(true);
            let (file, was) = (n.receipt(), fs::read_to_string(n.receipt()).unwrap());
            fs::write(&file, "x [").unwrap();
            git(&n.fx.root, &["commit", "-q", "-a", "-m", "changed"]);
            fs::write(&file, &was).unwrap();
            git(&n.fx.root, &["add", "--", file.to_str().unwrap()]);
            git(&n.fx.root, &["update-index", how, file.to_str().unwrap()]);
            match text {
                Some("") => {}
                Some(text) => fs::write(&file, text).unwrap(),
                None => fs::remove_file(&file).unwrap(),
            }
            n.ok(&["duty", "add", "more", "--for", "everyone", "--proof", "evidence", "--why", "It goes along"]);
            let before = n.remote_head();
            // With the first text on the disk and in the index, and git told only to assume it, that text is what goes.
            if text == Some("") && how == "--assume-unchanged" {
                n.ok(&["sync"]);
            } else {
                let no = n.no(&["sync"]);
                assert!(no.contains(RC), "{how} {text:?}: {no}");
                assert_eq!(n.remote_head(), before, "{how} {text:?}");
                shell(&command_for(&no, "rc-00001"));
                n.ok(&["sync"]);
            }
            let at = file.strip_prefix(&n.fx.root).unwrap().to_string_lossy().to_string();
            assert_eq!(git(&n.fx.root, &["show", &format!("origin/main:{at}")]).trim(), was.trim(), "{how} {text:?}");
        }
    }
}

impl Net {
    /// The project and the folder of its remote.
    pub fn parts(self) -> (Fx, tempfile::TempDir) {
        (self.fx, self._tmp)
    }
}

/// Another text of the file was staged. The command that puts the file back keeps it first.
#[test]
fn a_staged_text_of_a_receipt_is_kept_before_the_receipt_goes_back() {
    let n = net(true);
    let mut files = vec![n.receipt(), n.evidence()];
    for file in &files {
        fs::write(file, "only staged").unwrap();
        git(&n.fx.root, &["add", "-f", file.to_str().unwrap()]);
        fs::write(file, "on the disk").unwrap();
    }
    let no = n.no(&["sync"]);
    let commands: Vec<&str> = no.split('`').skip(1).step_by(2).filter(|p| p.contains("commit-tree")).collect();
    assert_eq!(commands.len(), 2, "{no}");
    for command in commands {
        shell(command);
    }
    n.ok(&["sync"]);
    let first = git(&n.fx.root, &["for-each-ref", "--format=%(refname)", "refs/heads/kept-*"]);
    let first = first.lines().next().unwrap().to_string();
    for file in files.drain(..) {
        let rel = file.strip_prefix(&n.fx.root).unwrap().to_str().unwrap().to_string();
        assert_eq!(git(&n.fx.root, &["show", &format!("{first}:{rel}")]).trim(), "only staged");
    }
}

/// The receipt was gone at the "no", and somebody wrote or staged one before the command runs.
#[test]
fn a_receipt_that_is_there_again_is_not_written_over() {
    for staged in [false, true] {
        let n = net(true);
        let file = n.receipt();
        fs::remove_file(&file).unwrap();
        let command = command_for(&n.no(&["sync"]), "rc-00001");
        fs::write(&file, "mine").unwrap();
        if staged {
            git(&n.fx.root, &["add", "-f", file.to_str().unwrap()]);
            fs::remove_file(&file).unwrap();
        }
        let done = std::process::Command::new("sh").args(["-c", &command]).output().unwrap();
        assert!(!done.status.success(), "{staged}: {command}");
        let rel = file.strip_prefix(&n.fx.root).unwrap().to_str().unwrap();
        match staged {
            true => assert_eq!(git(&n.fx.root, &["show", &format!(":{rel}")]), "mine"),
            false => assert_eq!(fs::read_to_string(&file).unwrap(), "mine"),
        }
        shell(&command_for(&n.no(&["sync"]), "rc-00001"));
        n.ok(&["sync"]);
    }
}

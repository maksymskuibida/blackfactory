//! What no commit holds, the last lines of the logs and the receipts, has a copy in git's own folder. The commands of git
//! that take it away are run for real, and nothing comes back but on `bf log --bring-back`.

use crate::common::*;
use crate::rebuild::{net, second_intent, three_lines, Machine, Net, TAKE, TAKEN};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

const BACK: &str = "`bf log --bring-back` puts";
const BRING_BACK: [&str; 2] = ["log", "--bring-back"];

/// The copies that grow, by what stands behind the mark of the project in their names.
fn copies(git: &Path) -> Vec<(String, PathBuf)> {
    let all = fs::read_dir(git).unwrap().map(|e| e.unwrap().path());
    let name = |f: &PathBuf| {
        let name = f.file_name()?.to_str()?.strip_prefix("bf-open-")?.to_string();
        Some((name.split_once('-')?.1.to_string(), f.clone()))
    };
    let mut all: Vec<_> = all.filter_map(|f| name(&f)).collect();
    all.sort();
    all
}

fn copy_of(m: &Machine, name: &str) -> Option<String> {
    let all = copies(&m.root.join(".git"));
    let one = all.into_iter().find(|(n, _)| n == name);
    one.map(|(_, file)| fs::read_to_string(file).unwrap())
}

fn read(file: &Path) -> String {
    fs::read_to_string(file).unwrap()
}

fn commit(m: &Machine) {
    git(&m.root, &["add", "-A"]);
    git(&m.root, &["commit", "-q", "-m", "state"]);
}

fn add(m: &Machine, what: &str) {
    m.bf(&["cleanup", "add", "copy", what, "--why", "x"]);
}

/// A sealed receipt, by its id and its file.
fn receipt(m: &Machine, n: &Net) -> PathBuf {
    let p = n.fx.project();
    let v = bf::evidence::write_receipt(&p, json!({"type": "run", "check": "unit", "exit": 0})).unwrap();
    assert!(p.receipts_dir().starts_with(&m.root));
    p.receipts_dir().join(format!("{}.toml", v["id"].as_str().unwrap()))
}
/// Each way in which git takes lines away, and whether a stash holds them afterwards.
const WAYS: [(&[&str], bool); 4] = [
    (&["reset", "-q", "--hard"], false),
    (&["checkout", "-q", "-f", "HEAD", "--", "factory"], false),
    (&["restore", "--staged", "--worktree", "factory"], false),
    (&["stash", "-q", "-u"], true),
];

#[test]
fn lines_that_git_takes_away_come_back_on_the_command_alone() {
    for (way, is_stash) in WAYS {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        commit(&m);
        add(&m, "/tmp/d");
        add(&m, "/tmp/e");
        m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
        let workspace = n.fx.project().workspace_log_path();
        let before = (read(&log), read(&workspace));
        git(&m.root, way);
        let short = read(&log);
        assert!(before.0.starts_with(&short) && before.0 != short, "{way:?}");
        // Every command says it, and none of them puts anything back.
        for args in [&["log", "--verify"][..], &["cleanup", "add", "copy", "/tmp/f", "--why", "x"]] {
            let o = m.run(args, "");
            assert_eq!(o.code, 2, "{way:?}: {}", o.all());
            assert!(o.all().contains("`bf log --bring-back` puts 2"), "{way:?}: {}", o.all());
            assert_eq!(o.all().contains("run `git stash pop` first"), is_stash, "{way:?}: {}", o.all());
            assert_eq!(read(&log), short, "{way:?}");
        }
        let said = m.bf(&BRING_BACK).all();
        assert!(said.contains("2 line(s) are back"), "{way:?}: {said}");
        assert_eq!((read(&log), read(&workspace)), before, "{way:?}");
        m.bf(&["log", "--verify", "--all"]);
        assert!(m.bf(&BRING_BACK).all().contains("nothing to put back"));
        add(&m, "/tmp/f");
    }
}

/// The human does what the line says first.
#[test]
fn after_the_stash_is_popped_nothing_is_said() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    commit(&m);
    add(&m, "/tmp/d");
    let file = receipt(&m, &n);
    let before = read(&log);
    git(&m.root, &["stash", "-q", "-u"]);
    let o = m.run(&["status"], "");
    assert_eq!(o.all().matches("git stash pop").count(), o.all().matches("bf log --bring-back").count(), "{}", o.all());
    assert!(o.stderr.contains("Receipts that this machine wrote are not here"), "{}", o.all());
    git(&m.root, &["stash", "pop", "-q"]);
    let o = m.bf(&["status"]);
    assert!(!o.all().contains("bf log --bring-back"), "{}", o.all());
    assert!(read(&log) == before && file.is_file());
}

#[test]
fn a_receipt_that_git_cleans_away_is_named_in_one_line_and_comes_back() {
    let n = net();
    let m = n.first();
    three_lines(&m);
    let file = receipt(&m, &n);
    let other = receipt(&m, &n);
    let text = read(&file);
    git(&m.root, &["add", "factory/log", "factory/spaces"]);
    git(&m.root, &["commit", "-q", "-m", "logs"]);
    git(&m.root, &["clean", "-fdxq", "factory"]);
    assert!(!file.exists() && !other.exists());
    let o = m.bf(&["status"]);
    let lines: Vec<&str> = o.stderr.lines().filter(|l| l.contains(BACK)).collect();
    assert_eq!(lines.len(), 1, "{}", o.all());
    assert!(lines[0].contains("rc-00001.toml") && lines[0].contains("rc-00002.toml"), "{}", lines[0]);
    // One that lies there already is not written over.
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    fs::write(&other, "mine").unwrap();
    m.bf(&BRING_BACK);
    assert_eq!((read(&file), read(&other)), (text, "mine".to_string()));
    assert!(!m.bf(&["status"]).stderr.contains(BACK));
}

#[test]
fn a_receipt_or_a_line_without_a_good_seal_never_comes_back() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    commit(&m);
    add(&m, "/tmp/d");
    add(&m, "/tmp/e");
    let file = receipt(&m, &n);
    git(&m.root, &["reset", "-q", "--hard"]);
    fs::remove_file(&file).unwrap();
    let short = read(&log);
    for (name, copy) in copies(&m.root.join(".git")) {
        let text = read(&copy);
        let text = match name.ends_with(".toml") {
            true => text.replace("exit = 0", "exit = 1"),
            false => text.replace("/tmp/d", "/tmp/x"),
        };
        fs::write(copy, text).unwrap();
    }
    let no = m.run(&BRING_BACK, "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert_four_parts(&no.stderr);
    assert!(no.stderr.contains("lacks 2 line(s)") && no.stderr.contains("no good seal"), "{}", no.all());
    assert!(read(&log) == short && !file.exists());
    // Nothing promises what does not come.
    assert!(!m.run(&["log", "--verify"], "").stdout.contains(BACK));
}

/// What the state branch holds byte for byte goes, and the last line of it stays so that the next one follows it.
#[test]
fn a_copy_goes_once_a_commit_holds_it() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    receipt(&m, &n);
    let name = "default.first.events.jsonl";
    let held = copy_of(&m, name).unwrap();
    assert!(read(&log).ends_with(&held));
    assert!(copy_of(&m, "default.first.rc-00001.toml").is_some());
    commit(&m);
    add(&m, "/tmp/d");
    let text = copy_of(&m, name).unwrap();
    assert_eq!(text.lines().count(), 2, "{text}");
    assert!(read(&log).ends_with(&text));
    assert!(copy_of(&m, "default.first.rc-00001.toml").is_none());
    n.sync();
    assert_eq!(copy_of(&m, name).unwrap().lines().count(), 1);
    // The next line goes behind the one that stayed.
    add(&m, "/tmp/e");
    assert_eq!(copy_of(&m, name).unwrap().lines().count(), 2);
}

/// Another engine, or a plain `git pull`, wrote lines that the copy lacks: it is made again from the log.
#[test]
fn a_copy_that_missed_lines_is_made_again() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    let file = copies(&m.root.join(".git")).into_iter().find(|(n, _)| n == "default.first.events.jsonl").unwrap().1;
    for broken in ["", "{\"half", "no line\n"] {
        fs::write(&file, broken).unwrap();
        add(&m, "/tmp/d");
        let (copy, log) = (read(&file), read(&log));
        assert!(log.ends_with(&copy) && copy.contains("/tmp/d"), "{broken}: {copy}");
    }
}

/// Lines that the log lost and that are in no other place are never written over.
#[test]
fn a_copy_with_lines_that_the_log_lacks_gets_a_name_of_its_own() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    let file = copies(&m.root.join(".git")).into_iter().find(|(n, _)| n == "default.first.events.jsonl").unwrap().1;
    let lost = read(&log).replace("\"h\":\"", "\"h\":\"0");
    fs::write(&file, &lost).unwrap();
    let said = m.bf(&["cleanup", "add", "copy", "/tmp/d", "--why", "x"]).stderr;
    let hash = bf::util::sha256_hex(lost.as_bytes());
    let name = format!("bf-kept-{}-events.jsonl", &hash[..8]);
    assert!(said.contains(&name), "{said}");
    assert_eq!(read(&m.root.join(".git").join(name)), lost);
    assert!(read(&file).contains("/tmp/d"));
}

#[test]
fn a_log_that_the_human_takes_as_it_stands_loses_the_copy() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    commit(&m);
    add(&m, "/tmp/d");
    let file = receipt(&m, &n);
    git(&m.root, &["reset", "-q", "--hard"]);
    fs::remove_file(&file).unwrap();
    m.run(&["hooks", "remove", "nope"], "");
    m.human(TAKEN);
    m.bf(&TAKE);
    assert!(!m.bf(&["status"]).all().contains(BACK));
    assert!(m.bf(&BRING_BACK).all().contains("nothing to put back"));
    assert!(!read(&log).lines().any(|l| l.contains("\"cleanup.added\"") && l.contains("/tmp/d")));
    // The log goes on with a copy of its own.
    add(&m, "/tmp/e");
    assert!(read(&log).ends_with(&copy_of(&m, "default.first.events.jsonl").unwrap()));
}

/// After a new key the old lines are of no key here, so nothing fits until the human took the logs.
#[test]
fn lines_of_the_old_key_do_not_come_back_under_a_new_one() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    commit(&m);
    add(&m, "/tmp/d");
    fs::remove_file(n.fx.state_dir().join("key")).unwrap();
    m.bf(&["init", "--new-key"]);
    git(&m.root, &["reset", "-q", "--hard"]);
    let short = read(&log);
    let no = m.run(&BRING_BACK, "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert_eq!(read(&log), short);
    m.run(&["hooks", "remove", "nope"], "");
    m.human(TAKEN);
    m.bf(&TAKE);
    assert!(m.bf(&BRING_BACK).all().contains("nothing to put back"));
}

/// Where no copy can be written every command goes on, and the doctor says it.
#[test]
fn a_copy_that_cannot_be_written_stops_no_command() {
    let n = net();
    let m = n.first();
    three_lines(&m);
    for (_, file) in copies(&m.root.join(".git")) {
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        fs::write(file.join("x"), "x").unwrap();
    }
    add(&m, "/tmp/d");
    m.human("Go on.");
    n.sync();
    let o = m.run(&["doctor"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("cannot be copied into git's own folder"), "{}", o.all());
}

/// The one command is for every log, and for an intent whose whole folder went.
#[test]
fn an_intent_that_no_commit_held_comes_back_with_its_log() {
    let n = net();
    let m = n.first();
    three_lines(&m);
    commit(&m);
    second_intent(&m);
    let log = m.root.join("factory/spaces/default/intents/second/log/events.jsonl");
    let before = read(&log);
    git(&m.root, &["reset", "-q", "--hard"]);
    git(&m.root, &["clean", "-fdq", "factory"]);
    assert!(!log.exists());
    m.bf(&BRING_BACK);
    assert_eq!(read(&log), before);
    m.bf(&["log", "--verify", "--all"]);
}

/// A command in a worktree of the project works on the main checkout, so its copies lie there too.
#[test]
fn a_command_in_a_worktree_keeps_its_copy_at_the_main_checkout() {
    let n = net();
    let m = n.first();
    three_lines(&m);
    let of_main = copies(&m.root.join(".git"));
    let tree = n.tmp.path().join("tree");
    git(&m.root, &["worktree", "add", "-q", tree.to_str().unwrap(), "-b", "side"]);
    let o = n.fx.bf_env(&tree, &["cleanup", "add", "copy", "/tmp/w", "--why", "x"], "", &[
        ("BF_STATE_HOME", m.base.to_str().unwrap()), ("BF_SESSION", crate::rebuild::SESSION),
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(copies(&m.root.join(".git/worktrees/tree")).is_empty());
    let now = copies(&m.root.join(".git"));
    assert_eq!(now.iter().map(|c| &c.0).collect::<Vec<_>>(), of_main.iter().map(|c| &c.0).collect::<Vec<_>>());
    assert!(copy_of(&m, "default.first.events.jsonl").unwrap().contains("/tmp/w"));
}

/// What a commit held is in no copy, so a reset to an older one leaves nothing that fits, and nothing promises it.
#[test]
fn after_a_reset_to_an_older_commit_nothing_is_promised_until_the_newer_one_is_back() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    commit(&m);
    add(&m, "/tmp/d");
    add(&m, "/tmp/e");
    commit(&m);
    add(&m, "/tmp/f");
    let before = read(&log);
    git(&m.root, &["reset", "-q", "--hard", "HEAD~1"]);
    let short = read(&log);
    let said = m.run(&["log", "--verify"], "").all();
    assert!(said.contains("do not bring the log to the last line") && !said.contains(BACK), "{said}");
    assert_eq!(m.run(&BRING_BACK, "").code, 2);
    assert_eq!(read(&log), short);
    git(&m.root, &["reset", "-q", "--hard", "ORIG_HEAD"]);
    m.bf(&BRING_BACK);
    assert_eq!(read(&log), before);
}

/// A link in the place of the copy leads no line into the log or anywhere else.
#[test]
fn a_link_in_the_place_of_a_copy_is_replaced_and_never_written_through() {
    for symbolic in [false, true] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        let file = copies(&m.root.join(".git")).into_iter().find(|(n, _)| n == "default.first.events.jsonl").unwrap().1;
        fs::remove_file(&file).unwrap();
        match symbolic {
            true => std::os::unix::fs::symlink(&log, &file).unwrap(),
            false => fs::hard_link(&log, &file).unwrap(),
        }
        add(&m, "/tmp/d");
        assert!(!file.is_symlink());
        assert_eq!(read(&log).matches("/tmp/d").count(), 1);
        m.bf(&["log", "--verify", "--all"]);
        add(&m, "/tmp/e");
        m.bf(&["log", "--verify", "--all"]);
    }
}

const NAME: &str = "default.first.events.jsonl";

fn file_of(m: &Machine, name: &str) -> PathBuf {
    copies(&m.root.join(".git")).into_iter().find(|(n, _)| n == name).unwrap().1
}

/// Nothing comes back, and nothing says that it would.
fn stays(m: &Machine, log: &Path, why: &str) {
    let short = read(log);
    let said = m.run(&["log", "--verify"], "").all();
    assert!(!said.contains(BACK), "{why}: {said}");
    m.run(&BRING_BACK, "");
    assert_eq!(read(log), short, "{why}");
}

/// A copy from before the taking, as an engine that knows none leaves it or a session puts it back, undoes no taking.
#[test]
fn a_copy_from_before_a_taking_brings_nothing_back_after_it() {
    for again in [false, true] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        commit(&m);
        add(&m, "/tmp/d");
        let file = file_of(&m, NAME);
        let old = read(&file);
        git(&m.root, &["reset", "-q", "--hard"]);
        m.run(&["hooks", "remove", "nope"], "");
        m.human(TAKEN);
        m.bf(&TAKE);
        let taken = read(&log);
        fs::write(&file, &old).unwrap();
        if again {
            // Without the reset the log is whole, and nothing is added to it.
            m.bf(&BRING_BACK);
            assert_eq!(read(&log), taken);
        }
        git(&m.root, &["reset", "-q", "--hard"]);
        stays(&m, &log, "a taking");
        assert!(!read(&log).contains("/tmp/d"));
    }
}

/// The taking itself has a copy too. It left the committed lines as they were, so it comes back whole.
#[test]
fn a_taking_that_no_commit_holds_comes_back() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    commit(&m);
    add(&m, "/tmp/d");
    git(&m.root, &["reset", "-q", "--hard"]);
    m.run(&["hooks", "remove", "nope"], "");
    m.human(TAKEN);
    m.bf(&TAKE);
    let taken = read(&log);
    git(&m.root, &["reset", "-q", "--hard"]);
    m.bf(&BRING_BACK);
    assert_eq!(read(&log), taken);
    m.bf(&["log", "--verify", "--all"]);
}

/// A join gives the lines from here other numbers and seals. The ones from before it have good seals too.
#[test]
fn a_copy_from_before_a_join_brings_nothing_back_after_it() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    n.sync();
    let there = n.cloud("two");
    add(&there, "/tmp/theirs");
    there.bf(&["sync"]);
    add(&m, "/tmp/mine");
    let old = read(&file_of(&m, NAME));
    let before = git(&m.root, &["rev-parse", "HEAD"]);
    n.sync();
    assert!(read(&log).contains("/tmp/theirs"));
    git(&m.root, &["reset", "-q", "--hard", before.trim()]);
    // The lines that the sync itself wrote to the workspace log are in no commit, and they do come back.
    let short = read(&log);
    m.run(&BRING_BACK, "");
    assert_eq!(read(&log), short);
    stays(&m, &log, "a join");
    fs::write(file_of(&m, NAME), old).unwrap();
    stays(&m, &log, "a join, with the copy from before");
    git(&m.root, &["reset", "-q", "--hard", "origin/main"]);
    m.bf(&BRING_BACK);
    m.bf(&["log", "--verify", "--all"]);
    n.sync();
}

/// The human took the log without the lines. They do not come back behind that word, and it does not count once they did.
#[test]
fn a_word_that_takes_the_short_log_and_the_way_back_exclude_each_other() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    commit(&m);
    add(&m, "/tmp/d");
    let before = read(&log);
    git(&m.root, &["reset", "-q", "--hard"]);
    let short = read(&log);
    m.run(&["hooks", "remove", "nope"], "");
    m.human(TAKEN);
    let no = m.run(&BRING_BACK, "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert_four_parts(&no.stderr);
    assert!(no.stderr.contains("the human took the log") && no.stderr.contains(TAKEN), "{}", no.all());
    assert_eq!(read(&log), short);
    m.human("Do not take the log, bring the lines back.");
    m.bf(&BRING_BACK);
    assert!(read(&log).starts_with(&before));
    let no = m.run(&TAKE, "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert_four_parts(&no.stderr);
    assert!(!read(&log).contains("\"head.accept\""));
    // The same when nothing newer was said and the word lies in the log by now.
    git(&m.root, &["reset", "-q", "--hard"]);
    m.bf(&BRING_BACK);
    let no = m.run(&TAKE, "");
    assert_eq!(no.code, 2, "{}", no.all());
}

/// The word can lie in another log than the one it takes: the messages of a session go where the session works.
#[test]
fn a_word_in_another_log_that_takes_this_one_stops_the_way_back() {
    for short_is_the_workspace in [false, true] {
        let n = net();
        let m = n.first();
        let own = three_lines(&m);
        m.human("Go on.");
        commit(&m);
        let log = match short_is_the_workspace {
            true => n.fx.project().workspace_log_path(),
            false => own.clone(),
        };
        // The session of the word works on no intent, or on the intent while the workspace log is the short one.
        let session = match short_is_the_workspace {
            true => crate::rebuild::SESSION,
            false => "d3333333-3333-4333-8333-333333333333",
        };
        let base = m.base.to_str().unwrap();
        let env = [("BF_STATE_HOME", base), ("BF_SESSION", session)];
        let run = |args: &[&str], stdin: &str| n.fx.bf_env(&m.root, args, stdin, &env);
        let says = |words: &str| {
            let payload = json!({"session_id": session, "cwd": m.root, "hook_event_name": "UserPromptSubmit", "prompt": words});
            let o = run(&["human-turn"], &payload.to_string());
            assert_eq!(o.code, 0, "{}", o.all());
        };
        match short_is_the_workspace {
            true => drop(m.bf(&["hooks", "add", "stop", "--reminder", "Read it."])),
            false => add(&m, "/tmp/d"),
        }
        let before = read(&log);
        git(&m.root, &["reset", "-q", "--hard"]);
        let short = read(&log);
        let told = run(&["hooks", "remove", "nope", "--intent", "first"], "");
        assert!(told.stderr.contains("Everything that is wrong"), "{}", told.all());
        says(TAKEN);
        run(&["status"], "");
        let no = run(&BRING_BACK, "");
        assert_eq!(no.code, 2, "{short_is_the_workspace}: {}", no.all());
        assert!(no.stderr.contains("the human took the log"), "{short_is_the_workspace}: {}", no.all());
        assert_eq!(read(&log), short);
        says("Do not take the log, bring the lines back.");
        let o = run(&BRING_BACK, "");
        assert_eq!(o.code, 0, "{short_is_the_workspace}: {}", o.all());
        assert!(read(&log).starts_with(&before));
    }
}

/// An older engine wrote the last line, so the copy ends before it. The human's word in the copy is named and never deleted.
#[test]
fn a_taking_keeps_the_lines_of_a_copy_that_ends_before_the_last_line() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    commit(&m);
    m.human("No, never delete it.");
    let file = file_of(&m, NAME);
    let old = read(&file);
    assert!(old.contains("never delete it"));
    add(&m, "/tmp/e");
    fs::write(&file, &old).unwrap();
    git(&m.root, &["reset", "-q", "--hard"]);
    let said = m.run(&["log", "--verify"], "");
    let name = file.file_name().unwrap().to_str().unwrap();
    assert!(said.stdout.contains(name) && !said.stdout.contains(BACK), "{}", said.all());
    assert_eq!(m.run(&BRING_BACK, "").code, 2);
    m.human(TAKEN);
    let taken = m.bf(&TAKE);
    assert!(!read(&log).contains("\"No, never delete it.\""));
    let kept = fs::read_dir(m.root.join(".git")).unwrap().map(|e| e.unwrap().path());
    let mut kept = kept.filter(|f| f.file_name().unwrap().to_str().unwrap().starts_with("bf-kept-"));
    let one = kept.find(|f| read(f).contains("No, never delete it.")).expect("the copy is kept");
    assert!(taken.all().contains(one.file_name().unwrap().to_str().unwrap()), "{}", taken.all());
}

/// What the human says in another session is about other work, and it does not set the word aside.
#[test]
fn an_unrelated_no_in_another_session_does_not_free_the_way_back() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    second_intent(&m);
    commit(&m);
    add(&m, "/tmp/d");
    git(&m.root, &["reset", "-q", "--hard"]);
    let short = read(&log);
    m.run(&["hooks", "remove", "nope"], "");
    m.human(TAKEN);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    // The session that works on the second intent.
    let other = "c4444444-4444-4444-8444-444444444444";
    let payload = json!({"session_id": other, "cwd": m.root, "hook_event_name": "UserPromptSubmit",
        "prompt": "No, make the button blue instead."});
    let env = [("BF_STATE_HOME", m.base.to_str().unwrap()), ("BF_SESSION", other)];
    let o = n.fx.bf_env(&m.root, &["human-turn"], &payload.to_string(), &env);
    assert_eq!(o.code, 0, "{}", o.all());
    n.fx.bf_env(&m.root, &["status"], "", &env);
    let second = m.root.join("factory/spaces/default/intents/second/log/events.jsonl");
    assert!(read(&second).contains("make the button blue"));
    for o in [m.run(&BRING_BACK, ""), n.fx.bf_env(&m.root, &BRING_BACK, "", &env)] {
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains("the human took the log"), "{}", o.all());
        assert_eq!(read(&log), short);
    }
    // The word still takes the log.
    m.bf(&TAKE);
}

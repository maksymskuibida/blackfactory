//! T-2: the engine is killed at a named point while it writes (`bf::base::crash`), and what it leaves is read by the
//! ordinary commands. The logs verify, the next command works, and what was finished stands and is not done twice.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
const KILLED: i32 = -1;

/// Runs a command that is killed at this point, and holds that it was.
fn killed_in(fx: &Fx, dir: &Path, at: &str, args: &[&str], stdin: &str) {
    let env = [("BF_CRASH_AT", at), ("BF_TEST_UNTIED", "1"), ("BF_SESSION", SESSION)];
    let o = fx.bf_env(dir, args, stdin, &env);
    assert_eq!(o.code, KILLED, "{at}, {args:?}: {}", o.all());
    assert!(o.stderr.ends_with(&format!("{at}\n")), "{at}, {args:?}: {}", o.all());
}

fn killed(fx: &Fx, at: &str, args: &[&str]) {
    killed_in(fx, &fx.root, at, args, "");
}

/// Every log and every receipt is whole, and the commands that read them work.
fn all_is_well(fx: &Fx, at: &str) {
    for args in [&["log", "--verify", "--all"][..], &["status"], &["next"], &["duty", "list"], &["doctor"]] {
        let o = fx.bf(args);
        assert_eq!(o.code, 0, "{at}, {args:?}: {}", o.all());
    }
}

fn lines(log: &Path) -> Vec<Value> {
    let text = fs::read_to_string(log).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn count(lines: &[Value], kind: &str, field: &str, is: &str) -> usize {
    lines.iter().filter(|l| l["kind"] == kind && l[field] == is).count()
}

fn add(name: &str) -> Vec<&str> {
    vec!["duty", "add", name, "--for", "everyone", "--proof", "check", "--why", "They pass", "--check", "false"]
}

/// An intent with a duty whose check fails, which ran once.
fn with_a_duty() -> Fx {
    let fx = Fx::light_intent();
    registered(&fx.project(), "false", &["false"]);
    fx.must(&add("tests"));
    fx.must(&["duty", "run", "tests"]);
    fx
}

/// Where the line stands once the engine is killed there, whole.
const AFTER_THE_LINE: [&str; 4] = ["log.written", "seal.half", "seal.ready", "seal.moved"];

#[test]
fn a_line_of_an_intents_log_is_there_whole_or_not_at_all() {
    for at in [&["log.before", "log.half"][..], &AFTER_THE_LINE].concat() {
        let fx = with_a_duty();
        killed(&fx, at, &add("more"));
        let is_there = AFTER_THE_LINE.contains(&at);
        let log = fx.project().log_path();
        assert_eq!(count(&lines(&log), "duty.added", "name", "more"), usize::from(is_there), "{at}");
        assert_eq!(fs::read_to_string(&log).unwrap().ends_with('\n'), at != "log.half", "{at}");
        all_is_well(&fx, at);
        // The same command again does what is left to do, and what is done it does not do twice.
        let o = fx.bf(&add("more"));
        assert_eq!(o.code, if is_there { 2 } else { 0 }, "{at}: {}", o.all());
        assert!(!is_there || o.stderr.contains("is set already"), "{at}: {}", o.all());
        fx.must(&["duty", "run", "more"]);
        assert_eq!(count(&lines(&log), "duty.added", "name", "more"), 1, "{at}");
        all_is_well(&fx, at);
    }
}

#[test]
fn a_torn_line_that_is_cut_off_survives_a_second_kill() {
    let fx = with_a_duty();
    killed(&fx, "log.half", &add("more"));
    let log = fx.project().log_path();
    let torn = fs::read(&log).unwrap();
    for at in ["heal.kept", "log.before", "log.half"] {
        killed(&fx, at, &add("more"));
        all_is_well(&fx, at);
    }
    let o = fx.must(&add("more"));
    assert!(o.all().contains("bf-kept-"), "the torn bytes are kept, and it says where: {}", o.all());
    assert_eq!(count(&lines(&log), "duty.added", "name", "more"), 1);
    let kept = fs::read_dir(fx.root.join(".git")).unwrap().flatten().map(|e| e.path());
    let mut kept = kept.filter(|f| f.to_string_lossy().contains("bf-kept-"));
    assert!(kept.any(|f| fs::read(f).unwrap() == torn), "nothing of the log is lost");
    all_is_well(&fx, "after all");
}

/// The prompt hook writes the message into the workspace log. It is there once, whenever the hook is killed.
#[test]
fn a_message_of_the_human_is_in_the_workspace_log_once() {
    for at in [&["log.before", "log.half", "log.tidied"][..], &AFTER_THE_LINE].concat() {
        let fx = with_a_duty();
        let said = |words: &str| {
            json!({"session_id": "0b6f1c3e-aaaa-bbbb-dddd-1234567890ab", "cwd": fx.root,
                "hook_event_name": "UserPromptSubmit", "prompt": words}).to_string()
        };
        killed_in(&fx, &fx.root, at, &["human-turn"], &said("the first message"));
        all_is_well(&fx, at);
        let o = fx.bf_env(&fx.root, &["human-turn"], &said("the second message"), &[("BF_TEST_UNTIED", "1")]);
        assert_eq!(o.code, 0, "{at}: {}", o.all());
        let all = lines(&bf::events::Place::Workspace.log_path(&fx.project()));
        let words: Vec<&str> = all.iter().filter(|l| l["kind"] == "human.turn").filter_map(|l| l["text"].as_str()).collect();
        assert_eq!(words, ["the first message", "the second message"], "{at}");
        all_is_well(&fx, at);
    }
}

/// An approval is the work that nobody may have to do again.
#[test]
fn an_approval_stands_or_can_be_given_again() {
    for at in ["log.before", "log.half", "log.written", "seal.ready", "seal.moved"] {
        let fx = Fx::light_intent();
        let records = fx.project().records_dir();
        fs::create_dir_all(&records).unwrap();
        fs::write(records.join("design.md"), "# Design\n\n- N-1 | promise | It works in a second.\n").unwrap();
        fx.must(&["gate", "open", "plan", "--kind", "design"]);
        fx.must(&["page", "set", "gate-plan", "https://example.com/x"]);
        fx.human("Yes, I approve the plan.");
        let approve = ["word", "--quote", "Yes, I approve the plan", "--gate", "plan"];
        let is_approved = || fx.must(&["gate", "show", "plan", "--json"]).json()["approved"] == true;
        killed(&fx, at, &approve);
        assert_eq!(is_approved(), AFTER_THE_LINE.contains(&at), "{at}");
        all_is_well(&fx, at);
        if !is_approved() {
            fx.must(&approve);
        }
        assert!(is_approved(), "{at}");
        all_is_well(&fx, at);
    }
}

fn receipt(fx: &Fx, n: u32) -> PathBuf {
    fx.project().receipts_dir().join(format!("rc-{n:05}.toml"))
}

fn sound(fx: &Fx) -> Vec<String> {
    let all = bf::evidence::load_receipts(&fx.project()).unwrap();
    all.iter().filter(|r| r.seal_ok).map(|r| r.id().to_string()).collect()
}

#[test]
fn a_receipt_is_there_whole_or_not_at_all() {
    for at in ["receipt.ran", "receipt.half", "receipt.ready", "receipt.placed", "receipt.written"] {
        let fx = with_a_duty();
        let first = fs::read(receipt(&fx, 1)).unwrap();
        killed(&fx, at, &["duty", "run", "tests"]);
        let is_there = ["receipt.placed", "receipt.written"].contains(&at);
        assert_eq!(receipt(&fx, 2).exists(), is_there, "{at}");
        assert_eq!(sound(&fx).len(), 1 + usize::from(is_there), "{at}");
        all_is_well(&fx, at);
        // The next run takes the next free number, and git sees nothing that is no receipt.
        fx.must(&["duty", "run", "tests"]);
        assert_eq!(sound(&fx).len(), 2 + usize::from(is_there), "{at}");
        let seen = git(&fx.root, &["status", "--porcelain", "-uall"]);
        assert!(!seen.contains(".output-"), "{at}: {seen}");
        assert_eq!(fs::read(receipt(&fx, 1)).unwrap(), first, "{at}: the finished one is as it was");
        all_is_well(&fx, at);
    }
}

/// The note beside the checkout of a verification says what that one lacks, and a receipt names it. Half a note would say
/// that less is missing.
#[test]
fn the_note_of_what_a_checkout_lacks_is_whole_or_not_there() {
    let fx = Fx::light_intent();
    registered(&fx.project(), "works", &["true"]);
    let token = crate::verify_receipts::token_of(&fx, 1);
    let run = ["verify", "run", "--token", &token, "works"];
    for at in ["gaps.half", "gaps.ready", "gaps.moved"] {
        killed(&fx, at, &run);
        assert!(sound(&fx).is_empty(), "{at}");
        all_is_well(&fx, at);
    }
    fx.must(&run);
    assert_eq!(sound(&fx), ["rc-00001"]);
    all_is_well(&fx, "after the run");
}

/// A drive that knows no second name for a file. The same points, and the lock that the move needs is let go by a kill.
#[test]
fn a_receipt_is_written_where_a_file_can_have_one_name_alone() {
    let fx = with_a_duty();
    let run = |more: &[(&str, &str)]| {
        let env = [&[("BF_TEST_NO_SECOND_NAMES", "1")], more].concat();
        fx.bf_env(&fx.root, &["duty", "run", "tests"], "", &env)
    };
    for at in ["receipt.half", "receipt.ready", "receipt.placed"] {
        let before = sound(&fx).len();
        assert_eq!(run(&[("BF_CRASH_AT", at)]).code, KILLED);
        assert_eq!(sound(&fx).len(), before + usize::from(at == "receipt.placed"), "{at}");
        all_is_well(&fx, at);
    }
    let o = run(&[]);
    assert!(o.code == 0 && o.stdout.contains("rc-00003"), "{}", o.all());
    // Many at once: each gets a number of its own, and none is written over.
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| assert_eq!(run(&[]).code, 0));
        }
    });
    assert_eq!(sound(&fx).len(), 9);
    all_is_well(&fx, "six at once");
}

/// A folder that takes no file: the command says which file and why, and there is no half receipt.
#[test]
fn a_receipt_that_cannot_be_written_is_said() {
    let fx = with_a_duty();
    let lock = fx.state_dir().join("receipts.lock");
    fs::create_dir(&lock).unwrap();
    let o = fx.bf_env(&fx.root, &["duty", "run", "tests"], "", &[("BF_TEST_NO_SECOND_NAMES", "1")]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("rc-00002.toml") && o.stderr.contains("could not be written"), "{}", o.all());
    assert_eq!(sound(&fx), ["rc-00001"]);
    all_is_well(&fx, "no receipt");
}

/// What an engine before this one could leave: a receipt under its name with nothing in it, or half of it.
#[test]
fn an_unfinished_receipt_of_an_older_engine_goes_by_the_step_that_is_named() {
    for (part, is_sent) in [(0, false), (2, false), (2, true)] {
        let fx = with_a_duty();
        let whole = fs::read(receipt(&fx, 1)).unwrap();
        fs::write(receipt(&fx, 2), &whole[..whole.len() * part / 4]).unwrap();
        if is_sent {
            fx.commit_all("with the unfinished one");
        }
        let verify = || fx.bf(&["log", "--verify", "--all"]);
        let o = verify();
        assert_eq!(o.code, 2, "{}", o.all());
        let step = "bf sync --let-go first/rc-00002 --quote";
        assert!(o.stdout.contains(step) && o.stdout.contains("\"first/rc-00002 can go\""), "{}", o.all());
        // It takes the human's words, and words about this file.
        let let_go = |quote: &str| {
            let args = ["sync", "--let-go", "first/rc-00002", "--quote", quote];
            fx.bf_env(&fx.root, &args, "", &[("BF_SESSION", SESSION)])
        };
        assert_eq!(let_go("first/rc-00002 can go").code, 2);
        fx.human("first/rc-00002 can go");
        let o = let_go("first/rc-00002 can go");
        assert_eq!(o.code, 0, "{}", o.all());
        let o = verify();
        assert!(o.code == 0 && o.stdout.contains("On the human's word"), "{}", o.all());
        fx.must(&["duty", "run", "tests"]);
        assert_eq!(sound(&fx), ["rc-00001", "rc-00003"]);
        // The word is about the file as it was then.
        fs::write(receipt(&fx, 2), "other").unwrap();
        assert_eq!(verify().code, 2);
    }
}

/// Words from before the receipt was left unfinished are not about it, and one that git held whole is no unfinished one.
#[test]
fn a_receipt_that_said_something_once_is_never_called_unfinished() {
    let fx = with_a_duty();
    fx.human("first/rc-00002 can go");
    fs::write(receipt(&fx, 2), "").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    fs::OpenOptions::new().write(true).open(receipt(&fx, 2)).unwrap().set_modified(later).unwrap();
    let args = ["sync", "--let-go", "first/rc-00002", "--quote", "first/rc-00002 can go"];
    let o = fx.bf_env(&fx.root, &args, "", &[("BF_SESSION", SESSION)]);
    assert!(o.code == 2 && o.stderr.contains("before"), "{}", o.all());
    fs::remove_file(receipt(&fx, 2)).unwrap();
    fx.commit_all("the receipt");
    fs::write(receipt(&fx, 1), "").unwrap();
    let is_damaged = || {
        let o = fx.bf(&["log", "--verify", "--all"]);
        assert!(o.code == 2 && o.stdout.contains("cannot be read") && !o.stdout.contains("--let-go"), "{}", o.all());
    };
    is_damaged();
    fx.commit_all("a commit that holds it so changes nothing");
    is_damaged();
}

/// Wherever git holds a whole text of it, and where nobody can say, a receipt is not called unfinished and no word about
/// an unfinished one lets it go.
#[test]
fn a_receipt_that_git_may_hold_whole_is_never_called_unfinished() {
    type Held = fn(&Fx);
    let object = |fx: &Fx| {
        let id = git(&fx.root, &["rev-parse", "HEAD~1"]);
        fx.root.join(".git/objects").join(&id[..2]).join(&id[2..])
    };
    let cases: [(&str, Held); 7] = [
        ("staged alone", |fx| drop(git(&fx.root, &["add", "-A"]))),
        ("on another branch", |fx| {
            git(&fx.root, &["checkout", "-q", "-b", "other"]);
            fx.commit_all("the receipt");
            git(&fx.root, &["checkout", "-q", "main"]);
        }),
        ("in a commit that was taken back", |fx| {
            fx.commit_all("the receipt");
            git(&fx.root, &["reset", "-q", "--hard", "HEAD~1"]);
        }),
        ("in the first commit of all", |fx| {
            git(&fx.root, &["checkout", "-q", "--orphan", "alone"]);
            git(&fx.root, &["config", "log.showRoot", "false"]);
            fx.commit_all("all");
        }),
        ("in a history that is cut short", |fx| {
            fx.must(&["status"]);
            fs::write(fx.root.join(".git/shallow"), git(&fx.root, &["rev-parse", "HEAD"]) + "\n").unwrap();
        }),
        ("where a commit cannot be read", |_| {}),
        ("named by a line of the log", |fx| {
            let line = json!({"n": 1, "items": [{"id": "N-1", "pass": true, "receipts_ok": true, "receipts": ["rc-00001"]}]});
            bf::context::record::append(&fx.project(), "verify.recorded", line).unwrap();
        }),
    ];
    for (which, hold) in cases {
        let fx = with_a_duty();
        hold(&fx);
        if which == "where a commit cannot be read" {
            git(&fx.root, &["commit", "-q", "--allow-empty", "-m", "one more"]);
            fs::remove_file(object(&fx)).unwrap();
        }
        fs::create_dir_all(receipt(&fx, 1).parent().unwrap()).unwrap();
        fs::write(receipt(&fx, 1), "").unwrap();
        let o = fx.bf(&["log", "--verify", "--all"]);
        assert!(o.code == 2 && o.stdout.contains("cannot be read"), "{which}: {}", o.all());
        assert!(!o.all().contains("--let-go"), "{which}: {}", o.all());
        fx.human("first/rc-00001 can go");
        let args = ["sync", "--let-go", "first/rc-00001", "--quote", "first/rc-00001 can go"];
        let o = fx.bf_env(&fx.root, &args, "", &[("BF_SESSION", SESSION)]);
        assert_ne!(o.code, 0, "{which}: {}", o.all());
        assert!(!fx.intent_log_lines().iter().any(|l| l["kind"] == "once.let_go"), "{which}: {}", o.all());
    }
}

/// Each file of a new project is there whole or not at all. Its config file comes last, so an init that is killed before
/// that leaves no project, and the next one makes it.
#[test]
fn a_new_project_holds_no_half_file() {
    let fx = Fx::new();
    let cases = [
        ("workspace.half", "factory/workspace.toml"), ("workspace.ready", "factory/workspace.toml"), ("workspace.moved", ""),
        ("config.half", ""), ("config.ready", ""), ("config.moved", ""), ("key.half", ""), ("key.ready", ""), ("key.moved", ""),
        ("policy.half", "factory/policy.toml"), ("policy.ready", "factory/policy.toml"), ("policy.moved", "factory/policy.md"),
        ("added.half", ""), ("log.before", ""), ("log.half", ""), ("log.written", ""), ("seal.half", ""), ("seal.ready", ""),
        ("seal.moved", ""),
        ("project.ready", ""), ("project.moved", ""),
    ];
    for (i, (at, file)) in cases.into_iter().enumerate() {
        let root = fx.root.parent().unwrap().join(format!("new-{i}"));
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        let init = ["init", "--workspace", "--name", "new"];
        killed_in(&fx, &root, at, &init, "");
        assert!(file.is_empty() || !root.join(file).exists(), "{at}: nothing half made lies in the place");
        assert_eq!(root.join("factory/config.toml").exists(), at == "project.moved", "{at}");
        for args in [&init[..], &["log", "--verify"], &["status"], &["doctor"]] {
            let o = fx.bf_in(&root, args);
            assert_eq!(o.code, 0, "{at}, {args:?}: {}", o.all());
            assert!(!o.all().contains("it is a reader"), "{at}, {args:?}: {}", o.all());
        }
        for made in ["config.toml", "workspace.toml", "policy.toml", "policy.md"] {
            let text = fs::read_to_string(root.join("factory").join(made)).unwrap_or_default();
            assert!(!text.is_empty(), "{at}: {made}");
        }
    }
}

/// A project from before the state folder kept its key in its own folder. That is the only one there is until it stands
/// whole in its new place.
#[test]
fn a_key_that_moves_is_never_lost() {
    for at in ["key.half", "key.ready", "key.moved"] {
        let fx = with_a_duty();
        let old = fx.root.join(".bf/key");
        let key = fs::read_to_string(fx.project().key_path()).unwrap();
        fs::remove_file(fx.project().key_path()).unwrap();
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, &key).unwrap();
        let config = fx.root.join("factory/config.toml");
        let text = fs::read_to_string(&config).unwrap();
        let text: Vec<&str> = text.lines().filter(|l| !l.starts_with("project_id")).collect();
        fs::write(&config, text.join("\n") + "\n").unwrap();
        killed(&fx, at, &["init"]);
        assert_eq!(fs::read_to_string(&old).unwrap(), key, "{at}");
        let new = fx.project().key_path();
        assert_eq!(new.exists(), at == "key.moved", "{at}");
        fx.must(&["init", "--new-key"]);
        assert_eq!(fs::read_to_string(&new).unwrap(), key, "{at}");
    }
}

#[test]
fn the_name_of_the_machine_and_the_list_of_ignored_files_are_whole_or_not_there() {
    let fx = with_a_duty();
    let name = fx.root.join(".bf/machine-id");
    let _ = fs::remove_file(&name);
    let p = fx.project();
    // Any command that writes a line of its own needs the name.
    fs::remove_file(p.key_path()).unwrap();
    let note = ["decision", "add", "--note", "--what", "One table.", "--why", "Less code."];
    killed(&fx, "machine.half", &note);
    assert!(!name.exists());
    fx.must(&note);
    assert_eq!(fs::read_to_string(&name).unwrap().trim().len(), 8);

    let fx = Fx::light_intent();
    registered(&fx.project(), "false", &["false"]);
    fx.must(&add("tests"));
    let ignore = fx.project().receipts_dir().join(".gitignore");
    killed(&fx, "ignore.half", &["duty", "run", "tests"]);
    assert!(!ignore.exists());
    fx.must(&["duty", "run", "tests"]);
    assert_eq!(fs::read_to_string(&ignore).unwrap().lines().count(), 2);
}

/// A machine without the key writes lines of its own. One that is cut off costs itself alone, and the lists say so.
#[test]
fn a_torn_line_of_a_reader_costs_one_line_and_is_named() {
    let fx = with_a_duty();
    fs::remove_file(fx.project().key_path()).unwrap();
    let note = |what: &'static str| ["decision", "add", "--note", "--what", what, "--why", "Less code."];
    fx.must(&note("The first."));
    killed(&fx, "line.half", &note("The torn one."));
    for _ in 0..2 {
        let o = fx.must(&["decision", "list"]);
        assert!(o.stdout.contains("The first.") && !o.stdout.contains("The torn one."), "{}", o.all());
        assert!(o.stdout.contains("Damaged files of lines without a seal"), "{}", o.all());
        fx.must(&note("The next."));
    }
    let read = bf::facts::own_lines::read(&fx.project());
    assert_eq!((read.lines.len(), read.damaged.len()), (3, 1));
}

#[test]
fn a_torn_note_on_a_duty_costs_one_note_and_is_named() {
    let fx = with_a_duty();
    fx.must(&["duty", "add", "shot", "--for", "everyone", "--proof", "evidence", "--why", "It is seen"]);
    fs::remove_file(fx.project().key_path()).unwrap();
    fs::write(fx.root.join("shot.txt"), "seen\n").unwrap();
    let prove = ["duty", "prove", "shot", "--file", "shot.txt"];
    fx.must(&prove);
    let notes = fx.project().layout.intent_bf().join("duties.proved.jsonl");
    killed(&fx, "line.half", &prove);
    fx.must(&prove);
    assert_eq!(lines(&notes).len(), 2, "the torn one alone is lost");
    let o = fx.must(&["duty", "list"]);
    assert!(o.stdout.contains("cannot be read and are passed over: 1."), "{}", o.all());
    assert_eq!(fx.must(&["duty", "list", "--json"]).json()["torn_notes"], 1);
}

#[test]
fn a_torn_notice_of_a_waiting_session_costs_one_notice_and_is_named() {
    let fx = with_a_duty();
    let waits = |words: &str| {
        json!({"session_id": SESSION, "cwd": fx.root, "hook_event_name": "Notification", "message": words}).to_string()
    };
    // The notices are kept while the human is away.
    fx.human("/factory:human-absent");
    let say = |words: &str| {
        let o = fx.bf_stdin(&fx.root, &["hook", "idle"], &waits(words));
        assert_eq!(o.code, 0, "{}", o.all());
    };
    say("the first notice");
    let journal = fx.project().intent_state_file("waits.journal");
    let first = fs::read(&journal).unwrap();
    for cut in [first.len() - 1, 9] {
        // What a kill left: the line without its end, or a part of its time.
        fs::write(&journal, [&first[..], &first[..cut]].concat()).unwrap();
        let shown = |torn: u64, waits: usize| {
            let v = fx.must(&["absent", "status", "--json"]).json();
            assert_eq!((v["torn_waits"].as_u64(), v["waits"].as_array().unwrap().len()), (Some(torn), waits), "{cut}: {v}");
        };
        shown(1, 1);
        say("the next notice");
        // A line that lacked only its end is whole now.
        shown(u64::from(cut == 9), if cut == 9 { 2 } else { 3 });
    }
    assert!(fx.must(&["absent", "status"]).stdout.contains("passed over"));
}

/// The guard notes each pass that waits for its call.
#[test]
fn a_torn_note_of_the_guard_costs_one_note() {
    let fx = with_a_duty();
    fx.human("a word");
    let notes = || {
        let dir = fx.state_dir().join("caller-open");
        let mut files = fs::read_dir(dir).unwrap().flatten().map(|e| e.path());
        files.next().unwrap()
    };
    fx.call_under_way("", &["status"], "");
    let whole = fs::read(notes()).unwrap();
    // One that lacks its end is whole all the same. A torn one is taken out when the guard goes through the notes.
    for (cut, kept) in [(1, 2), (20, 1)] {
        fs::write(notes(), &whole[..whole.len() - cut]).unwrap();
        fx.call_under_way("", &["next"], "");
        let all = fs::read_to_string(notes()).unwrap();
        assert_eq!((all.lines().count(), lines(&notes()).len()), (kept, kept), "{all}");
    }
}

#[test]
fn a_torn_line_of_the_ignored_files_is_followed_by_a_whole_one() {
    let fx = with_a_duty();
    let ignore = fx.root.join(".gitignore");
    fs::write(&ignore, "target/").unwrap();
    killed(&fx, "added.half", &["init"]);
    fx.must(&["init"]);
    let text = fs::read_to_string(&ignore).unwrap();
    assert_eq!((text.lines().next(), text.lines().last()), (Some("target/"), Some(".bf/")), "{text}");
}

/// The switch is no part of a build that is handed out. The test build, which has it, shows that the look finds it.
#[test]
fn a_release_build_has_no_such_switch() {
    let holds = |exe: &Path| {
        let bytes = fs::read(exe).unwrap();
        ["BF_CRASH_AT", "BF_TEST_NO_SECOND_NAMES"].map(|w| bytes.windows(w.len()).any(|x| x == w.as_bytes()))
    };
    assert_eq!(holds(Path::new(bin())), [true; 2]);
    let Some(exe) = std::env::var_os("BF_RELEASE_ARTIFACT") else {
        assert!(std::env::var_os("CI").is_none(), "CI gave no BF_RELEASE_ARTIFACT: nothing would be checked");
        eprintln!("NOT CHECKED: BF_RELEASE_ARTIFACT names no release build");
        return;
    };
    assert_eq!(holds(Path::new(&exe)), [false; 2]);
    for at in ["log.half", "seal.half", "receipt.half"] {
        let fx = with_a_duty();
        for args in [&add("more")[..], &["duty", "run", "more"]] {
            let mut c = hermetic(Command::new(&exe));
            // A release build looks for the session it runs in, so the intent is named.
            c.args(args).args(["--intent", "first"]).current_dir(&fx.root).env("BF_STATE_HOME", &fx.state_base).env("BF_CRASH_AT", at);
            let o = c.stdin(Stdio::null()).output().unwrap();
            assert!(o.status.success(), "{at}, {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        }
        assert_eq!(sound(&fx).len(), 2, "{at}");
        all_is_well(&fx, at);
    }
}

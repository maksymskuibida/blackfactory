//! A copy that was kept of a log is named where it is read, and once.

use crate::common::git;
use crate::rebuild::{net, run_printed_by, second_intent, three_lines, Machine, SESSION, TAKE, TAKEN};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const NAME: &str = "`.git/bf-kept-";

/// A line of the log that was cut short behind its whole lines, as a process that was killed leaves it.
fn tear(log: &Path) {
    let text = fs::read_to_string(log).unwrap();
    fs::write(log, format!("{text}{{\"half")).unwrap();
}

/// What the answer of a hook shows the human.
fn shown(m: &Machine, args: &[&str], payload: Value) -> String {
    let o = m.run(args, &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.stderr.contains(NAME), "{}", o.all());
    let answer: Value = serde_json::from_str(&o.stdout).unwrap_or_default();
    answer["systemMessage"].as_str().unwrap_or("").to_string()
}

#[test]
fn a_command_after_a_restore_names_the_copy_once() {
    for command in [&["status"][..], &["log", "--verify"], &["doctor"]] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        n.sync();
        m.bf(&["cleanup", "add", "copy", "/tmp/not-sent", "--why", "x"]);
        let text = fs::read_to_string(&log).unwrap();
        fs::write(&log, text.replacen('{', "", 1)).unwrap();
        m.human(TAKEN);
        run_printed_by(&m, &m.run(&TAKE, ""), "");
        // The first command says everything that is wrong too, and the next one only its "no".
        for first in [true, false] {
            let said = m.run(command, "").all();
            assert_eq!(said.matches(NAME).count(), 1, "{command:?} {first}: {said}");
            assert_eq!(said.contains("Everything that is wrong"), first, "{command:?}: {said}");
            assert_eq!(said.contains("the copy named above holds lines"), first, "{command:?}: {said}");
        }
        // What was told is kept whole: the taking writes it into the log.
        m.human(TAKEN);
        m.bf(&TAKE);
        assert!(fs::read_to_string(&log).unwrap().contains(NAME), "{command:?}");
    }
}

#[test]
fn a_hook_that_repairs_a_log_shows_the_human_the_copy() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    let base = json!({"session_id": SESSION, "cwd": m.root});
    let with = |more: Value| {
        let mut v = base.clone();
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    let said = with(json!({"hook_event_name": "UserPromptSubmit", "prompt": "Go on."}));
    tear(&log);
    let line = shown(&m, &["human-turn"], said.clone());
    assert_eq!(line.matches(NAME).count(), 1, "{line}");
    assert!(line.contains("factory/log/events.jsonl"), "{line}");
    // Nothing was repaired, so there is nothing to say.
    assert_eq!(shown(&m, &["human-turn"], said), "");
    let picked = with(json!({"hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
        "tool_input": {"questions": [{"question": "Which?", "options": [{"label": "One"}]}]},
        "tool_response": {"answers": {"Which?": "One"}}}));
    tear(&log);
    let line = shown(&m, &["hook", "ask-answer"], picked);
    assert_eq!(line.matches(NAME).count(), 1, "{line}");
}

/// Takes the last line out of a log and leaves a copy of the whole one, as a printed step does. Gives the name of the copy.
fn cut(m: &Machine, log: &Path, name: &str) -> String {
    let text = fs::read_to_string(log).unwrap();
    let name = format!("bf-kept-{name}-events.jsonl");
    fs::write(m.root.join(".git").join(&name), &text).unwrap();
    let (rest, _) = text.trim_end().rsplit_once('\n').unwrap();
    fs::write(log, format!("{rest}\n")).unwrap();
    name
}

const COMMANDS: [&[&str]; 5] = [
    &["status"],
    &["status", "--json"],
    &["log", "--verify"],
    &["log", "--verify", "--json"],
    &["log", "--verify", "--all"],
];

/// With two logs short, "above" could mean either copy, so each log is told with its own.
#[test]
fn with_two_short_logs_each_is_told_with_its_own_copy() {
    for command in COMMANDS {
        let n = net();
        let m = n.first();
        let own = three_lines(&m);
        m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
        let workspace = n.fx.project().workspace_log_path();
        let copies = [cut(&m, &workspace, "11111111"), cut(&m, &own, "22222222")];
        let o = m.run(command, "");
        assert!(!o.all().contains("named above"), "{command:?}: {}", o.all());
        let told = o.stderr.lines().find(|l| l.starts_with("Everything that is wrong"));
        let told = told.unwrap_or_else(|| panic!("{command:?}: {}", o.all()));
        let (first, second) = told.split_once("factory/log/events.jsonl: ").unwrap();
        assert!(first.contains(&copies[0]) && !first.contains(&copies[1]), "{command:?}: {told}");
        assert!(second.contains(&copies[1]) && !second.contains(&copies[0]), "{command:?}: {told}");
    }
}

/// The answer with `--json` goes to a program, so what stands on standard error points at nothing in it.
#[test]
fn standard_error_beside_json_names_the_copy_itself() {
    for command in COMMANDS.iter().filter(|c| c.contains(&"--json")) {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        let copy = cut(&m, &log, "22222222");
        let o = m.run(command, "");
        assert!(o.stdout.contains(&copy), "{command:?}: {}", o.all());
        assert_eq!(o.stderr.matches(&copy).count(), 1, "{command:?}: {}", o.all());
        assert!(!o.stderr.contains("named above"), "{command:?}: {}", o.all());
    }
}

/// A log whose file is gone is told with its copy too, and the taking writes that down.
#[test]
fn a_log_whose_file_is_gone_is_told_with_its_copy() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    n.sync();
    let copy = cut(&m, &log, "22222222");
    fs::remove_file(&log).unwrap();
    let o = m.run(&["status", "--json"], "");
    assert!(o.stderr.contains("the file is gone") && o.stderr.contains(&copy), "{}", o.all());
    m.human(TAKEN);
    m.bf(&TAKE);
    assert!(fs::read_to_string(&log).unwrap().contains(&copy));
}

/// A sync goes through when only lines that were never sent are gone, and says so, with the copy that holds them.
#[test]
fn a_sync_after_a_restore_says_that_the_log_is_short() {
    for json in [false, true] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        n.sync();
        assert!(!m.bf(&["sync"]).stdout.contains("shorter than it was"));
        m.bf(&["cleanup", "add", "copy", "/tmp/not-sent", "--why", "x"]);
        let whole = fs::read_to_string(&log).unwrap();
        fs::write(&log, whole.replacen('{', "", 1)).unwrap();
        m.human(TAKEN);
        run_printed_by(&m, &m.run(&TAKE, ""), "");
        // As long as it is so, and not only the first time.
        for _ in 0..2 {
            let o = m.bf(if json { &["sync", "--json"] } else { &["sync"] });
            assert_eq!(o.stdout.matches("shorter than it was").count(), 1, "{}", o.all());
            assert_eq!(o.stdout.matches(NAME).count(), 1, "{}", o.all());
            if json {
                let v: Value = serde_json::from_str(&o.stdout).unwrap();
                assert_eq!(v["short"][0]["log"], "factory/log/events.jsonl", "{v}");
            }
        }
        // With the lines back there is nothing to say.
        fs::write(&log, &whole).unwrap();
        assert!(!m.bf(&["sync"]).stdout.contains("shorter than it was"));
    }
}

/// Each short log is named with its own copy, also that of an intent which the session does not work on.
#[test]
fn a_sync_names_each_short_log() {
    let n = net();
    let m = n.first();
    let own = three_lines(&m);
    second_intent(&m);
    n.sync();
    let second = n.fx.root.join("factory/spaces/default/intents/second/log/events.jsonl");
    for of in ["first", "second"] {
        m.bf(&["cleanup", "add", "copy", "/tmp/not-sent", "--why", "x", "--space", "default", "--intent", of]);
    }
    let copies = [cut(&m, &own, "11111111"), cut(&m, &second, "22222222")];
    let o = m.bf(&["sync"]);
    for (log, copy) in [&own, &second].into_iter().zip(&copies) {
        let log = log.strip_prefix(&n.fx.root).unwrap().to_str().unwrap();
        let line = o.stdout.lines().find(|l| l.contains(&format!("{log} does not verify")));
        assert!(line.is_some_and(|l| l.contains(copy)), "{log}: {}", o.all());
    }
}

/// The remote's log grew while a line that was never sent was lost here. After the join the log verifies, so the sync that
/// joins is the last one that can say it. From another branch such a log is a "no", and nothing is joined.
#[test]
fn a_sync_that_makes_a_short_log_verify_says_what_is_gone() {
    for how in ["restored", "cut", "refused"] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        n.sync();
        let other = n.cloud("two");
        other.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "x"]);
        other.bf(&["sync"]);
        m.bf(&["cleanup", "add", "copy", "/tmp/not-sent", "--why", "x"]);
        let copy = match how {
            "cut" => {
                let text = fs::read_to_string(&log).unwrap();
                let (rest, _) = text.trim_end().rsplit_once('\n').unwrap();
                fs::write(&log, format!("{rest}\n")).unwrap();
                String::new()
            }
            _ => cut(&m, &log, "22222222"),
        };
        if how == "refused" {
            // The remote takes nothing, after the lines came in here.
            use std::os::unix::fs::PermissionsExt;
            let hook = n.tmp.path().join("bare.git/hooks/pre-receive");
            fs::create_dir_all(hook.parent().unwrap()).unwrap();
            fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
            fs::write(n.fx.project().records_dir().join("mine.md"), "# Mine\n").unwrap();
        }
        let o = m.run(&["sync"], "");
        assert_eq!(o.code, if how == "refused" { 2 } else { 0 }, "{how}: {}", o.all());
        assert!(fs::read_to_string(&log).unwrap().contains("/tmp/there"), "{how}: {}", o.all());
        assert_eq!(o.all().matches("Lines of factory/log/events.jsonl were missing").count(), 1, "{how}: {}", o.all());
        assert!(o.all().contains(&copy) && !o.all().contains("does not verify"), "{how}: {}", o.all());
        assert_eq!(m.run(&["log", "--verify"], "").code, 0, "{how}");
        assert!(!m.run(&["sync"], "").all().contains("were missing"), "{how}");
    }
}

/// The lines of an older version that lies here come back with the sync, so nothing is gone.
#[test]
fn a_sync_that_brings_the_missing_lines_back_says_nothing_of_them() {
    for beside in [false, true] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        let old = fs::read_to_string(&log).unwrap();
        n.sync();
        if beside {
            git(&m.root, &["checkout", "-q", "-b", "work"]);
        }
        m.bf(&["cleanup", "add", "copy", "/tmp/sent", "--why", "x"]);
        n.sync();
        if !beside {
            git(&m.root, &["reset", "-q", "--soft", "HEAD~1"]);
            git(&m.root, &["restore", "--staged", "."]);
        }
        fs::write(&log, &old).unwrap();
        let o = m.bf(&["sync", "--json"]);
        assert!(fs::read_to_string(&log).unwrap().contains("/tmp/sent"), "{beside}: {}", o.all());
        let v: Value = serde_json::from_str(&o.stdout).unwrap();
        assert_eq!(v["short"], json!([]), "{beside}: {}", o.all());
    }
}

/// One of two missing lines comes back, so the text does not say that none did.
#[test]
fn a_sync_that_brings_some_of_the_missing_lines_back_does_not_say_that_none_came() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    let old = fs::read_to_string(&log).unwrap();
    n.sync();
    m.bf(&["cleanup", "add", "copy", "/tmp/sent", "--why", "x"]);
    n.sync();
    m.bf(&["cleanup", "add", "copy", "/tmp/not-sent", "--why", "x"]);
    git(&m.root, &["reset", "-q", "--soft", "HEAD~1"]);
    git(&m.root, &["restore", "--staged", "."]);
    fs::write(&log, &old).unwrap();
    let o = m.bf(&["sync"]);
    assert!(fs::read_to_string(&log).unwrap().contains("/tmp/sent"), "{}", o.all());
    let said = "Not all of them came back as this machine had them";
    assert!(o.stdout.contains(said) && !o.stdout.contains("did not come back"), "{}", o.all());
}

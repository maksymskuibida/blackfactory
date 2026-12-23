//! Jobs and hand-backs: two plain files beside the records, read by `bf job` and by the checklist.

use crate::common;
use common::*;
use std::fs;
use std::path::PathBuf;

fn write(dir: PathBuf, name: &str, text: &str) {
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name), text).unwrap();
}

fn job(fx: &Fx, name: &str, text: &str) {
    write(fx.project().layout.jobs_dir(), name, text);
}

fn hand_back(fx: &Fx, name: &str, text: &str) {
    write(fx.project().layout.handbacks_dir(), name, text);
}

fn ok(fx: &Fx, args: &[&str]) -> Out {
    let o = fx.bf(args);
    assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
    o
}

#[test]
fn the_list_gives_each_job_with_whom_it_is_for_its_state_and_its_hand_back() {
    let fx = Fx::light_intent();
    assert!(ok(&fx, &["job", "list"]).stdout.contains("No jobs"));
    job(&fx, "b-door", "# The door\nfor: builder\n\nFix it.\n");
    job(&fx, "a.free", "Only words, no head at all.\n");
    job(&fx, "c_old", "for: reviewer\nstate: closed\n");
    hand_back(&fx, "b-door", "state: done\n\nIt is fixed.\n");
    hand_back(&fx, "c_old", "Looked at it.\n");

    let text = ok(&fx, &["job", "list"]).stdout;
    // The first line says which intent is in hand.
    let lines: Vec<&str> = text.trim().lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            "a.free, open, no hand-back yet",
            "b-door, open, for: builder, hand-back: done",
            "c_old, closed, for: reviewer, has a hand-back",
        ]
    );
    let v = ok(&fx, &["job", "list", "--json"]).json();
    let jobs = v["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 3, "{v}");
    assert_eq!(jobs[0]["for"], serde_json::Value::Null);
    assert_eq!(jobs[1]["handback"]["state"], "done");
    assert_eq!(jobs[2]["open"], false);
}

#[test]
fn a_job_is_shown_with_its_records_and_the_policys_advice() {
    let fx = Fx::light_intent();
    let records = fx.project().layout.records_dir();
    write(records.join("plan"), "door.md", "# Door\n");
    fs::write(fx.root.join("factory/policy.md"), "Knock before you enter.\n").unwrap();
    job(
        &fx,
        "door",
        "for: builder\nrecords: door, plan/door.md, lost\n\nFix the door.\n",
    );
    let text = ok(&fx, &["job", "show", "door"]).stdout;
    for part in ["Fix the door.", "Knock before you enter.", "not found: lost"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    let v = ok(&fx, &["job", "show", "door", "--json"]).json();
    assert_eq!(v["records_folder"], records.to_string_lossy().as_ref());
    let named = v["records"].as_array().unwrap();
    assert!(named[0]["file"].as_str().unwrap().ends_with("plan/door.md"));
    assert_eq!(named[0]["file"], named[1]["file"]);
    assert!(named[2]["file"].is_null(), "{v}");
    assert!(v["handback"].is_null(), "{v}");
}

#[test]
fn a_long_policy_is_cut_with_the_place_of_the_rest() {
    let fx = Fx::light_intent();
    let text: String = (1..=45).map(|i| format!("Advice {i}.\n")).collect();
    fs::write(fx.root.join("factory/policy.md"), text).unwrap();
    job(&fx, "door", "Fix the door.\n");
    let said = ok(&fx, &["job", "show", "door"]).stdout;
    assert!(said.contains("Advice 40.") && !said.contains("Advice 41."), "{said}");
    assert!(said.contains("5 more lines are in the policy file, factory/policy.md."), "{said}");
    let v = ok(&fx, &["job", "show", "door", "--json"]).json();
    assert_eq!(v["policy_more_lines"], 5);
    assert_eq!(v["policy_file"], "factory/policy.md");
}

/// A call of a session that works on no intent, on a machine without the key, as in a fresh clone.
fn fresh(fx: &Fx, args: &[&str]) -> Out {
    let state = tempfile::tempdir().unwrap();
    let state = state.path().to_string_lossy().to_string();
    let env = [
        ("BF_STATE_HOME", state.as_str()),
        ("BF_TEST_NO_CURRENT", "1"),
        ("CLAUDE_CODE_SESSION_ID", "5c1d7f7e-aaaa-bbbb-cccc-1234567890ab"),
    ];
    fx.bf_env(&fx.root, args, "", &env)
}

#[test]
fn a_session_with_no_intent_reads_the_jobs_of_the_open_intents() {
    let fx = Fx::light_intent();
    job(&fx, "door", "for: builder\n\nFix the door.\n");
    let o = fresh(&fx, &["job", "show", "door"]);
    // The session has no intent in hand, so the command it is told to run names it. One that has it is not told.
    assert!(o.stdout.contains("`bf job handback door --intent first`"), "{}", o.all());
    let own = ok(&fx, &["job", "show", "door"]).stdout;
    assert!(own.contains("`bf job handback door`"), "{own}");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("Fix the door."), "{}", o.all());
    assert!(o.stdout.contains("Intent: default/first"), "{}", o.all());
    let o = fresh(&fx, &["job", "list"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("Intent: default/first"), "{}", o.all());
    assert!(o.stdout.contains("door, open, for: builder"), "{}", o.all());
    let o = fresh(&fx, &["job", "show", "nobody"]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert!(o.all().contains("No open intent has a job `nobody`"), "{}", o.all());
    assert_eq!(fresh(&fx, &["job", "show", "No"]).code, 1);

    // A second intent with a job of the same name: both are named, none is guessed.
    let words = "please start a new intent named second";
    assert_eq!(fx.human(words).code, 0);
    ok(&fx, &["intent", "new", "second", "--quote", words]);
    let second = fx.root.join("factory/spaces/default/intents/second");
    write(second.join("jobs"), "door", "Paint the door.\n");
    write(second.join("jobs"), "wall", "Paint the wall.\n");
    let o = fresh(&fx, &["job", "show", "door"]);
    assert_eq!(o.code, 1, "{}", o.all());
    for part in ["--intent first", "--intent second"] {
        assert!(o.all().contains(part), "{part}: {}", o.all());
    }
    let o = fresh(&fx, &["job", "show", "wall"]);
    assert!(o.stdout.contains("Paint the wall."), "{}", o.all());
}

#[test]
fn a_name_that_fits_no_job_is_an_input_error_that_says_the_rule() {
    let fx = Fx::light_intent();
    for bad in ["Door", "../records/a", "a b", ".hidden"] {
        let o = fx.bf(&["job", "show", bad]);
        assert_eq!(o.code, 1, "{bad}: {}", o.all());
        assert!(o.all().contains("lower-case letters"), "{bad}: {}", o.all());
    }
    let o = fx.bf(&["job", "show", "nobody"]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert!(o.all().contains("no job `nobody`"), "{}", o.all());
    assert_eq!(fx.bf(&["job"]).code, 1);

    // A file with such a name is named, never dropped in silence.
    job(&fx, "Big", "for: builder\n");
    assert!(ok(&fx, &["job", "list"]).stdout.contains("Big"));
}

#[test]
fn the_checklist_names_an_open_job_with_a_hand_back_until_its_head_says_closed() {
    let fx = Fx::light_intent();
    let named = |fx: &Fx| {
        let v = ok(fx, &["next", "--json"]).json();
        v["checklist"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().contains("door"))
    };
    job(&fx, "door", "for: builder\n");
    assert!(!named(&fx), "a job nobody handed back is not a reminder");
    hand_back(&fx, "door", "state: done\n");
    assert!(named(&fx));
    job(&fx, "door", "for: builder\nstate: closed\n");
    assert!(!named(&fx));
}

#[test]
fn a_machine_without_the_key_reads_jobs_and_gets_the_same_line() {
    let fx = Fx::light_intent();
    job(&fx, "door", "for: builder\n");
    hand_back(&fx, "door", "state: done\n");
    let state = tempfile::tempdir().unwrap();
    let state = state.path().to_string_lossy().to_string();
    let intent = fx.project().layout.intent.clone().unwrap_or_default();
    let run = |args: &[&str]| {
        let mut all = args.to_vec();
        all.extend(["--intent", intent.as_str()]);
        let o = fx.bf_env(&fx.root, &all, "", &[("BF_STATE_HOME", &state)]);
        assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
        o.stdout
    };
    assert!(run(&["job", "list"]).contains("door, open, for: builder, hand-back: done"));
    assert!(run(&["job", "show", "door"]).contains("for: builder"));
    assert!(run(&["next"]).contains("still open: door"));
}

#[test]
fn a_hand_back_with_a_wrong_name_or_for_no_job_is_named() {
    let fx = Fx::light_intent();
    job(&fx, "door", "for: builder\n");
    hand_back(&fx, "door", "state: done\n");
    hand_back(&fx, "The Door", "state: done\n");
    hand_back(&fx, "dor", "state: done\n");
    let text = ok(&fx, &["job", "list"]).stdout;
    assert!(text.contains("Hand-back not read, the name does not fit: The Door"), "{text}");
    assert!(text.contains("Hand-back for no job in this intent: dor\n"), "{text}");
    let v = ok(&fx, &["job", "list", "--json"]).json();
    assert_eq!(v["handbacks_not_read"], serde_json::json!(["The Door"]));
    assert_eq!(v["handbacks_without_job"], serde_json::json!(["dor"]));
}

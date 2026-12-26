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

const CHANGED: &str = "The text of the job `door` changed since this session read it";

/// The two files that the line names, put through the `diff` that it prints.
fn printed_diff(said: &str) -> String {
    let line = said.lines().find(|l| l.contains(CHANGED)).unwrap();
    let command = line.split('`').find(|part| part.starts_with("diff ")).unwrap();
    let o = std::process::Command::new("sh").args(["-c", command]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn a_session_hears_once_that_a_job_it_read_changed_and_again_at_the_hand_back() {
    let fx = Fx::light_intent();
    let state = tempfile::tempdir().unwrap();
    let state = state.path().to_string_lossy().to_string();
    // With the project's key and on a machine without it.
    for (with_key, session) in [(true, "5c1d7f7e-aaaa-bbbb-cccc-1234567890ab"), (false, "6c1d7f7e-aaaa-bbbb-cccc-1234567890ab")] {
        let run = |session: &str, args: &[&str]| {
            let mut all = args.to_vec();
            all.extend(["--intent", "first"]);
            let mut env = vec![("CLAUDE_CODE_SESSION_ID", session)];
            if !with_key {
                env.push(("BF_STATE_HOME", state.as_str()));
            }
            fx.bf_env(&fx.root, &all, "", &env)
        };
        let says = |args: &[&str]| run(session, args).stderr.contains(CHANGED);

        job(&fx, "door", "for: builder\n\nFix the door.\n");
        assert!(!run(session, &["job", "show", "door"]).all().contains(CHANGED));
        assert!(!says(&["duty", "list"]), "nothing changed yet");

        job(&fx, "door", "for: builder\n\nPaint the door.\n");
        // One that never read the job hears nothing.
        let other = run("7c1d7f7e-aaaa-bbbb-cccc-1234567890ab", &["duty", "list"]);
        assert!(!other.all().contains(CHANGED), "{}", other.all());
        let o = run(session, &["duty", "list", "--json"]);
        assert_eq!(o.code, 0, "{}", o.all());
        o.json();
        assert_eq!(o.stderr.matches(CHANGED).count(), 1, "{}", o.all());
        assert!(o.stderr.contains("`bf job show door --intent first`"), "{}", o.all());
        let diff = printed_diff(&o.stderr);
        assert!(diff.contains("< Fix the door.") && diff.contains("> Paint the door."), "{diff}");

        assert!(!says(&["duty", "list"]), "it is said once");
        let o = run(session, &["job", "handback", "door"]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(o.stderr.contains(CHANGED), "{}", o.all());

        // A newer text is told of, also with a command that is refused.
        job(&fx, "door", "for: builder\n\nOil the door.\n");
        let o = run(session, &["duty", "run", "nobody"]);
        assert_ne!(o.code, 0, "{}", o.all());
        assert!(o.stderr.contains(CHANGED), "{}", o.all());

        // Reading it again compares the two, and takes the new text as read.
        let o = run(session, &["job", "show", "door"]);
        let diff = printed_diff(&o.stdout);
        assert!(diff.contains("< Fix the door.") && diff.contains("> Oil the door."), "{diff}");
        assert!(!says(&["job", "handback", "door"]));

        // Closed after its hand-back: nothing is left to do there.
        job(&fx, "door", "for: builder\nstate: closed\n\nOil the door.\n");
        assert!(!says(&["duty", "list"]));
    }
}

#[test]
fn the_command_that_shows_the_change_of_a_job_is_one_the_guard_lets_through() {
    let fx = Fx::light_intent();
    let env = [("CLAUDE_CODE_SESSION_ID", "5c1d7f7e-aaaa-bbbb-cccc-1234567890ab")];
    let run = |args: &[&str]| fx.bf_env(&fx.root, args, "", &env);
    job(&fx, "door", "Fix the door.\n");
    assert_eq!(run(&["job", "show", "door", "--intent", "first"]).code, 0);
    job(&fx, "door", "Paint the door.\n");
    let said = run(&["duty", "list", "--intent", "first"]).stderr;
    let command = said.split('`').find(|part| part.starts_with("diff ")).unwrap();
    let judged = |command: &str| {
        let call = serde_json::json!({
            "session_id": env[0].1, "cwd": fx.root, "hook_event_name": "PreToolUse",
            "tool_name": "Bash", "tool_input": {"command": command},
        });
        fx.bf_stdin(&fx.root, &["guard"], &call.to_string()).all()
    };
    let said = judged(command);
    assert!(!said.contains("\"deny\""), "{said}");
    // The same call does refuse a write there.
    let said = judged("rm -r .bf/intents");
    assert!(said.contains("\"deny\""), "{said}");
}

#[test]
fn a_job_is_not_to_be_closed_while_a_gate_waits_for_the_human() {
    let fx = Fx::light_intent();
    let line = || {
        let v = ok(&fx, &["next", "--json"]).json();
        let all = v["checklist"].as_array().unwrap().clone();
        let mut all = all.iter().map(|l| l.as_str().unwrap().to_string());
        all.find(|l| l.contains("still open: door")).unwrap()
    };
    job(&fx, "door", "for: builder\n");
    hand_back(&fx, "door", "state: done\n");
    assert!(line().contains("close the job with `state: closed`"), "{}", line());
    write(fx.project().layout.records_dir(), "plan.md", "# Plan\n\n- P-1 | promise | The door opens.\n");
    ok(&fx, &["gate", "open", "design", "--kind", "design"]);
    let said = line();
    assert!(said.contains("first comes the human's word on the gate design"), "{said}");
    assert!(!said.contains("state: closed"), "{said}");
}

#[test]
fn a_hand_back_without_a_text_says_what_the_job_asks_for() {
    let fx = Fx::light_intent();
    const LEFT: &str = "The text of the hand-back is still to be written";
    let back = |name: &str| ok(&fx, &["job", "handback", name, "--state", "done"]).stdout;
    job(&fx, "door", "for: builder\n\nFix it.\n\n## The report\n\n- the commit\n- what you decided\n");
    job(&fx, "wall", "Paint it.\n");
    let said = back("door");
    assert_eq!(said.matches(LEFT).count(), 1, "{said}");
    assert!(said.contains("The job asks for: the commit; what you decided."), "{said}");
    assert!(back("wall").contains("say what was done, with the commit"));

    let file = fx.project().layout.handbacks_dir().join("door");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{text}\nCommit abc, nothing decided.\n")).unwrap();
    assert!(!back("door").contains(LEFT));
}

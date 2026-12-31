//! Projects whose old run was moved to a new intent, made by the engines of then: the fixtures `moved_0.1.0`,
//! `moved_0.1.3` and `half_moved_0.1.3` below `tests/fixtures/`. The old run `default/unitconv` was approved with an engine
//! of the earlier flow and moved to `default/converter` with the engine that the folder names. In the first two the move is
//! done and `default/first` was set aside. In the third it stopped before the gate was approved. The code that moved runs is
//! gone. These tests hold that such a project still reads, verifies, rebuilds, joins and goes on.

use crate::common;
use crate::old_project::OldProject;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// The kinds of line that only the move wrote.
const KINDS: [&str; 6] = [
    "oldrun.started",
    "oldrun.done",
    "oldrun.aside",
    "numbers.start",
    "oldrun.reading.asked",
    "oldrun.reading.recorded",
];
const LOGS: [&str; 2] = [
    "factory/spaces/log/events.jsonl",
    "factory/spaces/default/intents/converter/log/events.jsonl",
];

/// The fixtures with a move that is done.
const MOVED: [&str; 2] = ["moved_0.1.0", "moved_0.1.3"];
const HALF: &str = "half_moved_0.1.3";

/// The project as it lay in its repository, with everything committed.
fn copy(name: &str) -> OldProject {
    let p = OldProject::copy_of(name);
    git(&p.root, &["init", "-q", "-b", "main"]);
    no_auto_maintenance(&p.root);
    git(&p.root, &["add", "-A"]);
    git(&p.root, &["commit", "-q", "-m", "all"]);
    p
}

/// The state folder of the project.
fn state_of(p: &OldProject) -> std::path::PathBuf {
    fs::read_dir(&p.state_base).unwrap().flatten().next().unwrap().path()
}

fn bf(p: &OldProject, args: &[&str]) -> Out {
    p.run_with(bin(), &[args, &["--space", "default", "--intent", "converter"]].concat())
}

fn must(p: &OldProject, args: &[&str]) -> Out {
    let o = bf(p, args);
    assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
    o
}

fn lines(root: &Path, log: &str) -> Vec<Value> {
    let text = fs::read_to_string(root.join(log)).unwrap();
    text.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

/// Everything that the project shows of itself, with nothing in it that depends on the time or the folder.
fn shown(p: &OldProject) -> Vec<Value> {
    let of = |args: &[&str]| must(p, args).json();
    vec![
        of(&["gate", "list", "--json"]),
        of(&["decision", "list", "--json"]),
        of(&["cleanup", "list", "--no-size", "--json"])["entries"].clone(),
        of(&["next", "--json"]),
    ]
}

#[test]
fn the_fixture_holds_every_line_and_field_that_the_move_wrote() {
    for name in MOVED {
        let dir = fixture(name).join("project");
        let all: Vec<Value> = LOGS.iter().flat_map(|log| lines(&dir, log)).collect();
        for kind in KINDS {
            assert!(all.iter().any(|l| l["kind"] == kind), "{name}: {kind}");
        }
        let has = |kind: &str, field: &str| all.iter().any(|l| l["kind"] == kind && !l[field].is_null());
        for field in ["oldrun", "reading_cleared", "outside_git"] {
            assert!(has("decision.added", field), "{name}: {field}");
        }
        assert!(has("rulefile.proposed", "carried") && has("rulefile.proposed", "layer"), "{name}");
    }
}

#[test]
fn a_moved_project_reads_verifies_and_says_nothing_of_a_move() {
    for name in MOVED {
        let p = copy(name);
        let gates = must(&p, &["gate", "list"]).stdout;
        assert!(gates.contains("design"), "{name}: {gates}");
        assert!(must(&p, &["log", "--verify"]).stdout.contains("ok"), "{name}");
        // The logs of the workspace, of the old runs and of the new intent.
        let all = p.run_with(bin(), &["log", "--verify", "--all"]);
        assert!(all.code == 0 && all.stdout.contains("converter") && all.stdout.contains("unitconv"), "{name}: {}", all.all());
        // The fixture has no guard table, so the check of the folder ends with an error, and the log is whole all the same.
        assert!(bf(&p, &["doctor"]).stdout.contains("log chain: ok"), "{name}");
        for args in [&["status"][..], &["next"], &["waiting"]] {
            let said = must(&p, args).all();
            for word in ["neither migrated", "not finished", "bf oldrun"] {
                assert!(!said.contains(word), "{name}: {args:?} says {word}: {said}");
            }
        }
        // The rule that the human asked for again is in force, with the line on the layer it once had.
        let next = must(&p, &["next"]).stdout;
        assert!(next.contains("Errors go to the error stream."), "{name}: {next}");
        assert!(next.contains("In an earlier run this stood in the layer"), "{name}: {next}");
        // Nothing of the rule files that the move wrote is taken for an edit by hand.
        assert!(!next.contains("RC-"), "{name}: {next}");
    }
}

/// The command that is gone answers in one sentence, whatever the project holds.
#[test]
fn the_command_of_the_move_answers_with_one_sentence_in_every_such_project() {
    for name in [MOVED[0], MOVED[1], HALF] {
        let p = copy(name);
        let before = p.hashes();
        for args in [&["oldrun", "list"][..], &["oldrun", "done", "default/unitconv"], &["oldrun"]] {
            let o = p.run_with(bin(), args);
            assert_eq!(o.code, 2, "{name}: {}", o.all());
            assert!(o.all().contains("v0.1.5") && o.all().contains("is gone"), "{name}: {}", o.all());
            assert_eq!(o.all().trim().lines().count(), 1, "{name}: {}", o.all());
        }
        assert_eq!(p.hashes(), before, "{name}");
    }
}

/// A second machine that has the repository and not the key reads the same, and hears of a half-done move too.
#[test]
fn a_machine_without_the_key_reads_a_moved_project_and_hears_of_a_half_done_move() {
    for name in [MOVED[0], MOVED[1], HALF] {
        let p = copy(name);
        fs::remove_dir_all(&p.state_base).unwrap();
        fs::create_dir_all(&p.state_base).unwrap();
        assert!(must(&p, &["gate", "list"]).stdout.contains("design"), "{name}");
        let next = must(&p, &["next"]).stdout;
        assert!(next.contains("Errors go to the error stream."), "{name}: {next}");
        assert_eq!(next.contains("is not finished"), name == HALF, "{name}: {next}");
        assert_eq!(next.contains("v0.1.5"), name == HALF, "{name}: {next}");
    }
}

/// Nothing looks for the approved files of an old run any more, so the list of the clean-up says that, before its entries: with a
/// move that is done or half done, with the folder of the old run gone, and with a run that nobody moved.
#[test]
fn the_cleanup_list_says_that_it_does_not_look_for_approved_files_of_old_runs() {
    let list = ["cleanup", "list", "--no-size"];
    let says = |text: &str| {
        let first = text.lines().find(|l| l.contains("no longer looks"));
        first.is_some_and(|l| l.contains("before you remove a worktree, a clone or a branch") && l.contains("the engine v0.1.5 look with its command `oldrun outside`"))
    };
    for name in [MOVED[0], MOVED[1], HALF] {
        let p = copy(name);
        must(&p, &["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
        let said = must(&p, &list).stdout;
        assert!(says(&said), "{name}: {said}");
        assert!(said.find("no longer looks").unwrap() < said.find("/tmp/x").unwrap(), "{name}: {said}");
        assert_eq!(must(&p, &[&list[..], &["--json"]].concat()).json()["outside_git"], json!({"looked": false}), "{name}");
        fs::remove_dir_all(p.root.join("factory/spaces/default/intents/unitconv")).unwrap();
        fs::remove_dir_all(p.root.join("factory/log")).unwrap();
        assert!(says(&must(&p, &list).stdout), "{name}, with the old runs gone");
    }
    let old = Fx::new().old_run();
    fs::create_dir_all(old.root.join("factory/spaces/default/intents/next")).unwrap();
    assert!(says(&old.must(&[&list[..], &["--intent", "next"]].concat()).stdout));
    let none = Fx::light_intent();
    assert!(!none.must(&list).stdout.contains("earlier flow"));
    assert!(none.must(&[&list[..], &["--json"]].concat()).json()["outside_git"].is_null());
}

/// What the human had not answered when the move ended stays on their list, and their word closes it.
#[test]
fn an_entry_that_the_move_left_open_is_still_answered_by_the_human() {
    for name in MOVED {
        let p = copy(name);
        let open = |p: &OldProject| {
            let list = must(p, &["decision", "list", "--json"]).json();
            list["open"].to_string()
        };
        let before = open(&p);
        assert!(before.contains("\"D-3\"") && before.contains("default/first"), "{name}: {before}");
        // The policy names the folder of transcripts of then. This machine has another one.
        let transcripts = p.root.parent().unwrap().join("transcripts");
        fs::create_dir_all(&transcripts).unwrap();
        let line = |l: &str| match l.starts_with("transcript_root") {
            true => format!("transcript_root = {:?}\n", transcripts.to_str().unwrap()),
            false => format!("{l}\n"),
        };
        for file in [p.root.join("factory/policy.toml"), state_of(&p).join("policy.accepted.toml")] {
            let text: String = fs::read_to_string(&file).unwrap().lines().map(line).collect();
            fs::write(&file, text).unwrap();
        }
        let transcript = transcripts.join("main-chat.jsonl");
        let payload = json!({"session_id": "main-chat", "transcript_path": transcript, "cwd": p.root,
            "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": "Keep D-3."});
        let o = p.run_session("main-chat", &["human-turn"], &payload.to_string());
        assert_eq!(o.code, 0, "{name}: {}", o.all());
        let typed = json!({"type": "user", "origin": {"kind": "human"}, "promptSource": "typed", "turnOrigin": "human",
            "message": {"role": "user", "content": "Keep D-3."}});
        fs::write(&transcript, format!("{typed}\n")).unwrap();
        let word = ["word", "--quote", "Keep D-3.", "--keep", "D-3", "--space", "default", "--intent", "converter"];
        let o = p.run_session("main-chat", &word, "");
        assert_eq!(o.code, 0, "{name}: {}", o.all());
        assert!(!open(&p).contains("\"D-3\""), "{name}: {}", open(&p));
        assert!(must(&p, &["log", "--verify"]).stdout.contains("ok"), "{name}");
    }
}

/// A pass for a command of the move that never ran serves no other command and stops none.
#[test]
fn a_pass_that_a_command_of_the_move_left_behind_stops_nothing() {
    for name in [MOVED[0], MOVED[1], HALF] {
        let p = copy(name);
        let passes = || {
            let dir = state_of(&p).join("intents/default/converter");
            let all = fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
            all.filter(|n| n.starts_with("caller-pass-")).count()
        };
        assert!(passes() > 0, "{name}: the fixture has one");
        must(&p, &["decision", "add", "--note", "--what", "One file.", "--why", "Less code."]);
        for args in [&["next"][..], &["decision", "list"], &["cleanup", "list", "--no-size"], &["log", "--verify"]] {
            must(&p, args);
        }
    }
}

/// The real move that stopped half way: every list names it, no gate goes on, the refusal says in plain words which engine
/// finishes it, and nothing is written.
#[test]
fn a_real_move_that_is_half_done_names_the_engine_that_finishes_it() {
    let p = copy(HALF);
    for list in ["status", "next"] {
        let said = must(&p, &[list]).stdout;
        assert!(said.contains("The move of the old run default/unitconv to this intent was started and is not finished"), "{list}: {said}");
        assert!(said.contains("An engine up to v0.1.5, with its harness, can finish it."), "{list}: {said}");
    }
    let log = p.root.join(LOGS[1]);
    let before = fs::read(&log).unwrap();
    for args in [&["gate", "open", "design", "--kind", "design"][..], &["gate", "approve", "design", "--quote", "Yes."]] {
        let o = bf(&p, args);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert_four_parts(&o.all());
        for part in ["default/unitconv", "default/converter", "an engine up to v0.1.5 can", "Install the engine v0.1.5", "`--replace <file>`", "nobody edited"] {
            assert!(o.all().contains(part), "{args:?} lacks {part}: {}", o.all());
        }
    }
    assert_eq!(fs::read(&log).unwrap(), before);
    assert!(must(&p, &["log", "--verify"]).stdout.contains("ok"));
    let all = p.run_with(bin(), &["log", "--verify", "--all"]);
    assert_eq!(all.code, 0, "{}", all.all());
}

#[test]
fn a_moved_project_whose_quick_copies_are_lost_reads_the_same() {
    for name in [MOVED[0], MOVED[1], HALF] {
        rebuilt_alike(&copy(name), name);
    }
}

fn rebuilt_alike(p: &OldProject, name: &str) {
    let before = shown(p);
    let state = state_of(p);
    // The key stays, as on a machine that is given it. All else is made again from the logs.
    for entry in fs::read_dir(&state).unwrap().flatten() {
        let path = entry.path();
        match path.file_name().unwrap().to_str().unwrap() {
            "key" => {}
            _ if path.is_dir() => fs::remove_dir_all(&path).unwrap(),
            _ => fs::remove_file(&path).unwrap(),
        }
    }
    for (now, then) in shown(p).iter().zip(&before) {
        assert_eq!(now, then, "{name}");
    }
    assert!(must(p, &["log", "--verify"]).stdout.contains("ok"), "{name}");
}

#[test]
fn a_gate_of_a_moved_intent_opens_again_on_the_records_of_the_move() {
    for name in MOVED {
        let p = copy(name);
        let design = "factory/spaces/default/intents/converter/records/design.md";
        let text = fs::read_to_string(p.root.join(design)).unwrap();
        assert!(text.contains("[R-1 2]") && text.contains("pins: R-1"), "{text}");
        let o = must(&p, &["gate", "open", "design", "--kind", "design"]);
        assert!(o.stdout.contains("round 2, with 2 promises"), "{}", o.stdout);
        let data = "factory/spaces/default/intents/converter/data/gate-design.json";
        let data = fs::read_to_string(p.root.join(data)).unwrap();
        assert!(data.contains("A result has three decimals."), "{data}");
    }
}

/// An entry about files that git did not keep names them on the page of a gate, as it did when it was filed.
#[test]
fn an_entry_about_files_outside_git_still_names_them() {
    let fx = with_a_promise();
    let place = bf::events::Place::Intent;
    let line = json!({"id": "D-1", "important": true, "what": "Approved files.", "why": "W.", "undo": "U.", "redo_cost": "C.",
        "who": "The main session.", "outside_git": {"run": "default/old", "files": ["abc"], "listed": ["In notes: 1\nunits.md"]}});
    bf::context::record::append_many_at(&fx.project(), place, vec![("decision.added".into(), line)]).unwrap();
    fx.must(&OPEN);
    let data = fx.project().layout.intent_git().join("data/gate-plan.json");
    let data = fs::read_to_string(data).unwrap();
    assert!(data.contains("Approved files.") && data.contains("units.md"), "{data}");
}

/// The ids of an old run are not given a second time.
#[test]
fn a_new_entry_counts_from_above_the_ids_of_the_old_run() {
    let fx = Fx::light_intent();
    let line = json!({"run": "default/old", "above": {"D": 7}});
    let place = bf::events::Place::Intent;
    bf::context::record::append_many_at(&fx.project(), place, vec![("numbers.start".into(), line)]).unwrap();
    let o = fx.must(&[
        "decision", "add", "--important", "--what", "One file.", "--why", "Less code.", "--undo", "Split it.",
        "--redo-cost", "An hour.",
    ]);
    assert!(o.stdout.contains("D-8"), "{}", o.stdout);
}

/// Two machines go on with a moved project, and lines of the move are among those that a sync puts behind the others.
#[test]
fn a_sync_joins_logs_that_hold_lines_of_a_move() {
    for name in MOVED {
        joined(name);
    }
}

fn joined(name: &str) {
    let a = copy(name);
    let base = a.root.parent().unwrap().to_path_buf();
    git(&base, &["init", "--bare", "-q", "-b", "main", "bare.git"]);
    git(&a.root, &["remote", "add", "origin", base.join("bare.git").to_str().unwrap()]);
    git(&a.root, &["push", "-q", "-u", "origin", "main"]);
    must(&a, &["sync"]);
    let b = OldProject::copy_of(name);
    fs::remove_dir_all(&b.root).unwrap();
    git(&base, &["clone", "-q", "bare.git", b.root.to_str().unwrap()]);
    fs::remove_dir_all(&b.state_base).unwrap();
    copy_tree(&a.state_base, &b.state_base);
    let decided = |p: &OldProject, what: &str| {
        must(p, &["decision", "add", "--important", "--what", what, "--why", "W.", "--undo", "U.", "--redo-cost", "C."]);
    };
    decided(&a, "From the first.");
    must(&a, &["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
    must(&a, &["rule", "propose", "--level", "space", "--text", "Say it short.", "--why", "W."]);
    must(&a, &["sync"]);
    decided(&b, "From the second.");
    let mut project = bf::store::Project::discover_in(&b.root, "default", "converter").unwrap();
    project.state_base = Some(b.state_base.clone());
    for kind in KINDS {
        let place = match kind {
            "oldrun.started" | "oldrun.done" | "oldrun.aside" => bf::events::Place::Workspace,
            _ => bf::events::Place::Intent,
        };
        let line = json!({"run": "default/unitconv", "to": "default/converter", "above": {}, "items": []});
        bf::context::record::append_many_at(&project, place, vec![(kind.into(), line)]).unwrap();
    }
    must(&b, &["sync"]);
    must(&a, &["sync"]);
    for p in [&a, &b] {
        assert!(must(p, &["log", "--verify"]).stdout.contains("ok"));
        for (log, kinds) in LOGS.iter().zip([&KINDS[..3], &KINDS[3..]]) {
            let all = lines(&p.root, log);
            for kind in kinds {
                assert!(all.iter().filter(|l| l["kind"] == *kind).count() >= 2, "{kind}");
            }
        }
    }
    assert_eq!(lines(&a.root, LOGS[0]), lines(&b.root, LOGS[0]));
    assert_eq!(lines(&a.root, LOGS[1]), lines(&b.root, LOGS[1]));
}

fn line(fx: &Fx, kind: &str, line: Value) {
    let place = bf::events::Place::Workspace;
    bf::context::record::append_many_at(&fx.project(), place, vec![(kind.into(), line)]).unwrap();
}

fn with_a_promise() -> Fx {
    let fx = Fx::light_intent();
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), "# Design\n\n## P\n\n- N-1 | promise | It loads.\n").unwrap();
    fx
}

const OPEN: [&str; 5] = ["gate", "open", "plan", "--kind", "design"];

/// Nobody held the records of a move that was not finished against the approved words, and this engine cannot.
#[test]
fn no_gate_opens_while_a_move_to_the_intent_is_half_done() {
    let fx = with_a_promise();
    let to = |intent: &str| json!({"run": "default/old", "to": format!("default/{intent}")});
    line(&fx, "oldrun.started", to("other"));
    fx.must(&OPEN);
    let ends = [("oldrun.done", json!({"run": "default/old"})), ("oldrun.aside", json!({"run": "default/old", "why": "W"}))];
    for (kind, end) in ends {
        line(&fx, "oldrun.started", to("first"));
        let before = fx.intent_log_lines().len();
        for gate in ["design", "look", "final"] {
            let o = fx.refused(&["gate", "open", "plan", "--kind", gate]);
            assert_four_parts(&o.all());
            for part in ["default/old", "default/first", "v0.1.5"] {
                assert!(o.all().contains(part), "{gate}: {}", o.all());
            }
        }
        assert_eq!(fx.intent_log_lines().len(), before);
        line(&fx, kind, end);
        fx.must(&OPEN);
    }
}

/// A gate that was open before is not approved either, by neither command, and other words still count.
#[test]
fn no_gate_is_approved_while_a_move_to_the_intent_is_half_done() {
    let fx = with_a_promise();
    fx.must(&OPEN);
    fx.must(&["page", "set", "gate-plan", "https://example.com/x"]);
    line(&fx, "oldrun.started", json!({"run": "default/old", "to": "default/first"}));
    fx.human("Yes, I approve the plan.");
    let ways = [
        &["gate", "approve", "plan", "--quote", "I approve the plan"][..],
        &["word", "--quote", "I approve the plan", "--gate", "plan"],
    ];
    for way in ways {
        let o = fx.refused(way);
        assert!(o.all().contains("v0.1.5"), "{}", o.all());
    }
    let words = |fx: &Fx| fx.intent_log_lines().iter().filter(|l| l["kind"] == "word.recorded").count();
    assert_eq!(words(&fx), 0);
    line(&fx, "oldrun.done", json!({"run": "default/old"}));
    fx.must(ways[0]);
    assert_eq!(words(&fx), 1);
}

/// A run that nobody moved is history: nothing asks for its move at the end of a turn, and nothing changes in it.
#[test]
fn a_run_that_was_never_moved_is_left_alone_and_says_which_engine_can_move_it() {
    let fx = Fx::new().old_run();
    let log = fs::read(fx.project().log_path()).unwrap();
    let payload = json!({"session_id": "s-1", "cwd": fx.root.to_string_lossy(), "hook_event_name": "Stop"});
    let o = fx.bf_stdin(&fx.root, &["hook", "stop"], &payload.to_string());
    assert!(o.code == 0 && !o.stdout.contains("block"), "{}", o.all());
    let status = fx.must(&["status"]).stdout;
    assert!(status.contains("v0.1.5") && status.contains("history"), "{status}");
    assert_eq!(fs::read(fx.project().log_path()).unwrap(), log);
}

/// The move is named in every list from its start, and nobody is asked for a yes that the engine would refuse.
#[test]
fn a_half_done_move_is_named_by_every_list_and_its_gate_is_offered_to_nobody() {
    let fx = with_a_promise();
    fx.must(&OPEN);
    fx.must(&["page", "set", "gate-plan", "https://example.com/x"]);
    let said = |args: &[&str]| fx.must(args).stdout;
    let offers = "gate plan";
    assert!(said(&["waiting"]).contains(offers), "{}", said(&["waiting"]));
    line(&fx, "oldrun.started", json!({"run": "default/old", "to": "default/first"}));
    for list in ["status", "next"] {
        let text = said(&[list]);
        assert!(text.contains("The move of the old run default/old to this intent was started and is not finished"), "{list}: {text}");
        assert!(!text.contains(offers), "{list}: {text}");
    }
    assert!(!said(&["waiting"]).contains(offers), "{}", said(&["waiting"]));
    line(&fx, "oldrun.done", json!({"run": "default/old"}));
    assert!(!said(&["next"]).contains("default/old"));
    assert!(said(&["waiting"]).contains(offers));
}

/// The engine that can finish the move needs the folder of the old run, so the way back from git is named first. The
/// printed commands do it.
#[test]
fn a_half_done_move_whose_old_run_is_gone_names_the_way_back_from_git() {
    let fx = with_a_promise();
    let folder = "factory/spaces/default/intents/old";
    let log = fx.root.join(folder).join("log/events.jsonl");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log, "{\"kind\":\"project.init\",\"seq\":1}\n").unwrap();
    fx.commit_all("the old run");
    line(&fx, "oldrun.started", json!({"run": "default/old", "to": "default/first"}));
    let there = fx.refused(&OPEN).all();
    assert!(!there.contains("git checkout") && there.contains("with its harness"), "{there}");
    fs::remove_dir_all(fx.root.join(folder)).unwrap();
    fx.commit_all("it goes");
    let gone = fx.refused(&OPEN).all();
    assert_four_parts(&gone);
    assert!(gone.contains("`--replace <file>`") && gone.contains("nobody edited"), "{gone}");
    assert!(gone.contains(&format!("git checkout COMMIT~1 -- {folder}")) && gone.contains("with its harness"), "{gone}");
    assert!(gone.find("git checkout").unwrap() < gone.find("Install the engine").unwrap(), "{gone}");
    let commits = git(&fx.root, &["log", "--format=%H", "--diff-filter=D", "--", folder]);
    let before = format!("{}~1", commits.lines().next().unwrap());
    git(&fx.root, &["checkout", &before, "--", folder]);
    assert!(log.is_file());
}

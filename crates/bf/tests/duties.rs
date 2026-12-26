//! Duties: what a worker shows before it hands work back, the checklist of a worker and `bf job handback`.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The first message of a session that another session started.
const BRIEF: &str = "Task (from the session that started this one):\n\nBuild the parser.";
const LEAD: &str = "lead";
const WORKER: &str = "worker";

/// Somebody who runs a command: a session, or an agent of one with its role.
#[derive(Clone, Copy)]
struct By {
    session: &'static str,
    agent: &'static str,
    role: &'static str,
}

const fn session(session: &'static str) -> By {
    By {
        session,
        agent: "",
        role: "",
    }
}

const fn agent(session: &'static str, agent: &'static str, role: &'static str) -> By {
    By {
        session,
        agent,
        role,
    }
}

fn say(fx: &Fx, session: &str, text: &str) {
    let payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy(), "prompt": text});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

/// A message that the human typed, with the transcript the harness names.
fn types(fx: &Fx, session: &str, text: &str) {
    let transcript = fx.transcript_root().join(format!("{session}.jsonl"));
    let payload = json!({
        "session_id": session, "transcript_path": transcript.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(), "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit", "prompt": text,
    });
    ok(fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string()));
}

/// A project of the one flow with a lead, and a worker session that it started.
fn project() -> Fx {
    let fx = Fx::light_intent();
    say(&fx, LEAD, "Please build the parser.");
    say(&fx, WORKER, BRIEF);
    fx
}

fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:=".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_string()
    } else {
        format!("'{word}'")
    }
}

/// Runs a command as the harness does: the guard sees the call first and names who makes it.
fn run_in(fx: &Fx, dir: &Path, by: By, args: &[&str]) -> Out {
    let line: Vec<String> = args.iter().map(|a| quoted(a)).collect();
    let mut call = json!({
        "session_id": by.session, "cwd": dir.to_string_lossy(), "hook_event_name": "PreToolUse",
        "tool_name": "Bash", "tool_input": {"command": format!("bf {}", line.join(" "))},
    });
    if !by.agent.is_empty() {
        call["agent_id"] = json!(by.agent);
        call["agent_type"] = json!(by.role);
    }
    let root = fx.root.to_string_lossy().to_string();
    let o = fx.bf_stdin(&fx.root, &["guard", "--root", &root], &call.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let out = untold_in(fx, dir, by.session, args);
    // The tool call is over: the hook after it runs, as it does for a command that failed too.
    call["hook_event_name"] = json!("PostToolUse");
    ok(fx.bf_stdin(&fx.root, &["hook", "post-tool"], &call.to_string()));
    out
}

/// The same with no guard before it: the engine cannot tell the caller.
fn untold_in(fx: &Fx, dir: &Path, session: &str, args: &[&str]) -> Out {
    fx.bf_env(dir, args, "", &[("CLAUDE_CODE_SESSION_ID", session)])
}

fn run(fx: &Fx, by: By, args: &[&str]) -> Out {
    run_in(fx, &fx.root, by, args)
}

fn ok(o: Out) -> Out {
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

fn no(o: Out) -> Out {
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    o
}

fn add(fx: &Fx, name: &str, whom: &str, proof: &str, more: &[&str]) {
    let why = "The lead wants to see it.";
    let base = ["duty", "add", name, "--for", whom, "--proof", proof, "--why", why];
    // `--check` takes the command here, and the check gets its name from it.
    let mut more: Vec<String> = more.iter().map(|w| w.to_string()).collect();
    if let Some(at) = more.iter().position(|w| w == "--check") {
        more[at + 1] = check_of(&fx.project(), &more[at + 1]);
    }
    let more: Vec<&str> = more.iter().map(String::as_str).collect();
    ok(run(fx, session(LEAD), &[&base[..], &more].concat()));
}

fn job(fx: &Fx, name: &str, text: &str) {
    let dir = fx.project().layout.jobs_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name), text).unwrap();
}

fn handback_file(fx: &Fx, name: &str) -> PathBuf {
    fx.project().layout.handbacks_dir().join(name)
}

fn hand_back(fx: &Fx, by: By, name: &str, more: &[&str]) -> Out {
    run(fx, by, &[&["job", "handback", name], more].concat())
}

/// The lines of `bf duty list` for one duty's proofs.
fn proofs(fx: &Fx, name: &str) -> Vec<String> {
    let v = fx.must(&["duty", "list", "--json"]).json();
    let duties = v["duties"].as_array().unwrap();
    let duty = duties.iter().find(|d| d["name"] == name).unwrap();
    let said = duty["proofs"].as_array().unwrap().iter();
    said.map(|p| p.as_str().unwrap().to_string()).collect()
}

fn hook(fx: &Fx, event: &str, by: By) -> String {
    let mut payload = json!({"session_id": by.session, "cwd": fx.root.to_string_lossy()});
    if !by.agent.is_empty() {
        payload["agent_id"] = json!(by.agent);
        payload["agent_type"] = json!(by.role);
    }
    let o = ok(fx.bf_stdin(&fx.root, &["hook", event], &payload.to_string()));
    // Two ends of a turn within a few seconds count as one: the test takes the mark away.
    let _ = fs::remove_dir_all(fx.state_dir().join("stop-fired"));
    let v: Value = serde_json::from_str(&o.stdout).unwrap_or(Value::Null);
    v["reason"].as_str().unwrap_or("").to_string()
}

fn receipt(fx: &Fx) -> PathBuf {
    let dir = fx.project().receipts_dir();
    let mut all: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    all.sort();
    all.pop().unwrap()
}

#[test]
fn duty_check_counts_only_for_the_present_files() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "test ! -e broken"]);
    let worker = session(WORKER);
    let held = |why: &str| {
        let o = no(hand_back(&fx, worker, "j", &[]));
        assert!(o.stderr.contains("tests"), "{}", o.all());
        let said = proofs(&fx, "tests").join("\n");
        assert!(said.contains(why), "{why}: {said}");
    };
    // The exit code.
    fs::write(fx.root.join("broken"), "x").unwrap();
    ok(run(&fx, worker, &["duty", "run", "tests"]));
    held("did not end well");
    fs::remove_file(fx.root.join("broken")).unwrap();
    // The content.
    ok(run(&fx, worker, &["duty", "run", "tests"]));
    ok(hand_back(&fx, worker, "j", &[]));
    fs::write(fx.root.join("new.txt"), "x").unwrap();
    held("for older files");
    fs::remove_file(fx.root.join("new.txt")).unwrap();
    ok(hand_back(&fx, worker, "j", &[]));
    // The seal.
    let path = receipt(&fx);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("check = \"tests\"", "check = \"other\"")).unwrap();
    held("its seal does not hold");
}

#[test]
fn a_check_in_a_worktree_is_compared_with_that_worktree() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "true"]);
    let tree = fx.root.parent().unwrap().join("tree");
    git(&fx.root, &["worktree", "add", "-q", "-b", "work", &tree.to_string_lossy()]);
    fs::write(tree.join("work.txt"), "x").unwrap();
    let worker = session(WORKER);
    ok(run_in(&fx, &tree, worker, &["duty", "run", "tests"]));
    // Another checkout may change: the work was checked where it is.
    fs::write(fx.root.join("other.txt"), "x").unwrap();
    ok(hand_back(&fx, worker, "j", &[]));
    fs::write(tree.join("work.txt"), "y").unwrap();
    no(hand_back(&fx, worker, "j", &[]));
    assert!(proofs(&fx, "tests")[0].contains("for older files"));
    git(&fx.root, &["worktree", "remove", "--force", &tree.to_string_lossy()]);
    no(hand_back(&fx, worker, "j", &[]));
    assert!(proofs(&fx, "tests")[0].contains("could not be compared"));
}

#[test]
fn a_firm_check_runs_only_the_named_command() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    let base = ["duty", "add", "tests", "--for", "everyone", "--proof", "check", "--why", "x"];
    let o = no(run(&fx, session(LEAD), &[&base[..], &["--firm"]].concat()));
    assert!(o.stderr.contains("--check"), "{}", o.all());
    let o = no(run(&fx, session(LEAD), &[&base[..], &["--command", "true"]].concat()));
    assert!(o.stderr.contains("`bf check add"), "{}", o.all());
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "test -d factory"]);
    let worker = session(WORKER);
    let o = no(run(&fx, worker, &["duty", "run", "tests", "--", "true"]));
    assert!(o.stderr.contains("test -d factory"), "{}", o.all());
    ok(run(&fx, worker, &["duty", "run", "tests"]));
    ok(hand_back(&fx, worker, "j", &[]));
    // A receipt of the duty as it was set before, with another command, meets nothing.
    ok(run(&fx, session(LEAD), &["duty", "drop", "tests", "--why", "x"]));
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "true"]);
    no(hand_back(&fx, worker, "j", &[]));
    // A reminder takes the worker's own command, and its line names it.
    add(&fx, "lint", "everyone", "check", &[]);
    no(run(&fx, worker, &["duty", "run", "lint"]));
    ok(run(&fx, worker, &["duty", "run", "lint", "--", "test", "-d", "factory"]));
    let o = ok(hand_back(&fx, worker, "j", &["--reason", "tests=no time"]));
    assert!(o.stdout.contains("`test -d factory`, exit 0"), "{}", o.all());
}

#[test]
fn a_run_of_another_worker_is_not_ones_own() {
    let fx = project();
    say(&fx, "second", BRIEF);
    job(&fx, "j", "Do it.\n");
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "true"]);
    ok(run(&fx, session("second"), &["duty", "run", "tests"]));
    no(hand_back(&fx, session(WORKER), "j", &[]));
    // A session answers for its agents, and an agent for itself.
    ok(run(&fx, agent(WORKER, "a1", "builder"), &["duty", "run", "tests"]));
    no(hand_back(&fx, agent(WORKER, "a2", "builder"), "j", &[]));
    ok(hand_back(&fx, agent(WORKER, "a1", "builder"), "j", &[]));
    ok(hand_back(&fx, session(WORKER), "j", &[]));
}

#[test]
fn a_failed_run_of_another_worker_on_the_same_files_is_named() {
    let fx = project();
    say(&fx, "second", BRIEF);
    job(&fx, "j", "Do it.\n");
    // The file lies outside of the code, so both runs are on the same files.
    let red = fx.root.parent().unwrap().join("red");
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", &format!("test ! -e {}", red.display())]);
    ok(run(&fx, session(WORKER), &["duty", "run", "tests"]));
    fs::write(&red, "x").unwrap();
    ok(run(&fx, session("second"), &["duty", "run", "tests"]));
    // A second run of the same worker that ends well hides nothing.
    fs::remove_file(&red).unwrap();
    ok(run(&fx, session("second"), &["duty", "run", "tests"]));
    let o = ok(hand_back(&fx, session(WORKER), "j", &[]));
    assert!(o.stdout.contains("on the same files") && o.stdout.contains("ended with exit 1"), "{}", o.all());
    assert!(o.stdout.contains("run by session second"), "{}", o.all());
    let said = proofs(&fx, "tests");
    assert!(said.iter().any(|line| line.contains("exit 1") && line.contains("did not end well")), "{said:?}");
    assert!(said.iter().any(|line| line.contains("exit 0")), "{said:?}");
}

#[test]
fn a_runner_the_engine_could_not_tell_is_said() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "true"]);
    ok(fx.bf(&["duty", "run", "tests"]));
    let o = ok(hand_back(&fx, session(WORKER), "j", &[]));
    assert!(o.stdout.contains("run by someone the engine could not tell"), "{}", o.all());
    // With a session in the environment that one is named, and that it may have been an agent of it.
    ok(untold_in(&fx, &fx.root, WORKER, &["duty", "run", "tests"]));
    let o = ok(hand_back(&fx, session(WORKER), "j", &[]));
    assert!(o.stdout.contains("run in session worker by itself or by an agent of it"), "{}", o.all());
    assert!(!o.stdout.contains("could not tell"), "{}", o.all());
}

#[test]
fn a_record_of_the_one_who_owes_it_meets_no_firm_duty() {
    let fx = project();
    job(&fx, "j", "for: builder\n\nDo it.\n");
    add(&fx, "review", "everyone", "record", &["--firm"]);
    add(&fx, "notes", "everyone", "evidence", &[]);
    let report = fx.root.parent().unwrap().join("report.md");
    fs::write(&report, "It is good.\n").unwrap();
    let report = report.to_string_lossy().to_string();
    let prove = |name: &str| ["duty", "prove", name, "--file", &report].map(str::to_string);
    let attach = |by: Option<By>, name: &str| {
        let args = prove(name);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match by {
            Some(by) => ok(run(&fx, by, &args)),
            None => ok(untold_in(&fx, &fx.root, WORKER, &args)),
        }
    };
    let worker = session(WORKER);
    // The worker itself, an agent of the role the job is for, and somebody the engine cannot tell.
    for by in [Some(worker), Some(agent(WORKER, "a1", "builder")), None] {
        attach(by, "review");
        attach(by, "notes");
        let o = no(hand_back(&fx, worker, "j", &[]));
        assert!(o.stderr.contains("review") && !o.stderr.contains("notes"), "{}", o.all());
    }
    let o = ok(hand_back(&fx, worker, "j", &["--reason", "review=nobody is free"]));
    let line = |o: &Out, name: &str| {
        let start = format!("- {name} (");
        let found = o.stdout.lines().find(|l| l.starts_with(&start));
        found.unwrap_or_else(|| panic!("{}", o.all())).to_string()
    };
    assert!(line(&o, "review").contains("missing"), "{}", o.all());
    assert!(line(&o, "review").contains("someone the engine could not tell"), "{}", o.all());
    assert!(!line(&o, "notes").contains("missing"), "{}", o.all());
    // Another agent attaches its record: the duty is met, and the line names it.
    attach(Some(agent(WORKER, "a2", "reviewer")), "review");
    let o = ok(hand_back(&fx, worker, "j", &[]));
    assert!(line(&o, "review").contains("agent a2 (reviewer)"), "{}", o.all());
}

#[test]
fn one_workers_record_never_meets_another_workers_duty() {
    let fx = project();
    say(&fx, "second", BRIEF);
    job(&fx, "j", "Do it.\n");
    job(&fx, "k", "Do that.\n");
    add(&fx, "review", "everyone", "record", &["--firm"]);
    add(&fx, "notes", "everyone", "evidence", &[]);
    let report = fx.root.parent().unwrap().join("report.md");
    fs::write(&report, "It is good.\n").unwrap();
    let report = report.to_string_lossy().to_string();
    let prove = |by: By, name: &str, more: &[&str]| {
        run(&fx, by, &[&["duty", "prove", name, "--file", &report], more].concat())
    };
    let (first, second) = (session(WORKER), session("second"));
    let lacks = |by: By, job: &str| {
        let o = no(hand_back(&fx, by, job, &[]));
        assert!(o.stderr.contains("review"), "{}", o.all());
    };
    // Its own record, and the one of its own reviewer, stay in the session they were attached in.
    ok(prove(second, "review", &[]));
    ok(prove(second, "notes", &[]));
    ok(prove(agent("second", "r1", "reviewer"), "review", &[]));
    lacks(first, "j");
    let o = ok(hand_back(&fx, first, "j", &["--reason", "review=none yet"]));
    assert!(o.stdout.contains("- notes (reminder): missing"), "{}", o.all());
    ok(hand_back(&fx, second, "k", &[]));
    // A reviewer of another session names the job, and its record counts for that hand-back only.
    let lead_reviewer = agent(LEAD, "r2", "reviewer");
    ok(prove(lead_reviewer, "review", &[]));
    lacks(first, "j");
    let o = ok(prove(lead_reviewer, "review", &["--job", "j"]));
    assert!(o.stdout.contains("hand-back of the job j only"), "{}", o.all());
    let o = ok(hand_back(&fx, first, "j", &[]));
    assert!(o.stdout.contains("for the job j"), "{}", o.all());
    lacks(first, "k");
    // With the job named, a record of the one who owes it still meets no firm duty.
    ok(prove(first, "review", &["--job", "k"]));
    lacks(first, "k");
    assert_ne!(prove(first, "review", &["--job", "nothing"]).code, 0);
    no(prove(first, "review", &["--job"]));
    // Two agents of one kind in one session are two workers.
    let (a1, a2) = (agent(LEAD, "a1", "builder"), agent(LEAD, "a2", "builder"));
    ok(run(&fx, session(LEAD), &["duty", "drop", "review", "--why", "x"]));
    add(&fx, "review", "everyone", "record", &["--firm"]);
    ok(prove(a1, "review", &[]));
    ok(prove(a1, "notes", &[]));
    lacks(a2, "k");
    assert!(hook(&fx, "subagent-stop", a2).contains("- notes ("));
    ok(prove(lead_reviewer, "review", &[]));
    ok(hand_back(&fx, a2, "k", &[]));
}

#[test]
fn duty_record_is_kept_with_who_attached_it() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "review", "everyone", "record", &["--firm"]);
    let report = fx.root.parent().unwrap().join("my report.md");
    fs::write(&report, "It is good.\n").unwrap();
    let file = report.to_string_lossy().to_string();
    let by = agent(WORKER, "a2", "reviewer");
    let v = ok(run(&fx, by, &["duty", "prove", "review", "--file", &file, "--json"])).json();
    fs::remove_file(&report).unwrap();
    let kept = fx.root.join(v["file"].as_str().unwrap());
    assert!(kept.starts_with(fx.project().layout.intent_git().join("evidence")), "{kept:?}");
    assert_eq!(fs::read_to_string(&kept).unwrap(), "It is good.\n");
    let said = proofs(&fx, "review").remove(0);
    assert!(said.contains("agent a2 (reviewer) of session worker"), "{said}");
    assert!(said.contains(&v["sha256"].as_str().unwrap()[..12]), "{said}");
    assert!(!said.contains("last change"), "{said}");
    // The code changed after it: the line says so, and the record still counts.
    fs::write(fx.root.join("new.txt"), "x").unwrap();
    let o = ok(hand_back(&fx, session(WORKER), "j", &[]));
    assert!(o.stdout.contains("given before the last change"), "{}", o.all());
    // The kept copy is held against its fingerprint.
    fs::write(&kept, "It is bad.\n").unwrap();
    assert!(proofs(&fx, "review")[0].contains("the kept copy was changed since"));
    fs::remove_file(&kept).unwrap();
    assert!(proofs(&fx, "review")[0].contains("the kept copy is gone"));
    // A larger file is a "no" that asks for a smaller one.
    let large = fx.root.parent().unwrap().join("large.log");
    fs::File::create(&large).unwrap().set_len(10 * 1024 * 1024 + 1).unwrap();
    let large = large.to_string_lossy().to_string();
    let o = no(run(&fx, by, &["duty", "prove", "review", "--file", &large]));
    assert!(o.stderr.contains("smaller"), "{}", o.all());
}

#[test]
fn duty_receipt_is_no_proof_for_the_final_verification() {
    use bf::evidence;
    use bf::flow::decide::{Content, RepoContent};
    use bf::verify::proof::{fault_of, Fault, Wanted};
    let fx = project();
    add(&fx, "tests", "everyone", "check", &["--check", "true"]);
    ok(run(&fx, session(WORKER), &["duty", "run", "tests"]));
    let p = fx.project();
    let receipts = evidence::load_receipts(&p).unwrap();
    let r = receipts.last().unwrap();
    assert!(r.seal_ok && !r.passes());
    let content = Content {
        repos: vec![RepoContent {
            repo: r.v["repo"].as_str().unwrap().into(),
            commit: String::new(),
            files_hash: r.content().into(),
        }],
        clean: true,
    };
    // Even a verification that asked for just this content, under any name, does not take it.
    for verification in ["", "V-1"] {
        let wanted = Wanted {
            intent: r.v["intent"].as_str().unwrap(),
            verification,
            content: &content,
            checks: &bf::state::checks::fold(&bf::events::load_log(&p).unwrap().events),
            holder: "verifier",
            asker: "asker",
        };
        assert_eq!(fault_of(r.id(), true, &wanted, &receipts), Some(Fault::OfDuty));
    }
}

#[test]
fn duty_is_not_set_or_dropped_from_below() {
    let fx = project();
    let base = ["duty", "add", "tests", "--for", "everyone", "--proof", "check", "--why", "x"];
    let below = [session(WORKER), agent(LEAD, "a1", "builder")];
    for by in below {
        no(run(&fx, by, &base));
    }
    ok(run(&fx, session(LEAD), &base));
    for by in below {
        no(run(&fx, by, &["duty", "drop", "tests", "--why", "x"]));
    }
    no(run(&fx, session(LEAD), &base));
    ok(run(&fx, session(LEAD), &["duty", "drop", "tests", "--why", "done"]));
    assert_eq!(fx.must(&["duty", "list", "--json"]).json()["duties"], json!([]));
    no(run(&fx, session(LEAD), &["duty", "drop", "tests", "--why", "done"]));
}

#[test]
fn a_named_session_and_the_humans_word_set_and_drop_a_duty() {
    let fx = project();
    let base = ["duty", "add", "tests", "--for", "everyone", "--proof", "check", "--why", "x"];
    let named = |kind: &str| {
        let line = bf::events::Event::new(kind, json!({"session": WORKER, "by": LEAD}));
        bf::context::record::append_to(&fx.project(), &bf::events::Scope::Workspace, line).unwrap();
    };
    named(bf::events::SETTER_ADDED);
    ok(run(&fx, session(WORKER), &base));
    no(run(&fx, agent(WORKER, "a1", "builder"), &["duty", "drop", "tests", "--why", "x"]));
    named(bf::events::SETTER_DROPPED);
    let drop = ["duty", "drop", "tests", "--why", "x"];
    no(run(&fx, session(WORKER), &drop));
    types(&fx, WORKER, "The duty tests is a good one.");
    let words = ["--quote", "The duty tests is a good one."];
    let o = run(&fx, session(WORKER), &[&drop[..], &words[..]].concat());
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("Take the duty tests off"), "a sentence that works: {}", o.all());
    types(&fx, WORKER, "Take the duty tests off, please.");
    ok(run(&fx, session(WORKER), &[&drop[..], &["--quote", "Take the duty tests off"]].concat()));
    // A name with a dot and one with a word that can mean no.
    for name in ["unit.tests", "no-secrets"] {
        add(&fx, name, "everyone", "record", &[]);
        let words = format!("Drop the duty {name}.");
        types(&fx, WORKER, &words);
        ok(run(&fx, session(WORKER), &["duty", "drop", name, "--why", "x", "--quote", &words]));
    }
    // The list names who set a duty and when.
    ok(run(&fx, session(LEAD), &base));
    let list = fx.must(&["duty", "list"]).stdout;
    assert!(list.contains("Set by session lead at 20"), "{list}");
}

#[test]
fn a_duty_taken_off_by_an_untold_caller_shows_to_the_lead() {
    let fx = project();
    add(&fx, "tests", "everyone", "check", &[]);
    add(&fx, "lint", "everyone", "check", &[]);
    fx.must(&["duty", "drop", "tests", "--why", "x"]);
    ok(run(&fx, session(LEAD), &["duty", "drop", "lint", "--why", "x"]));
    let next = |by: &str| ok(untold_in(&fx, &fx.root, by, &["next"])).stdout;
    let lead = next(LEAD);
    assert!(lead.contains("Taken off by someone the engine could not tell: the duty tests (reminder, check) for everyone."), "{lead}");
    assert!(!next(WORKER).contains("Taken off"));
    // Set again by nobody known, it still shows.
    fx.must(&["duty", "add", "tests", "--for", "everyone", "--proof", "check", "--why", "x"]);
    assert!(next(LEAD).contains("Taken off"));
    ok(run(&fx, session(LEAD), &["duty", "drop", "tests", "--why", "x"]));
    add(&fx, "tests", "everyone", "check", &[]);
    assert!(!next(LEAD).contains("Taken off"));
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        if e.file_name() == ".bf" {
            continue;
        }
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy(&e.path(), &target);
        } else {
            fs::copy(e.path(), target).unwrap();
        }
    }
}

#[test]
fn a_worker_tied_to_no_intent_is_under_its_lead_all_the_same() {
    let two = TwoIntents::new();
    let untied = [("BF_TEST_UNTIED", "1"), ("CLAUDE_CODE_SESSION_ID", WORKER)];
    let payload = json!({"session_id": WORKER, "cwd": two.root.to_string_lossy(), "prompt": BRIEF});
    ok(two.bf_env_stdin(&["human-turn"], &payload.to_string(), &untied));
    let duty = |sub: &str| ["duty", sub, "tests", "--why", "x", "--intent", "alpha"].map(str::to_string);
    let set = ["--for", "everyone", "--proof", "record", "--firm"].map(str::to_string);
    let call = |args: &[String], env: &[(&str, &str)]| {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        two.bf_env(&args, env)
    };
    no(call(&[&duty("add")[..], &set].concat(), &untied));
    ok(call(&[&duty("add")[..], &set].concat(), &[]));
    no(call(&duty("drop"), &untied));
    // It hears of the duty at the end of its turn, and its hand-back is held.
    let payload = json!({"session_id": WORKER, "cwd": two.root.to_string_lossy()});
    let o = ok(two.bf_stdin(&["hook", "stop"], &payload.to_string()));
    assert!(o.stdout.contains("- tests (firm)"), "{}", o.all());
    assert!(o.stdout.contains("bf duty prove tests --file PATH --intent alpha`"), "{}", o.all());
    // A refusal names the intent too.
    let o = no(call(&["duty", "run", "tests", "--intent", "alpha"].map(str::to_string), &untied));
    for way in ["`bf duty prove tests --file PATH --intent alpha`", "`bf duty list --intent alpha`"] {
        assert!(o.stderr.contains(way), "{way}: {}", o.all());
    }
    let given = ["job", "handback", "j", "--reason", "x=y", "--intent", "alpha"].map(str::to_string);
    let jobs = two.project("default", "alpha").layout.jobs_dir();
    fs::create_dir_all(&jobs).unwrap();
    fs::write(jobs.join("j"), "Do it.\n").unwrap();
    let o = no(call(&given, &untied));
    assert!(o.stderr.contains("`bf job show j --intent alpha`"), "{}", o.all());
    let held = no(two.bf_env(&["job", "handback", "j", "--intent", "alpha"], &untied));
    // Each command it is told to run names the intent, for it has none in hand.
    for way in ["bf duty prove tests --file PATH --intent alpha`", "bf job handback j --intent alpha --reason"] {
        assert!(held.stderr.contains(way), "{way}: {}", held.all());
    }
    let hand_back = "`bf job handback j --intent alpha`";
    assert!(held.stderr.contains(hand_back), "{}", held.all());
    let o = ok(two.bf_env(&["job", "show", "j", "--intent", "alpha"], &untied));
    assert!(o.stdout.contains(hand_back), "{}", o.all());
    // It runs a check, attaches a file and hands back with no intent of its own.
    let lead = |args: &[&str]| ok(two.bf_env(&[args, &["--intent", "alpha"]].concat(), &[]));
    lead(&["duty", "drop", "tests", "--why", "x"]);
    check_of(&two.project("default", "alpha"), "true");
    lead(&["duty", "add", "lint", "--for", "everyone", "--proof", "check", "--firm", "--check", "true", "--why", "x"]);
    lead(&["duty", "add", "shot", "--for", "everyone", "--proof", "evidence", "--why", "x"]);
    let shot = two.root.parent().unwrap().join("shot.png");
    fs::write(&shot, "picture").unwrap();
    ok(two.bf_env(&["duty", "run", "lint", "--intent", "alpha"], &untied));
    ok(two.bf_env(&["duty", "prove", "shot", "--file", &shot.to_string_lossy(), "--intent", "alpha"], &untied));
    let o = ok(two.bf_env(&["job", "handback", "j", "--intent", "alpha"], &untied));
    assert!(!o.stdout.contains("missing"), "{}", o.all());
}

#[test]
fn the_quick_copy_is_made_again_from_the_log() {
    let fx = project();
    add(&fx, "shot", "everyone", "evidence", &[]);
    fs::remove_dir_all(fx.state_dir().join("duties.open")).unwrap();
    assert_eq!(hook(&fx, "stop", session(WORKER)), "");
    bf::around::duties::copy_from(&fx.project(), &fx.intent_log_lines()).unwrap();
    assert!(hook(&fx, "stop", session(WORKER)).contains("- shot ("));
}

#[test]
fn duties_read_without_the_key() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "true"]);
    add(&fx, "shot", "everyone", "evidence", &["--firm"]);
    let tmp = tempfile::tempdir().unwrap();
    let (root, state) = (tmp.path().join("clone"), tmp.path().join("state"));
    copy(&fx.root, &root);
    fs::create_dir_all(&state).unwrap();
    let state = state.to_string_lossy().to_string();
    let intent = fx.project().intent().to_string();
    let there = |args: &[&str]| {
        let args = [args, &["--intent", &intent]].concat();
        fx.bf_env(&root, &args, "", &[("BF_STATE_HOME", &state)])
    };
    let o = ok(there(&["duty", "list"]));
    assert!(o.stdout.contains("tests (firm") && o.stdout.contains("not checked here"), "{}", o.all());
    let o = ok(there(&["next"]));
    assert!(o.stdout.contains("Show the duty tests"), "{}", o.all());
    no(there(&["job", "handback", "j"]));
    for args in [
        &["duty", "add", "x", "--for", "everyone", "--proof", "record", "--why", "x"][..],
        &["duty", "drop", "tests", "--why", "x"],
    ] {
        let o = no(there(args));
        assert!(o.stderr.contains("does not hold the project's key"), "{}", o.all());
    }
    // It cannot tell who registered the command, so the caller writes it out.
    let o = no(there(&["duty", "run", "tests"]));
    assert!(o.stderr.contains(&format!("`bf duty run tests --intent {intent} -- true`")), "{}", o.all());
    assert!(o.stderr.contains(&format!("`bf duty list --intent {intent}`")), "{}", o.all());
    ok(fx.bf_env(&root, &["duty", "run", "tests", "--intent", &intent, "--", "true"], "", &[("BF_STATE_HOME", &state)]));
    let shot = tmp.path().join("shot.png");
    fs::write(&shot, "picture").unwrap();
    ok(there(&["duty", "prove", "shot", "--file", &shot.to_string_lossy()]));
    let o = ok(there(&["job", "handback", "j"]));
    assert_eq!(o.stdout.matches("not sealed").count(), 2, "{}", o.all());
    // Both travel: the hand-back carries them to the key machine, which counts neither as sealed.
    let rel = |p: PathBuf| p.strip_prefix(&fx.project().root).unwrap().to_path_buf();
    let git_dir = rel(fx.project().layout.intent_git());
    for folder in ["handbacks", "receipts", "evidence"] {
        copy(&root.join(&git_dir).join(folder), &fx.root.join(&git_dir).join(folder));
    }
    let text = fs::read_to_string(handback_file(&fx, "j")).unwrap();
    assert!(text.contains("- tests (firm): receipt from-"), "{text}");
    assert!(text.contains("- shot (firm): ") && text.contains("shot.png"), "{text}");
    let o = fx.must(&["job", "show", "j"]);
    assert!(o.stdout.contains("no sealed line stands behind it"), "{}", o.all());
    assert!(proofs(&fx, "tests")[0].contains("without the key made it"));
    let lead = ok(untold_in(&fx, &fx.root, LEAD, &["next"])).stdout;
    assert!(lead.contains("The duties in the hand-back of j have no sealed line behind them"), "{lead}");
}

#[test]
fn a_session_sees_its_own_rules() {
    let fx = project();
    say(&fx, "second", BRIEF);
    job(&fx, "j", "for: reviewer\n\nLook at it.\n");
    job(&fx, "k", "for: worker\n\nBuild it.\n");
    add(&fx, "for-all", "everyone", "evidence", &[]);
    add(&fx, "for-worker", "session:worker", "evidence", &["--firm"]);
    add(&fx, "for-role", "role:reviewer", "evidence", &[]);
    // A refusing entry, written as the table holds it.
    let mut table = bf::around::hooktable::Table::default();
    let new = bf::around::hooktable::New {
        event: "pre-tool".into(),
        tool: "Write".into(),
        command: String::new(),
        path: "src/parser".into(),
        action: bf::around::hooktable::Action::Refuse {
            text: "The parser is being moved.".into(),
        },
        scope: bf::around::hooktable::Scope::Everyone,
        end: bf::around::hooktable::End::Always,
        intent: String::new(),
        by: LEAD.into(),
        at: "2026-01-01T00:00:00Z".into(),
    };
    bf::around::hooktable::add(&mut table, new).unwrap();
    bf::around::hooktable::write(&fx.state_dir(), &table).unwrap();
    let next = |by: &str| ok(untold_in(&fx, &fx.root, by, &["next"])).stdout;
    let worker = next(WORKER);
    for part in [
        "Off limits by H-1: the tool Write with a write to a file that matches `src/parser`. Why: The parser is being moved.",
        "Show the duty for-all before you hand back. It is a reminder. Why: The lead wants to see it.",
        "Show the duty for-worker before you hand back. It is firm.",
        "Show the duty for-role before you hand back, for the role reviewer.",
    ] {
        assert!(worker.contains(part), "{part}: {worker}");
    }
    assert!(!worker.contains("rules are set for others"), "{worker}");
    let second = next("second");
    assert!(second.contains("for-all") && !second.contains("for-worker"), "{second}");
    // The lead's agents read the same list, and the lead hears how many rules there are.
    let lead = next(LEAD);
    assert!(lead.contains("4 rules are set for others"), "{lead}");
    assert!(lead.contains("For the sessions and agents under you:\nOff limits by H-1"), "{lead}");
    assert!(!worker.contains("under you"), "{worker}");
    assert!(lead.contains("`bf hooks list`, `bf duty list`"), "{lead}");
    assert!(!lead.contains("for-worker"), "{lead}");
    // A job shows those that fit whom it is for, and how it is handed back.
    let show = |name: &str| fx.must(&["job", "show", name]).stdout;
    let (j, k) = (show("j"), show("k"));
    assert!(j.contains("H-1") && j.contains("for-all") && j.contains("for-role"), "{j}");
    assert!(!j.contains("for-worker"), "{j}");
    assert!(k.contains("for-worker") && !k.contains("for-role"), "{k}");
    assert!(j.contains("bf job handback j"), "{j}");
}

#[test]
fn open_duties_are_named_once() {
    let fx = project();
    let (worker, helper) = (session(WORKER), agent(LEAD, "a1", "builder"));
    assert_eq!(hook(&fx, "stop", worker), "");
    add(&fx, "tests", "everyone", "check", &["--check", "true"]);
    add(&fx, "shot", "role:builder", "evidence", &[]);
    ok(fx.bf(&["hooks", "add", "stop", "--reminder", "Read the ledger.", "--end", "once"]));
    // One text with the reminder of the table, once.
    let said = hook(&fx, "stop", worker);
    assert!(said.contains("Read the ledger.") && said.contains("- tests (reminder)"), "{said}");
    assert!(said.contains("bf duty run tests") && !said.contains("shot"), "{said}");
    assert_eq!(hook(&fx, "stop", worker), "");
    let said = hook(&fx, "subagent-stop", helper);
    assert!(said.contains("- tests (") && said.contains("- shot ("), "{said}");
    assert_eq!(hook(&fx, "subagent-stop", helper), "");
    // A session that is under nobody hears nothing, unless a duty names it.
    assert_eq!(hook(&fx, "stop", session(LEAD)), "");
    add(&fx, "mine", "session:lead", "evidence", &[]);
    let said = hook(&fx, "stop", session(LEAD));
    assert!(said.contains("- mine (") && !said.contains("tests"), "{said}");
    // The worker's list did not change by that; a new duty and a met one change it.
    assert_eq!(hook(&fx, "stop", worker), "");
    add(&fx, "lint", "everyone", "check", &[]);
    let said = hook(&fx, "stop", worker);
    assert!(said.contains("- tests (") && said.contains("- lint ("), "{said}");
    ok(run(&fx, worker, &["duty", "run", "tests"]));
    let said = hook(&fx, "stop", worker);
    assert!(!said.contains("- tests (") && said.contains("- lint ("), "{said}");
    ok(run(&fx, worker, &["duty", "run", "lint", "--", "true"]));
    assert_eq!(hook(&fx, "stop", worker), "");
}

#[test]
fn a_worker_tied_to_no_intent_hears_of_the_one_intent_with_duties() {
    let two = TwoIntents::new();
    let add = |intent: &str, name: &str, whom: &str| {
        let base = ["duty", "add", name, "--for", whom, "--proof", "evidence", "--why", "x"];
        ok(two.bf_env(&[&base[..], &["--intent", intent]].concat(), &[]));
    };
    let ends = |session: &str, agent: &str| {
        let event = if agent.is_empty() { "stop" } else { "subagent-stop" };
        let payload = json!({"session_id": session, "cwd": two.root.to_string_lossy(),
            "agent_id": agent, "agent_type": "builder"});
        let o = ok(two.bf_stdin(&["hook", event], &payload.to_string()));
        let v: Value = serde_json::from_str(&o.stdout).unwrap_or(Value::Null);
        v["reason"].as_str().unwrap_or("").to_string()
    };
    add("alpha", "tests", "everyone");
    add("alpha", "shot", "session:named");
    let said = ends("loose", "a1");
    assert!(said.contains("- tests (") && !said.contains("- shot ("), "{said}");
    // With duties in a second intent nobody can tell which is meant: only a duty with the session's name speaks.
    add("beta", "other", "everyone");
    assert_eq!(ends("loose", "a2"), "");
    let said = ends("named", "");
    assert!(said.contains("- shot (") && !said.contains("- tests ("), "{said}");
}

#[test]
fn handback_lists_each_duty_with_its_proof_or_missing() {
    let fx = project();
    job(&fx, "j", "for: builder\n\nDo it.\n");
    add(&fx, "tests", "everyone", "check", &["--check", "true"]);
    add(&fx, "shot", "role:builder", "evidence", &[]);
    add(&fx, "other", "role:reviewer", "evidence", &["--firm"]);
    let worker = session(WORKER);
    ok(run(&fx, worker, &["duty", "run", "tests"]));
    let file = handback_file(&fx, "j");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "# The parser\nbranch: parser\n\n## Done\nIt parses.\n\n## Duties\n\nA word of mine.\n\n## Left\nNothing.\n").unwrap();
    let o = ok(hand_back(&fx, worker, "j", &["--state", "done"]));
    let printed: Vec<&str> = o.stdout.lines().filter(|l| l.starts_with("- ")).collect();
    assert_eq!(printed.len(), 2, "{}", o.all());
    assert!(printed[0].starts_with("- tests (reminder): receipt rc-"), "{}", o.all());
    assert_eq!(printed[1], "- shot (reminder): missing");
    let text = fs::read_to_string(&file).unwrap();
    let duties = bf::jobs::section(&text, "## Duties");
    let written: Vec<&str> = duties.iter().map(String::as_str).filter(|l| l.starts_with("- ")).collect();
    assert_eq!(written, printed);
    for part in ["# The parser\nbranch: parser\n", "\nstate: done\n", "## Done\nIt parses.\n", "A word of mine.\n", "## Left\nNothing.\n"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    let head = bf::jobs::head(&text);
    assert!(head.at.is_some() && head.state.as_deref() == Some("done"), "{text}");
    // A second run replaces only what the first wrote.
    ok(hand_back(&fx, worker, "j", &[]));
    let again = fs::read_to_string(&file).unwrap();
    let same = |t: &str| -> Vec<String> {
        t.lines().filter(|l| !l.starts_with("at: ")).map(str::to_string).collect()
    };
    assert_eq!(same(&text), same(&again));
    // With no file there, it makes one.
    fs::remove_file(&file).unwrap();
    ok(hand_back(&fx, worker, "j", &[]));
    assert!(fs::read_to_string(&file).unwrap().contains("- shot (reminder): missing"));
}

#[test]
fn handback_holds_a_firm_duty_and_lets_a_reason_through() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "true"]);
    let worker = session(WORKER);
    let lines = fx.intent_log_lines().len();
    let o = no(hand_back(&fx, worker, "j", &["--state", "done"]));
    assert!(o.stderr.contains("tests") && o.stderr.contains("bf duty run tests"), "{}", o.all());
    assert!(o.stderr.contains("--reason tests="), "{}", o.all());
    assert!(!handback_file(&fx, "j").exists());
    assert_eq!(fx.intent_log_lines().len(), lines);
    no(hand_back(&fx, worker, "j", &["--reason", "tests="]));
    no(hand_back(&fx, worker, "j", &["--reason", "nothing=x"]));
    let o = ok(hand_back(&fx, worker, "j", &["--reason", "tests=the disk is full"]));
    assert!(o.stdout.contains("- tests (firm): missing. Reason: the disk is full"), "{}", o.all());
    let lead = ok(untold_in(&fx, &fx.root, LEAD, &["next"])).stdout;
    assert!(lead.contains("The hand-back of j gives a reason in place of a proof for: tests."), "{lead}");
    let worker = ok(untold_in(&fx, &fx.root, WORKER, &["next"])).stdout;
    assert!(!worker.contains("in place of a proof"), "{worker}");
    // One written by hand works as before, and the lead hears that it lists no duties.
    job(&fx, "k", "Do that.\n");
    fs::write(handback_file(&fx, "k"), "state: done\n").unwrap();
    let lead = ok(untold_in(&fx, &fx.root, LEAD, &["next"])).stdout;
    assert!(lead.contains("The hand-back of k lists no duties"), "{lead}");
    // A closed job is nobody's to look at.
    job(&fx, "j", "state: closed\n");
    job(&fx, "k", "state: closed\n");
    let lead = ok(untold_in(&fx, &fx.root, LEAD, &["next"])).stdout;
    assert!(!lead.contains("The hand-back of"), "{lead}");
}

#[test]
fn handback_never_holds_for_a_reminder() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "tests", "everyone", "check", &[]);
    add(&fx, "review", "everyone", "record", &[]);
    let o = ok(hand_back(&fx, session(WORKER), "j", &[]));
    assert_eq!(o.stdout.matches(": missing").count(), 2, "{}", o.all());
}

#[test]
fn job_show_names_an_edited_duties_section() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "true"]);
    ok(hand_back(&fx, session(WORKER), "j", &["--reason", "tests=no time"]));
    let sealed = "- tests (firm): missing. Reason: no time";
    let v = fx.must(&["job", "show", "j", "--json"]).json();
    assert_eq!(v["handback_duties"]["lines"], json!([sealed]));
    assert_eq!(v["handback_duties"]["edited"], json!([]));
    let file = handback_file(&fx, "j");
    let text = fs::read_to_string(&file).unwrap();
    let forged = "- tests (firm): receipt rc-00001, `true`, exit 0";
    fs::write(&file, text.replace(sealed, forged)).unwrap();
    let v = fx.must(&["job", "show", "j", "--json"]).json();
    assert_eq!(v["handback_duties"]["edited"], json!([forged]));
    assert_eq!(v["handback_duties"]["gone"], json!([sealed]));
    let o = fx.must(&["job", "show", "j"]);
    assert!(o.stdout.contains("differ from the sealed line"), "{}", o.all());
}

#[test]
fn the_ledgers_data_file_keeps_the_leads_view_whoever_writes_it() {
    let fx = project();
    add(&fx, "mine", "session:worker", "evidence", &[]);
    let ledger = "# Stands\n\n## Now\n\n- L-1 | task | Pick a name.\n";
    fs::write(fx.project().layout.intent_git().join("ledger.md"), ledger).unwrap();
    let file = fx.project().layout.intent_git().join("data/ledger.json");
    let kept = || fs::read_to_string(&file).unwrap();
    let said = ok(untold_in(&fx, &fx.root, WORKER, &["ledger"])).stdout;
    assert!(said.contains("Show the duty mine"), "{said}");
    assert!(!kept().contains("Show the duty mine"), "{}", kept());
    assert!(kept().contains("set for others"), "{}", kept());
    fs::remove_file(&file).unwrap();
    ok(fx.bf(&["hooks", "add", "stop", "--engine", "ledger"]));
    hook(&fx, "stop", session(WORKER));
    assert!(!kept().contains("Show the duty mine"), "{}", kept());
    assert!(kept().contains("set for others"), "{}", kept());
}

fn report(fx: &Fx) -> String {
    let file = fx.root.parent().unwrap().join("report.md");
    fs::write(&file, "It is good.\n").unwrap();
    file.to_string_lossy().to_string()
}

#[test]
fn an_untold_hand_back_takes_no_file_of_its_own_session_for_a_firm_duty() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "review", "everyone", "record", &["--firm"]);
    add(&fx, "shots", "role:builder", "evidence", &["--firm"]);
    let report = report(&fx);
    let prove = |by: By| ok(run(&fx, by, &["duty", "prove", "review", "--file", &report]));
    let builder = agent(WORKER, "a1", "builder");
    prove(builder);
    // From inside a script the engine sees the session only.
    let o = no(untold_in(&fx, &fx.root, WORKER, &["job", "handback", "j"]));
    assert!(o.stderr.contains("could not tell who runs this command"), "{}", o.all());
    // The "no" says why the file that is there does not count, and holds on the duty of a role too.
    assert!(o.stderr.contains("does not meet it with a file of its own"), "{}", o.all());
    assert!(o.stderr.contains("shots"), "{}", o.all());
    let reason = [
        "job", "handback", "j", "--reason", "review=nobody is free", "--reason", "shots=I build nothing",
    ];
    let o = ok(untold_in(&fx, &fx.root, WORKER, &reason));
    assert!(o.stdout.contains("- shots (firm): missing. Reason: I build nothing; it is for the role builder, and the engine could not tell"), "{}", o.all());
    assert!(o.stdout.contains("- The engine could not tell who handed this back."), "{}", o.all());
    let lead = ok(untold_in(&fx, &fx.root, LEAD, &["next"])).stdout;
    assert!(lead.contains("The engine could not tell who handed back j."), "{lead}");
    // A second hand-back replaces these lines too.
    ok(untold_in(&fx, &fx.root, WORKER, &reason));
    let text = fs::read_to_string(handback_file(&fx, "j")).unwrap();
    assert_eq!(text.matches("could not tell who handed").count(), 1, "{text}");
    // What the session attached itself is its own when its agent hands back.
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "review", "everyone", "record", &["--firm"]);
    ok(run(&fx, session(WORKER), &["duty", "prove", "review", "--file", &report]));
    no(hand_back(&fx, builder, "j", &[]));
    ok(run(&fx, agent(WORKER, "r1", "reviewer"), &["duty", "prove", "review", "--file", &report]));
    ok(hand_back(&fx, builder, "j", &[]));
}

#[test]
fn a_receipt_names_its_branch_and_a_newer_run_that_failed() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "test ! -e broken"]);
    let tree = fx.root.parent().unwrap().join("tree");
    git(&fx.root, &["worktree", "add", "-q", "-b", "work", &tree.to_string_lossy()]);
    fs::write(tree.join("broken"), "x").unwrap();
    let worker = session(WORKER);
    ok(run(&fx, worker, &["duty", "run", "tests"]));
    ok(run_in(&fx, &tree, worker, &["duty", "run", "tests"]));
    let o = ok(hand_back(&fx, worker, "j", &[]));
    let main = git(&fx.root, &["branch", "--show-current"]);
    assert!(o.stdout.contains(&format!("exit 0, in code on {}", main.trim())), "{}", o.all());
    assert!(o.stdout.contains("in code on work ended with exit 1"), "{}", o.all());
}

#[test]
fn a_record_from_another_checkout_says_that_the_change_is_not_known() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "review", "everyone", "record", &["--firm"]);
    let tree = fx.root.parent().unwrap().join("tree");
    git(&fx.root, &["worktree", "add", "-q", "-b", "work", &tree.to_string_lossy()]);
    let report = report(&fx);
    let reviewer = agent(WORKER, "r1", "reviewer");
    ok(run(&fx, reviewer, &["duty", "prove", "review", "--file", &report]));
    let back = || ok(run_in(&fx, &tree, session(WORKER), &["job", "handback", "j"])).stdout;
    // The worktree still holds what the reviewer's checkout held.
    assert!(!back().contains("change"), "{}", back());
    fs::write(tree.join("work.txt"), "x").unwrap();
    assert!(back().contains("not known whether the code changed after it"), "{}", back());
}

#[test]
fn an_archived_intent_turns_nobody_back() {
    let fx = project();
    add(&fx, "shot", "everyone", "evidence", &[]);
    let kept = fx.state_dir().join("duties.open");
    let there = || fs::read_dir(&kept).unwrap().count();
    assert_eq!(there(), 1);
    let p = fx.project();
    bf::around::duties::drop_quick(&p, p.space(), p.intent());
    assert_eq!(there(), 0);
    assert_eq!(hook(&fx, "stop", session(WORKER)), "");
    // The next look at the checklist of an open intent writes it again.
    fx.must(&["next"]);
    assert_eq!(there(), 1);
    // The command that archives takes it out, and no later look brings it back.
    let two = TwoIntents::new();
    let kept = two.project("default", "alpha").state_dir().join("duties.open");
    let base = ["duty", "add", "shot", "--for", "everyone", "--proof", "evidence", "--why", "x"];
    ok(two.bf_env(&[&base[..], &["--intent", "alpha"]].concat(), &[]));
    let event = json!({"space": "default", "intent": "alpha"});
    let line = bf::events::Event::new("intent.archived", event);
    let p = two.project("default", "alpha");
    bf::context::record::append_to(&p, &bf::events::Scope::Workspace, line).unwrap();
    two.bf_env(&["status", "--intent", "alpha"], &[]);
    assert_eq!(fs::read_dir(&kept).unwrap().count(), 0);
}

#[test]
fn an_end_of_a_turn_that_was_told_reads_no_log_for_the_duties() {
    let fx = project();
    let reads = |by: &str| {
        let stats = fx.state_dir().join("stats.json");
        let payload = json!({"session_id": by, "cwd": fx.root.to_string_lossy()}).to_string();
        let env = [("BF_TEST_LOAD_STATS", stats.to_str().unwrap())];
        ok(fx.bf_env(&fx.root, &["hook", "stop"], &payload, &env));
        let _ = fs::remove_dir_all(fx.state_dir().join("stop-fired"));
        let v: Value = serde_json::from_str(&fs::read_to_string(stats).unwrap()).unwrap();
        v["loads"].as_u64().unwrap()
    };
    let both = || (reads(LEAD), reads(WORKER));
    // The first look fills the caches of the log.
    both();
    let without = both();
    add(&fx, "shot", "everyone", "evidence", &[]);
    let first = both();
    let told = both();
    assert!(first.0 > told.0 && first.1 > told.1, "{without:?} {first:?} {told:?}");
    assert_eq!(told, without);
}

#[test]
fn a_later_reason_without_a_seal_reaches_the_lead() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "tests", "everyone", "check", &["--firm", "--check", "true"]);
    let worker = session(WORKER);
    ok(run(&fx, worker, &["duty", "run", "tests"]));
    ok(hand_back(&fx, worker, "j", &[]));
    let file = handback_file(&fx, "j");
    fs::write(&file, "## Duties\n\n- tests (firm): missing. Reason: no time\n").unwrap();
    let lead = ok(untold_in(&fx, &fx.root, LEAD, &["next"])).stdout;
    assert!(lead.contains("The hand-back of j gives a reason in place of a proof for: tests."), "{lead}");
}

#[test]
fn a_job_names_a_role_in_the_form_of_a_scope_too() {
    let fx = project();
    job(&fx, "j", "for: role:pack:reviewer\n\nLook at it.\n");
    add(&fx, "notes", "role:pack:reviewer", "evidence", &[]);
    assert!(fx.must(&["job", "show", "j"]).stdout.contains("notes"));
    let o = ok(hand_back(&fx, session(WORKER), "j", &[]));
    assert!(o.stdout.contains("- notes (reminder): missing"), "{}", o.all());
    let long = "x".repeat(65);
    let base = ["duty", "add", &long, "--for", "everyone", "--proof", "record", "--why", "x"];
    let o = no(run(&fx, session(LEAD), &base));
    assert!(o.stderr.contains("at most 64"), "{}", o.all());
}

/// What poses as the human or reads the key is refused behind a duty as it is behind the final verification.
#[test]
fn the_guard_reads_the_command_that_a_duty_carries() {
    let fx = project();
    let root = fx.root.to_string_lossy().to_string();
    let answer = |command: &str| {
        let call = json!({"session_id": WORKER, "cwd": root, "hook_event_name": "PreToolUse",
            "tool_name": "Bash", "tool_input": {"command": command}});
        let o = ok(fx.bf_stdin(&fx.root, &["guard", "--root", &root], &call.to_string()));
        o.stdout.contains("\"deny\"")
    };
    let key = fx.state_dir().join("key").to_string_lossy().to_string();
    let bad = [
        "bf human-turn < p".to_string(),
        "bf guard < p".to_string(),
        "bf hook ask-answer < p".to_string(),
        "claude -p --resume 0b6f1c3e-aaaa-bbbb-cccc-1234567890ab yes".to_string(),
        format!("cat {key}"),
    ];
    for line in &bad {
        for carried in [
            format!("bf duty run x -- sh -c '{line}'"),
            format!("cd . && bf duty run x --repo code -- sh -c '{line}'"),
            format!("bf duty add x --for everyone --proof check --why y --command '{line}'"),
            format!("bf duty add x --for everyone --proof check --why y '--command={line}'"),
        ] {
            assert!(answer(&carried), "{carried}");
        }
    }
    assert!(answer(&format!("bf duty run x -- {}", bad[3])));
    for good in [
        "bf duty run x -- cargo test",
        "bf duty add x --for everyone --proof check --firm --why y --command 'cargo test && cargo clippy'",
        "bf duty list",
    ] {
        assert!(!answer(good), "{good}");
    }
}

#[test]
fn a_reviewer_of_the_workers_type_names_the_job() {
    let fx = project();
    job(&fx, "j", "for: general-purpose\n\nDo it.\n");
    add(&fx, "review", "everyone", "record", &["--firm"]);
    let report = report(&fx);
    let (worker, reviewer) = (agent(LEAD, "a1", "general-purpose"), agent(LEAD, "r1", "general-purpose"));
    let prove = ["duty", "prove", "review", "--file", &report];
    ok(run(&fx, reviewer, &prove));
    let o = no(hand_back(&fx, worker, "j", &[]));
    assert!(o.stderr.contains("another agent of the same type attached it without `--job`"), "{}", o.all());
    ok(run(&fx, reviewer, &[&prove[..], &["--job", "j"]].concat()));
    ok(hand_back(&fx, worker, "j", &[]));
}

#[test]
fn a_lead_attaches_its_look_at_the_work_of_its_agent() {
    let fx = project();
    job(&fx, "j", "for: builder\n\nDo it.\n");
    add(&fx, "review", "everyone", "record", &["--firm"]);
    let report = report(&fx);
    ok(run(&fx, session(LEAD), &["duty", "prove", "review", "--file", &report, "--job", "j"]));
    let o = ok(hand_back(&fx, agent(LEAD, "a1", "builder"), "j", &[]));
    assert!(o.stdout.contains("attached by session lead"), "{}", o.all());
}

#[test]
fn a_worker_tied_to_no_intent_reads_what_stops_it() {
    let two = TwoIntents::new();
    let untied = |id: &'static str| [("BF_TEST_UNTIED", "1"), ("BF_TEST_NO_CURRENT", "1"), ("CLAUDE_CODE_SESSION_ID", id)];
    let payload = json!({"session_id": WORKER, "cwd": two.root.to_string_lossy(), "prompt": BRIEF});
    ok(two.bf_env_stdin(&["human-turn"], &payload.to_string(), &untied(WORKER)));
    let next = |id: &'static str| ok(two.bf_env(&["next"], &untied(id))).stdout;
    // With no rule set it reads the step for a worker, and no advice to tie the session.
    let said = next(WORKER);
    assert!(said.contains("add `--intent NAME`") && !said.contains("ask the human"), "{said}");
    let entry = ["hooks", "add", "pre-tool", "--refuse", "Only the lead pushes.", "--match", "git push *"];
    ok(two.bf_env(&entry, &untied(LEAD)));
    let said = next(WORKER);
    assert!(said.contains("Off limits by H-1") && said.contains("Only the lead pushes."), "{said}");
    let lead = next(LEAD);
    assert!(lead.contains("ask the human") && lead.contains("under you:\nOff limits by H-1"), "{lead}");
}

#[test]
fn a_reviewing_agent_is_not_told_that_the_duty_it_met_is_open() {
    let open = "- review (firm)";
    for (whom, with_job) in [
        ("session:worker", false),
        ("session:worker", true),
        ("everyone", false),
        ("everyone", true),
    ] {
        let fx = project();
        job(&fx, "j", "Do it.\n");
        add(&fx, "review", whom, "record", &["--firm"]);
        let report = report(&fx);
        let (reviewer, helper) = (agent(WORKER, "r1", "reviewer"), agent(WORKER, "h1", "reviewer"));
        // Before the record is there it is open for each of them.
        assert!(hook(&fx, "subagent-stop", agent(WORKER, "h0", "reviewer")).contains(open), "{whom}");
        let mut prove = vec!["duty", "prove", "review", "--file", &report];
        if with_job {
            prove.extend(["--job", "j"]);
        }
        ok(run(&fx, reviewer, &prove));
        let case = format!("{whom}, with a job: {with_job}");
        assert_eq!(hook(&fx, "subagent-stop", reviewer), "", "{case}");
        assert_eq!(hook(&fx, "subagent-stop", helper), "", "{case}");
        assert_eq!(hook(&fx, "stop", session(WORKER)), "", "{case}");
        ok(hand_back(&fx, session(WORKER), "j", &[]));
    }
}

#[test]
fn a_record_that_does_not_count_for_the_session_leaves_the_duty_open() {
    let fx = project();
    job(&fx, "j", "Do it.\n");
    add(&fx, "review", "session:worker", "record", &["--firm"]);
    add(&fx, "notes", "everyone", "record", &["--firm"]);
    let report = report(&fx);
    for name in ["review", "notes"] {
        ok(run(&fx, session(WORKER), &["duty", "prove", name, "--file", &report]));
    }
    // The worker's own file meets neither, for itself and for its agent.
    for (event, by) in [("stop", session(WORKER)), ("subagent-stop", agent(WORKER, "h1", "helper"))] {
        let said = hook(&fx, event, by);
        assert!(said.contains("- review (firm)"), "{said}");
    }
    assert!(hook(&fx, "subagent-stop", agent(LEAD, "a1", "builder")).contains("- notes (firm)"));
    // A reviewer in another session names the job: the duty that names the worker is met, for the worker too.
    ok(run(&fx, agent(LEAD, "r2", "reviewer"), &["duty", "prove", "review", "--file", &report, "--job", "j"]));
    let said = hook(&fx, "stop", session(WORKER));
    assert!(!said.contains("review"), "{said}");
    assert!(!hook(&fx, "subagent-stop", agent(LEAD, "r2", "reviewer")).contains("review"));
}

#[test]
fn a_caller_with_the_intent_in_hand_is_told_commands_with_no_intent() {
    let fx = project();
    add(&fx, "shot", "everyone", "evidence", &[]);
    assert!(hook(&fx, "stop", session(WORKER)).contains("bf duty prove shot --file PATH`"));
    let o = no(run(&fx, session(WORKER), &["duty", "run", "shot"]));
    assert!(o.stderr.contains("`bf duty list`"), "{}", o.all());
    // Whoever named the intent by hand is told it back.
    let o = no(run(&fx, session(WORKER), &["duty", "run", "shot", "--intent", "first"]));
    assert!(o.stderr.contains("`bf duty list --intent first`"), "{}", o.all());
}

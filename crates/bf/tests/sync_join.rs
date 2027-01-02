//! Two machines that hold the project's key write one log. The remote is a bare repository in a temporary folder.
//! The second machine is a clone with a state folder of its own, and holds the key in a file or in its environment.

use crate::common;
use crate::parts::{in_parts, Part};
use bf::flow::decide::{decide, Standing};
use bf::flowcmd::gather::{gather_any, Want};
use bf::context::caller::Caller;
use bf::key::VARIABLE;
use bf::statecache::Cx;
use bf::store::Project;
use bf::verify::record::{record, Handed};
use bf::verify::start::start;
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const FIRST: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
const SECOND: &str = "7d2e4a10-aaaa-bbbb-cccc-1234567890ab";
const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n";

/// The machines' common ground.
struct Net {
    fx: Fx,
    tmp: tempfile::TempDir,
    /// Dropped last: the place of the kept start.
    _place: Option<std::sync::Arc<Flock>>,
}

/// One machine: its clone, its state folder, the key when it is in the environment, and its session.
struct Machine<'a> {
    fx: &'a Fx,
    root: PathBuf,
    state: PathBuf,
    key: Option<String>,
    session: &'static str,
    /// The second that every command of it reads from the clock, or the real one.
    second: Option<String>,
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let (a, b) = (e.path(), to.join(e.file_name()));
        if a.is_dir() {
            copy(&a, &b);
        } else {
            fs::copy(a, b).unwrap();
        }
    }
}

/// A project whose first machine has synced, with its design records on the remote.
fn net() -> Net {
    let (fx, tmp) = kept_start("sync_join::net", &|| {
        let n = new_net();
        (n.fx, Some(n.tmp))
    });
    Net { _place: fx.place(), fx, tmp: tmp.unwrap() }
}

/// The same, built through every call.
fn new_net() -> Net {
    let fx = Fx::light_intent();
    let tmp = tempfile::tempdir().unwrap();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), DESIGN).unwrap();
    // The workspace log has a line of its own.
    let line = json!({"space": "default", "change": "c0"});
    let line = bf::events::Event::new("space.edit.dropped", line);
    bf::context::record::append_to(&p, &bf::events::Scope::Workspace, line).unwrap();
    fs::write(fx.root.join("app.txt"), "app\n").unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "bare.git"]);
    git(&fx.root, &["add", "-A"]);
    git(&fx.root, &["commit", "-q", "-m", "all"]);
    git(&fx.root, &["branch", "-M", "main"]);
    let bare = tmp.path().join("bare.git");
    git(&fx.root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&bare, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    git(&fx.root, &["push", "-q", "-u", "origin", "main"]);
    let n = Net { fx, tmp, _place: None };
    n.first().sync();
    n
}

impl Net {
    fn bare(&self) -> PathBuf {
        self.tmp.path().join("bare.git")
    }
    fn first(&self) -> Machine<'_> {
        Machine {
            fx: &self.fx,
            root: self.fx.root.clone(),
            state: self.fx.state_base.clone(),
            key: None,
            session: FIRST,
            second: None,
        }
    }
    /// A machine that was made before.
    fn again(&self, name: &str) -> Machine<'_> {
        Machine {
            fx: &self.fx,
            root: fs::canonicalize(self.tmp.path().join(name)).unwrap(),
            state: self.tmp.path().join(format!("{name}-state")),
            key: None,
            session: SECOND,
            second: None,
        }
    }
    /// Another machine as it is after a sync: a clone, and the state folder of the first as it stands now.
    fn machine(&self, name: &str) -> Machine<'_> {
        let root = self.tmp.path().join(name);
        git(self.tmp.path(), &["clone", "-q", "bare.git", name]);
        let state = self.tmp.path().join(format!("{name}-state"));
        copy(&self.fx.state_base, &state);
        let m = Machine {
            fx: &self.fx,
            root: fs::canonicalize(root).unwrap(),
            state,
            key: None,
            session: SECOND,
            second: None,
        };
        let p = m.project();
        let f = bf::session::files::SessionFile {
            space: Some(p.space().to_string()),
            intent: Some(p.intent().to_string()),
            ..Default::default()
        };
        bf::session::files::write(&p, SECOND, &f).unwrap();
        m
    }
    /// The same with the key in the environment and no key file.
    fn cloud(&self, name: &str) -> Machine<'_> {
        let mut m = self.machine(name);
        let file = m.project().key_path();
        m.key = Some(fs::read_to_string(&file).unwrap());
        fs::remove_file(file).unwrap();
        m
    }
    fn tip(&self) -> String {
        git(&self.bare(), &["rev-parse", "main"]).trim().to_string()
    }
    fn branches(&self) -> Vec<String> {
        let all = git(&self.bare(), &["for-each-ref", "--format=%(refname:short)", "refs/heads"]);
        all.lines().map(str::to_string).filter(|b| b != "main").collect()
    }
    /// The remote takes no push to these branches.
    #[cfg(unix)]
    fn shut(&self, refs: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.bare().join("hooks/update");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let script = format!("#!/bin/sh\ncase \"$1\" in {refs}) echo the door is shut >&2; exit 1;; esac\n");
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn open(&self) {
        let _ = fs::remove_file(self.bare().join("hooks/update"));
    }
}

impl Machine<'_> {
    fn project(&self) -> Project {
        let mut p = Project::discover(&self.root).unwrap();
        p.state_base = Some(self.state.clone());
        p.reload_policy().unwrap();
        p
    }
    fn run(&self, args: &[&str], stdin: &str) -> Out {
        let state = self.state.to_string_lossy().to_string();
        let mut env = vec![("BF_STATE_HOME", state.as_str())];
        if let Some(key) = &self.key {
            env.push((VARIABLE, key));
        }
        if let Some(second) = &self.second {
            env.push(("BF_TEST_NOW", second));
        }
        self.fx.bf_env(&self.root, args, stdin, &env)
    }
    fn bf(&self, args: &[&str]) -> Out {
        let mut all = args.to_vec();
        if !matches!(args[0], "sync" | "hook" | "human-turn") {
            all.extend(["--space", "default", "--intent", "first"]);
        }
        self.run(&all, "")
    }
    fn must(&self, args: &[&str]) -> Out {
        let o = self.bf(args);
        assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
        o
    }
    /// The list that the main session shows the human.
    fn shows(&self, list: &[&str]) -> Out {
        let place = ["--space", "default", "--intent", "first"];
        self.seen(None, &[list, &place[..]].concat())
    }
    /// A command that the guard saw first, as the harness runs it.
    fn seen(&self, agent: Option<(&str, &str)>, args: &[&str]) -> Out {
        let command = format!("bf {}", args.join(" "));
        let mut call = json!({"tool_name": "Bash", "tool_input": {"command": command},
            "session_id": self.session, "cwd": self.root.to_string_lossy()});
        if let Some((id, kind)) = agent {
            call["agent_id"] = json!(id);
            call["agent_type"] = json!(kind);
        }
        self.run(&["guard"], &call.to_string());
        let o = self.run(args, "");
        assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
        o
    }
    /// The same for a command of the main session that may be refused.
    fn asks(&self, args: &[&str]) -> Out {
        let call = json!({"tool_name": "Bash", "tool_input": {"command": format!("bf {}", args.join(" "))},
            "session_id": self.session, "cwd": self.root.to_string_lossy()});
        self.run(&["guard"], &call.to_string());
        self.run(args, "")
    }
    fn sync(&self) -> Value {
        self.must(&["sync", "--json"]).json()
    }
    fn no(&self) -> String {
        let o = self.bf(&["sync"]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.all());
        o.all()
    }
    fn human(&self, text: &str) {
        let payload = json!({"session_id": self.session, "cwd": self.root.to_string_lossy(),
            "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": text});
        let o = self.run(&["human-turn"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        // The next command brings it from the spool into the log.
        self.must(&["next"]);
    }
    fn stop(&self) -> Value {
        let payload = json!({"session_id": self.session, "cwd": self.root.to_string_lossy(),
            "hook_event_name": "Stop"});
        let o = self.run(&["hook", "stop"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        serde_json::from_str(&o.stdout).unwrap_or(Value::Null)
    }
    fn log_file(&self) -> PathBuf {
        self.project().log_path()
    }
    fn text(&self) -> String {
        fs::read_to_string(self.log_file()).unwrap()
    }
    fn lines(&self) -> Vec<Value> {
        self.text().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }
    fn workspace_lines(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.project().workspace_log_path()).unwrap();
        text.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }
    /// Both logs verify whole, with their heads.
    fn verifies(&self) {
        let o = self.must(&["log", "--verify"]);
        assert!(!o.all().contains("does not"), "{}", o.all());
        let p = self.project();
        let key = self.key.clone().or_else(|| p.read_key()).unwrap();
        for place in [bf::events::Place::Intent, bf::events::Place::Workspace] {
            let text = fs::read_to_string(place.log_path(&p)).unwrap();
            let all: Vec<&str> = text.lines().collect();
            let bad = bf::remote::join::bad_seal(&key, place.seal_name(&p).as_deref(), &all, 0);
            assert_eq!(bad, None, "{}", place.show(&p));
            let lines: Vec<Value> = all.iter().map(|l| serde_json::from_str(l).unwrap()).collect();
            crate::join_numbers::known_to_the_table(&lines);
            let head = bf::events::read_head_at(&p, place).unwrap();
            let last: Value = serde_json::from_str(all[head.count as usize - 1]).unwrap();
            assert_eq!(last["h"], head.last_hash.as_str(), "{}", place.show(&p));
        }
    }
    fn standing(&self) -> Standing {
        let p = self.project();
        let g = gather_any(&mut Cx::new(&p), Want::default()).unwrap();
        decide(&g.input())
    }
    fn decided(&self, what: &str) {
        self.must(&[
            "decision", "add", "--important", "--what", what, "--why", "Less code.", "--undo", "Split it.",
            "--redo-cost", "An hour.",
        ]);
    }
    fn gate(&self, name: &str, kind: &str) {
        self.must(&["gate", "open", name, "--kind", kind]);
        self.must(&["page", "set", &format!("gate-{name}"), "https://example.com/x"]);
    }
    /// The data of the page of a gate, as it was opened last.
    fn page_of(&self, gate: &str) -> String {
        let data = self.project().layout.intent_git().join(format!("data/gate-{gate}.json"));
        fs::read_to_string(data).unwrap()
    }
    fn approve(&self, gate: &str) {
        self.human(&format!("Yes, I approve the {gate}."));
        let quote = format!("I approve the {gate}");
        self.must(&["gate", "approve", gate, "--quote", &quote]);
    }
    fn verify_started(&self) -> String {
        start(&mut Cx::new(&self.project()), &who("asker"), &[]).unwrap().token
    }
    fn verify_recorded(&self, token: &str, pass: bool) {
        let file = self.state.join("results.md");
        let word = if pass { "pass" } else { "fail" };
        fs::write(&file, format!("- N-1 | {word} | It was tried.\n  steps: Opened it.\n")).unwrap();
        let dirs = [self.root.display().to_string()];
        let handed = Handed {
            token,
            file: &file,
            dirs: &dirs,
        };
        record(&mut Cx::new(&self.project()), &who("verifier"), &handed).unwrap();
    }
    fn write(&self, rel: &str, text: &str) {
        fs::write(self.project().records_dir().join(rel), text).unwrap();
    }
    fn head(&self) -> String {
        git(&self.root, &["rev-parse", "HEAD"]).trim().to_string()
    }
}

fn who(session: &str) -> Caller {
    Caller {
        session: session.into(),
        agent: String::new(),
        agent_type: String::new(),
    }
}

fn find<'v>(lines: &'v [Value], kind: &str, part: &str) -> &'v Value {
    let hit = |l: &&Value| l["kind"] == kind && l.to_string().contains(part);
    lines.iter().rfind(hit).unwrap_or_else(|| panic!("no {kind} with {part}"))
}

fn first_seals(lines: &[Value]) -> Vec<String> {
    let first = |l: &Value| l["first_h"].as_str().or(l["h"].as_str()).unwrap().to_string();
    lines.iter().map(first).collect()
}

fn no_line_twice(lines: &[Value]) {
    let seals = first_seals(lines);
    let once: BTreeSet<&String> = seals.iter().collect();
    assert_eq!(once.len(), seals.len(), "a line is there twice");
}

#[test]
fn the_later_machine_puts_its_lines_after() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.decided("One table.");
    a.write("a.md", "# A\n");
    a.sync();
    let there = a.text();
    b.decided("Two tables.");
    b.write("b.md", "# B\n");
    let said = b.sync();
    // The remote's lines are unchanged, and the ones written here come after them.
    assert!(b.text().starts_with(&there));
    assert_eq!(said["joined"][0]["log"], "default/first");
    assert_eq!(said["joined"][0]["ids"], json!([{"was": "D-1", "is": "D-2"}]));
    let lines = b.lines();
    let moved = find(&lines, "decision.added", "Two tables.");
    assert_eq!(moved["id"], "D-2");
    let from = there.lines().count();
    assert_eq!(moved["put_before"], json!([{"from": from, "to": from}]));
    assert!(moved["first_h"].is_string());
    b.verifies();
    assert_eq!(b.head(), n.tip());

    a.sync();
    assert_eq!(a.text(), b.text());
    assert_eq!(a.head(), n.tip());
    a.verifies();
    // Every version of the log in the history of the branch is the beginning of the next one.
    let rel = a.log_file();
    let rel = rel.strip_prefix(&a.root).unwrap().to_str().unwrap();
    let all = git(&a.root, &["log", "--reverse", "--format=%H", "--", rel]);
    let versions: Vec<String> =
        all.lines().map(|c| git(&a.root, &["show", &format!("{c}:{rel}")])).collect();
    // The first commit of the fixture holds a log of its own.
    let versions = &versions[1..];
    assert!(versions.len() >= 3);
    for (one, next) in versions.iter().zip(&versions[1..]) {
        assert!(next.starts_with(one));
    }
    // Both go on from there.
    a.decided("Three tables.");
    a.sync();
    b.sync();
    assert_eq!(a.text(), b.text());
    b.verifies();
}

#[test]
fn a_number_in_another_log_moves_too() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.decided("One table.");
    a.sync();
    b.human("Please make an intent named second.");
    let asked = |lines: &[Value]| find(lines, "human.turn", "named second")["seq"].clone();
    let was = asked(&b.lines());
    let p = b.project();
    let used = json!({"space": "default", "log": "default/first", "turn": was, "quote": "second"});
    let used = bf::events::Event::new("space.archived", used);
    bf::context::record::append_to(&p, &bf::events::Scope::Workspace, used).unwrap();
    b.sync();
    let is = asked(&b.lines());
    assert_ne!(was, is);
    let lines = b.workspace_lines();
    let line = find(&lines, "space.archived", "default/first");
    assert_eq!(line["turn"], is);
    // It kept its place and says what it was sealed with first.
    assert!(line["first_h"].is_string() && line["put_before"].is_null());
    b.verifies();
    a.sync();
    a.verifies();
}

#[test]
fn a_foreign_line_with_a_bad_seal_stops_the_join() {
    let n = net();
    let (a, b, c) = (n.first(), n.machine("b"), n.machine("c"));
    let rel = a.log_file();
    let rel = rel.strip_prefix(&a.root).unwrap().to_str().unwrap();
    let base = b.text();
    let next = base.lines().count() + 1;
    // A line somebody wrote by hand on the remote.
    fs::write(b.log_file(), format!("{base}{{\"seq\":{next},\"kind\":\"there\"}}\n")).unwrap();
    git(&b.root, &["commit", "-q", "-am", "by hand"]);
    git(&b.root, &["push", "-q", "origin", "main"]);
    a.human("a second word");
    let (tip, here) = (n.tip(), a.text());
    let said = a.no();
    assert!(said.contains(&format!("Line {next} of {rel}")), "{said}");
    assert_eq!((a.text(), n.tip()), (here, tip));
    // The other way round: a line changed by hand here is given no new seal.
    git(&b.root, &["revert", "--no-edit", "HEAD"]);
    git(&b.root, &["push", "-q", "origin", "main"]);
    c.decided("One table.");
    c.sync();
    a.human("a third word");
    fs::write(a.log_file(), a.text().replace("a third word", "a better word")).unwrap();
    let said = a.no();
    assert!(said.contains("given a new one"), "{said}");
    a.verifies_not();
}

impl Machine<'_> {
    fn verifies_not(&self) {
        assert_ne!(self.bf(&["log", "--verify"]).code, 0);
    }
}

#[test]
fn a_moved_word_covers_nothing_from_elsewhere() {
    let n = net();
    let a = n.first();
    a.decided("One table.");
    a.gate("plan", "design");
    a.sync();
    let b = n.machine("b");
    b.must(&["next"]);
    // There the gate is opened again, a decision is added and a promise changes.
    a.write("design.md", &DESIGN.replace("a second", "two seconds"));
    a.gate("plan", "design");
    a.decided("Two tables.");
    a.sync();
    // Here the human answers what stood there before.
    b.human("Yes, I approve the plan. I saw the whole list.");
    b.must(&["word", "--quote", "I approve the plan. I saw the whole list", "--gate", "plan", "--seen"]);
    assert!(b.standing().gates[0].approved);
    b.sync();
    let st = b.standing();
    assert!(!st.gates[0].approved && !st.design_approved, "{:?}", st.gates);
    assert!(st.approved.is_empty(), "{:?}", st.approved);
    assert_eq!(st.open_list, [bf::flow::decide::Open::Entry("D-2".into())]);
    // The message does not approve the new page either when it is recorded again.
    let o = b.bf(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
    // A new one does.
    b.approve("plan");
    assert!(b.standing().design_approved);
}

#[test]
fn a_message_from_before_the_join_does_not_speak_of_the_gate_that_came() {
    let n = net();
    let a = n.first();
    a.gate("plan", "design");
    a.sync();
    let b = n.machine("b");
    a.gate("plan", "design");
    a.sync();
    b.human("Yes, I approve the plan.");
    b.sync();
    let o = b.bf(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("speaks of another page"), "{}", o.all());
    assert!(!b.standing().design_approved);
}

/// An intent that is ready for its final gate, on both machines.
fn verified(n: &Net) -> (Machine<'_>, Machine<'_>) {
    let a = n.first();
    a.gate("plan", "design");
    a.approve("plan");
    a.sync();
    let token = a.verify_started();
    a.verify_recorded(&token, true);
    a.sync();
    (n.first(), n.machine("b"))
}

#[test]
fn a_moved_final_gate_is_opened_again() {
    let n = net();
    let (a, b) = verified(&n);
    a.decided("One table.");
    a.sync();
    b.gate("done", "final");
    let said = b.sync();
    assert_eq!(said["joined"][0]["final_gate"], "done");
    assert!(b.standing().gates.iter().any(|g| g.name == "done" && g.moved));
    let next = b.must(&["next"]).all();
    assert!(next.contains("Open it again"), "{next}");
    b.gate("done", "final");
    // The page that was published before the sync is the one that its page compares with.
    let data = b.project().layout.intent_git().join("data/gate-done.json");
    let page = fs::read_to_string(data).unwrap();
    let with = "compared with round 1 of the gate done, the last one that was published";
    assert!(page.contains(with), "{page}");
    b.approve("done");
    assert!(b.standing().final_approved);
}

#[test]
fn a_finding_that_a_sync_brings_after_the_opening_holds_the_final_yes_back() {
    let n = net();
    let (a, b) = verified(&n);
    a.gate("done", "final");
    a.sync();
    b.sync();
    b.must(&["check", "security", "open", "--saw", "A token stands in the log."]);
    b.sync();
    a.sync();
    a.human("Yes, I approve the done.");
    let o = a.bf(&["gate", "approve", "done", "--quote", "I approve the done"]);
    assert!(o.code != 0 && o.all().contains("A token stands in the log."), "{}", o.all());
    assert!(!a.standing().final_approved);
    let id = o.all()[o.all().find("S-").unwrap()..][..8].to_string();
    a.must(&["check", "security", "aside", &id, "--why", "It can wait."]);
    a.must(&["gate", "approve", "done", "--quote", "I approve the done"]);
    assert!(a.standing().final_approved);
}

#[test]
fn a_moved_final_approval_does_not_finish() {
    let n = net();
    let (a, _) = verified(&n);
    a.decided("One table.");
    a.gate("done", "final");
    a.sync();
    let c = n.machine("c");
    a.decided("Two tables.");
    a.sync();
    c.approve("done");
    assert!(c.standing().final_approved);
    c.sync();
    let st = c.standing();
    assert!(!st.final_approved && !st.finished);
    let (_, why) = st.final_outdated().unwrap();
    assert!(why.elsewhere);
    // The rest of the word counts: it covers the entry the page showed, and not the one from elsewhere.
    assert_eq!(st.open_list, [bf::flow::decide::Open::Entry("D-2".into())]);
    c.gate("done", "final");
    assert!(c.page_of("done").contains(YES_FROM_ELSEWHERE), "{}", c.page_of("done"));
}

const YES_FROM_ELSEWHERE: &str = "your last yes on this gate does not count. The reason at that time: a sync brought lines of another machine";

#[test]
fn the_page_after_a_moved_yes_to_an_older_opening_says_why_it_does_not_count() {
    let n = net();
    let a = n.first();
    a.gate("plan", "design");
    a.sync();
    let b = n.machine("b");
    a.gate("plan", "design");
    a.sync();
    b.approve("plan");
    b.sync();
    assert!(!b.standing().design_approved);
    b.gate("plan", "design");
    assert!(b.page_of("plan").contains(YES_FROM_ELSEWHERE), "{}", b.page_of("plan"));
    b.approve("plan");
    b.gate("plan", "design");
    assert!(!b.page_of("plan").contains("Not approved yet"));
}

#[test]
fn a_moved_word_does_not_loosen_the_judge_or_the_absence() {
    let n = net();
    let a = n.first();
    a.must(&["judge", "mode", "strict"]);
    a.sync();
    let b = n.machine("b");
    // There strict is set once more, and the human goes away.
    let p = a.project();
    let line = bf::flowcmd::events::mode_set(bf::flow::decide::JudgeMode::Strict);
    bf::context::record::append(&p, "mode.set", line).unwrap();
    a.human("I am away for the day.");
    a.must(&["word", "--quote", "I am away", "--absent"]);
    a.sync();
    b.human("The judge may be less strict, and I am back.");
    b.must(&["word", "--quote", "The judge may be less strict, and I am back", "--loosen-judge", "--back"]);
    b.must(&["judge", "mode", "normal"]);
    b.sync();
    let st = b.standing();
    assert_eq!(st.mode, bf::flow::decide::JudgeMode::Strict);
    assert!(!st.loosen_allowed && st.absent);
    // The flag that the hooks and the guard read says the same.
    let state = bf::state::fold::replay(&b.project()).unwrap();
    assert!(state.absent.on);
}

#[test]
fn a_joined_log_passes_no_verification_alone() {
    let n = net();
    let a = n.first();
    a.gate("plan", "design");
    a.approve("plan");
    a.sync();
    let b = n.machine("b");
    // There one is started later and fails. Here one passes.
    let token = b.verify_started();
    b.verify_recorded(&token, true);
    let token = a.verify_started();
    a.verify_recorded(&token, false);
    a.sync();
    let said = b.sync();
    assert_eq!(said["joined"][0]["verifications"], json!([2]));
    let st = b.standing();
    assert_eq!((st.under_way, st.joined_away), (Some(2), vec![2]));
    let o = b.bf(&["gate", "open", "done", "--kind", "final"]);
    assert_eq!(o.code, 2, "{}", o.all());
    // It is given up, and the failed one is the newest again.
    b.must(&["verify", "abandon", "V-2", "--why", "Two machines verified."]);
    let st = b.standing();
    assert_eq!(st.under_way, None);
    assert!(st.verification.is_some_and(|v| v.n == 1 && !v.passing));
}

#[test]
fn one_verification_with_two_results_counts_as_not_recorded() {
    let n = net();
    let a = n.first();
    a.gate("plan", "design");
    a.approve("plan");
    let token = a.verify_started();
    a.sync();
    let b = n.machine("b");
    a.verify_recorded(&token, false);
    a.sync();
    b.verify_recorded(&token, true);
    b.sync();
    let st = b.standing();
    assert_eq!((st.under_way, st.joined_away), (Some(1), vec![1]));
    assert!(st.verification.is_none());
}

#[test]
fn two_verifications_with_one_number() {
    let n = net();
    let a = n.first();
    a.gate("plan", "design");
    a.approve("plan");
    a.sync();
    let b = n.machine("b");
    a.verify_started();
    a.sync();
    let token = b.verify_started();
    b.verify_recorded(&token, true);
    let said = b.sync();
    assert_eq!(said["joined"][0]["ids"], json!([{"was": "V-1", "is": "V-2"}]));
    let lines = b.lines();
    let ns = |kind: &str| -> Vec<u64> {
        let of = lines.iter().filter(|l| l["kind"] == kind);
        of.map(|l| l["n"].as_u64().unwrap()).collect()
    };
    assert_eq!(ns("verify.started"), [1, 2]);
    assert_eq!(ns("verify.recorded"), [2]);
}

#[test]
fn two_main_sessions_on_one_intent_are_named() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.human("A word on the first machine.");
    a.sync();
    b.human("A word on the second machine.");
    b.sync();
    let lines = b.lines();
    let line = lines.last().unwrap();
    assert_eq!(line["kind"], "log.joined");
    assert_eq!(line["sessions"], json!([FIRST, SECOND]));
    let own = b.lines();
    let moved = find(&own, "human.turn", "second machine");
    let (first, last) = (line["first"].as_u64().unwrap(), line["last"].as_u64().unwrap());
    assert!((first..=last).contains(&moved["seq"].as_u64().unwrap()));
    assert_eq!(last, own.len() as u64 - 1);
    let next = b.must(&["next"]).all();
    assert!(next.contains(FIRST) && next.contains(SECOND), "{next}");
    // The other machine hears of it too. A later sync of each that joins nothing ends it there.
    a.sync();
    assert!(a.must(&["next"]).all().contains(SECOND));
    for m in [&a, &b] {
        // What it wrote since goes behind the lines of the other one first.
        m.sync();
        m.sync();
        let next = m.must(&["next"]).all();
        assert!(!next.contains("Two main sessions"), "{next}");
    }
    b.verifies();
}

// ---- the end of a turn ----

#[test]
fn every_turn_end_syncs_on_a_cloud_key_machine() {
    let n = net();
    let (a, b) = (n.first(), n.cloud("b"));
    b.write("b.md", "# B\n");
    b.human("A word in the cloud.");
    assert_eq!(b.stop()["decision"], Value::Null);
    assert_eq!(b.head(), n.tip());
    // With nothing to send it reaches no remote.
    let away = n.tmp.path().join("away.git");
    fs::rename(n.bare(), &away).unwrap();
    let said = b.stop();
    assert!(said["decision"].is_null() && said["systemMessage"].is_null(), "{said}");
    fs::rename(&away, n.bare()).unwrap();
    // A lasting machine makes no push.
    a.write("a.md", "# A\n");
    let tip = n.tip();
    a.stop();
    assert_eq!(n.tip(), tip);
}

#[test]
fn the_turn_end_names_no_state_branch() {
    let n = net();
    let b = n.cloud("b");
    let config = b.root.join("factory/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(&config, text.replace("state_branch = \"main\"\n", "")).unwrap();
    let tip = n.tip();
    let said = b.stop();
    assert!(said["reason"].as_str().unwrap().contains("run `bf sync` once"), "{said}");
    assert_eq!(n.tip(), tip);
    assert!(b.stop()["decision"].is_null(), "said once");
    assert!(!fs::read_to_string(&config).unwrap().contains("state_branch"));
}

#[test]
fn a_no_at_the_turn_end_is_handed_once() {
    let n = net();
    let b = n.cloud("b");
    b.write("b.md", "# B\n");
    let away = n.tmp.path().join("away.git");
    fs::rename(n.bare(), &away).unwrap();
    let said = b.stop();
    assert_eq!(said["decision"], "block", "{said}");
    assert!(said["reason"].as_str().unwrap().contains("could not reach"), "{said}");
    let line = said["systemMessage"].as_str().unwrap();
    assert_eq!(line.lines().count(), 1, "{line}");
    let head = b.head();
    let again = b.stop();
    assert!(again["decision"].is_null(), "{again}");
    assert_eq!(again["systemMessage"], said["systemMessage"]);
    assert_eq!(b.head(), head, "the commit stays");
    // The next turn tries again.
    fs::rename(&away, n.bare()).unwrap();
    assert!(b.stop()["decision"].is_null());
    assert_eq!(b.head(), n.tip());
}

#[test]
fn a_cloud_key_machine_puts_its_id_into_the_name_of_a_receipt() {
    let n = net();
    let b = n.cloud("b");
    b.gate("plan", "design");
    b.approve("plan");
    let run = |m: &Machine| {
        let started = m.seen(None, &["verify", "start", "--json"]).json();
        let token = started["token"].as_str().unwrap().to_string();
        let agent = Some(("verifier-1", "verifier"));
        m.seen(None, &["check", "add", "works", "--why", "x", "--", "true"]);
        m.seen(agent, &["verify", "run", "--token", &token, "works"]);
        let mut names: Vec<String> = fs::read_dir(m.project().receipts_dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|f| f.starts_with("rc-"))
            .collect();
        names.sort();
        names
    };
    let names = run(&b);
    let id = bf::standing::own::machine(&b.project()).unwrap();
    assert_eq!(names, [format!("rc-{}-00001.toml", id.trim())]);
    let a = n.first();
    a.gate("plan", "design");
    a.approve("plan");
    assert_eq!(run(&a), ["rc-00001.toml"]);
}

#[test]
fn a_cloud_key_machine_is_not_told_again_what_the_remote_holds_already() {
    let n = net();
    let b = n.cloud("b");
    let state = b.project().state_dir().join("sync-remotes.json");
    fs::remove_file(&state).unwrap();
    b.write("b.md", "# B\n");
    assert_eq!(b.sync()["first_push"], false);
    // A machine with its key in a file that never pushed there is told.
    let c = n.machine("c");
    fs::remove_file(c.project().state_dir().join("sync-remotes.json")).unwrap();
    c.write("c.md", "# C\n");
    assert_eq!(c.sync()["first_push"], true);
}

// ---- the waiting branch ----

#[cfg(unix)]
#[test]
fn a_refused_push_goes_to_a_waiting_branch() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    n.shut("refs/heads/main");
    b.write("b.md", "# B\n");
    b.decided("One table.");
    let said = b.must(&["sync"]).stdout;
    assert!(said.contains("the door is shut") && said.contains("bf-waiting/main/"), "{said}");
    let branches = n.branches();
    assert_eq!(branches.len(), 1);
    assert_eq!(git(&n.bare(), &["rev-parse", &branches[0]]).trim(), b.head());
    // It goes on there, and puts its newer commits in place of the ones that wait.
    b.decided("Two tables.");
    b.sync();
    assert_eq!(n.branches(), branches);

    // The next machine with the key takes it in and deletes it.
    n.open();
    a.decided("Three tables.");
    let said = a.sync();
    assert_eq!(said["taken"], json!([{"branch": branches[0], "kept": null}]));
    assert!(n.branches().is_empty());
    assert_eq!(fs::read_to_string(a.project().records_dir().join("b.md")).unwrap(), "# B\n");
    a.verifies();
    let ids: Vec<Value> = a.standing().open_list.iter().map(|o| json!(format!("{o:?}"))).collect();
    assert_eq!(ids.len(), 3, "{ids:?}");

    // Its own machine comes back with more, after the other one went on in the same file.
    a.write("b.md", "# B, and more\n");
    a.sync();
    b.decided("Four tables.");
    b.sync();
    assert_eq!(b.head(), n.tip());
    assert_eq!(fs::read_to_string(b.project().records_dir().join("b.md")).unwrap(), "# B, and more\n");
    no_line_twice(&b.lines());
    b.verifies();
    a.sync();
    assert_eq!(a.text(), b.text());
    let what = |t: &str| a.text().matches(t).count();
    for text in ["One table.", "Two tables.", "Three tables.", "Four tables."] {
        assert_eq!(what(text), 1, "{text}");
    }
}

#[cfg(unix)]
#[test]
fn a_push_refused_everywhere_gives_both_reasons() {
    let n = net();
    let b = n.machine("b");
    n.shut("*");
    b.write("b.md", "# B\n");
    let said = b.no();
    assert!(said.contains("only on this machine"), "{said}");
    assert_eq!(said.matches("the door is shut").count(), 2, "{said}");
}

#[test]
fn a_sync_can_go_straight_to_the_waiting_branch() {
    let n = net();
    let b = n.machine("b");
    let tip = n.tip();
    b.write("b.md", "# B\n");
    let said = b.must(&["sync", "--waiting", "--json"]).json();
    assert!(said["waits"]["why"].is_null(), "{said}");
    assert_eq!(n.tip(), tip);
    assert_eq!(n.branches().len(), 1);
    // When it may push after all, its own branch goes.
    b.sync();
    assert_eq!(b.head(), n.tip());
    assert!(n.branches().is_empty());
}

#[test]
fn a_waiting_branch_that_moved_is_not_deleted() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    b.write("b.md", "# B\n");
    b.must(&["sync", "--waiting"]);
    let branch = n.branches().remove(0);
    // It moves on between the look of the other machine and its push.
    b.write("c.md", "# C\n");
    git(&b.root, &["add", "-A"]);
    git(&b.root, &["commit", "-q", "-m", "more"]);
    git(&b.root, &["push", "-q", "origin", "HEAD:refs/heads/later"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = n.bare().join("hooks/post-update");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        let script = format!("#!/bin/sh\ngit update-ref refs/heads/{branch} refs/heads/later\n");
        fs::write(&hook, script).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        let said = a.sync();
        assert_eq!(said["taken"][0]["branch"], branch.as_str());
        assert_eq!(said["taken"][0]["kept"], "moved", "{said}");
        assert!(n.branches().contains(&branch));
        // The next sync takes the rest.
        fs::remove_file(&hook).unwrap();
        let said = a.sync();
        assert!(said["taken"][0]["kept"].is_null(), "{said}");
        assert!(!n.branches().contains(&branch));
        assert!(a.project().records_dir().join("c.md").is_file());
    }
}

#[cfg(unix)]
impl Net {
    /// The host takes pushes and lets nobody delete a branch, as some do.
    fn keeps_branches(&self) {
        self.on_update("case \"$3\" in *[!0]*) ;; *) echo HTTP 403 >&2; exit 1;; esac");
    }
    fn on_update(&self, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.bare().join("hooks/update");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn a_waiting_branch_that_may_not_be_deleted_is_taken_in_once() {
    let n = net();
    let (a, b, c) = (n.first(), n.machine("b"), n.machine("c"));
    b.write("b.md", "# B\n");
    b.decided("One table.");
    b.must(&["sync", "--waiting"]);
    let branch = n.branches().remove(0);
    n.keeps_branches();
    let said = a.must(&["sync"]).all();
    let line = said.lines().find(|l| l.contains(&branch)).unwrap();
    assert!(line.contains("Took in") && line.contains("does no harm"), "{said}");
    assert_eq!(said.matches(&branch).count(), 1, "{said}");
    for raw in ["HTTP 403", "remote:", "error:", "rejected", "hook"] {
        assert!(!said.contains(raw), "{raw}: {said}");
    }
    assert_eq!(n.branches(), std::slice::from_ref(&branch));

    // Nothing new came, so no later sync says or sends anything about it, on any machine. The first
    // sync after the clone may still send the lines on the rule files that it saw.
    let said = a.must(&["sync"]).all();
    assert!(!said.contains(&branch), "{said}");
    let tip = n.tip();
    for m in [&a, &c, &a] {
        let said = m.must(&["sync"]).all();
        assert!(!said.contains(&branch), "{said}");
        assert_eq!(n.tip(), tip);
        let look = m.must(&["sync", "--check"]).all();
        assert!(!look.contains(&branch), "{look}");
    }
    a.write("a.md", "# A\n");
    let said = a.sync();
    assert_eq!((&said["taken"], &said["cleared"]), (&json!([]), &json!([])), "{said}");
    let taken = || a.workspace_lines().iter().filter(|l| l["kind"] == "waiting.taken").count();
    assert_eq!(taken(), 1);

    // What its machine sends there after that is new, and is taken in once too.
    b.write("more.md", "# More\n");
    b.must(&["sync", "--waiting"]);
    let said = a.sync();
    assert_eq!(said["taken"], json!([{"branch": branch, "kept": "refused"}]));
    assert!(a.project().records_dir().join("more.md").is_file());
    assert_eq!(a.sync()["taken"], json!([]));
    assert_eq!(taken(), 2);
    a.verifies();

    // A machine that may delete it does.
    n.open();
    let said = c.sync();
    assert_eq!((&said["taken"], &said["cleared"]), (&json!([]), &json!([branch])), "{said}");
    assert!(n.branches().is_empty());
    assert_eq!(a.text().matches("One table.").count(), 1);
}

/// A machine sends its commits to its own waiting branch, and to the state branch later, after a rebase. The host lets it
/// delete nothing, so the branch goes to the commits that are in, and nobody takes the old ones for new.
#[cfg(unix)]
#[test]
fn an_own_waiting_branch_that_may_not_be_deleted_looks_new_to_nobody() {
    let n = net();
    let (a, b, r) = (n.first(), n.machine("b"), n.machine("r"));
    fs::remove_file(r.project().key_path()).unwrap();
    n.keeps_branches();
    b.write("b.md", "# B\n");
    b.decided("One table.");
    b.must(&["sync", "--waiting"]);
    let branch = n.branches().remove(0);
    a.decided("Two tables.");
    a.write("a.md", "# A\n");
    git(&a.root, &["add", "-A"]);
    git(&a.root, &["commit", "-q", "-m", "a"]);
    git(&a.root, &["push", "-q", "origin", "HEAD:main"]);
    let said = b.must(&["sync"]).all();
    assert!(!said.contains(&branch) && !said.contains("HTTP 403"), "{said}");
    assert_eq!(b.head(), n.tip());
    assert_eq!(git(&n.bare(), &["rev-parse", &branch]).trim(), n.tip());
    // The file goes on, so that the old commits would be in conflict with it now.
    b.write("b.md", "# B, and more\n");
    b.sync();
    let tip = n.tip();
    for m in [&a, &b, &r] {
        let said = m.must(&["sync"]).all();
        assert!(!said.contains(&branch), "{said}");
        assert_eq!(n.tip(), tip);
    }
    a.verifies();
}

/// A commit that is made while a sync talks to the remote was neither checked nor named, so it stays here: not on the
/// state branch, and not on the own waiting branch that is moved after a refused delete.
#[cfg(unix)]
#[test]
fn a_commit_made_during_a_sync_goes_nowhere() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    b.write("b.md", "# B\n");
    b.must(&["sync", "--waiting"]);
    let branch = n.branches().remove(0);
    a.write("a.md", "# A\n");
    git(&a.root, &["add", "-A"]);
    git(&a.root, &["commit", "-q", "-m", "a"]);
    git(&a.root, &["push", "-q", "origin", "HEAD:main"]);
    let commit = "echo secret > private.txt && git add private.txt && git commit -q -m private";
    n.on_update(&format!(
        "case \"$3\" in *[!0]*) exit 0;; esac\n[ -e {root}/private.txt ] || env -i PATH=\"$PATH\" HOME=/nowhere \\\n\
         GIT_AUTHOR_NAME=x GIT_AUTHOR_EMAIL=x@localhost GIT_COMMITTER_NAME=x GIT_COMMITTER_EMAIL=x@localhost \\\n\
         sh -c 'cd {root} && {commit}' >&2\nexit 1",
        root = b.root.display()
    ));
    b.must(&["sync"]);
    assert!(git(&b.root, &["log", "-1", "--format=%s"]).contains("private"));
    assert_eq!(git(&n.bare(), &["rev-parse", &branch]).trim(), n.tip());
    assert!(!git(&n.bare(), &["log", "--all", "--name-only"]).contains("private.txt"));

    // The other window: after the commits were named, and before the push.
    let c = n.machine("c");
    git(&c.root, &["config", "user.name", "x"]);
    git(&c.root, &["config", "user.email", "x@localhost"]);
    c.write("c.md", "# C\n");
    git(&c.root, &["add", "-A"]);
    git(&c.root, &["commit", "-q", "-m", "named"]);
    let mut named = Vec::new();
    bf::remote::sync::run(&mut Cx::new(&c.project()), &mut |others| {
        named.extend(others.to_vec());
        fs::write(c.root.join("private.txt"), "secret\n").unwrap();
        git(&c.root, &["add", "private.txt"]);
        git(&c.root, &["commit", "-q", "-m", "private"]);
    })
    .unwrap();
    assert!(named.len() == 1 && named[0].ends_with("named"), "{named:?}");
    assert!(git(&n.bare(), &["log", "-3", "--format=%s", "main"]).contains("named"));
    assert!(!git(&n.bare(), &["log", "--all", "--name-only"]).contains("private.txt"));
    assert!(c.root.join("private.txt").is_file());
}

/// Many branches that the host keeps cost a sync with nothing to do one push, not one each.
#[cfg(unix)]
#[test]
fn the_branches_that_a_host_keeps_are_tried_with_one_push() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    b.write("b.md", "# B\n");
    b.must(&["sync", "--waiting"]);
    let first = n.branches().remove(0);
    for i in 0..4 {
        git(&n.bare(), &["branch", &format!("bf-waiting/main/m{i}"), &first]);
    }
    let count = n.bare().join("pushes");
    n.keeps_branches();
    let hook = n.bare().join("hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\necho one >> pushes\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    a.sync();
    a.sync();
    fs::write(&count, "").unwrap();
    let said = a.sync();
    assert_eq!((&said["taken"], &said["cleared"]), (&json!([]), &json!([])), "{said}");
    assert_eq!(fs::read_to_string(&count).unwrap().lines().count(), 1);
    assert_eq!(n.branches().len(), 5);
    n.open();
    assert_eq!(a.sync()["cleared"].as_array().unwrap().len(), 5);
    assert!(n.branches().is_empty());
}

/// The host turns a whole push down when one of its branches may not go, as a hook over the push or a rule of the host does.
/// The others go one by one, and later syncs do not try the refused ones alone again.
#[cfg(unix)]
#[test]
fn one_branch_that_a_host_keeps_does_not_hold_the_others() {
    use std::os::unix::fs::PermissionsExt;
    for kept in [1, 4] {
        let n = net();
        let (a, b) = (n.first(), n.machine("b"));
        b.write("b.md", "# B\n");
        b.must(&["sync", "--waiting"]);
        let first = git(&n.bare(), &["rev-parse", &n.branches()[0]]).trim().to_string();
        for i in 0..6 {
            // The kept ones are the first that are tried.
            let name = if i < kept { "a-kept" } else { "m" };
            git(&n.bare(), &["branch", &format!("bf-waiting/main/{name}{i}"), &first]);
        }
        let hook = n.bare().join("hooks/pre-receive");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        let script = "#!/bin/sh\necho one >> pushes\nwhile read old new name; do\n\
            case \"$new $name\" in *[!0]*' '*) ;; *a-kept*) echo rule >&2; exit 1;; esac\ndone\n";
        fs::write(&hook, script).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        let said = a.must(&["sync"]).all();
        assert!(!said.contains("rule") && !said.contains("error"), "{kept}: {said}");
        // More than a few refusals end it for one sync, and the next one goes on behind them.
        a.sync();
        let left = n.branches();
        assert_eq!(left.len(), kept, "{left:?}");
        assert!(left.iter().all(|b| b.contains("a-kept")), "{left:?}");
        // With nothing new it is one push again.
        let count = n.bare().join("pushes");
        fs::write(&count, "").unwrap();
        let tip = n.tip();
        a.sync();
        assert_eq!((fs::read_to_string(&count).unwrap().lines().count(), n.tip()), (1, tip), "{kept}");
        // A new one beside them goes all the same.
        git(&n.bare(), &["branch", "bf-waiting/main/z", &first]);
        a.sync();
        assert_eq!(n.branches(), left);
        a.verifies();
    }
}

#[cfg(unix)]
#[test]
fn an_own_waiting_branch_that_can_only_grow_is_no_failure() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    b.write("b.md", "# B\n");
    b.must(&["sync", "--waiting"]);
    let branch = n.branches().remove(0);
    a.write("a.md", "# A\n");
    git(&a.root, &["add", "-A"]);
    git(&a.root, &["commit", "-q", "-m", "a"]);
    git(&a.root, &["push", "-q", "origin", "HEAD:main"]);
    n.shut("refs/heads/bf-waiting/*");
    let said = b.must(&["sync"]).all();
    assert!(!said.contains("the door is shut"), "{said}");
    assert_eq!(b.head(), n.tip());
    assert_eq!(n.branches(), std::slice::from_ref(&branch));
    // The next one with the key takes it in, and no later one does.
    assert_eq!(a.sync()["taken"], json!([{"branch": branch, "kept": "refused"}]));
    // The lines on the rule files that a machine saw first go too.
    for m in [&a, &b] {
        assert_eq!(m.sync()["taken"], json!([]));
    }
    let tip = n.tip();
    for m in [&a, &b, &a] {
        assert_eq!(m.sync()["taken"], json!([]));
    }
    assert_eq!(n.tip(), tip);
}

#[test]
fn a_waiting_branch_with_a_bad_seal_is_skipped() {
    let n = net();
    let (a, b, c) = (n.first(), n.machine("b"), n.machine("c"));
    b.human("a true word");
    b.must(&["sync", "--waiting"]);
    let bad = n.branches().remove(0);
    // Somebody changes the words on the waiting branch.
    fs::write(b.log_file(), b.text().replace("a true word", "a false word")).unwrap();
    git(&b.root, &["commit", "-q", "-am", "by hand"]);
    git(&b.root, &["push", "-q", "origin", &format!("HEAD:refs/heads/{bad}")]);
    c.write("c.md", "# C\n");
    c.must(&["sync", "--waiting"]);
    let said = a.sync();
    assert_eq!(said["skipped"][0]["branch"], bad.as_str());
    assert!(said["skipped"][0]["why"].as_str().unwrap().contains("seal"), "{said}");
    // The other one is in, and the skipped one stands.
    assert_eq!(said["taken"].as_array().unwrap().len(), 1);
    assert_eq!(n.branches(), [bad]);
    assert!(!a.text().contains("a false word"));
    assert!(a.project().records_dir().join("c.md").is_file());
    a.verifies();
}

#[test]
fn a_waiting_branch_with_a_conflict_stays() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    b.write("a.md", "# There\n");
    b.must(&["sync", "--waiting"]);
    a.write("a.md", "# Here\n");
    let said = a.sync();
    let why = said["skipped"][0]["why"].as_str().unwrap();
    assert!(why.contains("a.md"), "{said}");
    assert_eq!(n.branches().len(), 1);
    assert_eq!(a.head(), n.tip());
}

#[test]
fn a_reader_takes_no_waiting_branch_and_names_it() {
    let n = net();
    let b = n.machine("b");
    let r = n.machine("r");
    fs::remove_file(r.project().key_path()).unwrap();
    b.write("b.md", "# B\n");
    b.must(&["sync", "--waiting"]);
    let branch = n.branches().remove(0);
    let said = r.must(&["sync"]).stdout;
    assert!(said.contains(&branch), "{said}");
    assert_eq!(n.branches(), std::slice::from_ref(&branch));
    let next = r.must(&["next"]).all();
    assert!(next.contains(&branch), "{next}");
    // A reader's own work waits there too, and a machine with the key takes it.
    r.write("r.md", "# R\n");
    r.must(&["sync", "--waiting"]);
    assert_eq!(n.branches().len(), 2);
    n.first().sync();
    assert!(n.branches().is_empty());
    assert!(n.fx.project().records_dir().join("r.md").is_file());
}

// ---- cases at the edges of a join ----

#[test]
fn two_hook_entries_with_one_id_both_stay() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    let add = |m: &Machine, text: &str| {
        m.must(&["hooks", "add", "stop", "--reminder", text]);
    };
    add(&a, "look at the list");
    a.sync();
    add(&b, "look at the page");
    b.sync();
    a.sync();
    for m in [&a, &b] {
        let lines = m.workspace_lines();
        let table = bf::events::hooklog::table_of(&lines);
        let ids: Vec<&str> = table.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["H-1", "H-2"]);
        let moved = find(&lines, "hook.added", "look at the page");
        assert_eq!((&moved["id"], &moved["entry"]["id"]), (&json!("H-2"), &json!("H-2")));
    }
}

/// A commit message says nothing about what was taken: only a sealed line does.
#[test]
fn a_commit_message_takes_no_branch_and_drops_no_commit() {
    let n = net();
    let (a, b, c) = (n.first(), n.machine("b"), n.machine("c"));
    c.write("c.md", "# C\n");
    c.must(&["sync", "--waiting"]);
    let waits = c.head();
    // The waiting branch has a conflict here, so nobody can take it.
    a.write("c.md", "# Mine\n");
    git(&b.root, &["commit", "-q", "--allow-empty", "-m", "x\n\nbf-taken: HEAD"]);
    git(&b.root, &["commit", "-q", "--allow-empty", "-m", &format!("x\n\nbf-taken: {waits}")]);
    git(&b.root, &["push", "-q", "origin", "main"]);
    a.sync();
    assert_eq!(fs::read_to_string(a.project().records_dir().join("c.md")).unwrap(), "# Mine\n");
    assert_eq!(a.head(), n.tip());
    assert_eq!(n.branches().len(), 1, "a branch nobody took stays");
}

/// The line that says a branch was taken goes along when the log that holds it is joined again.
#[test]
fn a_branch_taken_before_a_second_join_is_not_taken_twice() {
    let n = net();
    let (a, b, c) = (n.first(), n.machine("b"), n.machine("c"));
    b.write("b.md", "# B\n");
    b.decided("One table.");
    b.must(&["sync", "--waiting"]);
    // The first machine takes it in, and may not push it yet.
    let line = json!({"space": "default", "change": "c1"});
    let line = bf::events::Event::new("space.edit.dropped", line);
    bf::context::record::append_to(&c.project(), &bf::events::Scope::Workspace, line).unwrap();
    n.shut_once(&c);
    let said = a.sync();
    assert!(n.bare().join("moved").exists(), "{said}");
    assert!(n.branches().is_empty(), "{:?}", n.branches());
    a.verifies();
    let taken = a.workspace_lines().iter().filter(|l| l["kind"] == "waiting.taken").count();
    assert_eq!(taken, 1);
    // Its own machine comes back after the file went on.
    a.write("b.md", "# B, and more\n");
    a.sync();
    b.decided("Two tables.");
    b.sync();
    assert_eq!(b.head(), n.tip());
    no_line_twice(&b.lines());
    b.verifies();
}

impl Net {
    /// The first push to the state branch finds that another machine pushed its lines just before.
    fn shut_once(&self, other: &Machine) {
        use std::os::unix::fs::PermissionsExt;
        git(&other.root, &["add", "-A"]);
        git(&other.root, &["commit", "-q", "-m", "from elsewhere"]);
        git(&other.root, &["push", "-q", "origin", "main:refs/heads/next"]);
        let path = self.bare().join("hooks/pre-receive");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let script = "#!/bin/sh\n[ -e moved ] && exit 0\ntouch moved\nunset GIT_QUARANTINE_PATH\n\
            git update-ref refs/heads/main refs/heads/next\ngit update-ref -d refs/heads/next\n";
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn a_no_whose_words_change_is_handed_once() {
    let n = net();
    let b = n.cloud("b");
    b.write("b.md", "# B\n");
    // The remote's own words are others at each try.
    let script = n.tmp.path().join("away.sh");
    fs::write(&script, "echo \"failed after $(date +%N) ns\" >&2\nexit 1\n").unwrap();
    let away = format!("sh '{}'", script.display());
    git(&b.root, &["config", "remote.origin.uploadpack", &away]);
    let said = b.stop();
    assert_eq!(said["decision"], "block", "{said}");
    let again = b.stop();
    assert!(again["decision"].is_null(), "{again}");
    assert_ne!(again["systemMessage"], said["systemMessage"], "the words did change");
    // An end that was turned back already is not turned back for a new "no".
    fs::remove_file(b.project().state_dir().join("sync-said")).unwrap();
    let payload = json!({"session_id": b.session, "cwd": b.root.to_string_lossy(),
        "hook_event_name": "Stop", "stop_hook_active": true});
    let o = b.run(&["hook", "stop"], &payload.to_string());
    let v: Value = serde_json::from_str(&o.stdout).unwrap();
    assert!(v["decision"].is_null() && v["systemMessage"].is_string(), "{v}");
    // It waits for the next prompt, and comes once.
    let prompt = json!({"session_id": b.session, "cwd": b.root.to_string_lossy(), "prompt": "Go on."});
    let next = || b.run(&["hook", "prompt"], &prompt.to_string()).stdout;
    assert!(next().contains("could not reach"));
    assert!(!next().contains("could not reach"));
}

#[test]
fn a_commit_made_while_the_rebase_runs_stays_on_the_branch() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.write("a.md", "one\ntwo\n");
    a.sync();
    b.sync();
    b.write("a.md", "one\ntwo\nthree\n");
    b.sync();
    a.write("a.md", "zero\none\ntwo\n");
    // git runs this when it merges the record that both sides changed.
    let ran = n.tmp.path().join("ran");
    let driver = n.tmp.path().join("driver.sh");
    let root = a.root.display();
    let late = a.project().records_dir().join("late.md");
    let script = format!(
        "if [ ! -e '{ran}' ]; then touch '{ran}'; echo late > '{late}'\n\
         env -i PATH=\"$PATH\" git -C '{root}' add '{late}'\n\
         env -i PATH=\"$PATH\" git -C '{root}' -c user.name=t -c user.email=t@example.com commit -q -m late\n\
         fi\ngit merge-file \"$1\" \"$2\" \"$3\"\n",
        ran = ran.display(),
        late = late.display()
    );
    fs::write(&driver, script).unwrap();
    let run = format!("sh '{}' %A %O %B", driver.display());
    git(&a.root, &["config", "merge.late.driver", &run]);
    fs::create_dir_all(a.root.join(".git/info")).unwrap();
    fs::write(a.root.join(".git/info/attributes"), "*.md merge=late\n").unwrap();
    a.sync();
    assert!(ran.exists());
    assert_eq!(fs::read_to_string(&late).unwrap(), "late\n");
    assert!(git(&a.root, &["log", "--format=%s"]).lines().any(|l| l == "late"));
    assert_eq!(a.head(), n.tip());
}

#[test]
fn a_record_and_a_log_that_both_sides_changed_have_a_way_out() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.write("a.md", "# There\n");
    a.decided("One table.");
    a.sync();
    b.write("a.md", "# Here\n");
    b.decided("Two tables.");
    let said = b.no();
    assert!(said.contains("a.md") && !said.contains("events.jsonl"), "{said}");
    let step = |said: &str| -> String {
        let at = said.find("bf sync --solved ").unwrap() + "bf sync --solved ".len();
        said[at..].chars().take_while(char::is_ascii_hexdigit).collect()
    };
    let tip = step(&said);
    assert_eq!(tip, n.tip());
    // The remote's text moves on before the answer: the answer is not about that one.
    a.write("a.md", "# There, later\n");
    a.sync();
    b.write("a.md", "# There and here\n");
    let o = b.bf(&["sync", "--solved", &tip]);
    assert_eq!(o.code, 2, "{}", o.all());
    let tip = step(&o.all());
    b.write("a.md", "# There, later, and here\n");
    b.must(&["sync", "--solved", &tip]);
    assert_eq!(b.head(), n.tip());
    let text = |m: &Machine| fs::read_to_string(m.project().records_dir().join("a.md")).unwrap();
    assert_eq!(text(&b), "# There, later, and here\n");
    b.verifies();
    a.sync();
    assert_eq!((text(&a), a.text()), (text(&b), b.text()));
    no_line_twice(&a.lines());
}

#[test]
fn a_waiting_branch_beside_an_edited_product_file_holds_nothing_up() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    fs::write(b.root.join("app.txt"), "from b\n").unwrap();
    git(&b.root, &["add", "app.txt"]);
    git(&b.root, &["commit", "-q", "-m", "the app"]);
    b.must(&["sync", "--waiting"]);
    fs::write(a.root.join("app.txt"), "not committed\n").unwrap();
    a.write("a.md", "# A\n");
    let said = a.sync();
    assert_eq!(said["skipped"].as_array().unwrap().len(), 1, "{said}");
    assert_eq!(said["taken"], json!([]));
    assert_eq!(a.head(), n.tip());
    assert_eq!(n.branches().len(), 1);
    assert_eq!(fs::read_to_string(a.root.join("app.txt")).unwrap(), "not committed\n");
}

/// Push what stands in a clone to a waiting branch, as a machine with another engine could.
fn sent_by_hand(m: &Machine, name: &str, when: &str) {
    git(&m.root, &["add", "-A"]);
    let date = format!("GIT_COMMITTER_DATE={when}");
    let mut c = std::process::Command::new("env");
    c.arg(date).args(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "-C"])
        .arg(&m.root)
        .args(["commit", "-q", "-m", name]);
    assert!(hermetic(c).status().unwrap().success());
    git(&m.root, &["push", "-q", "origin", &format!("HEAD:refs/heads/bf-waiting/main/{name}")]);
}

#[test]
fn a_waiting_branch_with_a_rule_file_becomes_a_proposal_or_stays() {
    let n = net();
    let a = n.first();
    fs::write(a.root.join("CLAUDE.md"), "Knock.\n").unwrap();
    git(&a.root, &["add", "CLAUDE.md"]);
    git(&a.root, &["commit", "-q", "-m", "a rule"]);
    // A turn starts: the first sight of the rule files.
    let payload = json!({"session_id": a.session, "cwd": a.root.to_string_lossy()});
    a.run(&["hook", "prompt"], &payload.to_string());
    a.sync();
    let (b, c) = (n.machine("b"), n.machine("c"));
    fs::write(b.root.join("CLAUDE.md"), "Knock twice.\n").unwrap();
    sent_by_hand(&b, "text", "2026-01-01T00:00:00Z");
    fs::write(c.root.join("CLAUDE.md"), "Knock.\0\n").unwrap();
    sent_by_hand(&c, "bytes", "2026-01-02T00:00:00Z");
    let said = a.sync();
    assert_eq!(said["taken"][0]["branch"], "bf-waiting/main/text", "{said}");
    assert_eq!(said["skipped"][0]["branch"], "bf-waiting/main/bytes", "{said}");
    assert_eq!(fs::read_to_string(a.root.join("CLAUDE.md")).unwrap(), "Knock.\n");
    let lines = a.workspace_lines();
    find(&lines, "rulefile.proposed", "Knock twice.");
    // The next one goes through as well.
    a.write("a.md", "# A\n");
    a.sync();
    assert_eq!(a.head(), n.tip());
}

#[test]
fn waiting_branches_are_taken_the_oldest_first() {
    let n = net();
    let (a, b, c) = (n.first(), n.machine("b"), n.machine("c"));
    b.decided("The later one.");
    sent_by_hand(&b, "a-later", "2026-01-02T00:00:00Z");
    c.decided("The older one.");
    sent_by_hand(&c, "z-older", "2026-01-01T00:00:00Z");
    a.sync();
    let text = a.text();
    assert!(text.find("The older one.").unwrap() < text.find("The later one.").unwrap());
    a.verifies();
}

#[test]
fn the_end_of_a_turn_says_what_went_along() {
    let n = net();
    let b = n.cloud("b");
    b.write("b.md", "# B\n");
    git(&b.root, &["add", "-A"]);
    git(&b.root, &["commit", "-q", "-m", "the records grow"]);
    let said = b.stop();
    let line = said["systemMessage"].as_str().unwrap();
    assert!(line.contains("the records grow"), "{said}");
    assert!(said["decision"].is_null(), "{said}");
}

#[test]
fn the_log_of_an_old_run_with_lines_on_both_sides_is_not_joined() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    let old = |m: &Machine| {
        let dir = m.root.join("factory/spaces/default/intents/old/log");
        fs::create_dir_all(&dir).unwrap();
        dir.join("events.jsonl")
    };
    let line = |seq: usize, prev: &str, what: &str| {
        let mut m = json!({"seq": seq, "kind": "unit.start", "what": what, "prev": prev,
            "_in": "default/old"});
        let key = a.project().read_key().unwrap();
        let h = bf::events::event_hash(&key, prev, m.as_object().unwrap());
        m["h"] = json!(h);
        (format!("{m}\n"), h)
    };
    let (first, h) = line(1, "", "one");
    fs::write(old(&a), &first).unwrap();
    a.sync();
    b.sync();
    fs::write(old(&a), format!("{first}{}", line(2, &h, "here").0)).unwrap();
    fs::write(old(&b), format!("{first}{}", line(2, &h, "there").0)).unwrap();
    b.sync();
    let said = a.no();
    assert!(said.contains("has to give way"), "{said}");
}

#[test]
fn a_list_from_elsewhere_was_not_seen_here() {
    let n = net();
    // This machine has not heard of the decision when its human speaks.
    let b = n.machine("b");
    let r = n.machine("r");
    fs::remove_file(r.project().key_path()).unwrap();
    // A builder without the key files a decision, and its line joins the list of every machine.
    r.decided("One table.");
    r.sync();
    let a = n.first();
    a.sync();
    // The first machine shows the list. Here the human speaks before that list came.
    a.shows(&["next"]);
    a.sync();
    b.human_only("Fine, I saw the whole list.");
    b.sync();
    let lines = b.lines();
    let shown = lines.iter().find(|l| l["kind"] == "list.shown").expect("a list was shown there");
    let id = shown["unsealed"][0].as_str().unwrap().to_string();
    let said = find(&lines, "human.turn", "Fine, I saw");
    assert!(shown["seq"].as_u64() < said["seq"].as_u64(), "the list stands before the message now");
    let covered = |m: &Machine| {
        let lines = m.lines();
        let human = bf::state::fold::replay(&m.project()).unwrap().human_words;
        bf::standing::own::covered(&lines, &human)
    };
    b.bf(&["word", "--quote", "I saw the whole list", "--seen"]);
    let o = b.bf(&["word", "--quote", "Fine, I saw the whole list", "--keep", &id]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(!covered(&b).contains(&id));
    // A message from after the sync speaks of it.
    b.shows(&["next"]);
    b.human("Now I saw the whole list.");
    b.must(&["word", "--quote", "Now I saw the whole list", "--seen"]);
    assert!(covered(&b).contains(&id));
    b.verifies();
}

impl Machine<'_> {
    /// A message with no command after it that could show a list.
    fn human_only(&self, text: &str) {
        let payload = json!({"session_id": self.session, "cwd": self.root.to_string_lossy(),
            "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": text});
        let o = self.run(&["human-turn"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        self.must(&["cleanup", "list"]);
    }
}

#[test]
fn a_flag_line_after_the_join_for_a_moved_message_moves_nothing() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.human("I am away for the day.");
    a.must(&["word", "--quote", "I am away", "--absent"]);
    a.sync();
    b.human("I'm here");
    b.sync();
    let turn = find(&b.lines(), "human.turn", "I'm here")["seq"].clone();
    let p = b.project();
    let line = json!({"session": b.session, "by": "message", "turn": turn});
    bf::context::record::append(&p, "absent.release", line).unwrap();
    assert!(bf::state::fold::replay(&p).unwrap().absent.on);
}

/// The article that this machine builds with this sentence and records. Gives its manifest.
fn article(m: &Machine, sentence: &str) -> String {
    let (page, out) = (m.state.join("article.html"), m.state.join("out"));
    let html = format!(
        "<title>Fast</title><h1>Fast</h1><p data-point=\"speed\" data-promise=\"N-1\">{sentence}</p><div data-kit=\"everything\"></div>"
    );
    fs::write(&page, html).unwrap();
    let data = m.project().layout.intent_git().join("data/gate-plan.json");
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/article.py");
    let mut run = std::process::Command::new("python3");
    run.arg("-I").arg(tool).args([&page, &data]).args(["--name", "fast", "--out"]).arg(&out);
    let o = run.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let built = out.join("fast");
    m.must(&["page", "set", "gate-plan", "https://example.com/x", "--built", built.to_str().unwrap()]);
    fs::read_to_string(built.join("manifest.json")).unwrap()
}

/// An article that another machine recorded after the human had spoken is not the one of their yes, though a sync puts it before.
#[test]
fn a_yes_keeps_no_article_that_came_from_elsewhere_after_it() {
    let quote = "I approve the plan";
    // The first article is known where the yes is typed, or none is.
    for knows_one in [true, false] {
        let n = net();
        let a = n.first();
        a.gate("plan", "design");
        let first = knows_one.then(|| article(&a, "You do not wait."));
        a.sync();
        let b = n.machine("b");
        b.human("Yes, I approve the plan.");
        let second = article(&a, "Nobody waits.");
        a.sync();
        b.sync();
        let o = b.must(&["gate", "approve", "plan", "--quote", quote]);
        let word = find(&b.lines(), "word.recorded", "approve_gate").clone();
        let kept = fs::read_to_string(b.project().layout.intent_git().join("data/approved-gate-plan.json"));
        assert!(kept.is_err(), "{kept:?}");
        // The files of the other machine hold the second article alone, so the first one is lost, and that is said.
        assert_eq!(o.all().contains("could not be kept"), knows_one, "{}", o.all());
        assert_eq!(word.get("manifest"), knows_one.then(|| json!("")).as_ref());
        // Nor does the word name the page of the second.
        let page = |text: &str| serde_json::from_str::<Value>(text).unwrap()["page_hash"].clone();
        assert_ne!(word["page_hash"], page(&second));
        if let Some(first) = &first {
            assert_eq!(word["page_hash"], page(first));
        }
        b.must(&["gate", "open", "plan", "--kind", "design"]);
        let data: Value = serde_json::from_str(&b.page_of("plan")).unwrap();
        let why = if knows_one { "lost" } else { "no_article" };
        assert_eq!(data["approved_page"], json!({"none": why}));
        b.sync();
        b.verifies();
    }
}

/// A press names its article, so that one is kept also when its link comes from the other machine after the press.
#[test]
fn a_press_keeps_its_article_when_the_link_came_from_elsewhere_after_it() {
    for pressed in [true, false] {
        let n = net();
        let a = n.first();
        a.gate("plan", "design");
        a.sync();
        let b = n.machine("b");
        let manifest = article(&a, "You do not wait.</p><div data-kit=\"gate\"></div><p>");
        let sentence = match pressed {
            true => find(&a.lines(), "page.published", "shows")["press"]["approve"].as_str().unwrap().to_string(),
            // The buttons of the gate's own page name no article, so the rule for words holds.
            false => serde_json::from_str::<Value>(&b.page_of("plan")).unwrap()["press"]["approve"].as_str().unwrap().to_string(),
        };
        b.human(&crate::checked_article::framed(&sentence));
        a.sync();
        b.sync();
        let o = b.must(&["gate", "approve", "plan", "--quote", &sentence]);
        assert!(b.standing().design_approved && !o.all().contains("could not be kept"), "{}", o.all());
        let kept = fs::read_to_string(b.project().layout.intent_git().join("data/approved-gate-plan.json"));
        assert_eq!(kept.ok(), pressed.then(|| manifest.clone()));
        let word = find(&b.lines(), "word.recorded", "approve_gate").clone();
        let page = serde_json::from_str::<Value>(&manifest).unwrap()["page_hash"].clone();
        assert_eq!(word.get("page_hash"), pressed.then_some(&page));
        b.must(&["gate", "open", "plan", "--kind", "design"]);
        let data: Value = serde_json::from_str(&b.page_of("plan")).unwrap();
        assert_eq!(data["approved_page"]["file"].is_string(), pressed, "{}", data["approved_page"]);
        b.sync();
        b.verifies();
    }
}

/// A no that the human pressed later takes the yes back, on whichever machine each was read, and in whatever order they sync.
#[test]
fn a_younger_reject_that_another_machine_read_takes_the_yes_back() {
    use crate::press_from_thread::{at, comment, link, thread, ARTIFACT};
    let clock = |m: &mut Machine, time: &str| m.second = Some(at(time).to_string());
    for b_first in [false, true] {
        for (is_pressed, no_at, is_beside, counts) in [
            (true, "18:00", false, false),
            (false, "18:00", false, false),
            (true, "17:00", false, true),
            // The app hands the Reject over as a message, with a line beside it.
            (false, "18:00", true, false),
        ] {
            let about = format!("{b_first} {is_pressed} {no_at} {is_beside}");
            let n = net();
            let mut a = n.first();
            clock(&mut a, "10:00");
            a.must(&["gate", "open", "plan", "--kind", "design"]);
            clock(&mut a, "11:00");
            a.must(&["page", "set", "gate-plan", &link(ARTIFACT)]);
            let press: Value = serde_json::from_str(&a.page_of("plan")).unwrap();
            let of = |what: &str| press["press"][what].as_str().unwrap().to_string();
            clock(&mut a, "12:00");
            a.human("Thanks!");
            a.sync();
            let mut b = n.machine("b");
            clock(&mut b, "13:00");
            b.human("Hello.");
            let reads = |m: &Machine, press: Value| {
                let o = m.run(&["hook", "post-tool"], &thread(&m.root, m.session, &[press]).to_string());
                assert!(o.stdout.contains("was taken from this thread"), "{about}: {}", o.all());
            };
            let yes = match is_pressed {
                true => {
                    clock(&mut a, "19:00");
                    reads(&a, comment(1, "17:21", &of("approve")));
                    of("approve")
                }
                false => {
                    clock(&mut a, "17:21");
                    a.human("Yes, build it.");
                    "Yes, build it.".to_string()
                }
            };
            if is_beside {
                clock(&mut b, "18:01");
                let message = crate::checked_article::framed(&of("reject"));
                let message = message.replace("2026-01-12T12:00:00Z", &format!("2026-12-28T09:{no_at}Z"));
                b.human(&format!("{message}\nThanks for the page."));
            } else {
                clock(&mut b, "19:30");
                reads(&b, comment(2, no_at, &of("reject")));
            }
            clock(&mut a, "20:00");
            clock(&mut b, "20:00");
            if b_first {
                b.sync();
                a.sync();
            } else {
                a.sync();
                b.sync();
                a.sync();
            }
            let o = a.bf(&["word", "--quote", &yes, "--gate", "plan"]);
            assert_eq!(o.code == 0, counts, "{about}: {}", o.all());
            assert!(!o.all().contains("who runs the engine"), "{about}: {}", o.all());
            assert_eq!(a.standing().design_approved, counts, "{about}");
            a.verifies();
        }
    }
}

/// Two machines read one Approve. It is one word, and it counts whichever of the two recorded it and whoever syncs first.
#[test]
fn an_approve_that_both_machines_read_counts_on_both() {
    use crate::press_from_thread::{at, comment, link, thread, ARTIFACT};
    let clock = |m: &mut Machine, time: &str| m.second = Some(at(time).to_string());
    for a_first in [true, false] {
        for a_records in [true, false] {
            let about = format!("{a_first} {a_records}");
            let n = net();
            let mut a = n.first();
            clock(&mut a, "10:00");
            a.must(&["gate", "open", "plan", "--kind", "design"]);
            clock(&mut a, "11:00");
            a.must(&["page", "set", "gate-plan", &link(ARTIFACT)]);
            let press: Value = serde_json::from_str(&a.page_of("plan")).unwrap();
            let yes = press["press"]["approve"].as_str().unwrap().to_string();
            clock(&mut a, "12:00");
            a.human("Thanks!");
            a.sync();
            let mut b = n.machine("b");
            clock(&mut b, "13:00");
            b.human("Hello.");
            for m in [&mut a, &mut b] {
                clock(m, "18:00");
                let o = m.run(&["hook", "post-tool"], &thread(&m.root, m.session, &[comment(1, "17:21", &yes)]).to_string());
                assert!(o.stdout.contains("was taken from this thread"), "{about}: {}", o.all());
                clock(m, "19:00");
            }
            let word = ["word", "--quote", &yes, "--gate", "plan"];
            if a_records { &a } else { &b }.must(&word);
            let order: [&Machine; 3] = if a_first { [&a, &b, &a] } else { [&b, &a, &b] };
            for m in order {
                m.sync();
            }
            for m in [&a, &b] {
                assert!(m.standing().design_approved, "{about}");
                assert_eq!(m.bf(&word).code, 2, "{about}: one press is one word");
                m.verifies();
            }
        }
    }
}

/// The first link of a gate takes an older press, but not when a sync moved the link: then nothing says that it was the first.
#[test]
fn a_link_that_a_sync_moved_takes_no_older_press() {
    use crate::press_from_thread::{at, comment, link, thread, ARTIFACT};
    let clock = |m: &mut Machine, time: &str| m.second = Some(at(time).to_string());
    for is_moved in [false, true] {
        let n = net();
        let mut a = n.first();
        clock(&mut a, "10:00");
        a.must(&["gate", "open", "plan", "--kind", "design"]);
        a.sync();
        let mut b = n.machine("b");
        clock(&mut b, "11:00");
        if is_moved {
            b.human("Hello.");
            b.sync();
        }
        clock(&mut a, "13:00");
        a.must(&["page", "set", "gate-plan", &link(ARTIFACT)]);
        a.sync();
        assert_eq!(find(&a.lines(), "page.published", "gate-plan")["put_before"].is_array(), is_moved);
        a.human("Thanks!");
        let press: Value = serde_json::from_str(&a.page_of("plan")).unwrap();
        let yes = press["press"]["approve"].as_str().unwrap().to_string();
        clock(&mut a, "14:00");
        a.run(&["hook", "post-tool"], &thread(&a.root, a.session, &[comment(1, "12:00", &yes)]).to_string());
        let o = a.bf(&["word", "--quote", &yes, "--gate", "plan"]);
        assert_eq!(o.code == 0, !is_moved, "{is_moved}: {}", o.all());
        a.verifies();
    }
}

/// An answer from a page and a setting on another machine: the younger of the two stays, whatever the sync puts first.
#[test]
fn an_answer_from_a_page_and_a_setting_from_elsewhere_go_by_their_times() {
    use crate::press_from_thread::{at, comment, link, thread, ARTIFACT};
    let clock = |m: &mut Machine, time: &str| m.second = Some(at(time).to_string());
    for (setting, stays) in [("17:00", true), ("18:00", false)] {
        let n = net();
        let mut a = n.first();
        clock(&mut a, "11:00");
        a.must(&["page", "set", "questions", &link(ARTIFACT)]);
        a.sync();
        let mut b = n.machine("b");
        clock(&mut b, "13:00");
        b.human("Hello.");
        clock(&mut a, "16:00");
        a.human("I am away.");
        a.must(&["word", "--quote", "I am away.", "--absent"]);
        clock(&mut a, setting);
        a.human("I'm here");
        a.must(&["judge", "mode", "strict"]);
        clock(&mut b, "19:00");
        let sent = "Questions answered. Picks:\n1: typed: I am away, go on\n2: typed: The judge may be less strict";
        b.run(&["hook", "post-tool"], &thread(&b.root, b.session, &[comment(1, "17:21", sent)]).to_string());
        b.must(&["word", "--quote", "I am away, go on", "--absent"]);
        clock(&mut a, "20:00");
        clock(&mut b, "20:00");
        a.sync();
        b.sync();
        a.sync();
        for m in [&a, &b] {
            assert_eq!(m.must(&["absent", "status", "--json"]).json()["on"] == true, stays, "{setting}");
            m.verifies();
        }
    }
}

/// The texts of the versions that the page data of this machine names, each held against its hash.
fn versions(m: &Machine) -> Vec<Option<String>> {
    let data: Value = serde_json::from_str(&m.page_of("plan")).unwrap();
    let folder = m.project().layout.intent_git().join("data");
    let text = |row: &Value| {
        let text = fs::read_to_string(folder.join(row["file"].as_str()?)).unwrap();
        assert_eq!(row["sha256"], json!(bf::util::sha256_hex(text.as_bytes())));
        Some(text)
    };
    data["versions_before"].as_array().unwrap().iter().map(text).collect()
}

#[test]
fn both_machines_name_the_same_versions_after_a_sync() {
    let n = net();
    let a = n.first();
    a.gate("plan", "design");
    let one = article(&a, "You do not wait.");
    a.must(&["gate", "open", "plan", "--kind", "design"]);
    article(&a, "Nobody waits.");
    a.sync();
    let b = n.machine("b");
    b.must(&["gate", "open", "plan", "--kind", "design"]);
    // The first machine links its round again, and a sync puts that line after the opening of the second machine.
    b.sync();
    let two = article(&a, "Nobody has to wait.");
    a.sync();
    b.sync();
    // The file of the linked article holds the text of round 2 until this link writes it over.
    let three = article(&b, "It is there.");
    b.sync();
    a.sync();
    a.must(&["gate", "open", "plan", "--kind", "design"]);
    let all = [Some(one), Some(two), Some(three)];
    assert_eq!(versions(&a), all);
    a.sync();
    b.sync();
    b.must(&["gate", "open", "plan", "--kind", "design"]);
    assert_eq!(versions(&b), all);
    for m in [&a, &b] {
        m.verifies();
    }
}

/// Two machines link different articles in one round. The file holds both texts after the sync, which asks nobody, and the round has
/// the text of the article that was linked last in the joined log.
fn linked_in_one_round(way: &str) {
    let n = net();
    let a = n.first();
    a.gate("plan", "design");
    a.write("one.md", "# Base\n");
    a.sync();
    let b = n.machine("b");
    let first = article(&a, "You do not wait.");
    let second = article(&b, "Nobody waits.");
    assert_ne!(first, second);
    if way == "with a record" {
        a.write("one.md", "# One there\n");
        b.write("one.md", "# One here\n");
    }
    match way {
        "waiting" => {
            b.must(&["sync", "--waiting"]);
            a.must(&["sync"]);
            b.must(&["sync"]);
        }
        "with a record" => {
            a.sync();
            let said = b.no();
            assert!(said.contains("one.md") && !said.contains("linked-gate"), "{said}");
            b.write("one.md", "# One, both\n");
            let said = b.must(&["sync", "--solved", &n.tip(), "--json"]).json();
            assert_eq!(said["solved"].as_array().unwrap().len(), 1, "{said}");
        }
        _ => {
            a.sync();
            b.sync();
            a.sync();
        }
    }
    for m in [&a, &b] {
        m.must(&["sync"]);
        let held = m.project().layout.intent_git().join("data/linked-gate-plan.json");
        let held: Value = serde_json::from_str(&fs::read_to_string(held).unwrap()).unwrap();
        let held = held["manifests"].as_array().unwrap();
        assert!(held.len() == 2 && [&first, &second].iter().all(|x| held.contains(&json!(x))), "{way}: {held:?}");
    }
    a.must(&["gate", "open", "plan", "--kind", "design"]);
    assert_eq!(versions(&a), [Some(second)], "{way}");
    a.verifies();
}

#[test]
fn the_articles_that_two_machines_linked_in_one_round_are_both_kept() {
    linked_in_one_round("alone");
}

#[test]
fn both_articles_of_a_round_are_kept_beside_a_record_that_has_to_be_solved() {
    linked_in_one_round("with a record");
}

#[test]
fn both_articles_of_a_round_are_kept_when_one_comes_from_a_waiting_branch() {
    linked_in_one_round("waiting");
}

/// The machine that records the second article has the message already, so it keeps the first one for it.
#[test]
fn an_article_that_a_message_from_elsewhere_waits_on_is_kept() {
    let n = net();
    let a = n.first();
    a.gate("plan", "design");
    let first = article(&a, "You do not wait.");
    a.sync();
    let b = n.machine("b");
    b.human("Yes, I approve the plan.");
    b.sync();
    a.sync();
    article(&a, "Nobody waits.");
    a.sync();
    b.sync();
    let o = b.must(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
    assert!(!o.all().contains("could not be kept"), "{}", o.all());
    let kept = fs::read_to_string(b.project().layout.intent_git().join("data/approved-gate-plan.json"));
    assert_eq!(kept.unwrap(), first);
}

#[test]
fn a_page_that_both_machines_linked_is_approved_by_whoever_saw_it() {
    let n = net();
    let a = n.first();
    a.must(&["gate", "open", "plan", "--kind", "design"]);
    a.sync();
    let b = n.machine("b");
    for m in [&a, &b] {
        m.must(&["page", "set", "gate-plan", "https://example.com/x"]);
    }
    a.sync();
    b.approve("plan");
    b.sync();
    assert!(b.standing().design_approved);
    b.verifies();
}

#[test]
fn a_last_line_of_the_remote_that_is_cut_off_is_named() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    let next = b.text().lines().count() + 1;
    fs::write(b.log_file(), format!("{}{{\"seq\":{next},\"ki", b.text())).unwrap();
    git(&b.root, &["commit", "-q", "-am", "by hand"]);
    git(&b.root, &["push", "-q", "origin", "main"]);
    let said = a.no();
    assert!(said.contains(&format!("Line {next} of")), "{said}");
}

/// The proof of a duty follows the line that set it, a receipt too, and a duty of the other machine under the same
/// name is not taken off by a line that did not know it.
#[test]
fn a_duty_and_its_proof_stay_together() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    let add = |m: &Machine, name: &str, firm: bool| {
        registered(&m.project(), "true", &["true"]);
        let mut args = vec!["duty", "add", name, "--for", "everyone", "--proof", "check", "--why", "to know",
            "--check", "true"];
        if firm {
            args.push("--firm");
        }
        m.seen(None, &args);
    };
    add(&a, "lint", true);
    a.sync();
    add(&b, "tests", false);
    add(&b, "lint", false);
    let worker = Some(("w-1", "builder"));
    b.seen(worker, &["duty", "run", "tests"]);
    let book = |m: &Machine| bf::around::duties::book(&mut Cx::new(&m.project())).unwrap();
    let was = book(&b).ran[0].set;
    b.sync();
    let after = book(&b);
    let duty = |name: &str| after.duties.iter().find(|d| d.name == name).unwrap();
    assert_ne!(duty("tests").set, was, "its line moved");
    assert_eq!(after.ran[0].set, duty("tests").set);
    assert!(duty("lint").firm, "the firm one stays");
    b.verifies();
}

/// The receipts of a check follow the line that registered it, a drop takes off only the lines it knew, and a name that two
/// machines gave to two commands counts for nothing until it was taken off and registered again.
#[test]
fn a_check_and_its_receipts_stay_together_and_two_commands_under_one_name_count_for_nothing() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    let add = |m: &Machine, name: &str, command: &str| {
        m.seen(None, &["check", "add", name, "--why", "x", "--", command]);
    };
    for name in ["same", "two", "kept"] {
        add(&a, name, "true");
    }
    a.sync();
    for (name, command) in [("same", "true"), ("two", "false"), ("kept", "true"), ("own", "true")] {
        add(&b, name, command);
    }
    b.seen(None, &["check", "drop", "kept", "--why", "x"]);
    let worker = Some(("w-1", "builder"));
    for name in ["same", "two", "own"] {
        b.seen(None, &["duty", "add", name, "--for", "everyone", "--proof", "check", "--why", "x", "--check", name]);
        b.seen(worker, &["duty", "run", name]);
    }
    let book = |m: &Machine| bf::around::duties::book(&mut Cx::new(&m.project())).unwrap();
    b.sync();
    b.verifies();
    let after = book(&b);
    assert_eq!(after.checks.contested(), ["two"]);
    let of = |name: &str| after.ran.iter().find(|r| r.duty == name).unwrap().check.clone();
    assert_eq!(of("same").as_deref(), Ok("same"));
    assert_eq!(of("own").as_deref(), Ok("own"));
    assert_eq!(of("two"), Err(bf::state::checks::Lack::Contested));
    assert_eq!(after.checks.lines_of("kept").count(), 1, "the line of the other machine stays");
    let next = b.seen(None, &["next"]).stdout;
    assert!(next.contains("different commands as the check two"), "{next}");
    assert_eq!(b.bf(&["duty", "run", "two"]).code, 2);
    // The way on takes both lines off, although a duty names the check.
    b.seen(None, &["check", "drop", "two", "--why", "x"]);
    add(&b, "two", "true");
    b.sync();
    a.sync();
    let there = book(&a);
    assert!(there.checks.contested().is_empty());
    assert_eq!(there.checks.lines_of("two").count(), 1);
    assert!(there.ran.iter().find(|r| r.duty == "two").unwrap().check.is_err(), "it starts from nothing");
}

#[test]
fn only_the_files_that_the_no_listed_are_taken_as_solved() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    for m in ["one.md", "two.md"] {
        a.write(m, "# Base\n");
    }
    a.sync();
    b.sync();
    a.write("one.md", "# One there\n");
    a.write("two.md", "# Two there\n");
    a.sync();
    // Two commits here, each with a conflict of its own.
    for m in ["one.md", "two.md"] {
        b.write(m, "# Here\n");
        git(&b.root, &["commit", "-q", "-am", m]);
    }
    let tip = n.tip();
    // Nobody was told of a conflict yet: nothing counts as solved.
    let o = b.bf(&["sync", "--solved", &tip]);
    assert_eq!(o.code, 2, "{}", o.all());
    let said = b.no();
    assert!(said.contains("one.md") && said.contains("two.md"), "{said}");
    b.write("one.md", "# One, both\n");
    b.write("two.md", "# Two, both\n");
    let said = b.must(&["sync", "--solved", &tip, "--json"]).json();
    assert_eq!(said["solved"].as_array().unwrap().len(), 2, "{said}");
    assert_eq!(b.head(), n.tip());
}

#[test]
fn a_waiting_branch_in_conflict_is_not_solved_by_the_way() {
    let n = net();
    let (a, b, c) = (n.first(), n.machine("b"), n.machine("c"));
    for m in ["one.md", "two.md"] {
        a.write(m, "# Base\n");
    }
    a.sync();
    b.sync();
    c.sync();
    c.write("two.md", "# Two waits\n");
    c.must(&["sync", "--waiting"]);
    a.write("one.md", "# One there\n");
    a.write("two.md", "# Two there\n");
    sent_to_main(&a);
    b.write("one.md", "# One here\n");
    let said = b.no();
    assert!(said.contains("one.md") && !said.contains("two.md"), "{said}");
    b.write("one.md", "# One, both\n");
    let said = b.must(&["sync", "--solved", &n.tip(), "--json"]).json();
    assert_eq!(said["skipped"].as_array().unwrap().len(), 1, "{said}");
    assert_eq!(n.branches().len(), 1);
    let two = fs::read_to_string(b.project().records_dir().join("two.md")).unwrap();
    assert_eq!(two, "# Two there\n");
}

/// Push what stands in a clone to the state branch with git alone, so that no waiting branch is looked at.
fn sent_to_main(m: &Machine) {
    git(&m.root, &["add", "-A"]);
    git(&m.root, &["commit", "-q", "-m", "from there"]);
    git(&m.root, &["push", "-q", "origin", "HEAD:main"]);
}

#[test]
fn a_waiting_branch_with_a_new_rule_file_that_is_no_text_stays() {
    use std::os::unix::fs::symlink;
    let n = net();
    let a = n.first();
    a.first_sight();
    a.sync();
    let (b, c) = (n.machine("b"), n.machine("c"));
    fs::write(b.root.join("CLAUDE.md"), "Knock.\0\n").unwrap();
    sent_by_hand(&b, "bytes", "2026-01-01T00:00:00Z");
    symlink("elsewhere.md", c.root.join("CLAUDE.md")).unwrap();
    sent_by_hand(&c, "link", "2026-01-02T00:00:00Z");
    a.write("a.md", "# A\n");
    let said = a.sync();
    assert_eq!(said["skipped"].as_array().unwrap().len(), 2, "{said}");
    assert!(!a.root.join("CLAUDE.md").exists());
    // Nothing holds up the next one.
    a.write("a.md", "# A, more\n");
    a.sync();
    assert_eq!(a.head(), n.tip());
}

#[test]
fn a_new_line_with_a_bad_seal_does_not_leave_this_machine() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.human("a second word");
    fs::write(a.log_file(), a.text().replace("a second word", "a better word")).unwrap();
    // Nothing came from elsewhere, so nothing is joined.
    let tip = n.tip();
    for args in [&["sync"][..], &["sync", "--waiting"]] {
        let o = a.bf(args);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains("good seal"), "{}", o.all());
    }
    assert_eq!((n.tip(), n.branches().len()), (tip, 0));
    b.sync();
}

#[test]
fn a_rule_file_that_a_cut_off_sync_brought_is_no_edit_by_hand() {
    let n = net();
    let a = n.first();
    fs::write(a.root.join("CLAUDE.md"), "Knock.\n").unwrap();
    git(&a.root, &["add", "CLAUDE.md"]);
    git(&a.root, &["commit", "-q", "-m", "a rule"]);
    a.first_sight();
    a.sync();
    // As a sync leaves it that ends right after it moved the files: the text of a waiting branch stands in a commit
    // that no remote holds, and the note names the file.
    fs::write(a.root.join("CLAUDE.md"), "Knock twice.\n").unwrap();
    let p = a.project();
    let look = || {
        let q = bf::rulefiles::quick::fresh(&p).unwrap();
        let w = bf::rulefiles::turn::watch_of(&p, &q).unwrap();
        let all = bf::rulefiles::propose::changes(&w, &q);
        let one = all.iter().find(|c| c.path == "CLAUDE.md").unwrap();
        bf::rulefiles::carry::came_by_git(&p, &q, one)
    };
    git(&a.root, &["commit", "-q", "-am", "from there"]);
    assert!(!look());
    bf::rulefiles::carry::expect(&p, &["CLAUDE.md".to_string()]).unwrap();
    assert!(look());
    // The next sync judges it.
    let said = a.sync();
    assert_eq!(said["rules_back"], json!(["CLAUDE.md"]), "{said}");
    find(&a.workspace_lines(), "rulefile.proposed", "Knock twice.");
    assert!(bf::rulefiles::carry::expected(&p).is_empty());
}

#[test]
fn the_end_of_a_turn_tells_claude_of_a_rule_file_that_came() {
    let n = net();
    let a = n.first();
    a.first_sight();
    a.sync();
    let (b, c) = (n.machine("b"), n.cloud("c"));
    fs::write(b.root.join("CLAUDE.md"), "Knock.\n").unwrap();
    sent_by_hand(&b, "text", "2026-01-01T00:00:00Z");
    c.write("c.md", "# C\n");
    let said = c.stop();
    assert_eq!(said["decision"], "block", "{said}");
    assert!(said["reason"].as_str().unwrap().contains("CLAUDE.md"), "{said}");
    assert!(c.stop()["decision"].is_null());
}

#[test]
fn the_table_of_this_machine_has_what_a_join_brought() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.must(&["hooks", "add", "stop", "--reminder", "look at the list"]);
    a.sync();
    b.must(&["hooks", "add", "stop", "--reminder", "look at the page"]);
    b.sync();
    // The hook first: a command that lists the table would bring a stale copy up to date by itself.
    let said = b.stop().to_string();
    assert!(said.contains("look at the list") && said.contains("look at the page"), "{said}");
    let list = b.must(&["hooks", "list"]).all();
    assert!(list.contains("look at the list") && list.contains("look at the page"), "{list}");
}

impl Machine<'_> {
    /// A turn starts: the first sight of the rule files.
    fn first_sight(&self) {
        let payload = json!({"session_id": self.session, "cwd": self.root.to_string_lossy()});
        self.run(&["hook", "prompt"], &payload.to_string());
    }
}

const RULES: &str = "Be careful.\n";
const BRAVE_RULES: &str = "Be careful and brave.\n";

#[test]
fn words_are_ordered_by_when_they_were_said_after_two_machines_joined_a_log() {
    let n = net();
    let first = n.first();
    let file = first.root.join("CLAUDE.md");
    fs::write(&file, RULES).unwrap();
    git(&first.root, &["add", "-A"]);
    git(&first.root, &["commit", "-q", "-m", "rules"]);
    let hook = |m: &Machine, event: &str| {
        let payload = json!({"session_id": m.session, "cwd": m.root.to_string_lossy()});
        let o = m.run(&["hook", event], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    };
    let keeps = |m: &Machine| {
        m.human("I do not want RP-1.");
        m.must(&["word", "--quote", "I do not want RP-1.", "--decline", "RP-1"]);
    };
    // The log counts in seconds.
    let later = || std::thread::sleep(std::time::Duration::from_millis(1_100));
    hook(&first, "prompt");
    fs::write(&file, BRAVE_RULES).unwrap();
    hook(&first, "stop");
    first.shows(&["decision", "list"]);
    first.sync();
    let second = n.machine("b");
    // Here a Keep, then words that ask for the change. There a later Keep, which reaches the remote first.
    keeps(&first);
    later();
    first.human("Tell them to be brave.");
    later();
    keeps(&second);
    second.sync();
    first.sync();
    let lines = first.workspace_lines();
    let closed: Vec<&Value> = lines
        .iter()
        .filter(|l| l["kind"] == "rulefile.closed")
        .collect();
    assert_eq!(closed.len(), 2, "{closed:?}");
    // The moved line is the last one and holds the earlier Keep.
    assert!(closed[1]["first_h"].is_string());
    assert!(closed[1]["message_at"].as_str() < closed[0]["message_at"].as_str());
    let ask = |quote: &str| {
        let args = ["verdict", "ask", "--proposal", "RP-1", "--quote", quote];
        let call = json!({"tool_name": "Bash", "session_id": first.session,
            "tool_input": {"command": format!("bf {}", args.join(" "))},
            "cwd": first.root.to_string_lossy()});
        first.run(&["guard"], &call.to_string());
        first.run(&args, "")
    };
    let no = ask("to be brave");
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(no.all().contains("closed a proposal"), "{}", no.all());
    later();
    first.human("Now do be brave.");
    let o = ask("Now do be brave.");
    assert_eq!(o.code, 0, "{}", o.all());
}

/// Run the command in a text that takes commits back.
fn take_back(said: &str) {
    let from = said.find("git -C").expect("a git command");
    let line = &said[from..];
    let line = &line[..line.find('`').unwrap()];
    let mut c = std::process::Command::new("sh");
    c.args(["-c", line]);
    assert!(hermetic(c).status().unwrap().success(), "{line}");
}

/// The human's words `word` in a commit made by hand with another text, which has a bad seal. Gives the good log.
fn committed_with_a_bad_seal(m: &Machine, word: &str) -> String {
    m.human(word);
    let good = m.text();
    fs::write(m.log_file(), good.replace(word, "a better word")).unwrap();
    git(&m.root, &["commit", "-q", "-am", "by hand"]);
    good
}

#[test]
fn a_log_with_a_bad_seal_can_be_mended_before_and_after_the_commit() {
    let n = net();
    let a = n.first();
    a.human("a second word");
    let (good, head) = (a.text(), a.head());
    let bad = good.replace("a second word", "a better word");
    // Nothing is committed while a new line has a bad seal, so a mended log goes through.
    fs::write(a.log_file(), &bad).unwrap();
    assert!(a.no().contains("good seal"));
    assert_eq!(a.head(), head);
    fs::write(a.log_file(), &good).unwrap();
    a.sync();
    // The same line in a commit, with one of the product on top.
    let good = committed_with_a_bad_seal(&a, "a third word");
    fs::write(a.root.join("app.txt"), "more\n").unwrap();
    git(&a.root, &["commit", "-q", "-am", "the app grows"]);
    let first = a.no();
    assert!(first.contains(" reset "), "{first}");
    // The human mends the log. The commit is still in the way, and the text says so.
    fs::write(a.log_file(), &good).unwrap();
    let said = a.no();
    assert!(said.contains("by hand; ") && said.contains("the app grows"), "{said}");
    // The steps in their order: the commits go back, with a branch that keeps them, and the sync runs. The change of the
    // product stays in the file here, and nothing sends it.
    take_back(&said);
    a.sync();
    assert_eq!(a.head(), n.tip());
    assert_eq!(git(&n.bare(), &["show", "main:app.txt"]).trim(), "app");
    assert_eq!(fs::read_to_string(a.root.join("app.txt")).unwrap(), "more\n");
    assert!(git(&a.root, &["log", "--format=%s", "--branches=kept-*"]).contains("the app grows"));
    a.verifies();
}

#[test]
fn a_waiting_branch_is_not_taken_in_while_a_line_here_has_a_bad_seal() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    b.write("there.md", "from there\n");
    git(&b.root, &["add", "-A"]);
    git(&b.root, &["commit", "-q", "-m", "the work there"]);
    b.must(&["sync", "--waiting"]);
    let good = committed_with_a_bad_seal(&a, "a second word");
    let said = a.no();
    assert!(!said.contains("the work there"), "{said}");
    let there = a.project().records_dir().join("there.md");
    assert!(!there.exists());
    assert_eq!(n.branches().len(), 1);
    fs::write(a.log_file(), &good).unwrap();
    take_back(&said);
    a.sync();
    assert_eq!(n.branches().len(), 0);
    assert_eq!(fs::read_to_string(there).unwrap(), "from there\n");
    assert_eq!(a.head(), n.tip());
    a.verifies();
}

#[test]
fn a_bad_seal_in_a_commit_has_a_way_back_before_the_first_push_too() {
    let n = net();
    let a = n.first();
    let empty = n.tmp.path().join("empty.git");
    git(n.tmp.path(), &["init", "--bare", "-q", "-b", "main", "empty.git"]);
    git(&a.root, &["remote", "set-url", "origin", empty.to_str().unwrap()]);
    n.fx.may_go_to(empty.to_str().unwrap());
    git(&a.root, &["update-ref", "-d", "refs/remotes/origin/main"]);
    let good = committed_with_a_bad_seal(&a, "a second word");
    fs::write(a.log_file(), &good).unwrap();
    let said = a.no();
    take_back(&said);
    a.sync();
    assert_eq!(git(&empty, &["rev-parse", "main"]).trim(), a.head());
    a.verifies();
}

#[test]
fn the_way_back_over_a_merge_names_only_the_commits_made_here() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    fs::write(b.root.join("there.txt"), "there\n").unwrap();
    git(&b.root, &["add", "there.txt"]);
    git(&b.root, &["commit", "-q", "-m", "work from there"]);
    git(&b.root, &["push", "-q", "origin", "HEAD:main"]);
    b.sync();
    let good = committed_with_a_bad_seal(&a, "a second word");
    git(&a.root, &["fetch", "-q"]);
    git(&a.root, &["merge", "-q", "-m", "merged with it", "origin/main"]);
    fs::write(a.root.join("app.txt"), "more\n").unwrap();
    git(&a.root, &["add", "app.txt"]);
    let said = a.no();
    assert!(said.contains("by hand") && !said.contains("work from there"), "{said}");
    assert!(said.contains("not staged any more"), "{said}");
    fs::write(a.log_file(), &good).unwrap();
    take_back(&said);
    assert_eq!(fs::read_to_string(a.root.join("app.txt")).unwrap(), "more\n");
    // Nothing is committed again: the sync runs, what the merge brought is here, and the own file stays here alone.
    a.sync();
    assert_eq!(git(&n.bare(), &["show", "main:app.txt"]).trim(), "app");
    assert_eq!(fs::read_to_string(a.root.join("app.txt")).unwrap(), "more\n");
    assert_eq!(fs::read_to_string(a.root.join("there.txt")).unwrap(), "there\n");
    assert_eq!(a.head(), n.tip());
    a.verifies();
}

#[test]
fn a_bad_seal_in_the_very_first_commit_has_a_way_back() {
    let n = net();
    let a = n.first();
    a.human("a second word");
    let good = a.text();
    fs::write(a.log_file(), good.replace("a second word", "a better word")).unwrap();
    // A history that begins with the commit that holds the bad line, and a remote that holds nothing.
    let empty = n.tmp.path().join("empty.git");
    git(n.tmp.path(), &["init", "--bare", "-q", "-b", "main", "empty.git"]);
    git(&a.root, &["remote", "set-url", "origin", empty.to_str().unwrap()]);
    n.fx.may_go_to(empty.to_str().unwrap());
    git(&a.root, &["update-ref", "-d", "refs/remotes/origin/main"]);
    git(&a.root, &["update-ref", "-d", "HEAD"]);
    git(&a.root, &["add", "-A"]);
    git(&a.root, &["commit", "-q", "-m", "all at once"]);
    fs::write(a.log_file(), &good).unwrap();
    let said = a.no();
    assert!(said.contains("update-ref -d HEAD") && said.contains("all at once"), "{said}");
    take_back(&said);
    a.sync();
    assert!(!git(&empty, &["ls-tree", "-r", "--name-only", "main"]).contains("app.txt"));
    assert_eq!(fs::read_to_string(a.root.join("app.txt")).unwrap(), "app\n");
    let kept = git(&a.root, &["for-each-ref", "--format=%(refname:short)", "refs/heads/kept-*"]);
    assert_eq!(git(&a.root, &["show", &format!("{}:app.txt", kept.trim())]).trim(), "app");
    assert_eq!(git(&empty, &["rev-parse", "main"]).trim(), a.head());
    a.verifies();
}

#[test]
fn a_last_line_that_was_never_finished_does_not_travel_and_the_sync_says_so() {
    use std::io::Write;
    let n = net();
    let a = n.first();
    let half = |m: &Machine| {
        let mut f = fs::OpenOptions::new().append(true).open(m.log_file()).unwrap();
        // Cut off in the middle of a letter.
        f.write_all(b"{\"seq\":9,\"text\":\"\xc3").unwrap();
    };
    // Alone, and after a line that has to go.
    half(&a);
    assert_eq!(a.sync()["unfinished"].as_array().unwrap().len(), 1);
    a.human("a second word");
    half(&a);
    assert_eq!(a.sync()["unfinished"].as_array().unwrap().len(), 1);
    assert_eq!(a.sync()["unfinished"], json!([]));
    assert_eq!(a.head(), n.tip());
    a.verifies();
    n.machine("b").verifies();
    // A sync that ends in a "no" says it too.
    half(&a);
    fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap();
    assert!(a.no().contains("never finished"));
}

/// The log of a message with its last line changed by `damage`. The sync stops, names the line, and neither the file nor
/// the remote changes.
fn a_damaged_last_line_stops(damage: fn(&[u8]) -> Vec<u8>) {
    let n = net();
    let a = n.first();
    a.human_only("Never lose this.");
    let good = fs::read(a.log_file()).unwrap();
    let at = good[..good.len() - 1].iter().rposition(|b| *b == b'\n').unwrap() + 1;
    let bad = [&good[..at], &damage(&good[at..])].concat();
    fs::write(a.log_file(), &bad).unwrap();
    let (tip, head) = (n.tip(), a.head());
    let number = good.iter().filter(|b| **b == b'\n').count();
    let said = a.no();
    assert!(said.contains(&format!("Line {number} of ")), "{said}");
    assert_eq!(fs::read(a.log_file()).unwrap(), bad, "the file stays as it is");
    assert_eq!((n.tip(), a.head()), (tip, head));
    // Put right, it travels.
    fs::write(a.log_file(), &good).unwrap();
    a.sync();
    assert!(a.text().contains("Never lose this."));
    assert_eq!(a.head(), n.tip());
}

#[test]
fn a_finished_line_that_was_damaged_is_never_dropped() {
    a_damaged_last_line_stops(|line| [&line[..line.len() - 4], b"\n"].concat());
}

#[test]
fn a_finished_line_that_lost_its_end_is_never_dropped() {
    a_damaged_last_line_stops(|line| line[..line.len() - 4].to_vec());
}

#[test]
fn a_finished_line_with_bytes_that_are_no_text_is_never_dropped() {
    a_damaged_last_line_stops(|line| {
        let mut line = line.to_vec();
        line[20] = 0xff;
        line
    });
}

#[test]
fn a_finished_line_without_its_line_break_is_never_dropped() {
    a_damaged_last_line_stops(|line| line[..line.len() - 1].to_vec());
}

/// The log of a machine with its text changed by `change`. The sync names the line and what is odd about its end.
fn an_odd_line_end_stops(change: fn(&str) -> String, line: fn(usize) -> usize) {
    let n = net();
    let a = n.first();
    a.human_only("Never lose this.");
    // Before the commit of the line and after it.
    for _ in 0..2 {
        let good = a.text();
        let tip = n.tip();
        let bad = change(&good);
        fs::write(a.log_file(), &bad).unwrap();
        let said = a.no();
        assert!(!said.contains("no longer begins"), "{said}");
        let number = line(good.lines().count());
        assert!(said.contains(&format!("Line {number} of ")), "{said}");
        assert!(said.contains("plain line break"), "{said}");
        assert_eq!((a.text(), n.tip()), (bad, tip));
        fs::write(a.log_file(), &good).unwrap();
        a.sync();
    }
    a.verifies();
}

#[test]
fn a_log_whose_last_line_has_no_line_break_does_not_travel() {
    an_odd_line_end_stops(|t| t.trim_end().to_string(), |all| all);
}

#[test]
fn a_log_with_a_blank_line_does_not_travel() {
    an_odd_line_end_stops(|t| format!("{t}\n"), |all| all);
}

#[test]
fn a_log_with_line_breaks_of_another_system_does_not_travel() {
    an_odd_line_end_stops(|t| t.replace('\n', "\r\n"), |_| 1);
}

#[test]
fn a_blank_line_inside_a_log_does_not_travel() {
    an_odd_line_end_stops(|t| t.replacen('\n', "\n\n", 1), |_| 1);
}

#[test]
fn a_blank_line_that_a_commit_holds_already_stops_nobody() {
    let n = net();
    let a = n.first();
    // As an engine of before let it travel.
    fs::write(a.log_file(), a.text().replacen('\n', "\n\n", 1)).unwrap();
    git(&a.root, &["commit", "-q", "-am", "with a blank line"]);
    git(&a.root, &["push", "-q", "origin", "HEAD:main"]);
    let (b, c) = (n.machine("b"), n.machine("c"));
    // It goes on with the blank line, alone and with lines on both sides.
    a.human("a second word");
    a.sync();
    b.human("a third word");
    b.sync();
    b.verifies();
    a.sync();
    a.verifies();
    // Somebody mends it, on one machine, while another one has lines of its own.
    c.sync();
    fs::write(a.log_file(), a.text().replace("\n\n", "\n")).unwrap();
    a.human("a fourth word");
    a.sync();
    c.human("a fifth word");
    c.sync();
    c.verifies();
    b.sync();
    b.verifies();
    for word in ["second", "third", "fourth", "fifth"] {
        assert!(c.text().contains(&format!("a {word} word")));
    }
    assert!(!c.text().contains("\n\n"));
}

#[test]
fn a_repository_that_asks_git_for_other_line_breaks_syncs() {
    let n = net();
    let a = n.first();
    fs::write(a.root.join(".gitattributes"), "* text=auto eol=crlf\n").unwrap();
    git(&a.root, &["add", ".gitattributes"]);
    git(&a.root, &["commit", "-q", "-m", "breaks of another system"]);
    git(&a.root, &["push", "-q", "origin", "HEAD:main"]);
    a.sync();
    let b = n.machine("b");
    assert!(b.text().contains("\r\n"), "git wrote the log so");
    for word in ["a first word", "a second word"] {
        b.human(word);
        b.sync();
        a.human(word);
        a.sync();
        b.sync();
        b.verifies();
        a.verifies();
    }
    let log = b.log_file();
    let log = log.strip_prefix(&b.root).unwrap().to_str().unwrap();
    assert!(!git(&n.bare(), &["show", &format!("main:{log}")]).contains('\r'));
    // An odd end is still seen there.
    b.human("a third word");
    let good = b.text();
    fs::write(b.log_file(), good.trim_end()).unwrap();
    assert!(b.no().contains("plain line break"));
}

#[test]
fn a_missing_line_break_in_a_commit_does_not_travel() {
    let n = net();
    let (a, b, c) = (n.first(), n.machine("b"), n.machine("c"));
    let broken = |m: &Machine| {
        m.human("a second word");
        let good = m.text();
        fs::write(m.log_file(), good.trim_end()).unwrap();
        good
    };
    // In a commit made here: put right in the file, it goes.
    let good = broken(&a);
    git(&a.root, &["commit", "-q", "-am", "by hand"]);
    let tip = n.tip();
    let said = a.no();
    assert!(said.contains("plain line break"), "{said}");
    assert_eq!(n.tip(), tip);
    fs::write(a.log_file(), &good).unwrap();
    a.sync();
    a.verifies();
    // In a waiting branch: it stays.
    broken(&b);
    sent_by_hand(&b, "broken", "2026-01-01T00:00:00Z");
    let said = a.sync();
    assert_eq!(said["skipped"][0]["branch"], "bf-waiting/main/broken", "{said}");
    // On the remote itself: nothing comes in.
    c.sync();
    broken(&c);
    sent_to_main(&c);
    let said = a.no();
    assert!(said.contains("on origin does not end with"), "{said}");
}

#[test]
fn a_damaged_line_in_the_middle_is_named() {
    let n = net();
    let a = n.first();
    a.human_only("Never lose this.");
    a.human_only("Nor this.");
    let good = a.text();
    let at = find(&a.lines(), "human.turn", "Never lose this.")["seq"].as_u64().unwrap();
    fs::write(a.log_file(), good.replace("Never lose this.\"", "Never lose this.")).unwrap();
    let said = a.no();
    assert!(said.contains(&format!("Line {at} of ")), "{said}");
    fs::write(a.log_file(), &good).unwrap();
    a.sync();
    a.verifies();
}

#[test]
fn a_log_that_the_human_took_as_it_is_travels() {
    let n = net();
    let a = n.first();
    a.human("a second word");
    fs::write(a.log_file(), a.text().replace("a second word", "a better word")).unwrap();
    a.no();
    let words = json!({"session_id": a.session, "cwd": a.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": "Take the log."});
    a.run(&["human-turn"], &words.to_string());
    a.must(&["head", "accept", "--quote", "Take the log"]);
    a.sync();
    assert_eq!(a.head(), n.tip());
    a.verifies();
}

/// The human takes a log whose last line is gone, though the remote holds that line.
fn taken_without_its_last_line(m: &Machine) {
    let text = m.text();
    let at = text.trim_end().rfind('\n').unwrap() + 1;
    fs::write(m.log_file(), &text[..at]).unwrap();
    take_the_log(m);
}

fn take_the_log(m: &Machine) {
    // The human answers what a command said of it.
    m.run(&["status"], "");
    let words = json!({"session_id": m.session, "cwd": m.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": "Take the log."});
    m.run(&["human-turn"], &words.to_string());
    m.must(&["head", "accept", "--quote", "Take the log"]);
}

#[test]
fn a_taken_log_replaces_the_old_one_on_every_machine() {
    let n = net();
    let a = n.first();
    a.human("a word that stays");
    a.human("a word that goes");
    a.sync();
    let (b, c) = (n.machine("b"), n.machine("c"));
    // The third machine wrote on the old log meanwhile.
    c.human("a word from there");
    taken_without_its_last_line(&a);
    a.sync();
    assert_eq!(a.head(), n.tip());
    for m in [&b, &c] {
        m.sync();
        m.verifies();
        assert!(!m.text().contains("a word that goes") && m.text().contains("a word that stays"));
        m.human("a later word");
        m.sync();
        m.verifies();
    }
    a.sync();
    a.verifies();
    b.sync();
    b.verifies();
    let lines = a.lines();
    no_line_twice(&lines);
    for word in ["a word that stays", "a word from there"] {
        assert_eq!(a.text().matches(word).count(), 1, "{word}");
    }
    assert_eq!(a.text().matches("a later word").count(), 2);
    assert!(find(&lines, "human.turn", "a word from there")["seq"].as_u64() > find(&lines, "head.accept", "")["seq"].as_u64());
    assert_eq!((a.text(), a.head()), (b.text(), b.head()));
}

/// The step of the "no" that a git command stands in, from this word on.
fn run_step(m: &Machine, said: &str, word: &str) {
    let from = said.find(word).unwrap_or_else(|| panic!("{word}: {said}"));
    let command = said[from..].split('`').next().unwrap();
    git(&m.root, &command.split(' ').collect::<Vec<_>>());
}

/// `fetched`: this clone holds the other machine's commit before the human takes the log, and nobody brought it in.
fn lines_that_nobody_here_knew_stay(fetched: bool) {
    let n = net();
    let a = n.first();
    a.human("a word that goes");
    a.sync();
    let b = n.machine("b");
    b.human("a word from there");
    b.sync();
    if fetched {
        git(&a.root, &["fetch", "-q", "origin"]);
    }
    // The copy of what no commit holds begins with the last line that one does, and the taking keeps it.
    let goes = format!("{}\n", a.text().lines().last().unwrap());
    assert!(goes.contains("a word that goes"));
    taken_without_its_last_line(&a);
    let tip = n.tip();
    let said = a.no();
    assert!(said.contains("would be lost") && said.contains("bf head accept"), "{said}");
    // Taken again as it is, it still lacks them.
    take_the_log(&a);
    let said = a.no();
    assert!(said.contains("would be lost"), "{said}");
    assert_eq!(n.tip(), tip);
    // As the "no" says: the remote's log, and the human takes that one. The lines that only this machine had are kept.
    let before = a.text();
    run_last(&a, &said, "{ test -e ");
    let named = |text: String| (format!("bf-kept-{}-events.jsonl", &bf::util::sha256_hex(text.as_bytes())[..8]), text);
    let mut both = [named(goes), named(before)];
    both.sort();
    let names = fs::read_dir(a.root.join(".git")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.filter(|name| name.starts_with("bf-kept-")).collect();
    names.sort();
    assert_eq!(names, [both[0].0.as_str(), &both[1].0]);
    assert_eq!(crate::sync_remote::kept_copies(&a.root), [both[0].1.as_str(), &both[1].1]);
    take_the_log(&a);
    a.sync();
    a.verifies();
    assert_eq!(a.head(), n.tip());
    b.human("one more from there");
    b.sync();
    b.verifies();
    for word in ["a word that goes", "a word from there", "one more from there"] {
        assert_eq!(b.text().matches(word).count(), 1, "{word}");
    }
}

#[test]
fn a_taken_log_does_not_drop_lines_that_nobody_here_knew() {
    lines_that_nobody_here_knew_stay(false);
}

#[test]
fn a_taken_log_does_not_drop_lines_that_were_only_fetched() {
    lines_that_nobody_here_knew_stay(true);
}

/// The human takes the log after one line of it was changed.
fn taken_with_another_word(m: &Machine, was: &str, now: &str) {
    let text = m.text();
    assert!(text.contains(was));
    fs::write(m.log_file(), text.replace(was, now)).unwrap();
    take_the_log(m);
}

/// A commit that was never pushed holds lines of a log that the human then took in another form. The printed command takes
/// the commits back, and a product file among them is kept here and not sent.
#[test]
fn commits_with_lines_of_the_older_log_go_back_and_send_no_product_file() {
    for product in [false, true] {
        let n = net();
        let a = n.first();
        a.human("an early word");
        a.sync();
        a.human("a word of before");
        if product {
            fs::write(a.root.join("app.txt"), "more\n").unwrap();
        }
        git(&a.root, &["commit", "-q", "-am", "by hand"]);
        a.human("one more word");
        taken_with_another_word(&a, "a word of before", "another word");
        let said = a.no();
        assert!(said.contains("holds lines of the older log") && said.contains("by hand"), "{said}");
        assert_eq!(said.contains("kept-"), product, "{said}");
        take_back(&said);
        a.sync();
        assert_eq!(a.head(), n.tip());
        a.verifies();
        assert!(!git(&n.bare(), &["log", "--format=%s", "main"]).contains("by hand"));
        assert_eq!(git(&n.bare(), &["show", "main:app.txt"]).trim(), "app");
        if product {
            assert_eq!(fs::read_to_string(a.root.join("app.txt")).unwrap(), "more\n");
            assert!(git(&a.root, &["log", "--format=%s", "--branches=kept-*"]).contains("by hand"));
        }
    }
}

#[test]
fn a_machine_that_missed_a_taking_whose_line_is_gone_takes_the_next_one() {
    let n = net();
    let a = n.first();
    a.human("the early word");
    a.sync();
    let c = n.machine("c");
    let before = a.lines().len();
    taken_with_another_word(&a, "the early word", "another early word");
    a.sync();
    // The second damage takes the line of the first taking away.
    let text = a.text();
    let kept: Vec<&str> = text.lines().take(before).collect();
    assert!(!kept.concat().contains("head.accept"));
    fs::write(a.log_file(), format!("{}\n", kept.join("\n"))).unwrap();
    take_the_log(&a);
    a.sync();
    c.human("a word from there");
    c.sync();
    c.verifies();
    // The changed line had no good seal, so the taking left an empty one in its place, and that is what came here.
    assert!(c.text().contains("log.taken_out") && !c.text().contains("the early word"));
    assert_eq!(c.text().matches("a word from there").count(), 1);
    a.sync();
    assert_eq!(a.text(), c.text());
}

#[test]
fn a_shallow_clone_that_cannot_tell_a_taking_names_the_fetch() {
    let n = net();
    let a = n.first();
    a.human("the early word");
    a.sync();
    // A commit without a line of the log, which the first machine does not know yet.
    let b = n.machine("b");
    b.write("b.md", "# B\n");
    b.sync();
    let mut c = n.machine("c");
    let bare = format!("file://{}", n.bare().display());
    git(n.tmp.path(), &["clone", "-q", "--depth", "1", &bare, "shallow"]);
    c.root = fs::canonicalize(n.tmp.path().join("shallow")).unwrap();
    // A line that the remote lacks, so only the commit says what was replaced.
    a.human("a late word");
    taken_with_another_word(&a, "the early word", "another early word");
    a.sync();
    let said = c.no();
    assert!(said.contains("is shallow"), "{said}");
    run_step(&c, &said, "fetch --unshallow");
    c.sync();
    c.verifies();
    assert_eq!(a.text(), c.text());
}

#[cfg(unix)]
#[test]
fn a_taken_log_that_waits_is_not_joined_with_lines_it_did_not_know() {
    let n = net();
    let a = n.first();
    a.human("the early word");
    a.human("a word that goes");
    a.sync();
    let b = n.machine("b");
    n.shut("refs/heads/main");
    taken_without_its_last_line(&b);
    b.sync();
    let branches = n.branches();
    assert_eq!(branches.len(), 1);
    n.open();
    a.human("a word from here");
    let said = a.must(&["sync"]).stdout;
    assert!(said.contains(&branches[0]) && said.contains("were not there then"), "{said}");
    assert_eq!(n.branches(), branches);
    a.verifies();
    assert!(!a.text().contains("head.accept"));
    // When that machine is gone: what the branch holds, and how it goes when the human says so.
    let from = said.find("diff HEAD ").unwrap();
    let command = said[from..].split('`').next().unwrap();
    let diff = git(&a.root, &command.split(' ').collect::<Vec<_>>());
    // The command that takes a file of the branch cannot name it, so the text asks for a copy of the one here first.
    for part in said.split("restore --source=").skip(1) {
        assert!(part.contains("copy the file that is here"), "{said}");
    }
    assert!(diff.contains("a word from here") && diff.contains("head.accept"), "{diff}");
    assert!(said.contains(&format!("push origin --delete {}`", branches[0])), "{said}");
    // The machine that sent it is told what to do, as for any taken log.
    let said = b.no();
    assert!(said.contains("would be lost"), "{said}");
    run_step(&b, &said, "restore --source=");
    take_the_log(&b);
    b.sync();
    b.verifies();
    a.sync();
    a.verifies();
    assert!(n.branches().is_empty(), "{:?}", n.branches());
    no_line_twice(&a.lines());
    for word in ["the early word", "a word from here"] {
        assert_eq!(a.text().matches(word).count(), 1, "{word}");
    }
}

/// While the state branch stands still, such a branch goes in as it is.
#[cfg(unix)]
#[test]
fn a_taken_log_that_waits_goes_in_the_place_of_the_older_one() {
    let n = net();
    let a = n.first();
    a.human("a word that goes");
    a.sync();
    let b = n.machine("b");
    n.shut("refs/heads/main");
    taken_without_its_last_line(&b);
    b.sync();
    n.open();
    a.sync();
    a.verifies();
    assert!(n.branches().is_empty() && !a.text().contains("a word that goes"));
    b.sync();
    b.verifies();
    assert_eq!(a.text(), b.text());
}

/// Anybody who may push can write such a line, but not seal it.
#[test]
fn a_log_that_nobody_with_the_key_took_is_not_brought_in() {
    let n = net();
    let a = n.first();
    a.human("a word that goes");
    a.sync();
    let b = n.machine("b");
    let text = a.text();
    let at = text.trim_end().rfind('\n').unwrap() + 1;
    let last: Value = serde_json::from_str(&text[at..]).unwrap();
    let mut word = last.clone();
    word["kind"] = json!("head.accept");
    word["replaced"] = last["h"].clone();
    fs::write(a.log_file(), format!("{}{word}\n", &text[..at])).unwrap();
    git(&a.root, &["commit", "-q", "-am", "a forged word"]);
    git(&a.root, &["push", "-q", "origin", "main"]);
    let said = b.no();
    assert!(said.contains("no longer begins"), "{said}");
    assert_eq!(b.text(), text);
}

#[test]
fn a_yes_to_a_page_that_both_machines_linked_can_be_recorded_after_the_sync() {
    let n = net();
    let a = n.first();
    a.must(&["gate", "open", "plan", "--kind", "design"]);
    a.sync();
    let b = n.machine("b");
    for m in [&a, &b] {
        m.must(&["page", "set", "gate-plan", "https://example.com/x"]);
    }
    a.sync();
    b.human_only("Yes, I approve the plan.");
    b.sync();
    b.must(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
    assert!(b.standing().design_approved);
    b.verifies();
}

#[test]
fn a_yes_to_an_opening_that_came_from_elsewhere_is_refused() {
    let n = net();
    let a = n.first();
    a.gate("plan", "design");
    a.sync();
    let b = n.machine("b");
    a.gate("plan", "design");
    a.sync();
    b.human_only("Yes, I approve the plan.");
    b.sync();
    let o = b.bf(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("speaks of another page"), "{}", o.all());
}

#[test]
fn a_page_that_both_machines_linked_covers_its_lines_without_a_seal() {
    let n = net();
    let r = n.machine("r");
    fs::remove_file(r.project().key_path()).unwrap();
    r.decided("One table.");
    r.sync();
    let a = n.first();
    a.sync();
    a.must(&["gate", "open", "plan", "--kind", "design"]);
    a.sync();
    let b = n.machine("b");
    for m in [&a, &b] {
        m.must(&["page", "set", "gate-plan", "https://example.com/x"]);
    }
    a.sync();
    b.approve("plan");
    let covered = |m: &Machine| {
        let human = bf::state::fold::replay(&m.project()).unwrap().human_words;
        bf::standing::own::covered(&m.lines(), &human)
    };
    let before = covered(&b);
    assert!(!before.is_empty(), "the page showed the decision");
    b.sync();
    assert_eq!(covered(&b), before);
}

impl Machine<'_> {
    /// Writes the section on the way of building, which is in force as it stands in the file, and notes the edit.
    fn builds(&self, way: &str) {
        let file = self.root.join("factory/policy.md");
        fs::write(file, format!("# Policy\n\n## The way of building\n\n{way}")).unwrap();
        self.must(&["next"]);
    }
    fn policy_edits(&self) -> Vec<String> {
        let lines = self.lines().into_iter().filter(|l| l["kind"] == "policy.noticed");
        lines.map(|l| l["id"].as_str().unwrap().to_string()).collect()
    }
}

/// An ordinary edit of the policy that a sync put before the page has a text. Nothing says that it could not be shown.
#[test]
fn an_edit_of_the_policy_that_a_sync_put_before_the_page_is_not_said_to_have_no_text() {
    let n = net();
    let a = n.first();
    let b = n.machine("b");
    b.gate("plan", "design");
    a.builds("In small steps.\n");
    a.sync();
    b.sync();
    let edit = b.policy_edits().pop().unwrap();
    let lines = b.lines();
    let at = |kind: &str, part: &str| find(&lines, kind, part)["seq"].as_u64().unwrap();
    assert!(at("policy.noticed", &edit) < at("gate.opened", "plan"));
    b.human("Yes, I approve the plan.");
    let o = b.must(&["word", "--gate", "plan", "--quote", "I approve the plan"]).all();
    assert!(b.standing().design_approved);
    assert!(b.must(&["decision", "list"]).all().contains(&edit));
    assert!(!o.contains("could not be shown"), "{o}");
}

/// The id of an edit whose text is missing may have stood for another edit on this machine before a sync. It closes the edit
/// once a list named it in the session, though that list has no text to show.
#[test]
fn an_edit_without_its_text_is_closed_by_an_id_that_stood_for_another_one_before_a_sync() {
    let n = net();
    let a = n.first();
    let b = n.machine("b");
    let there = fs::read_to_string(b.root.join("factory/policy.md")).unwrap();
    b.builds("Alone.\n");
    let id = b.policy_edits().pop().unwrap();
    fs::write(b.root.join("factory/policy.md"), there).unwrap();
    a.builds(&"One more line.\n".repeat(20_000));
    assert_eq!(a.policy_edits().pop().unwrap(), id);
    a.builds("In small steps.\n");
    a.sync();
    b.sync();
    let words = format!("Keep {id}.");
    b.human(&words);
    assert_eq!(b.bf(&["word", "--keep", &id, "--quote", &words]).code, 2);
    let shown = b.shows(&["next"]).stdout;
    assert!(shown.contains(&format!("{id}: This text cannot be shown.")), "{shown}");
    b.verifies();
    b.human(&words);
    b.must(&["word", "--keep", &id, "--quote", &words]);
    let open = b.standing().open_list;
    assert!(!format!("{open:?}").contains(&format!("\"{id}\"")), "{open:?}");
}

// ---- what the end of a turn says, and what the state folder keeps ----

impl Machine<'_> {
    /// The end of a turn that a reminder turned back before.
    fn stop_again(&self) -> Value {
        let payload = json!({"session_id": self.session, "cwd": self.root.to_string_lossy(), "stop_hook_active": true});
        serde_json::from_str(&self.run(&["hook", "stop"], &payload.to_string()).stdout).unwrap_or_default()
    }
    fn prompt_of(&self, session: &str) -> String {
        let payload = json!({"session_id": session, "cwd": self.root.to_string_lossy(), "prompt": "Go on."});
        self.run(&["hook", "prompt"], &payload.to_string()).stdout
    }
}

#[test]
fn the_new_ids_of_a_join_wait_for_the_next_prompt_of_their_session() {
    let n = net();
    let (a, c) = (n.first(), n.cloud("c"));
    a.decided("One table.");
    a.sync();
    c.decided("Two tables.");
    let said = c.stop_again();
    assert!(said["decision"].is_null(), "{said}");
    assert_eq!(c.head(), n.tip());
    let news = "is D-2 now";
    assert!(!c.prompt_of(FIRST).contains(news), "another session does not get it");
    let prompt = c.prompt_of(c.session);
    assert!(prompt.contains(news), "{prompt}");
    assert!(!c.prompt_of(c.session).contains(news));
}

#[test]
fn an_entry_that_ended_here_keeps_its_mark_under_its_new_id() {
    use bf::around::hooktable::{read_copy, write_copy};
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    let add = |m: &Machine, text: &str| {
        m.must(&["hooks", "add", "stop", "--reminder", text]);
    };
    add(&a, "look at the list");
    a.sync();
    add(&b, "look at the page");
    // It ended here, and the line that says so could not be written.
    let state = b.project().state_dir();
    let mut copy = read_copy(&state).unwrap();
    copy.ended.insert("H-1".into(), "it did its work".into());
    write_copy(&state, &copy).unwrap();
    b.sync();
    b.must(&["hooks", "list"]);
    let table = bf::events::hooklog::table_of(&b.workspace_lines());
    let left: Vec<&str> = table.entries.iter().map(|e| e.id.as_str()).collect();
    let marks: Vec<String> = read_copy(&state).unwrap().ended.into_keys().collect();
    let gone = |id: &str| !left.contains(&id) || marks.contains(&id.to_string());
    assert!(gone("H-2") && !gone("H-1"), "{left:?} {marks:?}");
}

#[test]
fn a_refused_move_leaves_the_heads_as_they_were() {
    use bf::events::{read_head_at, Place};
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.decided("One table.");
    fs::write(a.root.join("new.txt"), "from there\n").unwrap();
    git(&a.root, &["add", "new.txt"]);
    git(&a.root, &["commit", "-q", "-m", "new"]);
    git(&a.root, &["push", "-q", "origin", "HEAD:main"]);
    a.sync();
    b.decided("Two tables.");
    // A file that git does not know stands where one comes.
    fs::write(b.root.join("new.txt"), "mine\n").unwrap();
    let heads = || {
        let p = b.project();
        [Place::Intent, Place::Workspace].map(|at| read_head_at(&p, at).map(|h| (h.count, h.last_hash)))
    };
    let (before, text) = (heads(), b.text());
    b.no();
    assert_eq!((heads(), b.text()), (before, text));
    b.verifies();
    fs::remove_file(b.root.join("new.txt")).unwrap();
    b.sync();
    b.verifies();
}

#[test]
fn a_lasting_machine_that_was_rebuilt_is_not_told_of_its_remote_again() {
    let n = net();
    let b = n.machine("b");
    let state = b.project().state_dir();
    fs::remove_file(state.join("sync-remotes.json")).unwrap();
    fs::write(state.join(bf::events::hooklog::REBUILT), "{}").unwrap();
    b.write("b.md", "# B\n");
    assert_eq!(b.sync()["first_push"], false);
}

#[test]
fn seen_does_not_close_a_proposal_that_came_later() {
    let n = net();
    let a = n.first();
    fs::write(a.root.join("CLAUDE.md"), "Knock.\n").unwrap();
    git(&a.root, &["add", "CLAUDE.md"]);
    git(&a.root, &["commit", "-q", "-m", "a rule"]);
    a.first_sight();
    a.sync();
    let (b, c) = (n.machine("b"), n.machine("c"));
    // A rule change from a waiting branch becomes a proposal on the first machine, whose list shows it.
    fs::write(c.root.join("CLAUDE.md"), "Knock twice.\n").unwrap();
    sent_by_hand(&c, "text", "2026-01-01T00:00:00Z");
    a.sync();
    a.shows(&["next"]);
    a.sync();
    b.human_only("Fine, I saw the whole list.");
    b.sync();
    let open = |m: &Machine| m.must(&["decision", "list", "--json"]).json()["open"].to_string();
    assert!(open(&b).contains("RP-1"), "{}", open(&b));
    b.bf(&["word", "--quote", "I saw the whole list", "--seen"]);
    assert!(open(&b).contains("RP-1"), "{}", open(&b));
    b.shows(&["next"]);
    b.human("Now I saw the whole list.");
    b.must(&["word", "--quote", "Now I saw the whole list", "--seen"]);
    assert!(!open(&b).contains("RP-1"), "{}", open(&b));
}

#[test]
fn a_change_from_outside_a_turn_that_only_the_other_list_showed_cannot_be_kept() {
    let n = net();
    let a = n.first();
    fs::write(a.root.join("CLAUDE.md"), "Knock.\n").unwrap();
    git(&a.root, &["add", "CLAUDE.md"]);
    git(&a.root, &["commit", "-q", "-m", "a rule"]);
    a.first_sight();
    a.stop();
    a.sync();
    let b = n.machine("b");
    // The same edit by hand on both machines, found when a turn starts. Only the first one shows its list.
    for m in [&a, &b] {
        fs::write(m.root.join("CLAUDE.md"), "Knock twice.\n").unwrap();
        m.first_sight();
    }
    let shown = a.shows(&["next"]).all();
    assert!(shown.contains("RC-"), "{shown}");
    a.sync();
    b.human_only("Fine, I saw the list, keep CLAUDE.md.");
    b.sync();
    let waits = || -> Vec<String> {
        let list = b.must(&["decision", "list", "--json"]).json()["open"].clone();
        let ids = list.as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string());
        ids.filter(|id| id.starts_with("RC-")).collect()
    };
    let list = waits();
    let id = list[0].clone();
    let keep = |quote: &str| b.bf(&["word", "--quote", quote, "--keep", &id]);
    let o = keep("keep CLAUDE.md");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.all().contains("word of refusal"), "{}", o.all());
    assert_eq!(waits(), list);
    b.shows(&["next"]);
    b.human(&format!("Now I saw it, keep {id}."));
    let o = keep(&format!("Now I saw it, keep {id}"));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(waits().is_empty());
}

impl Machine<'_> {
    fn hook(&self, event: &str) {
        let payload = json!({"session_id": self.session, "cwd": self.root.to_string_lossy()});
        let o = self.run(&["hook", event], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    }
    /// The human asks for a text of a rule file, and the judge says that the words ask for it.
    fn asked_for(&self, path: &str, text: &str, words: &str) {
        self.asked_for_state(path, Some(text), words);
    }
    /// The same, where None asks for the removal of the file.
    fn asked_for_state(&self, path: &str, text: Option<&str>, words: &str) {
        self.human(words);
        self.hook("prompt");
        match text {
            Some(text) => fs::write(self.root.join(path), text).unwrap(),
            None => fs::remove_file(self.root.join(path)).unwrap(),
        }
        let o = self.seen(None, &["verdict", "ask", "--json", "--rule", path, "--quote", words]);
        let token = o.json()["token"].as_str().unwrap().to_string();
        let dir = tempfile::tempdir().unwrap();
        let answer = dir.path().join("answer.md");
        fs::write(&answer, format!("- {path} | asked | The words ask for it.\n")).unwrap();
        let answer = answer.to_string_lossy();
        let judge = Some(("judge-1", "judge"));
        self.seen(judge, &["verdict", "give", "--token", &token, "--file", &answer]);
        self.hook("stop");
        assert_eq!(self.in_force(path).as_deref(), text);
    }
    /// The accepted text, by the log and by the copy the hooks read, which have to agree.
    fn in_force(&self, path: &str) -> Option<String> {
        let p = self.project();
        let by_log = bf::state::rulefiles::in_force::accepted_text(&p, path).unwrap().and_then(|a| a.text);
        let copy = bf::rulefiles::quick::fresh(&p).unwrap();
        assert_eq!(copy.accepted(path), by_log);
        by_log
    }
    fn rule(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).unwrap()
    }
    fn has_open_proposal(&self) -> bool {
        let copy = bf::rulefiles::quick::fresh(&self.project()).unwrap();
        copy.proposals.iter().any(|p| p.open)
    }
}

/// Rule files on the remote, and a judge, before any machine looked at them.
fn with_rules(n: &Net, files: &[(&str, &str)]) {
    let first = n.first();
    let judge = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents/judge.md");
    let judge = fs::read_to_string(judge).unwrap();
    for (path, text) in [(".claude/agents/judge.md", &*judge)].iter().chain(files) {
        let file = first.root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    git(&first.root, &["add", "-A", "-f", ".claude", "CLAUDE.md"]);
    git(&first.root, &["commit", "-q", "-m", "rules"]);
    git(&first.root, &["push", "-q", "origin", "main"]);
}

#[test]
fn a_first_sight_that_a_sync_moved_puts_no_asked_text_back() {
    let n = net();
    with_rules(&n, &[("CLAUDE.md", RULES)]);
    let (b, c) = (n.machine("b"), n.machine("c"));
    let a = n.first();
    // Each machine looks at the files on its own, and here the human speaks before the other text is asked for.
    for m in [&a, &b, &c] {
        m.hook("prompt");
    }
    a.human("Say something of cats.");
    std::thread::sleep(std::time::Duration::from_millis(1_100));
    b.asked_for("CLAUDE.md", BRAVE_RULES, "Tell them to be brave.");
    b.sync();
    // The second one joins the log, and the third one joins the joined log.
    for m in [&a, &c] {
        m.sync();
        let moved = m.workspace_lines();
        let moved = moved.iter().rfind(|l| l["kind"] == "rulefile.accepted" && l["path"] == "CLAUDE.md");
        assert!(moved.unwrap()["put_before"].is_array(), "the first sight stands last");
        assert_eq!(m.in_force("CLAUDE.md").as_deref(), Some(BRAVE_RULES));
        m.hook("prompt");
        m.hook("stop");
        assert_eq!(m.rule("CLAUDE.md"), BRAVE_RULES);
        assert!(!m.has_open_proposal());
        m.sync();
        m.verifies();
    }
    assert_eq!(git(&n.bare(), &["show", "main:CLAUDE.md"]).trim(), BRAVE_RULES.trim());
    // The accepted text rests on words that are later than these.
    a.sync();
    fs::write(a.root.join("CLAUDE.md"), "Be a cat.\n").unwrap();
    let args = ["verdict", "ask", "--rule", "CLAUDE.md", "--quote", "of cats"];
    let call = json!({"tool_name": "Bash", "session_id": a.session,
        "tool_input": {"command": format!("bf {}", args.join(" "))}, "cwd": a.root.to_string_lossy()});
    a.run(&["guard"], &call.to_string());
    let o = a.run(&args, "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("older"), "{}", o.all());
}

#[test]
fn an_asked_text_that_a_sync_moved_replaces_a_first_sight() {
    let n = net();
    with_rules(&n, &[("CLAUDE.md", RULES)]);
    let b = n.machine("b");
    let a = n.first();
    a.hook("prompt");
    b.hook("prompt");
    b.asked_for("CLAUDE.md", BRAVE_RULES, "Tell them to be brave.");
    a.sync();
    b.sync();
    a.sync();
    for m in [&a, &b] {
        assert_eq!(m.in_force("CLAUDE.md").as_deref(), Some(BRAVE_RULES));
        assert_eq!(m.rule("CLAUDE.md"), BRAVE_RULES);
        assert!(!m.has_open_proposal());
    }
}

#[test]
fn an_update_of_the_harness_that_a_sync_moved_puts_no_asked_text_back() {
    const RULE: &str = ".claude/rules/factory.md";
    const LIST: &str = ".claude/.bf-harness";
    let n = net();
    let list = |text: &str| {
        let hash = bf::util::sha256_hex(text.as_bytes());
        json!({"files": [{"path": "rules/factory.md", "sha256": hash}]}).to_string()
    };
    let old = "The rules of an older harness.\n";
    with_rules(&n, &[("CLAUDE.md", RULES), (RULE, old), (LIST, &list(old))]);
    let a = n.first();
    a.hook("prompt");
    a.sync();
    let b = n.machine("b");
    // Here the installer brings the file up to date. There the human asks for another text of it.
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/rules/factory.md");
    let shipped = fs::read_to_string(shipped).unwrap();
    fs::write(a.root.join(RULE), &shipped).unwrap();
    fs::write(a.root.join(LIST), list(&shipped)).unwrap();
    a.hook("prompt");
    assert_eq!(a.in_force(RULE).as_deref(), Some(&*shipped), "the update needs no verdict");
    b.asked_for(RULE, BRAVE_RULES, "Tell them to be brave.");
    b.sync();
    // Both sides changed the file, so it is solved by hand, for the text that was asked for.
    let said = a.no();
    assert!(said.contains("factory.md"), "{said}");
    fs::write(a.root.join(RULE), BRAVE_RULES).unwrap();
    // The text is accepted here only by the lines that the sync brings.
    a.must(&["sync", "--solved", &n.tip()]);
    assert_eq!(git(&n.bare(), &["show", &format!("main:{RULE}")]).trim(), BRAVE_RULES.trim());
    assert_eq!(a.in_force(RULE).as_deref(), Some(BRAVE_RULES));
    a.hook("prompt");
    a.hook("stop");
    assert_eq!(a.rule(RULE), BRAVE_RULES);
    assert!(!a.has_open_proposal());
}

#[test]
fn a_policy_solved_for_the_remotes_text_goes_with_a_section_of_its_own() {
    const AT: &str = "factory/policy.md";
    let way = |how: &str| format!("\n## The way of building\n\n{how}\n");
    let n = net();
    with_rules(&n, &[("CLAUDE.md", RULES)]);
    let first = n.first();
    fs::write(first.root.join(AT), format!("{RULES}{}", way("Slowly."))).unwrap();
    git(&first.root, &["add", AT]);
    git(&first.root, &["commit", "-q", "-m", "a policy"]);
    first.hook("prompt");
    first.sync();
    let b = n.machine("b");
    // Both sides change the policy: there on the human's words, here its own section.
    b.asked_for(AT, BRAVE_RULES, "Tell them to be brave.");
    fs::write(b.root.join(AT), format!("{BRAVE_RULES}{}", way("In big steps."))).unwrap();
    b.sync();
    fs::write(first.root.join(AT), format!("{RULES}{}", way("In small steps."))).unwrap();
    let said = first.no();
    assert!(said.contains(AT), "{said}");
    let mine = format!("{BRAVE_RULES}{}", way("In small steps."));
    fs::write(first.root.join(AT), &mine).unwrap();
    let said = first.must(&["sync", "--solved", &n.tip(), "--json"]).json();
    assert_eq!(said["solved"], json!([AT]), "{said}");
    assert_eq!(said["rules_held"], json!([]), "{said}");
    assert_eq!(git(&n.bare(), &["show", &format!("main:{AT}")]).trim(), mine.trim());
}

#[test]
fn a_solved_section_goes_past_a_hand_edit_that_waits() {
    const AT: &str = "factory/policy.md";
    let way = |how: &str| format!("\n## The way of building\n\n{how}\n");
    let n = net();
    with_rules(&n, &[("CLAUDE.md", RULES)]);
    let first = n.first();
    fs::write(first.root.join(AT), format!("{RULES}{}", way("Slowly."))).unwrap();
    git(&first.root, &["add", AT]);
    git(&first.root, &["commit", "-q", "-m", "a policy"]);
    first.hook("prompt");
    first.sync();
    let b = n.machine("b");
    fs::write(b.root.join(AT), format!("{RULES}{}", way("In big steps."))).unwrap();
    b.sync();
    // An edit by hand that nobody accepted, and a section of its own.
    let mine = format!("{RULES}Edited by hand.\n{}", way("In small steps."));
    fs::write(first.root.join(AT), &mine).unwrap();
    let said = first.no();
    assert!(said.contains(AT) && said.contains("bf sync --solved"), "{said}");
    first.must(&["sync", "--solved", &n.tip()]);
    // The section went, and the edit still waits here.
    let there = git(&n.bare(), &["show", &format!("main:{AT}")]);
    assert_eq!(there.trim(), format!("{RULES}{}", way("In small steps.")).trim());
    assert_eq!(fs::read_to_string(first.root.join(AT)).unwrap(), mine);
    // The remote's rules are other ones now: the older text here does not take their place.
    b.sync();
    b.asked_for(AT, BRAVE_RULES, "Tell them to be brave.");
    fs::write(b.root.join(AT), format!("{BRAVE_RULES}{}", way("In leaps."))).unwrap();
    b.sync();
    fs::write(first.root.join(AT), mine.replace("small", "tiny")).unwrap();
    first.no();
    let o = first.bf(&["sync", "--solved", &n.tip()]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("nobody accepted"), "{}", o.all());
}

#[test]
fn a_rule_file_solved_with_a_text_that_nobody_accepted_is_not_taken() {
    let n = net();
    with_rules(&n, &[("CLAUDE.md", RULES)]);
    let a = n.first();
    a.hook("prompt");
    a.sync();
    let b = n.machine("b");
    a.asked_for("CLAUDE.md", "Be careful and slow.\n", "Tell them to be slow.");
    b.asked_for("CLAUDE.md", BRAVE_RULES, "Tell them to be brave.");
    b.sync();
    a.no();
    let old = n.tip();
    // A text of both, which no verdict covers.
    fs::write(a.root.join("CLAUDE.md"), "Be careful, slow and brave.\n").unwrap();
    let o = a.bf(&["sync", "--solved", &old]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("nobody accepted") && o.all().contains("--rule CLAUDE.md"), "{}", o.all());
    // The remote's text can take its place, and the text here is kept first.
    run_last(&a, &o.all(), "{ test -e ");
    assert_eq!(crate::sync_remote::kept_copies(&a.root), ["Be careful, slow and brave.\n"]);
    assert_eq!(n.tip(), old);
    // The remote's text changes. The one of before counts as solved no more, and nothing is committed of it.
    b.asked_for("CLAUDE.md", "Be careful, brave and kind.\n", "Tell them to be kind.");
    b.sync();
    fs::write(a.root.join("CLAUDE.md"), BRAVE_RULES).unwrap();
    a.no();
    let head = a.head();
    let o = a.bf(&["sync", "--solved", &old]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(a.head(), head);
    // The remote's own text goes.
    fs::write(a.root.join("CLAUDE.md"), "Be careful, brave and kind.\n").unwrap();
    a.must(&["sync", "--solved", &n.tip()]);
    assert_eq!(a.head(), n.tip());
    assert_eq!(a.in_force("CLAUDE.md").as_deref(), Some("Be careful, brave and kind.\n"));
}

#[test]
fn a_text_asked_for_in_the_same_second_does_not_replace_the_remotes() {
    const KIND: &str = "Be careful, brave and kind.\n";
    let n = net();
    with_rules(&n, &[("CLAUDE.md", RULES)]);
    let mut a = n.first();
    a.hook("prompt");
    a.sync();
    let mut b = n.machine("b");
    // The clock shows whole seconds, and both texts are asked for in one of them.
    let second = Some(bf::util::now_secs().to_string());
    (a.second, b.second) = (second.clone(), second);
    a.asked_for("CLAUDE.md", "Be careful and slow.\n", "Tell them to be slow.");
    b.asked_for("CLAUDE.md", KIND, "Tell them to be kind.");
    b.sync();
    a.no();
    fs::write(a.root.join("CLAUDE.md"), KIND).unwrap();
    a.must(&["sync", "--solved", &n.tip()]);
    b.sync();
    // The remote's text is in force on both machines, and the next turn leaves it in the file.
    for m in [&a, &b] {
        assert_eq!(m.in_force("CLAUDE.md").as_deref(), Some(KIND));
        m.hook("prompt");
        m.hook("stop");
        assert_eq!(m.rule("CLAUDE.md"), KIND);
        assert!(!m.has_open_proposal());
        m.verifies();
    }
}

#[test]
fn a_sync_beside_the_state_branch_leaves_a_log_that_git_ignores_as_it_is() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    b.decided("Two tables.");
    b.sync();
    let p = a.project();
    let logs = [p.log_path(), p.workspace_log_path()];
    let rels = logs.each_ref().map(|l| l.strip_prefix(&a.root).unwrap().to_str().unwrap().to_string());
    git(&a.root, &["switch", "-q", "-c", "work"]);
    git(&a.root, &["rm", "-q", "--cached", &rels[0], &rels[1]]);
    fs::write(a.root.join(".gitignore"), "events.jsonl\n").unwrap();
    git(&a.root, &["add", ".gitignore"]);
    git(&a.root, &["commit", "-q", "-m", "the logs are private"]);
    a.human("an important word of mine");
    let was = logs.each_ref().map(|l| fs::read_to_string(l).unwrap());
    assert!(was[0].contains("an important word"));
    let said = a.sync();
    assert_eq!(said["ignored"].as_array().unwrap().len(), 2, "{said}");
    assert_eq!(logs.each_ref().map(|l| fs::read_to_string(l).unwrap()), was);
    a.verifies();
    // Nothing waits for a sync that would not carry it.
    let check = a.must(&["sync", "--check", "--json"]).json();
    assert_eq!(check["uncommitted"], json!([]), "{check}");
}

fn later() {
    // The log counts in seconds.
    std::thread::sleep(std::time::Duration::from_millis(1_100));
}

/// A change of a rule file waits as RP-1 on two machines. On the first an older word asks for it and a verdict puts it in
/// force. On the second a newer word keeps the accepted text. The one named reaches the remote first.
fn a_newer_keep_wins(accepted_first: bool) {
    let n = net();
    with_rules(&n, &[("CLAUDE.md", RULES)]);
    let a = n.first();
    a.hook("prompt");
    fs::write(a.root.join("CLAUDE.md"), BRAVE_RULES).unwrap();
    a.hook("stop");
    a.shows(&["decision", "list"]);
    a.sync();
    let b = n.machine("b");
    a.human("Tell them to be brave.");
    later();
    b.human("I do not want RP-1.");
    b.must(&["word", "--quote", "I do not want RP-1.", "--decline", "RP-1"]);
    a.proposal_in_force("RP-1", "CLAUDE.md", "to be brave");
    assert_eq!(a.in_force("CLAUDE.md").as_deref(), Some(BRAVE_RULES));
    assert_eq!(a.rule("CLAUDE.md"), BRAVE_RULES);
    let (one, two) = if accepted_first { (&a, &b) } else { (&b, &a) };
    one.sync();
    let said = two.sync();
    assert_eq!(said["rules_closed"], json!(["CLAUDE.md"]), "{said}");
    assert_eq!(said["rules_back"], json!([]), "{said}");
    one.sync();
    for m in [&a, &b] {
        assert_eq!(m.in_force("CLAUDE.md").as_deref(), Some(RULES));
        assert_eq!(m.rule("CLAUDE.md"), RULES);
        assert!(!m.has_open_proposal());
        m.verifies();
    }
    assert_eq!(git(&n.bare(), &["show", "main:CLAUDE.md"]).trim_end(), RULES.trim_end());
    // Words after the Keep put it in force all the same.
    later();
    a.human("Now do be brave.");
    a.proposal_in_force("RP-1", "CLAUDE.md", "Now do be brave.");
    a.sync();
    b.sync();
    assert_eq!(b.in_force("CLAUDE.md").as_deref(), Some(BRAVE_RULES));
}

/// One machine puts a step in a rule in force while another one proposes a step in the same rule. After the sync both lists
/// say what became of the second one, whichever machine reached the remote first.
#[test]
fn a_step_of_another_machine_that_was_overtaken_says_so_on_both() {
    let change = &["--change", "Two.", "--text", "Two, more."][..];
    let remove = &["--remove", "Two."][..];
    // What is accepted, what is proposed elsewhere, and whether the second is still told.
    for (accepted, waits, told) in [(change, remove, true), (remove, change, true), (remove, remove, false)] {
        for accepted_first in [true, false] {
            let n = net();
            with_rules(&n, &[("CLAUDE.md", "# Rules\n\n- One.\n- Two.\n- Three.\n")]);
            let a = n.first();
            a.hook("prompt");
            a.sync();
            let b = n.machine("b");
            let propose = |m: &Machine, step: &[&str]| {
                let args = ["rule", "propose", "--level", "factory", "--why", "It helps."];
                m.must(&[&args[..], step].concat());
            };
            propose(&a, accepted);
            propose(&b, waits);
            a.human("Do that with rule two.");
            a.proposal_in_force("RP-1", "CLAUDE.md", "Do that with rule two.");
            let (one, two) = if accepted_first { (&a, &b) } else { (&b, &a) };
            one.sync();
            two.sync();
            one.sync();
            for m in [&a, &b] {
                let list = m.must(&["decision", "list", "--json"]).json()["open"].to_string();
                let case = format!("{accepted:?} {waits:?} {accepted_first}: {list}");
                assert_eq!(list.contains("can no longer be made"), told, "{case}");
                assert_eq!(m.has_open_proposal(), told, "{case}");
                m.verifies();
            }
        }
    }
}

#[test]
fn a_newer_keep_wins_over_a_verdict_on_older_words_that_came_first() {
    a_newer_keep_wins(true);
}

#[test]
fn a_newer_keep_wins_over_a_verdict_on_older_words_that_came_later() {
    a_newer_keep_wins(false);
}

impl Machine<'_> {
    fn asks_for(&self, id: &str, quote: &str) -> Out {
        let args = ["verdict", "ask", "--json", "--proposal", id, "--quote", quote];
        let call = json!({"tool_name": "Bash", "session_id": self.session,
            "tool_input": {"command": format!("bf {}", args.join(" "))}, "cwd": self.root.to_string_lossy()});
        self.run(&["guard"], &call.to_string());
        self.run(&args, "")
    }
    /// The judge says that the words ask for the proposal.
    fn proposal_in_force(&self, id: &str, path: &str, quote: &str) {
        let o = self.asks_for(id, quote);
        assert_eq!(o.code, 0, "{}", o.all());
        let token = o.json()["token"].as_str().unwrap().to_string();
        let dir = tempfile::tempdir().unwrap();
        let answer = dir.path().join("answer.md");
        fs::write(&answer, format!("- {path} | asked | The words ask for it.\n")).unwrap();
        let answer = answer.to_string_lossy();
        self.seen(Some(("judge-1", "judge")), &["verdict", "give", "--token", &token, "--file", &answer]);
    }
    fn open_ids(&self) -> Vec<String> {
        let list = self.must(&["decision", "list", "--json"]).json()["open"].clone();
        let ids = list.as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string());
        ids.filter(|id| id.starts_with("D-")).collect()
    }
}

#[test]
fn an_id_that_a_sync_gave_anew_is_not_kept_for_the_other_machines_entry() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.decided("Delete the old data.");
    a.shows(&["decision", "list"]);
    a.sync();
    b.decided("Rename a button.");
    assert!(b.shows(&["decision", "list"]).all().contains("Rename a button."));
    assert_eq!(b.sync()["joined"][0]["ids"], json!([{"was": "D-1", "is": "D-2"}]));
    // The human read D-1 as the button.
    b.human("Keep D-1.");
    for act in ["--keep", "--redo"] {
        let o = b.bf(&["word", "--quote", "Keep D-1.", act, "D-1"]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.all());
        assert!(o.all().contains("a sync gave another entry"), "{}", o.all());
    }
    assert_eq!(b.open_ids(), ["D-1", "D-2"]);
    // After the list was shown again the same words count, for what it shows.
    b.shows(&["decision", "list"]);
    b.human("Keep D-1.");
    b.must(&["word", "--quote", "Keep D-1.", "--keep", "D-1"]);
    assert_eq!(b.open_ids(), ["D-2"]);
    b.sync();
    // The first machine read D-1 as it stands now, so its words count at once.
    a.sync();
    a.decided("One more table.");
    a.verifies();
}

/// The engine numbers its edits of the policy as the records number their promises. An edit of the other machine comes with a
/// sync, which puts its line before the list that the human read here. That list did not show it.
#[test]
fn an_edit_of_the_policy_that_a_sync_put_before_a_list_was_not_shown_by_it() {
    const POLICY: &str = "# Policy\n\nAsk first.\n\n## The way of building\n\n";
    let n = net();
    let a = n.first();
    a.write("design.md", &[DESIGN, "- P-2 | promise | It is fast.\n"].concat());
    // The gate notes the first text, as `P-1`.
    let policy = |text: &str| fs::write(a.root.join("factory/policy.md"), [POLICY, text].concat()).unwrap();
    policy("One.\n");
    a.gate("plan", "design");
    a.approve("plan");
    for m in ["add -A", "commit -q -m records", "push -q origin main"] {
        git(&a.root, &m.split(' ').collect::<Vec<_>>());
    }
    a.sync();
    let b = n.machine("b");
    // The edit of the first machine, and a list that the second one printed without knowing of it.
    policy("Two.\n");
    a.must(&["next"]);
    let edit = find(&a.lines(), "policy.noticed", "P-2").clone();
    a.sync();
    b.write("design.md", DESIGN);
    b.decided("Rename a button.");
    let list = b.shows(&["next"]).all();
    assert!(list.contains("It is fast") && !list.contains("change of the policy, P-2"), "{list}");
    b.sync();
    let lines = b.lines();
    let at = |l: &Value| l["seq"].as_u64().unwrap();
    let here = find(&lines, "policy.noticed", "P-2");
    assert_eq!(here["text"], edit["text"]);
    assert!(at(here) < at(find(&lines, "list.shown", "P-2")), "the sync put the edit before the list");
    // The human read of the promise alone, so the words close nothing.
    b.human("Keep P-2.");
    let o = b.bf(&["word", "--quote", "Keep P-2.", "--keep", "P-2"]);
    assert!(o.code == 2 && o.all().contains("the promise P-2"), "{}", o.all());
    b.shows(&["next"]);
    b.human("Keep P-2.");
    b.must(&["word", "--quote", "Keep P-2.", "--keep", "P-2"]);
    let open = b.must(&["decision", "list", "--json"]).json()["open"].clone();
    let has = |id: &str| open.as_array().unwrap().iter().any(|e| e["id"] == id);
    assert!(!has("P-2") && has("chg-P-2"), "{open}");
}

/// Words on the whole list count on the second machine for what the human read on the first one, and for nothing else.
#[test]
fn a_list_as_seen_closes_on_one_machine_what_was_read_on_the_other() {
    for (by, listed) in [(FIRST, true), ("unattended", false), ("scripted", false)] {
        let n = net();
        let a = n.first();
        a.decided("Delete the old data.");
        if by == "scripted" {
            // The brief of a script reads as typed, and only the first machine has the transcript that does not say so.
            let payload = json!({"session_id": by, "cwd": a.root.to_string_lossy(), "permission_mode": "default",
                "hook_event_name": "UserPromptSubmit", "prompt": "Build the table."});
            let o = n.fx.bf_env_unrecorded(&a.root, &["human-turn"], &payload.to_string(), &[]);
            assert_eq!(o.code, 0, "{}", o.all());
            let row = json!({"type": "user", "version": "9.9.9", "promptSource": "system",
                "message": {"role": "user", "content": "Build the table."}});
            let dir = n.fx.transcript_root().join("briefs");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("scripted.jsonl"), format!("{row}\n")).unwrap();
        }
        Machine { session: by, ..n.first() }.shows(&["next"]);
        assert!(a.lines().iter().any(|l| l["kind"] == "list.shown" && l["session"] == by));
        a.sync();
        let b = n.machine("b");
        b.human("I have seen the list.");
        let o = b.bf(&["word", "--quote", "I have seen the list.", "--seen"]);
        assert_eq!(o.code, if listed { 0 } else { 2 }, "{by}: {}", o.all());
        assert_eq!(b.open_ids().is_empty(), listed, "{}", o.all());
        b.shows(&["next"]);
        if !listed {
            b.human("Now I have seen the list.");
            b.must(&["word", "--quote", "Now I have seen the list.", "--seen"]);
            b.sync();
            a.sync();
            assert!(a.open_ids().is_empty() && b.open_ids().is_empty());
        }
    }
}

/// The human read the entry on the first machine and answers on the second one.
#[test]
fn an_entry_with_the_id_of_a_promise_that_was_listed_on_one_machine_is_closed_on_the_other() {
    // By the session in which the human typed, by one in which nobody did, and by none.
    for (by, listed) in [(Some(FIRST), true), (Some("unattended"), false), (None, false)] {
        let n = net();
        let a = n.first();
        a.write("design.md", &[DESIGN, "- D-1 | promise | It is fast.\n"].concat());
        for m in ["add -A", "commit -q -m records", "push -q origin main"] {
            git(&a.root, &m.split(' ').collect::<Vec<_>>());
        }
        a.decided("Delete the old data.");
        if let Some(session) = by {
            Machine { session, ..n.first() }.shows(&["next"]);
            assert!(a.lines().iter().any(|l| l["kind"] == "list.shown" && l["session"] == session));
        }
        a.sync();
        let b = n.machine("b");
        b.human("Keep D-1.");
        let o = b.bf(&["word", "--quote", "Keep D-1.", "--keep", "D-1"]);
        assert_eq!(o.code, if listed { 0 } else { 2 }, "{by:?}: {}", o.all());
        assert_eq!(b.open_ids().is_empty(), listed, "{}", o.all());
    }
}

#[test]
fn the_machine_whose_id_stayed_needs_no_new_list() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.decided("Delete the old data.");
    a.shows(&["decision", "list"]);
    a.sync();
    b.decided("Rename a button.");
    b.sync();
    a.sync();
    a.human("Keep D-1.");
    a.must(&["word", "--quote", "Keep D-1.", "--keep", "D-1"]);
    assert_eq!(a.open_ids(), ["D-2"]);
}

#[test]
fn words_on_a_proposal_do_not_reach_the_one_of_another_machine_that_has_its_id_now() {
    const SLOW: &str = "Be careful and slow.\n";
    let n = net();
    with_rules(&n, &[("CLAUDE.md", RULES)]);
    let a = n.first();
    a.hook("prompt");
    a.hook("stop");
    a.sync();
    let b = n.machine("b");
    for (m, text) in [(&b, BRAVE_RULES), (&a, SLOW)] {
        m.hook("prompt");
        fs::write(m.root.join("CLAUDE.md"), text).unwrap();
        m.hook("stop");
        m.shows(&["decision", "list"]);
    }
    b.sync();
    // Said before the sync, and once more after it.
    a.human("Put RP-1 in force.");
    let said = a.sync();
    let ids = said["joined"].as_array().unwrap().iter().flat_map(|j| j["ids"].as_array().unwrap().clone());
    assert_eq!(ids.collect::<Vec<_>>(), [json!({"was": "RP-1", "is": "RP-2"})]);
    for _ in 0..2 {
        let o = a.asks_for("RP-1", "Put RP-1 in force.");
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains("a sync gave another proposal"), "{}", o.all());
        let o = a.bf(&["word", "--quote", "Put RP-1 in force.", "--keep", "RP-1"]);
        assert_eq!(o.code, 2, "{}", o.all());
        later();
        a.human("Put RP-1 in force.");
    }
    assert!(a.shows(&["decision", "list"]).all().contains("brave"));
    later();
    a.human("Now put RP-1 in force.");
    a.proposal_in_force("RP-1", "CLAUDE.md", "Now put RP-1 in force.");
    assert_eq!(a.in_force("CLAUDE.md").as_deref(), Some(BRAVE_RULES));
    a.sync();
    a.verifies();
}

#[test]
fn a_hook_id_that_a_sync_gave_anew_takes_no_entry_of_the_other_machine_off() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    let limit = |m: &Machine, command: &str| {
        let add = ["hooks", "add", "pre-tool", "--tool", "Bash", "--match", command, "--refuse", "It is held."];
        m.seen(None, &add);
    };
    limit(&a, "make a");
    a.sync();
    limit(&b, "make b");
    b.sync();
    let entry = |id: &str| -> String {
        let table = bf::events::hooklog::table_of(&b.workspace_lines());
        table.entries.iter().find(|e| e.id == id).map(|e| e.command.clone()).unwrap_or_default()
    };
    assert_eq!((entry("H-1").as_str(), entry("H-2").as_str()), ("make a", "make b"));
    let remove = |more: &[&str]| -> Out {
        let args = [&["hooks", "remove", "H-1", "--why", "done"], more].concat();
        let call = json!({"tool_name": "Bash", "session_id": b.session,
            "tool_input": {"command": format!("bf {}", args.join(" "))}, "cwd": b.root.to_string_lossy()});
        b.run(&["guard"], &call.to_string());
        b.run(&args, "")
    };
    let words = ["--quote", "Drop H-1."];
    b.human("Drop H-1.");
    for more in [&words[..], &[]] {
        let o = remove(more);
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.all());
        assert!(o.all().contains("a sync gave another entry"), "{}", o.all());
    }
    // The list alone does not make the older words speak of the entry.
    b.seen(None, &["hooks", "list"]);
    let o = remove(&words);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(entry("H-1"), "make a");
    later();
    b.human("Drop H-1.");
    let o = remove(&words);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!((entry("H-1").as_str(), entry("H-2").as_str()), ("", "make b"));
    b.sync();
    b.verifies();
    a.sync();
    a.verifies();
}

/// The page that the human read shows the entry of this machine under the id that the other machine's entry has now.
#[test]
fn words_that_leave_an_entry_out_wait_until_the_human_knows_which_one_a_sync_made_it() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.decided("Delete the old data.");
    a.sync();
    b.decided("Rename a button.");
    b.gate("design", "design");
    b.sync();
    for (words, seen) in [("Approved, except D-1.", &[][..]), ("Approved, I saw the list, except D-1.", &["--seen"])] {
        b.human(words);
        let args = ["word", "--quote", words, "--gate", "design", "--except", "D-1"];
        let o = b.bf(&[&args[..], seen].concat());
        assert_eq!(o.code, 2, "{}", o.all());
        // The page gets its no, and the entries stay as they are: what stands under D-1 now is not what the human read.
        assert!(o.all().contains("recorded as a no"), "{}", o.all());
    }
    assert_eq!(b.open_ids(), ["D-1", "D-2"]);
    assert!(!b.standing().design_approved);
    b.human("Keep D-1.");
    let o = b.bf(&["word", "--quote", "Keep D-1.", "--keep", "D-1"]);
    assert!(o.code == 2 && o.all().contains("a sync gave another entry"), "{}", o.all());
    // The step that is printed works.
    b.shows(&["next"]);
    b.human("Approved, except D-2.");
    let o = b.bf(&["word", "--quote", "Approved, except D-2.", "--gate", "design", "--except", "D-2"]);
    assert!(o.code == 2 && o.all().contains("recorded as a no"), "{}", o.all());
    assert!(b.open_ids().contains(&"D-2".to_string()) && !b.standing().design_approved);
}

/// A closed entry is on no list, but whoever read the list since the sync knows that the id is not theirs.
#[test]
fn words_on_a_closed_entry_whose_id_a_sync_gave_anew_count_after_the_list() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.decided("Delete the old data.");
    a.shows(&["decision", "list"]);
    a.human("Keep D-1.");
    a.must(&["word", "--quote", "Keep D-1.", "--keep", "D-1"]);
    a.sync();
    b.decided("Rename a button.");
    b.sync();
    assert_eq!(b.open_ids(), ["D-2"]);
    b.human("Redo D-1.");
    let redo = ["word", "--quote", "Redo D-1.", "--redo", "D-1"];
    let o = b.bf(&redo);
    assert!(o.code == 2 && o.all().contains("`bf next`"), "{}", o.all());
    b.shows(&["next"]);
    b.human("Redo D-1.");
    let o = b.bf(&redo);
    assert!(!o.all().contains("a sync gave another entry"), "{}", o.all());
}

/// The key that an agent noted before the sync names the entry of the other machine after it.
#[test]
fn a_cleanup_key_that_a_sync_gave_anew_marks_no_entry_of_the_other_machine() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    let add = |m: &Machine, name: &str| {
        m.must(&["cleanup", "add", "session", name, "--why", "a helper"]);
    };
    add(&a, "helper-a");
    a.sync();
    add(&b, "helper-b");
    b.sync();
    let state = |m: &Machine, key: &str| -> (String, String) {
        let list = m.must(&["cleanup", "list", "--json"]).json();
        let entries = list["entries"].as_array().unwrap().clone();
        let e = entries.iter().find(|e| e["key"] == key).unwrap().clone();
        (e["target"].as_str().unwrap().into(), e["state"].as_str().unwrap().into())
    };
    let is = |target: &str, state: &str| (target.to_string(), state.to_string());
    let done = ["cleanup", "done", "C-1", "--why", "ended"];
    let stays = ["cleanup", "stays", "C-1", "--why", "needed"];
    let asks = |args: &[&str]| b.asks(args);
    // The data form that `state` reads shows the list to nobody.
    assert_eq!((state(&b, "C-1"), state(&b, "C-2")), (is("helper-a", "left"), is("helper-b", "left")));
    let lines = b.lines().len();
    for args in [&done, &stays] {
        let o = asks(args);
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.all());
        assert!(o.all().contains("it is C-2 (session helper-b) now"), "{}", o.all());
    }
    assert_eq!(b.lines().len(), lines);
    // The new key was never another entry's, so it needs no list.
    b.must(&["cleanup", "done", "C-2"]);
    // A list that an agent printed was read by nobody else.
    let agent = json!({"tool_name": "Bash", "session_id": b.session, "agent_id": "agent-1",
        "agent_type": "implementer", "cwd": b.root.to_string_lossy()});
    let state_base = b.state.to_string_lossy().to_string();
    // The harness gives the command of an agent the id of its session.
    let env = [("BF_STATE_HOME", state_base.as_str()), ("CLAUDE_CODE_SESSION_ID", b.session)];
    for list in [&["cleanup", "list"][..], &["cleanup"]] {
        let mut call = agent.clone();
        call["tool_input"] = json!({"command": format!("bf {}", list.join(" "))});
        b.run(&["guard"], &call.to_string());
        let o = b.fx.bf_env(&b.root, list, "", &env);
        assert!(o.code == 0 && o.all().contains("helper-a"), "{}", o.all());
        assert_eq!(asks(&done).code, 2, "{list:?}");
    }
    let ended = json!({"session_id": b.session, "agent_id": "agent-1", "agent_type": "implementer",
        "cwd": b.root.to_string_lossy(), "hook_event_name": "SubagentStop"});
    b.run(&["hook", "subagent-stop"], &ended.to_string());
    assert_eq!((state(&b, "C-1"), state(&b, "C-2")), (is("helper-a", "left"), is("helper-b", "done")));
    // The step that is printed works.
    b.seen(None, &["cleanup", "list"]);
    let o = asks(&stays);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(state(&b, "C-1"), is("helper-a", "stays"));
    let o = asks(&done);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(state(&b, "C-1"), is("helper-a", "done"));
    b.sync();
    b.verifies();
    a.sync();
    a.verifies();
}

#[test]
fn a_waiting_sync_from_another_branch_names_the_record_that_it_replaced() {
    let n = net();
    let b = n.machine("b");
    b.write("b.md", "# B\n");
    let first = b.must(&["sync", "--waiting"]).stdout;
    assert!(!first.contains("took the place"), "{first}");
    // A newer text of the same record goes in the place of the older one, and nothing is lost.
    b.write("b.md", "# B, and more\n");
    let second = b.must(&["sync", "--waiting"]).stdout;
    assert!(!second.contains("took the place"), "{second}");
    let was = git(&b.root, &["rev-parse", "--short", "HEAD"]).trim().to_string();
    git(&b.root, &["switch", "-q", "-c", "work", "origin/main"]);
    b.decided("Two tables.");
    let said = b.must(&["sync", "--waiting"]).stdout;
    let named = said.lines().find(|l| l.contains("took the place")).unwrap_or_else(|| panic!("{said}"));
    assert!(named.contains("b.md") && !named.contains("events.jsonl"), "{named}");
    assert!(named.contains("only in this clone") && named.contains(&was), "{named}");
    // The record is gone from the remote and stands in the commit that the report names.
    let waits = n.branches().remove(0);
    let holds = |repo: &Path, at: &str| git(repo, &["ls-tree", "-r", "--name-only", at]).contains("b.md");
    assert!(!holds(&n.bare(), &waits) && holds(&b.root, &was));
    // Said once: the next one replaces nothing but its own lines.
    b.decided("Three tables.");
    let said = b.must(&["sync", "--waiting", "--json"]).json();
    assert_eq!(said["waits"]["replaced"], json!([]), "{said}");
}

/// Both machines chose the same key for two things. Neither thing drops off the list.
#[test]
fn a_cleanup_key_that_two_machines_chose_gets_a_free_one_for_the_later_entry() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    let add = |m: &Machine, name: &str, key: &str| {
        m.must(&["cleanup", "add", "session", name, "--why", "a helper", "--key", key]);
    };
    add(&a, "helper-a", "tree");
    a.sync();
    add(&b, "helper-b", "tree");
    add(&b, "helper-c", "tree-2");
    b.must(&["cleanup", "stays", "tree", "--why", "needed"]);
    let said = b.sync();
    assert_eq!(said["joined"][0]["ids"], json!([{"was": "tree", "is": "tree.2"}]), "{said}");
    a.sync();
    for m in [&a, &b] {
        let list = m.must(&["cleanup", "list", "--json"]).json();
        let entries = list["entries"].as_array().unwrap().iter();
        let entries: Vec<[&str; 3]> =
            entries.map(|e| ["key", "target", "state"].map(|k| e[k].as_str().unwrap())).collect();
        assert_eq!(
            entries,
            [["tree", "helper-a", "left"], ["tree.2", "helper-b", "stays"], ["tree-2", "helper-c", "left"]]
        );
        m.verifies();
    }
    // The old key is held as one that the engine counted.
    let done = ["cleanup", "done", "tree", "--why", "ended"];
    let o = b.bf(&done);
    assert!(o.code == 2 && o.all().contains("it is tree.2 (session helper-b) now"), "{}", o.all());
    // A list in a terminal counts for the terminal alone.
    b.must(&["cleanup"]);
    assert_eq!(b.asks(&done).code, 2);
    b.must(&["cleanup", "stays", "tree", "--why", "needed"]);
    b.sync();
    b.verifies();
}

/// Two machines, of which one asked for another text of the rules and the other for the removal of the file. The first
/// one syncs last, and `later` says whose words are the later ones.
fn one_text_and_one_removal(text_is_later: bool) -> Net {
    let n = net();
    with_rules(&n, &[("CLAUDE.md", RULES)]);
    let a = n.first();
    a.hook("prompt");
    a.sync();
    let b = n.machine("b");
    let text = || a.asked_for("CLAUDE.md", SLOW, "Tell them to be slow.");
    let removal = || b.asked_for_state("CLAUDE.md", None, "Remove the file CLAUDE.md.");
    if text_is_later {
        removal();
        later();
        text();
    } else {
        text();
        later();
        removal();
    }
    n
}

const SLOW: &str = "Be careful and slow.\n";

/// Both machines are in step, and the file is what the human said last.
fn in_step(n: &Net, says: Option<&str>) {
    let (a, b) = (n.first(), n.again("b"));
    for m in [&a, &b, &a] {
        m.sync();
        m.hook("prompt");
        m.hook("stop");
        assert_eq!(m.in_force("CLAUDE.md").as_deref(), says);
        assert_eq!(fs::read_to_string(m.root.join("CLAUDE.md")).ok().as_deref(), says);
        assert!(!m.has_open_proposal());
        m.verifies();
    }
    let there = git(&n.bare(), &["ls-tree", "--name-only", "main"]);
    assert_eq!(there.lines().any(|l| l == "CLAUDE.md"), says.is_some(), "{there}");
}

/// Run the last command that a "no" prints with this beginning.
fn run_last(m: &Machine, no: &str, start: &str) {
    let all = crate::sync_remote::printed(no, start);
    crate::sync_remote::run_printed(&m.root, all.last().unwrap());
}

#[test]
fn a_rule_file_that_the_other_machine_removed_can_be_taken_away_here() {
    for text_is_later in [false, true] {
        let n = one_text_and_one_removal(text_is_later);
        let (a, b) = (n.first(), n.again("b"));
        b.sync();
        let no = a.no();
        for part in ["CLAUDE.md is a rule file that the other side removed", "Ask the human"] {
            assert!(no.contains(part), "{part}: {no}");
        }
        run_last(&a, &no, "rm -- ");
        assert!(!a.root.join("CLAUDE.md").exists());
        if text_is_later {
            // The human asked for the text last, so the removal needs newer words of them.
            assert!(no.contains("bf verdict ask --rule CLAUDE.md"), "{no}");
            fs::write(a.root.join("CLAUDE.md"), SLOW).unwrap();
            later();
            a.asked_for_state("CLAUDE.md", None, "Remove CLAUDE.md after all.");
        }
        a.must(&["sync", "--solved", &n.tip()]);
        in_step(&n, None);
    }
}

#[test]
fn a_rule_file_that_the_other_machine_removed_can_stay_here() {
    // The text rests on the later words, and nothing more is needed.
    let n = one_text_and_one_removal(true);
    n.again("b").sync();
    let a = n.first();
    a.no();
    a.must(&["sync", "--solved", &n.tip()]);
    in_step(&n, Some(SLOW));
    // The removal does. The human's newer words put the text in force again.
    let n = one_text_and_one_removal(false);
    n.again("b").sync();
    let a = n.first();
    a.no();
    let o = a.bf(&["sync", "--solved", &n.tip()]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("bf verdict ask --rule CLAUDE.md"), "{}", o.all());
    later();
    a.asked_for("CLAUDE.md", SLOW, "Keep the file, they shall be slow.");
    in_step(&n, Some(SLOW));
}

#[test]
fn a_rule_file_removed_here_can_come_back_with_the_other_machines_text_or_stay_away() {
    for stays in [true, false] {
        let n = one_text_and_one_removal(stays);
        let (a, b) = (n.first(), n.again("b"));
        a.sync();
        let no = b.no();
        assert!(no.contains("CLAUDE.md is a rule file that was removed here"), "{no}");
        if stays {
            run_last(&b, &no, "git -C");
            assert_eq!(b.rule("CLAUDE.md"), SLOW);
        }
        b.must(&["sync", "--solved", &n.tip()]);
        in_step(&n, stays.then_some(SLOW));
    }
}

/// A removal that nobody accepted is no removal: the accepted text comes back, and the change waits for the human.
#[test]
fn a_removal_that_nobody_accepted_does_not_take_an_accepted_text_away() {
    let n = net();
    with_rules(&n, &[("CLAUDE.md", RULES)]);
    let a = n.first();
    a.hook("prompt");
    a.sync();
    a.asked_for("CLAUDE.md", SLOW, "Tell them to be slow.");
    let b = n.machine("b");
    git(&b.root, &["rm", "-q", "CLAUDE.md"]);
    git(&b.root, &["commit", "-q", "-m", "gone"]);
    git(&b.root, &["push", "-q", "origin", "main"]);
    let no = a.no();
    run_last(&a, &no, "rm -- ");
    a.must(&["sync", "--solved", &n.tip()]);
    a.hook("prompt");
    a.hook("stop");
    assert_eq!(a.in_force("CLAUDE.md").as_deref(), Some(SLOW));
    assert_eq!(a.rule("CLAUDE.md"), SLOW);
    assert!(a.has_open_proposal());
    a.sync();
    assert_eq!(git(&n.bare(), &["show", "main:CLAUDE.md"]).trim(), SLOW.trim());
}

/// The other machine removed the file, and the text it was solved with here is one that nobody accepted. The step that
/// takes the file away keeps that text.
#[test]
fn a_step_that_takes_a_solved_file_away_keeps_its_text() {
    let n = one_text_and_one_removal(false);
    let (a, b) = (n.first(), n.again("b"));
    b.sync();
    a.no();
    fs::write(a.root.join("CLAUDE.md"), "Nobody accepted this.\n").unwrap();
    let no = a.bf(&["sync", "--solved", &n.tip()]);
    assert_eq!(no.code, 2, "{}", no.all());
    run_last(&a, &no.all(), "{ test -e ");
    assert!(!a.root.join("CLAUDE.md").exists(), "{}", no.all());
    assert_eq!(crate::sync_remote::kept_copies(&a.root), ["Nobody accepted this.\n"]);
}

/// Two machines carry the same rule of an old run over, and only one of them has that run, so the line on its layer
/// differs. The human's word on the one proposal says something of the other one all the same.
fn a_newer_keep_of_a_carried_rule(part: Part) {
    const RULE: &str = "Run the tests before each push. Never push on a Friday.";
    const PATH: &str = "factory/spaces/default/rules.md";
    for (run_is_where_it_is_asked_for, accepted_first) in part.cells([(true, true), (true, false), (false, true), (false, false)]) {
        let n = net();
        with_rules(&n, &[("CLAUDE.md", RULES)]);
        let a = n.first();
        a.hook("prompt");
        a.sync();
        let b = n.machine("b");
        // The engine that moved old runs named the layer only on a machine that had the run.
        let carry = |m: &Machine, has_it: bool| {
            let layer = if has_it { "project" } else { bf::rulefiles::layer::UNKNOWN };
            let new = format!("# Added rules\n\n- {RULE}\n  {}\n", bf::rulefiles::layer::sentence(layer));
            let mut line = json!({"id": "RP-1", "path": PATH, "level": "space", "why": "It was accepted.", "rule": RULE,
                "layer": layer, "carried": {"run": "main/before", "rule": "P-1"}, "session": m.session,
                "old_sha256": "", "new_sha256": bf::util::sha256_hex(new.as_bytes()), "new": new});
            if has_it {
                line["carried_as"] = json!("accepted");
            }
            let place = bf::events::Place::Workspace;
            let line = ("rulefile.proposed".to_string(), line);
            bf::context::record::append_many_at(&m.project(), place, vec![line]).unwrap();
            "RP-1".to_string()
        };
        let on_a = carry(&a, run_is_where_it_is_asked_for);
        let on_b = carry(&b, !run_is_where_it_is_asked_for);
        for m in [&a, &b] {
            m.shows(&["decision", "list"]);
        }
        a.human("Carry the rule about the tests over.");
        later();
        let keep = format!("I do not want {on_b}.");
        b.human(&keep);
        b.must(&["word", "--quote", &keep, "--decline", &on_b]);
        a.proposal_in_force(&on_a, PATH, "the rule about the tests");
        assert!(a.in_force(PATH).is_some());
        let (one, two) = if accepted_first { (&a, &b) } else { (&b, &a) };
        one.sync();
        two.sync();
        one.sync();
        for m in [&a, &b] {
            assert_eq!(m.in_force(PATH), None, "{run_is_where_it_is_asked_for} {accepted_first}");
            assert!(!m.root.join(PATH).exists());
            m.verifies();
        }
        // Words from before the Keep ask for neither of the two.
        for id in [&on_a, &on_b] {
            let o = a.asks_for(id, "the rule about the tests");
            assert_eq!(o.code, 2, "{id}: {}", o.all());
        }
    }
}

in_parts! {
    a_newer_keep_of_a_carried_rule_wins_whatever_layer_the_other_machine_names [a b c d] => a_newer_keep_of_a_carried_rule;
}

/// A run that is started once more may move to another intent, and the other machine hears of that too: a gate of an
/// intent opens only while no move to it is half done.
#[test]
fn a_second_start_of_an_old_run_reaches_the_other_machine() {
    let n = net();
    let a = n.first();
    a.sync();
    let b = n.machine("b");
    for to in ["default/first", "side/other", "default/first"] {
        let line = json!({"run": "main/before", "to": to});
        let place = bf::events::Place::Workspace;
        bf::context::record::append_many_at(&a.project(), place, vec![("oldrun.started".into(), line)]).unwrap();
        a.sync();
        b.sync();
        let o = b.bf(&["gate", "open", "plan", "--kind", "design"]);
        assert_eq!(o.all().contains("v0.1.5"), to == "default/first", "{}", o.all());
        assert_eq!(o.code == 2, to == "default/first", "{}", o.all());
        b.sync();
        a.sync();
    }
}

/// "Approved, build later." on one machine: the other one sees that the build waits, and its word to build comes back. Each had
/// a line of its own that the other did not know.
#[test]
fn the_mark_of_a_build_that_waits_goes_along_both_ways() {
    let n = net();
    let (a, b) = (n.first(), n.machine("b"));
    a.gate("plan", "design");
    a.human("Approved, build later.");
    a.must(&["word", "--gate", "plan", "--quote", "Approved, build later."]);
    b.decided("One list for both.");
    a.sync();
    b.sync();
    assert_eq!(b.standing().builds_waiting(), ["plan"]);
    assert!(b.standing().build_held && b.standing().design_approved);
    a.decided("Two lists for each.");
    b.human("Build it now.");
    b.must(&["word", "--build", "plan", "--quote", "Build it now."]);
    a.sync();
    b.sync();
    a.sync();
    for m in [&a, &b] {
        assert!(m.standing().builds_waiting().is_empty() && m.standing().design_approved);
        m.verifies();
    }
}

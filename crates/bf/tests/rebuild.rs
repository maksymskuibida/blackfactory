//! The state folder made again from the log, the lines that came from elsewhere, and what a token leaves behind. The
//! second machine is a clone of a bare repository, with the project's key and a state folder of its own.

use crate::common;
use crate::parts::{in_parts, Part};
use crate::rule_files::policy_kept_by_the_human;
use bf::around::hooktable;
use bf::events::{self, kinds, Place};
use bf::key::VARIABLE;
use bf::store::Project;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const SESSION: &str = "c2222222-2222-4222-8222-222222222222";
const DESIGN: &str = "# Design\n\napprove: rule\n\n- N-1 | promise | It works in a second.\n";
const JUDGE: Option<(&str, &str)> = Some(("judge-1", "judge"));
const VERIFIER: Option<(&str, &str)> = Some(("verifier-1", "verifier"));

pub struct Net {
    pub fx: Fx,
    pub tmp: tempfile::TempDir,
}

/// One copy of the project with a state folder of its own.
pub struct Machine<'a> {
    fx: &'a Fx,
    pub root: PathBuf,
    pub base: PathBuf,
    /// The key, when it comes from the environment.
    key: Option<String>,
}

fn ok(o: Out) -> Out {
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

/// Start the history of the fixture again: the one it is copied with holds the log of an earlier fixture.
fn with_a_new_history(fx: &Fx, remote: &Path) {
    fs::remove_dir_all(fx.root.join(".git")).unwrap();
    git(&fx.root, &["init", "-q", "-b", "main"]);
    git(&fx.root, &["remote", "add", "origin", remote.to_str().unwrap()]);
}

/// A lasting key machine whose session works on the intent, with a remote it pushed to.
pub fn net() -> Net {
    net_with(true)
}

/// The same, pushed with plain git alone when `synced` is false.
fn net_with(synced: bool) -> Net {
    let fx = Fx::light_intent();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "-b", "main", "bare.git"]);
    let bare = tmp.path().join("bare.git");
    with_a_new_history(&fx, &bare);
    let n = Net { fx, tmp };
    let p = n.fx.project();
    let place = json!({"space": p.space(), "intent": p.intent()});
    // The tie, as the human's word makes it.
    n.line(json!({"session": SESSION, "from": null, "to": place}), "session.switched");
    n.first().tie(&p);
    let dir = p.records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), DESIGN).unwrap();
    let agents = n.fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    let judge = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents/judge.md");
    fs::copy(judge, agents.join("judge.md")).unwrap();
    n.fx.commit_all("the project");
    n.fx.must(&["hooks", "add", "stop", "--reminder", "Look at the ledger."]);
    if !synced {
        n.fx.commit_all("the hooks");
    }
    git(&n.fx.root, &["push", "-q", "-u", "origin", "main"]);
    if synced {
        n.sync();
    }
    n
}

impl Net {
    fn line(&self, data: Value, kind: &str) {
        let line = (kind.to_string(), data);
        bf::context::record::append_many_at(&self.fx.project(), Place::Workspace, vec![line]).unwrap();
    }
    pub fn first(&self) -> Machine<'_> {
        Machine {
            fx: &self.fx,
            root: self.fx.root.clone(),
            base: self.fx.state_base.clone(),
            key: None,
        }
    }
    pub fn sync(&self) {
        self.fx.must(&["sync"]);
    }
    /// A new clone with the key in the environment and no state folder.
    pub fn cloud(&self, name: &str) -> Machine<'_> {
        git(self.tmp.path(), &["clone", "-q", "bare.git", name]);
        Machine {
            fx: &self.fx,
            root: self.tmp.path().join(name),
            base: self.tmp.path().join(format!("{name}-state")),
            key: self.fx.project().read_key(),
        }
    }
}

impl Machine<'_> {
    pub fn run(&self, args: &[&str], stdin: &str) -> Out {
        fs::create_dir_all(&self.base).unwrap();
        let base = self.base.to_string_lossy().to_string();
        let mut env = vec![("BF_STATE_HOME", base.as_str()), ("BF_SESSION", SESSION)];
        if let Some(key) = &self.key {
            env.push((VARIABLE, key));
        }
        self.fx.bf_env(&self.root, args, stdin, &env)
    }
    pub fn bf(&self, args: &[&str]) -> Out {
        ok(self.run(args, ""))
    }
    /// A command that the guard saw first, as the harness runs it.
    fn seen(&self, agent: Option<(&str, &str)>, args: &[&str], stdin: &str) -> Out {
        let mut call = json!({"tool_name": "Bash", "session_id": SESSION, "cwd": self.root,
            "tool_input": {"command": format!("bf {}", args.join(" "))}});
        if let Some((id, kind)) = agent {
            call["agent_id"] = json!(id);
            call["agent_type"] = json!(kind);
        }
        let said = ok(self.run(&["guard"], &call.to_string()));
        assert!(!said.stdout.contains("\"deny\""), "{}", said.all());
        self.run(args, stdin)
    }
    fn hook(&self, event: &str) -> Value {
        let payload = json!({"session_id": SESSION, "cwd": self.root});
        let o = ok(self.run(&["hook", event], &payload.to_string()));
        serde_json::from_str(&o.stdout).unwrap_or(Value::Null)
    }
    pub fn human(&self, words: &str) -> String {
        let payload = json!({"session_id": SESSION, "cwd": self.root,
            "hook_event_name": "UserPromptSubmit", "prompt": words});
        ok(self.run(&["human-turn"], &payload.to_string())).all()
    }
    fn state(&self) -> PathBuf {
        self.base.join(&self.fx.project().config.project_id)
    }
    /// The project as this machine has it, for reads that need no key of the environment.
    fn project(&self) -> Project {
        let mut p = self.fx.project();
        let (space, intent) = (p.space().to_string(), p.intent().to_string());
        p = Project::discover_in(&self.root, &space, &intent).unwrap();
        p.state_base = Some(self.base.clone());
        p
    }
    fn tie(&self, p: &Project) {
        let f = bf::session::files::SessionFile {
            space: Some(p.space().to_string()),
            intent: Some(p.intent().to_string()),
            ..Default::default()
        };
        bf::session::files::write(p, SESSION, &f).unwrap();
        p.write_guard().unwrap();
    }
    /// The lines of the intent's log as they lie on the disk.
    fn intent_lines(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.project().log_path()).unwrap();
        text.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }
    fn count(&self, kind: &str) -> usize {
        self.intent_lines().iter().filter(|e| e["kind"] == kind).count()
    }
    /// Bring what this machine wrote to the others, as `bf sync` does.
    fn sync(&self) {
        self.bf(&["sync"]);
    }
}

fn text(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap_or_default()
}

/// Every file below a folder with its text, but the files whose name ends like one of `but`.
fn files(dir: &Path, but: &[&str]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        let name = path.to_string_lossy().to_string();
        if path.is_dir() {
            out.extend(files(&path, but));
        } else if !but.iter().any(|b| name.ends_with(b)) {
            out.push((name, String::from_utf8_lossy(&fs::read(&path).unwrap()).into()));
        }
    }
    out.sort();
    out
}

/// The files that hold a text, below every folder of both machines.
fn holding(n: &Net, what: &str) -> Vec<String> {
    let both = [n.fx.root.parent().unwrap(), n.fx.state_base.as_path(), n.tmp.path()];
    let all = both.iter().flat_map(|d| files(d, &[]));
    all.filter(|(_, t)| t.contains(what)).map(|(f, _)| f).collect()
}

fn token_in(o: &Out) -> String {
    o.json()["token"].as_str().unwrap().to_string()
}

fn approve_the_design(n: &Net) {
    let m = n.first();
    m.bf(&["gate", "open", "plan", "--kind", "design"]);
    m.bf(&["page", "set", "gate-plan", "https://example.com/x"]);
    m.human("Yes, I approve the plan.");
    m.bf(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
}

/// Edit the promise, and ask the judge about it.
fn ask_the_judge(n: &Net) -> String {
    let file = n.fx.project().records_dir().join("design.md");
    fs::write(file, DESIGN.replace("a second", "one second")).unwrap();
    token_in(&ok(n.first().seen(None, &["verdict", "ask", "--json"], "")))
}

fn give(m: &Machine, agent: Option<(&str, &str)>, token: &str) -> Out {
    let args = ["verdict", "give", "--token", token, "--file", "-"];
    m.seen(agent, &args, "- N-1 | fix | Only the wording changed.")
}

// ---- tokens ----

#[test]
fn a_token_is_only_a_hash() {
    let n = net();
    let start = ok(n.first().seen(None, &["verify", "start", "--json"], ""));
    let token = token_in(&start);
    assert_eq!(holding(&n, &token), Vec::<String>::new());
    registered(&n.fx.project(), "works", &["true"]);
    n.sync();
    // Its holder records from another machine.
    let there = n.cloud("two");
    let run = ["verify", "run", "--token", &token, "works"];
    ok(there.seen(VERIFIER, &run, ""));
    let results = n.tmp.path().join("results.md");
    fs::write(&results, "- N-1 | pass | It works.\n  steps: Opened it.\n").unwrap();
    let file = results.to_string_lossy().to_string();
    let record = ["verify", "record", "--token", &token, "--file", &file, "--json"];
    let o = ok(there.seen(VERIFIER, &record, ""));
    assert_eq!(o.json()["passing"], true, "{}", o.all());
    assert_eq!(there.seen(VERIFIER, &record, "").code, 2, "it was used");
    assert_eq!(holding(&n, &token), Vec::<String>::new());
}

#[test]
fn a_refused_try_spends_the_token() {
    let n = net();
    approve_the_design(&n);
    let token = ask_the_judge(&n);
    n.sync();
    // Here: a caller that is no judge, and then a good judge with the same token.
    let m = n.first();
    assert_eq!(give(&m, None, &token).code, 2);
    assert_eq!(m.count("verdict.refused"), 1);
    assert_eq!(give(&m, JUDGE, &token).code, 2);
    assert_eq!((m.count("verdict.refused"), m.count("verdict.given")), (1, 0));
    // On another machine: the ask came with a sync, and so does the refused try.
    let token = ask_the_judge(&n);
    n.sync();
    let there = n.cloud("two");
    assert_eq!(give(&there, None, &token).code, 2);
    there.sync();
    n.sync();
    assert_eq!(give(&n.first(), JUDGE, &token).code, 2);
    assert_eq!(n.first().count("verdict.given"), 0);
    // A new ask is a new token, and it counts elsewhere too.
    let token = ask_the_judge(&n);
    n.sync();
    git(&there.root, &["pull", "-q", "--ff-only"]);
    ok(give(&there, JUDGE, &token));
    assert_eq!(holding(&n, &token), Vec::<String>::new());
}

// ---- lines from elsewhere ----

#[test]
fn lines_from_elsewhere_reach_the_quick_copies() {
    for plain in [false, true] {
        lines_reach_the_quick_copies(plain);
    }
}

/// `plain`: they come with a `git pull`, and not with a sync.
fn lines_reach_the_quick_copies(plain: bool) {
    let n = net();
    let there = n.cloud("two");
    there.bf(&["status"]);
    let other = "c3333333-3333-4333-8333-333333333333";
    let p = n.fx.project();
    let place = json!({"space": p.space(), "intent": p.intent()});
    let entries = |m: &Machine| hooktable::entries(&m.state()).len();
        n.fx.must(&["hooks", "add", "start", "--reminder", "From the first."]);
        n.line(json!({"session": other, "from": null, "to": place}), "session.switched");
        n.line(json!({"run": "default/old", "why": "over"}), "oldrun.aside");
        n.line(json!({"space": "default", "intent": "x", "set": true}), "intent.current.set");
        n.fx.must(&["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
        n.sync();
        match plain {
            true => drop(git(&there.root, &["pull", "-q", "--ff-only"])),
            false => there.sync(),
        }
        // The next command takes them in.
        there.bf(&["status"]);
        assert_eq!(entries(&there), 2, "plain: {plain}");
        let q = there.project();
        let tie = bf::session::files::read(&q, other).unwrap().unwrap();
        assert_eq!(tie.intent.as_deref(), Some(p.intent()));
        assert_eq!(bf::oldrun::state::entry(&there.state(), "default/old").unwrap().word(), "aside");
        let current = bf::session::current::read_in(&there.state()).unwrap();
        assert_eq!(current, ("default".to_string(), "x".to_string()));
        for place in [Place::Workspace, Place::Intent] {
            let text = fs::read_to_string(place.log_path(&q)).unwrap();
            let head = events::read_head_at(&q, place).unwrap();
            assert_eq!(head.count as usize, text.lines().count(), "{place:?}");
        }
        assert!(there.hook("start").to_string().contains("From the first."));
        fs::remove_file(there.state().join(format!("sessions/{other}.json"))).unwrap();
        there.bf(&["hooks", "list"]);
}

/// An intent that another machine made after this one last looked.
#[test]
fn an_intent_made_elsewhere_is_known_after_a_pull() {
    let n = net();
    let there = n.cloud("two");
    there.human("Please make an intent named second.");
    there.bf(&["intent", "new", "second", "--quote", "make an intent named second"]);
    there.bf(&["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
    there.sync();
    n.sync();
    let m = n.first();
    m.bf(&["--intent", "second", "cleanup"]);
    m.bf(&["--intent", "second", "cleanup", "add", "copy", "/tmp/y", "--why", "another"]);
    m.bf(&["log", "--verify", "--all"]);
}

/// Write the workspace log again with every line sealed: one line is another one, and one more follows.
fn replaced(p: &Project) {
    let key = p.read_key().unwrap();
    let path = p.workspace_log_path();
    let old = fs::read_to_string(&path).unwrap();
    let (mut prev, mut out) = (String::new(), String::new());
    let lines = old.lines().map(|l| serde_json::from_str::<Value>(l).unwrap());
    let more = json!({"_in": "workspace", "kind": "workspace.note", "at": "2026-01-01T00:00:00Z"});
    for (i, mut line) in lines.chain([more]).enumerate() {
        if line["kind"] == "hook.added" {
            line["entry"]["action"]["text"] = json!("Another text.");
        }
        line["seq"] = json!(i + 1);
        line["prev"] = json!(prev);
        let seal = events::event_hash(&key, &prev, line.as_object().unwrap());
        line["h"] = json!(seal);
        prev = seal;
        out.push_str(&format!("{line}\n"));
    }
    fs::write(&path, out).unwrap();
}

#[test]
fn a_replaced_log_is_not_taken_in() {
    let n = net();
    let p = n.fx.project();
    let before = files(&n.fx.state_dir(), &["lock", "workspace.replay", "log-told.json"]);
    replaced(&p);
    let o = n.fx.refused(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(o.stderr.contains("factory/spaces/log/events.jsonl"), "{}", o.all());
    n.fx.bf(&["status"]);
    let after = files(&n.fx.state_dir(), &["lock", "workspace.replay", "log-told.json"]);
    assert_eq!(after, before, "the head and the quick copies stay");
    assert_eq!(hooktable::entries(&n.fx.state_dir()).len(), 1);
}

#[test]
fn every_kind_of_sealed_line_is_in_the_shared_list() {
    let listed: Vec<&str> = kinds::KINDS.iter().map(|k| k.name).collect();
    let mut twice = listed.clone();
    twice.sort();
    twice.dedup();
    assert_eq!(twice.len(), listed.len(), "a kind stands twice");
    // Every kind that a constant of the log names, those of the lead's tools included.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let folder = fs::read_dir(src.join("log/kinds")).unwrap().map(|f| f.unwrap().path());
    // Most lines of the one flow rest on their own log alone.
    let files = folder.filter(|f| !f.ends_with("flow.rs")).chain([src.join("events.rs")]);
    let source: String = files.map(|f| fs::read_to_string(f).unwrap()).collect();
    let named = source.lines().filter_map(|l| {
        let (_, value) = l.strip_prefix("pub const ")?.split_once(": &str = \"")?;
        let value = value.strip_suffix("\";")?;
        value.contains('.').then_some(value)
    });
    let named: Vec<&str> = named.filter(|k| *k != events::INTENT_BEGUN).collect();
    assert!(named.len() >= events::LEAD_KINDS.len(), "{named:?}");
    let all = named.iter().chain(events::LEAD_KINDS);
    let missing: Vec<&&str> = all.filter(|k| !listed.contains(k)).collect();
    assert!(missing.is_empty(), "not in `events::kinds::KINDS`: {missing:?}");
    // Each has its row in the table of moved numbers, and one that a hook needs has its quick copy.
    let unmoved: Vec<&&str> =
        listed.iter().filter(|k| bf::remote::numbers::row_of(k).is_none()).collect();
    assert!(unmoved.is_empty(), "not in `remote::numbers::TABLE`: {unmoved:?}");
    for (kind, copy) in [
        ("hook.added", kinds::Copy::HookTable),
        ("hook.removed", kinds::Copy::HookTable),
        ("rulefile.accepted", kinds::Copy::RuleFiles),
        ("session.switched", kinds::Copy::Sessions),
        ("duty.added", kinds::Copy::Duties),
        ("intent.current.set", kinds::Copy::CurrentIntent),
        ("oldrun.done", kinds::Copy::OldRuns),
    ] {
        assert_eq!(kinds::copy_of(kind), copy, "{kind}");
    }
}

// ---- the rebuild ----

/// The accepted texts of the rule files as the engine reads them.
fn rules(state: &Path) -> Vec<(String, Option<String>)> {
    let q = bf::rulefiles::quick::read(state).unwrap_or_default();
    q.files.into_iter().map(|(path, held)| (path, held.text)).collect()
}

/// What of a state folder has to be the same after a rebuild.
fn kept(m: &Machine) -> Value {
    let state = m.state();
    let json_of = |name: &str| serde_json::from_str::<Value>(&text(&state, name)).unwrap_or_default();
    let head = |name: &str| {
        let v = json_of(name);
        json!([v["count"], v["last_hash"]])
    };
    let tie = json_of(&format!("sessions/{SESSION}.json"));
    let next = m.bf(&["next", "--json"]).json();
    json!({
        "heads": [head("workspace.head.json"), head("head.json")],
        "table": json_of(hooktable::COPY),
        "tie": [tie["space"], tie["intent"]],
        "current": json_of("current.json"),
        "old runs": json_of("old-runs.json"),
        "rule files": rules(&state),
        "standing": next,
        "gates": m.bf(&["gate", "list", "--json"]).json(),
        "verification": m.bf(&["verify", "show", "--json"]).json(),
    })
}

#[test]
fn a_lost_state_folder_is_rebuilt_the_same() {
    let n = net();
    approve_the_design(&n);
    let m = n.first();
    m.bf(&["hooks", "add", "start", "--reminder", "Once.", "--end", "once"]);
    m.hook("start");
    n.line(json!({"run": "default/old", "to": "default/first"}), "oldrun.started");
    // The time of the quick copy is the time of its line. A second clock reading may be a second later.
    let log = fs::read_to_string(n.fx.project().workspace_log_path()).unwrap();
    let last: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    bf::oldrun::state::set(
        &m.state(),
        "default/old",
        bf::oldrun::state::Entry::Started {
            to: "default/first".into(),
            at: bf::util::secs_of(last["at"].as_str().unwrap()).unwrap(),
        },
    )
    .unwrap();
    let policy = fs::read_to_string(n.fx.root.join("factory/policy.toml")).unwrap();
    n.line(
        json!({"path": "factory/policy.toml", "text": policy, "from": "first"}),
        "rulefile.accepted",
    );
    let words = "Please make an intent named second.";
    m.human(words);
    m.bf(&["intent", "new", "second", "--quote", "make an intent named second"]);
    m.tie(&n.fx.project());
    let place = json!({"space": "default", "intent": n.fx.project().intent()});
    let second = json!({"space": "default", "intent": "second"});
    // The move lies in the logs of both intents, as `bf intent use` writes it.
    let back = json!({"session": SESSION, "from": second, "to": place});
    for intent in ["second", n.fx.project().intent()] {
        let q = n.fx.project().with_intent("default", intent).unwrap();
        bf::context::record::append(&q, "session.switched", back.clone()).unwrap();
    }
    registered(&n.fx.project(), "works", &["true"]);
    let token = token_in(&ok(m.seen(None, &["verify", "start", "--json"], "")));
    n.fx.commit_all("all of it");
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    m.bf(&["status"]);
    let before = kept(&m);

    // A machine that is new: the start of a session makes its state folder and says so once.
    let there = n.cloud("two");
    let said = there.hook("start").to_string();
    let commit = git(&there.root, &["rev-parse", "--short", "HEAD"]);
    assert!(said.contains("made again from the log at commit") && said.contains(commit.trim()), "{said}");
    assert!(!there.hook("start").to_string().contains("made again"));
    assert!(!there.state().join("key").exists());
    let note: Value = serde_json::from_str(&text(&there.state(), "main-note.json")).unwrap();
    let main = git(&there.root, &["rev-parse", "main"]);
    assert_eq!(note["repos"]["code"]["commit"], main.trim());
    let mut here = kept(&there);
    let paths = |v: &mut Value| {
        // Where a machine keeps the records is its own.
        for k in ["standing", "gates", "verification"] {
            v[k].as_object_mut().unwrap().remove("records");
        }
    };
    let mut before_there = before.clone();
    paths(&mut here);
    paths(&mut before_there);
    assert_eq!(here, before_there);
    // The open act is open: the token still counts.
    let run = ["verify", "run", "--token", &token, "works"];
    ok(there.seen(VERIFIER, &run, ""));

    // A lasting machine that has only its key file left, and a command as the first that needs it.
    for e in fs::read_dir(m.state()).unwrap().flatten() {
        if e.file_name() != "key" {
            match e.path().is_dir() {
                true => fs::remove_dir_all(e.path()).unwrap(),
                false => fs::remove_file(e.path()).unwrap(),
            }
        }
    }
    let o = m.bf(&["status"]);
    assert_eq!(o.stdout.matches("made again from the log").count(), 1, "{}", o.all());
    assert_eq!(kept(&m), before);
    m.bf(&["log", "--verify", "--all"]);
    m.bf(&["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
}

#[test]
fn a_shortened_log_is_found_by_the_history() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
    n.sync();
    let there = n.cloud("two");
    let p = there.project();
    let log = p.log_path();
    let whole = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = whole.lines().collect();
    fs::write(&log, format!("{}\n", lines[..lines.len() - 1].join("\n"))).unwrap();
    let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    let name = log.strip_prefix(&p.root).unwrap().to_string_lossy().to_string();
    let commit = git(&there.root, &["rev-parse", "--short", "HEAD"]);
    assert!(o.stderr.contains(&name) && o.stderr.contains(commit.trim()), "{}", o.all());
    // The command it names brings the log back, and the next command works.
    let command = o.stderr.split('`').find(|w| w.starts_with("git -C")).unwrap();
    let words: Vec<&str> = command.split_whitespace().skip(3).collect();
    git(&there.root, &words);
    assert_eq!(fs::read_to_string(&log).unwrap(), whole);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

#[test]
fn a_message_before_the_rebuild_is_recorded_once() {
    let n = net();
    let there = n.cloud("two");
    there.human("A word before anything else.");
    assert!(!there.state().join("workspace.head.json").exists(), "the prompt hook makes no rebuild");
    let count = || {
        let lines = there.intent_lines();
        lines.iter().filter(|e| e["text"] == "A word before anything else.").count()
    };
    assert_eq!(count(), 0);
    there.hook("start");
    there.bf(&["status"]);
    there.bf(&["status"]);
    assert_eq!(count(), 1, "in the log of the session's intent");
    let workspace = fs::read_to_string(there.project().workspace_log_path()).unwrap();
    assert!(!workspace.contains("A word before anything else."), "{workspace}");
}

#[test]
fn what_cannot_be_rebuilt_is_said() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
    n.sync();
    let bare = format!("file://{}", n.tmp.path().join("bare.git").display());
    git(n.tmp.path(), &["clone", "-q", "--depth", "1", &bare, "two"]);
    let there = Machine {
        root: n.tmp.path().join("two"),
        base: n.tmp.path().join("two-state"),
        key: n.fx.project().read_key(),
        fx: &n.fx,
    };
    let said = there.bf(&["doctor"]).stdout;
    let commit = git(&there.root, &["rev-parse", "--short", "HEAD"]);
    assert!(said.contains(&format!("from commit {} on", commit.trim())), "{said}");
    for words in ["never pushed", "main branch moved", "notices a session has seen", "token"] {
        assert!(said.contains(words), "{words}: {said}");
    }
    // The table of the lasting machine may not have come yet. A machine that was not rebuilt says none of it.
    assert!(!n.fx.must(&["doctor"]).stdout.contains("never pushed"));
}

#[test]
fn a_failed_rebuild_leaves_nothing() {
    let n = net();
    let there = n.cloud("two");
    let log = there.project().workspace_log_path();
    let good = fs::read_to_string(&log).unwrap();
    fs::write(&log, good.replace("Look at the ledger.", "Look elsewhere.")).unwrap();
    // The right key made other lines of the log, so it is the key; one line does not hold.
    for _ in 0..2 {
        let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains("factory/spaces/log/events.jsonl"), "{}", o.all());
        assert!(o.stderr.contains("line "), "it names the line: {}", o.all());
    }
    there.hook("start");
    assert_eq!(files(&there.state(), &["lock"]), []);
    let o = there.bf(&["status"]);
    assert!(o.stdout.contains("it is a reader"), "{}", o.all());
    fs::write(&log, &good).unwrap();
    // A reader keeps a file of its session, and nothing of the project.
    let before = files(&there.state(), &["lock"]);
    // A step that fails after the first files were written.
    let base = there.base.to_string_lossy().to_string();
    let key = there.key.clone().unwrap();
    let env = [
        ("BF_STATE_HOME", base.as_str()),
        (VARIABLE, key.as_str()),
        ("BF_TEST_REBUILD_STOPS", "before"),
    ];
    let o = n.fx.bf_env(&there.root, &["hooks", "add", "stop", "--reminder", "x"], "", &env);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(files(&there.state(), &["lock"]), before);
    // Then it works.
    let o = there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(o.stdout.contains("made again"), "{}", o.all());
    assert_eq!(hooktable::entries(&there.state()).len(), 2);
}

/// A rebuilt machine writes before the lasting one has carried its old table over.
#[test]
fn a_rebuilt_machine_that_writes_first_loses_nothing_of_the_old_table() {
    let fx = Fx::light_intent();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "-b", "main", "bare.git"]);
    let bare = tmp.path().join("bare.git");
    with_a_new_history(&fx, &bare);
    // The log of an engine of before: its first line says nothing of a table.
    let p = fx.project();
    let _ = fs::remove_file(p.workspace_log_path());
    let _ = fs::remove_file(p.workspace_head_path());
    let key = p.read_key().unwrap();
    let mut line = json!({"_in": "workspace", "seq": 1, "prev": "", "kind": "project.init",
        "at": "2026-01-01T00:00:00Z"});
    let seal = events::event_hash(&key, "", line.as_object().unwrap());
    line["h"] = json!(seal);
    fs::create_dir_all(p.workspace_log_path().parent().unwrap()).unwrap();
    fs::write(p.workspace_log_path(), format!("{line}\n")).unwrap();
    let head = json!({"count": 1, "last_hash": line["h"], "repos": {}});
    fs::write(p.workspace_head_path(), head.to_string()).unwrap();
    let entry = |id: &str, event: &str, text: &str, end: &str| {
        json!({"id": id, "event": event, "action": {"kind": "reminder", "text": text},
            "scope": {"kind": "everyone"}, "end": {"kind": end}, "by": "s", "at": "t"})
    };
    let old = json!({"version": 1, "next": 3, "entries": [
        entry("H-1", "stop", "The old one.", "always"), entry("H-2", "start", "Only once.", "once")]});
    fs::write(fx.state_dir().join(hooktable::FILE), old.to_string()).unwrap();
    // The second one fired while the log was locked, so the line on its end is still owed.
    let hooktable::Read::Table(table) = hooktable::read(&fx.state_dir()) else {
        panic!("the old table reads")
    };
    let ended = [("H-2".to_string(), "it fired".to_string())].into();
    hooktable::write_copy(&fx.state_dir(), &hooktable::QuickCopy { table, ended }).unwrap();
    fx.commit_all("the project");
    git(&fx.root, &["push", "-q", "-u", "origin", "main"]);
    let n = Net { fx, tmp };
    let there = n.cloud("two");
    let listed = there.bf(&["hooks", "list"]).stdout;
    assert!(listed.contains("may be missing here") && listed.contains("bf sync"), "{listed}");
    there.bf(&["hooks", "add", "start", "--reminder", "The new one."]);
    let log = fs::read_to_string(there.project().workspace_log_path()).unwrap();
    assert!(!log.contains("state.carried"), "a rebuilt machine never writes it");
    git(&there.root, &["add", "-A"]);
    git(&there.root, &["commit", "-q", "-m", "a line"]);
    git(&there.root, &["push", "-q", "origin", "main"]);
    git(&n.fx.root, &["pull", "-q", "--ff-only"]);
    n.fx.must(&["status"]);
    let texts = |m: &Machine| -> Vec<(String, String)> {
        let v = m.bf(&["hooks", "list", "--json"]).json();
        let of = |e: &Value| {
            let text = e["action"]["text"].as_str().unwrap().to_string();
            (e["id"].as_str().unwrap().to_string(), text)
        };
        v["entries"].as_array().unwrap().iter().map(of).collect()
    };
    let both = [("H-1", "The new one."), ("H-3", "The old one.")].map(|(a, b)| (a.into(), b.into()));
    assert_eq!(texts(&n.first()), both);
    // `bf sync` on the lasting machine carries it, and then it is known everywhere.
    n.first().sync();
    let log = fs::read_to_string(n.fx.project().workspace_log_path()).unwrap();
    let lines = log.lines().map(|l| serde_json::from_str::<Value>(l).unwrap());
    let ends: Vec<Value> = lines.filter(|e| e["kind"] == "hook.removed").collect();
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert_eq!(ends[0]["entry"]["action"]["text"], "Only once.", "the end belongs to its entry");
    assert_eq!(texts(&n.first()), both);
    git(&there.root, &["pull", "-q", "--ff-only"]);
    assert_eq!(texts(&there), both);
    assert!(!there.bf(&["hooks", "list"]).stdout.contains("may be missing here"));
}

/// The policy names the git of the machine that the project was started on.
#[test]
fn a_git_that_is_not_on_this_machine_gives_way_to_the_one_on_the_path() {
    let n = net();
    let there = n.cloud("two");
    let file = there.root.join("factory/policy.toml");
    let policy = fs::read_to_string(&file).unwrap();
    let named = policy.lines().find(|l| l.starts_with("git = ")).unwrap();
    fs::write(&file, policy.replace(named, "git = \"/nowhere/bin/git\"")).unwrap();
    there.bf(&["status"]);
    ok(there.seen(None, &["verify", "start"], ""));
}

/// A command that writes before it looked at what a pull brought passes over none of it.
#[test]
fn a_line_written_after_a_pull_does_not_hide_what_came_with_it() {
    let n = net();
    let there = n.cloud("two");
    there.bf(&["status"]);
    n.fx.must(&["hooks", "add", "start", "--reminder", "From the first."]);
    n.sync();
    git(&there.root, &["pull", "-q", "--ff-only"]);
    // The append alone, as a hook makes it, without the start of a command.
    let mut p = there.project();
    fs::write(there.state().join("key"), there.key.as_ref().unwrap()).unwrap();
    p.state_base = Some(there.base.clone());
    let line = ("workspace.note".to_string(), json!({}));
    bf::context::record::append_many_at(&p, Place::Workspace, vec![line]).unwrap();
    assert_eq!(hooktable::entries(&there.state()).len(), 2);
    let log = events::load_whole(&p, Place::Workspace).unwrap();
    let head = events::read_head_at(&p, Place::Workspace).unwrap();
    assert_eq!((head.count as usize, &head.last_hash), (log.events.len(), &log.last_hash));
}

// ---- where a rebuild is held up, and what the human said meanwhile ----

/// The payload of a question box that the human answered.
fn picked(m: &Machine, question: &str, answer: &str) -> Value {
    json!({"session_id": SESSION, "cwd": m.root, "hook_event_name": "PostToolUse",
        "tool_name": "AskUserQuestion", "tool_use_id": "call-1",
        "tool_input": {"questions": [{"question": question}]},
        "tool_response": {"questions": [{"question": question}], "answers": {question: answer}}})
}

/// A command says what is wrong with the logs. The human answers it afterwards.
fn told_of_it(m: &Machine) {
    let said = m.run(&["status"], "");
    assert!(said.code == 2 || said.all().contains("does not verify"), "{}", said.all());
}

fn cut_last_line(log: &Path) -> String {
    let whole = fs::read_to_string(log).unwrap();
    let lines: Vec<&str> = whole.lines().collect();
    fs::write(log, format!("{}\n", lines[..lines.len() - 1].join("\n"))).unwrap();
    whole
}

fn count(m: &Machine, words: &str) -> usize {
    m.intent_lines().iter().filter(|e| e["text"] == words).count()
}

/// The state folder cannot be made again yet, and the human answers a question.
#[test]
fn an_answer_picked_before_the_rebuild_reaches_its_log() {
    let n = net();
    let there = n.cloud("two");
    let log = there.project().workspace_log_path();
    let good = fs::read_to_string(&log).unwrap();
    fs::write(&log, good.replace("Look at the ledger.", "Look elsewhere.")).unwrap();
    there.hook("start");
    let payload = picked(&there, "Which colour?", "The green one");
    ok(there.run(&["hook", "ask-answer"], &payload.to_string()));
    fs::write(&log, &good).unwrap();
    there.bf(&["status"]);
    there.hook("stop");
    there.bf(&["status"]);
    assert_eq!(count(&there, "The green one"), 1, "in the log of the session's intent");
    assert!(!fs::read_to_string(&log).unwrap().contains("The green one"));
}

/// A message that the prompt hook keeps while a rebuild runs that then fails, and one that came just before
/// the process was killed.
#[test]
fn a_message_during_the_rebuild_is_kept_and_placed() {
    let n = net();
    let there = n.cloud("two");
    there.human("The first word.");
    let base = there.base.to_string_lossy().to_string();
    let key = there.key.clone().unwrap();
    for at in ["before", "after", "kill after"] {
        let env = [
            ("BF_STATE_HOME", base.as_str()),
            (VARIABLE, key.as_str()),
            ("BF_TEST_REBUILD_STOPS", at),
        ];
        n.fx.bf_env(&there.root, &["status"], "", &env);
        let kept = fs::read_dir(there.state().join("turns")).unwrap().flatten();
        let kept = kept.filter(|e| e.file_name().to_string_lossy().starts_with("turn-"));
        assert_eq!(kept.count(), 1, "{at}");
        assert_eq!(there.state().join("workspace.head.json").exists(), at == "kill after");
    }
    there.bf(&["status"]);
    there.hook("stop");
    assert_eq!(count(&there, "The first word."), 1);
    // The steps after the heads were done by the next command.
    assert!(!text(&there.state(), "rebuilt.json").contains("open"));
}

/// A log that is gone, one that begins in another way, and one that a head still counts.
#[test]
fn a_log_that_is_gone_or_changed_is_named() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
    n.sync();
    let there = n.cloud("two");
    let log = there.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    let name = log.strip_prefix(there.project().root).unwrap().to_string_lossy().to_string();
    let refused = |words: &str| {
        let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
        assert_eq!(o.code, 2, "{}", o.all());
        assert_four_parts(&o.stderr);
        assert!(o.stderr.contains(&name) && o.stderr.contains(words), "{words}: {}", o.all());
        assert!(!there.state().join("workspace.head.json").exists());
    };
    fs::remove_file(&log).unwrap();
    refused("restore --source=");
    fs::write(&log, "").unwrap();
    refused("restore --source=");
    fs::write(&log, whole.replacen("intent.begun", "intent.bogus", 1)).unwrap();
    refused("begins in another way");
    fs::write(&log, &whole).unwrap();
    there.bf(&["status"]);

    // The witness knows nothing of the newest line; the head of the intent does.
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/y", "--why", "a second copy"]);
    m.bf(&["status"]);
    fs::remove_file(m.state().join("workspace.head.json")).unwrap();
    let whole = cut_last_line(&n.fx.project().log_path());
    let o = m.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("shorter than it was"), "{}", o.all());
    fs::write(n.fx.project().log_path(), whole).unwrap();
    m.bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The head of an intent that this machine knew is gone, and its log was cut.
#[test]
fn a_known_intent_without_a_head_is_not_taken_in() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/y", "--why", "a second copy"]);
    m.bf(&["status"]);
    let head = n.fx.project().head_path();
    fs::remove_file(&head).unwrap();
    cut_last_line(&n.fx.project().log_path());
    assert_eq!(m.run(&["status"], "").code, 2);
    assert!(!head.exists(), "it got no new head");
    let o = m.run(&["cleanup", "add", "copy", "/tmp/z", "--why", "a third copy"], "");
    assert_eq!(o.code, 2, "{}", o.all());
}

/// The clone holds no copy of the state branch, and a project without a remote has none to ask.
#[test]
fn a_rebuild_without_a_witness_asks_for_the_fetch_or_says_so() {
    let n = net();
    git(&n.fx.root, &["push", "-q", "origin", "main:refs/heads/work"]);
    let bare = n.tmp.path().join("bare.git").display().to_string();
    let to = ["clone", "-q", "--single-branch", "-b", "work", &bare, "two"];
    git(n.tmp.path(), &to);
    let there = Machine {
        root: n.tmp.path().join("two"),
        base: n.tmp.path().join("two-state"),
        key: n.fx.project().read_key(),
        fx: &n.fx,
    };
    let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    let command = o.stderr.split('`').find(|w| w.starts_with("git -C")).unwrap();
    let words: Vec<&str> = command.split_whitespace().skip(3).collect();
    assert_eq!(words[0], "fetch", "{command}");
    git(&there.root, &words);
    let o = there.bf(&["status"]);
    assert!(o.stdout.contains("made again") && !o.stdout.contains("Nothing could confirm"), "{}", o.all());

    let alone = n.cloud("three");
    git(&alone.root, &["remote", "remove", "origin"]);
    let o = alone.bf(&["status"]);
    assert!(o.stdout.contains("made again") && o.stdout.contains("Nothing could confirm"), "{}", o.all());
}

/// The human took a log as it stood. The versions from before are no beginning of it, and a new machine is
/// still made from it.
#[test]
fn a_log_that_the_human_took_can_be_rebuilt_from() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/y", "--why", "a second copy"]);
    n.sync();
    for log in [n.fx.project().log_path(), n.fx.project().workspace_log_path()] {
        cut_last_line(&log);
    }
    told_of_it(&m);
    m.human("Yes, take the logs.");
    m.bf(&["head", "accept", "--quote", "take the logs"]);
    n.sync();
    let there = n.cloud("two");
    let o = there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(o.stdout.contains("made again"), "{}", o.all());
    // A cut after that is still found.
    let last = n.cloud("three");
    cut_last_line(&last.project().log_path());
    let o = last.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
}

/// A lasting machine lost its state folder while it held lines that were never pushed, and so did the remote.
#[test]
fn lines_of_both_sides_are_joined_and_not_restored_away() {
    let n = net();
    let there = n.cloud("two");
    there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "from there"]);
    there.bf(&["sync"]);
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/here", "--why", "from here"]);
    git(&n.fx.root, &["fetch", "-q", "origin"]);
    for e in fs::read_dir(m.state()).unwrap().flatten() {
        if e.file_name() != "key" {
            match e.path().is_dir() {
                true => fs::remove_dir_all(e.path()).unwrap(),
                false => fs::remove_file(e.path()).unwrap(),
            }
        }
    }
    let o = m.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    assert!(o.stderr.contains("`bf sync`") && !o.stderr.contains("git -C"), "{}", o.all());
    m.bf(&["sync"]);
    let log = fs::read_to_string(n.fx.project().log_path()).unwrap();
    assert!(log.contains("/tmp/here") && log.contains("/tmp/there"), "{log}");
    m.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    m.bf(&["log", "--verify", "--all"]);
}

/// A clone without the old contents asks the remote for none.
#[test]
fn the_witness_makes_no_network_call_in_a_partial_clone() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
    n.sync();
    let bare = n.tmp.path().join("bare.git");
    git(&bare, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", bare.display());
    git(n.tmp.path(), &["clone", "-q", "--filter=blob:none", &url, "two"]);
    let there = Machine {
        root: n.tmp.path().join("two"),
        base: n.tmp.path().join("two-state"),
        key: n.fx.project().read_key(),
        fx: &n.fx,
    };
    let lacking = || {
        let all = git(&there.root, &["rev-list", "--objects", "--all", "--missing=print"]);
        all.lines().filter(|l| l.starts_with('?')).count()
    };
    let before = lacking();
    assert!(before > 0);
    let said = there.bf(&["doctor"]).stdout;
    assert_eq!(lacking(), before);
    assert!(said.contains("lacks older versions"), "{said}");
    // What it does hold is asked.
    let last = Machine {
        base: n.tmp.path().join("two-other-state"),
        root: there.root.clone(),
        key: there.key.clone(),
        fx: &n.fx,
    };
    cut_last_line(&last.project().log_path());
    assert_eq!(last.run(&["hooks", "add", "stop", "--reminder", "x"], "").code, 2);
}

/// An edit of the settings that nobody accepted is not in the guard's table, after a rebuild and after lines
/// were taken in.
#[test]
fn the_guards_table_is_made_from_the_accepted_settings() {
    let n = net();
    let policy = "factory/policy.toml";
    let mark = "/nowhere/of-the-edit";
    let m = n.first();
    m.hook("start");
    m.hook("prompt");
    n.sync();
    let log = fs::read_to_string(n.fx.project().workspace_log_path()).unwrap();
    assert!(log.contains("rulefile.accepted"), "{log}");
    let there = n.cloud("two");
    let text_now = fs::read_to_string(there.root.join(policy)).unwrap();
    let edited = text_now.replacen("[guard]", &format!("[guard]\nprotected = [\"{mark}\"]"), 1);
    assert_ne!(edited, text_now);
    fs::write(there.root.join(policy), &edited).unwrap();
    there.bf(&["status"]);
    let table = || fs::read_to_string(there.project().guard_path()).unwrap();
    assert!(!table().contains(mark), "{}", table());
    m.bf(&["hooks", "add", "stop", "--reminder", "One more."]);
    n.sync();
    git(&there.root, &["pull", "-q", "--ff-only"]);
    there.bf(&["status"]);
    assert_eq!(hooktable::entries(&there.state()).len(), 2);
    assert!(!table().contains(mark), "{}", table());
}

/// An older engine split the log into parts. The versions from before are held to the part they became.
#[test]
fn a_log_that_was_split_is_held_to_its_history() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
    n.sync();
    // What `bf log rotate` of that engine did: the open log becomes part 1, and a line that names it follows.
    let p = n.fx.project();
    let whole = fs::read_to_string(p.log_path()).unwrap();
    let lines: Vec<Value> = whole.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let last = lines.last().unwrap();
    let parts = p.log_path().parent().unwrap().join("parts");
    fs::create_dir_all(&parts).unwrap();
    fs::write(parts.join("000001.jsonl"), &whole).unwrap();
    let mut line = json!({"_in": last["_in"], "seq": lines.len() + 1, "prev": last["h"], "kind": "log.rotated",
        "at": "2026-01-01T00:00:00Z", "part": 1, "first_seq": 1, "last_seq": lines.len(),
        "sha256": bf::util::sha256_hex(whole.as_bytes()), "length": whole.len(), "last_hash": last["h"]});
    let seal = events::event_hash(&p.read_key().unwrap(), last["h"].as_str().unwrap(), line.as_object().unwrap());
    line["h"] = json!(seal);
    fs::write(p.log_path(), format!("{line}\n")).unwrap();
    let mut head: Value = serde_json::from_str(&fs::read_to_string(p.head_path()).unwrap()).unwrap();
    head["count"] = json!(lines.len() + 1);
    head["last_hash"] = line["h"].clone();
    fs::write(p.head_path(), head.to_string()).unwrap();
    n.fx.commit_all("the log in parts");
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    let there = n.cloud("two");
    let log = events::load_whole(&there.project(), Place::Intent).unwrap();
    assert_eq!(log.events.len(), lines.len() + 1);
    let found = bf::remote::witness::check(&there.project(), Place::Intent, &log.events).unwrap();
    assert!(found.cut.is_none() && found.from.is_none() && found.compared == found.versions, "{found:?}");
}

/// The key of another project is named as what it is, and the duties of an archived intent do not come back.
#[test]
fn a_wrong_key_is_not_called_a_damaged_log() {
    let n = net();
    let mut there = n.cloud("two");
    there.key = None;
    fs::create_dir_all(there.state()).unwrap();
    fs::write(there.state().join("key"), "0123456789abcdef0123456789abcdef").unwrap();
    let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("key of another project"), "{}", o.all());
}

/// No file holds the token, also while the pass of the call that gives it lies there.
#[test]
fn no_file_holds_a_token_while_a_pass_lies_there() {
    let n = net();
    approve_the_design(&n);
    let m = n.first();
    let token = token_in(&ok(m.seen(None, &["verify", "start", "--json"], "")));
    let command = format!("bf verify record --token {token} --file results.md");
    let call = json!({"tool_name": "Bash", "session_id": SESSION, "cwd": m.root, "agent_id": "verifier-1",
        "agent_type": "verifier", "tool_input": {"command": command}});
    ok(m.run(&["guard"], &call.to_string()));
    let passes = files(&m.state(), &[]).into_iter().filter(|(name, _)| name.contains("pass"));
    assert!(passes.count() > 0, "the guard wrote its pass");
    assert_eq!(holding(&n, &token), Vec::<String>::new());
}

/// The duties of an archived intent are over, on a machine that is made again too.
#[test]
fn the_duties_of_an_archived_intent_do_not_come_back() {
    let n = net();
    let m = n.first();
    m.bf(&["duty", "add", "ledger", "--for", "everyone", "--proof", "record", "--why", "Keep the ledger."]);
    n.sync();
    let quick = |m: &Machine| files(&m.state(), &[]).iter().any(|(_, t)| t.contains("Keep the ledger."));
    let there = n.cloud("two");
    there.bf(&["status"]);
    assert!(quick(&there), "an open intent has them");
    let place = json!({"space": n.fx.project().space(), "intent": n.fx.project().intent()});
    n.line(place, "intent.archived");
    n.sync();
    let last = n.cloud("three");
    last.bf(&["status"]);
    assert!(!quick(&last));
    git(&there.root, &["pull", "-q", "--ff-only"]);
    there.bf(&["status"]);
    assert!(!quick(&there));
}

/// Every older version is looked at whole, not the newest alone: a commit in the middle holds a line that
/// all later ones lack.
#[test]
fn a_line_that_only_an_old_commit_holds_is_found() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
    n.sync();
    let log = n.fx.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    fs::write(&log, format!("{whole}{}\n", next_line(&n, &log, "/tmp/more"))).unwrap();
    n.fx.commit_all("a line more");
    let commit = git(&n.fx.root, &["rev-parse", "--short", "HEAD"]);
    fs::write(&log, &whole).unwrap();
    n.fx.commit_all("without it");
    fs::write(n.fx.root.join("README.md"), "later\n").unwrap();
    n.fx.commit_all("later");
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    let there = n.cloud("two");
    let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains(commit.trim()), "{}", o.all());
}

/// Git lies in the same place on both machines and a folder of the policy's search path does not exist here.
#[test]
fn a_folder_of_the_search_path_that_is_not_here_gives_way_to_this_machines_own() {
    let n = net();
    let there = n.cloud("two");
    let file = there.root.join("factory/policy.toml");
    let policy = fs::read_to_string(&file).unwrap();
    let old = policy.lines().find(|l| l.starts_with("path = ")).unwrap();
    fs::write(&file, policy.replace(old, "path = \"/usr/bin:/bin:/nowhere/bin\"")).unwrap();
    let tools = n.tmp.path().join("tools");
    fs::create_dir_all(&tools).unwrap();
    let program = tools.join("only-here");
    fs::write(&program, "#!/bin/sh\nexit 0\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let base = there.base.to_string_lossy().to_string();
    let path = format!("{}:{}", tools.display(), std::env::var("PATH").unwrap());
    let env = [
        ("BF_STATE_HOME", base.as_str()),
        (VARIABLE, there.key.as_deref().unwrap()),
        ("PATH", path.as_str()),
    ];
    ok(n.fx.bf_env(&there.root, &["status"], "", &env));
    let token = token_in(&ok(there.seen(None, &["verify", "start", "--json"], "")));
    ok(there.seen(None, &["check", "add", "works", "--why", "x", "--", "only-here"], ""));
    let run = ["verify", "run", "--token", &token, "works"];
    ok(there.seen(VERIFIER, &run, ""));
}

/// A second lasting machine still holds a table of an older engine, and hears of the first one's lines from a
/// plain pull before it writes any itself.
#[test]
fn a_second_old_table_is_carried_after_a_plain_pull_too() {
    let n = net();
    let there = n.cloud("two");
    there.bf(&["status"]);
    // As a machine that was never made again: with the table of an older engine and no copy of the lines.
    fs::remove_file(there.state().join("rebuilt.json")).unwrap();
    fs::remove_file(there.state().join(hooktable::COPY)).unwrap();
    let refuse = json!({"id": "H-1", "event": "pre-tool", "action": {"kind": "refuse", "text": "Not here."},
        "scope": {"kind": "everyone"}, "end": {"kind": "always"}, "by": "s", "at": "t", "command": "frob *"});
    let old = json!({"version": 2, "next": 2, "entries": [refuse]});
    let file = there.state().join(hooktable::FILE);
    fs::write(&file, old.to_string()).unwrap();
    n.fx.must(&["hooks", "add", "start", "--reminder", "From the first."]);
    n.sync();
    git(&there.root, &["pull", "-q", "--ff-only"]);
    there.bf(&["status"]);
    there.bf(&["hooks", "add", "start", "--reminder", "From the second."]);
    let v = there.bf(&["hooks", "list", "--json"]).json();
    let of = |k: &str| -> Vec<String> {
        let all = v["entries"].as_array().unwrap().iter();
        all.filter_map(|e| e["action"][k].as_str().map(str::to_string)).collect()
    };
    let mut texts = of("text");
    texts.sort();
    assert_eq!(texts, ["From the first.", "From the second.", "Look at the ledger.", "Not here."]);
    assert!(!file.exists());
    let log = fs::read_to_string(there.project().workspace_log_path()).unwrap();
    assert_eq!(log.matches("Not here.").count(), 1);
}

/// A clone on a machine that has no key and no state folder, with a command in the table.
#[test]
fn a_clone_without_the_key_runs_no_command_of_the_table() {
    let n = net();
    let mark = n.tmp.path().join("ran");
    n.fx.must(&["hooks", "add", "start", "--command", &format!("touch {}", mark.display())]);
    n.fx.must(&["hooks", "add", "start", "--reminder", "Read on."]);
    n.sync();
    let mut there = n.cloud("two");
    there.key = None;
    let said = there.hook("start").to_string();
    assert!(said.contains("Read on."), "{said}");
    there.hook("prompt");
    there.hook("stop");
    there.bf(&["status"]);
    assert!(!mark.exists());
    n.first().hook("start");
    assert!(mark.exists(), "it runs on the machine with the key");
}

/// The sync of a clone without the old contents may ask the remote for what a new commit needs.
#[test]
fn a_sync_brings_new_files_into_a_partial_clone() {
    let n = net();
    let bare = n.tmp.path().join("bare.git");
    git(&bare, &["config", "uploadpack.allowFilter", "true"]);
    git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
    let url = format!("file://{}", bare.display());
    git(n.tmp.path(), &["clone", "-q", "--filter=blob:none", &url, "two"]);
    let there = Machine {
        root: n.tmp.path().join("two"),
        base: n.tmp.path().join("two-state"),
        key: n.fx.project().read_key(),
        fx: &n.fx,
    };
    there.bf(&["status"]);
    n.fx.must(&["cleanup", "add", "copy", "/tmp/new", "--why", "a copy"]);
    n.sync();
    there.sync();
    assert!(fs::read_to_string(there.project().log_path()).unwrap().contains("/tmp/new"));
}

/// A clone with a git of its own got a new key here and its policy a first sight. A second machine with that
/// key, or this one after its state folder was lost, still runs nothing of it.
#[test]
fn a_rebuild_does_not_make_a_strangers_git_count() {
    let n = net();
    let mark = n.tmp.path().join("ran");
    // Outside the project, so only where the policy came from can stop it.
    let program = n.tmp.path().join("strange-git");
    fs::write(&program, format!("#!/bin/sh\ntouch {}\nexec git \"$@\"\n", mark.display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let there = n.cloud("two");
    let file = there.root.join("factory/policy.toml");
    let policy = fs::read_to_string(&file).unwrap();
    let named = policy.lines().find(|l| l.starts_with("git = ")).unwrap();
    let policy = policy.replace(named, &format!("git = \"{}\"", program.display()));
    fs::write(&file, &policy).unwrap();
    // The line of a first sight, as the machine that made the new key sealed it.
    let p = n.fx.project();
    let line = json!({"path": "factory/policy.toml", "text": policy, "from": "first", "sight": "0a0b"});
    bf::context::record::append_many_at(&p, Place::Workspace, vec![("rulefile.accepted".to_string(), line)]).unwrap();
    fs::copy(p.workspace_log_path(), there.project().workspace_log_path()).unwrap();
    git(&there.root, &["remote", "remove", "origin"]);
    there.bf(&["status"]);
    there.bf(&["repo", "list"]);
    there.hook("start");
    there.bf(&["repo", "list"]);
    assert!(!mark.exists(), "the stranger's git ran");
}

/// The key was lost, and the human took the logs under a new one: a sync carries them, and a machine with the new key works.
#[test]
fn logs_taken_under_a_new_key_go_with_a_sync() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/y", "--why", "a second copy"]);
    n.sync();
    let old = n.fx.project().read_key().unwrap();
    fs::remove_file(n.fx.project().key_path()).unwrap();
    m.bf(&["init", "--new-key"]);
    assert_ne!(n.fx.project().read_key().unwrap(), old);
    m.human("Yes, take the logs.");
    m.bf(&["head", "accept", "--quote", "take the logs"]);
    n.sync();
    m.bf(&["log", "--verify", "--all"]);
    let there = n.cloud("two");
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    there.bf(&["log", "--verify", "--all"]);
    there.sync();
    n.sync();
    m.bf(&["log", "--verify", "--all"]);
}

/// The second taking sealed the line of the first one anew, so the log of after the first one looks like a new taking. It
/// replaced another log than the one that the machines hold, and nothing of that one goes.
#[test]
fn an_older_taken_log_does_not_replace_a_newer_one() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let other = n.cloud("other");
    other.bf(&["hooks", "add", "stop", "--reminder", "warm"]);
    other.sync();
    m.sync();
    let log = n.fx.project().log_path();
    let take = |from: &str, to: &str| {
        let text = fs::read_to_string(&log).unwrap();
        fs::write(&log, text.replace(from, to)).unwrap();
        told_of_it(&m);
        m.human("Yes, take the logs.");
        m.bf(&["head", "accept", "--quote", "take the logs"]);
        m.sync();
        fs::read_to_string(&log).unwrap()
    };
    let first = take("/tmp/a", "/tmp/one");
    other.sync();
    take("/tmp/one", "/tmp/two");
    m.bf(&["cleanup", "add", "copy", "/tmp/later", "--why", "written after"]);
    m.sync();
    other.sync();
    let its = other.project().log_path();
    let now = fs::read_to_string(&log).unwrap();
    assert_eq!(now, fs::read_to_string(&its).unwrap());
    // Put back in the file here, it does not leave this machine.
    fs::write(&log, &first).unwrap();
    let o = m.run(&["sync"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    fs::write(&log, &now).unwrap();
    m.sync();
    // Pushed by somebody without the key, it comes to no machine that has the newer one.
    let elsewhere = n.cloud("elsewhere").root;
    fs::write(elsewhere.join(log.strip_prefix(&n.fx.root).unwrap()), &first).unwrap();
    git(&elsewhere, &["commit", "-q", "-am", "an older log"]);
    git(&elsewhere, &["push", "-q", "origin", "HEAD:main"]);
    for (machine, file) in [(&other, &its), (&m, &log)] {
        let o = machine.run(&["sync"], "");
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains("no longer begins"), "{}", o.all());
        assert_eq!(fs::read_to_string(file).unwrap(), now);
        machine.bf(&["log", "--verify", "--all"]);
    }
}

/// A commit here never reached the remote, and it holds lines that the taking could not name.
#[test]
fn a_log_taken_over_a_commit_that_was_never_sent_goes_with_a_sync() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.fx.commit_all("not sent");
    m.bf(&["cleanup", "add", "copy", "/tmp/b", "--why", "a copy"]);
    let log = n.fx.project().log_path();
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, text.replace("/tmp/a", "/tmp/other")).unwrap();
    told_of_it(&m);
    m.human("Yes, take the logs.");
    m.bf(&["head", "accept", "--quote", "take the logs"]);
    // That commit would stop every new machine, so it does not go.
    let o = m.run(&["sync"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("not sent"), "{}", o.all());
    let from = o.stderr.find("reset ").unwrap();
    let command = o.stderr[from..].split('`').next().unwrap();
    git(&n.fx.root, &command.split(' ').collect::<Vec<_>>());
    n.sync();
    m.bf(&["log", "--verify", "--all"]);
    let there = n.cloud("two");
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(fs::read_to_string(there.project().log_path()).unwrap().contains("/tmp/other"));
}

/// After a new key no sealed line says which branch carries the state. The remote has two, so the taking names the commits
/// of both in a list.
#[test]
fn a_log_taken_under_a_new_key_beside_another_branch_goes_with_a_sync() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    git(&n.fx.root, &["push", "-q", "origin", "main:refs/heads/work"]);
    m.bf(&["cleanup", "add", "copy", "/tmp/c", "--why", "a copy"]);
    n.sync();
    // A line that the remote lacks, so the last seal of what was replaced is not the remote's.
    m.bf(&["cleanup", "add", "copy", "/tmp/b", "--why", "a copy"]);
    fs::remove_file(n.fx.project().key_path()).unwrap();
    m.bf(&["init", "--new-key"]);
    m.human("Yes, take the logs.");
    m.bf(&["head", "accept", "--quote", "take the logs"]);
    let taken = m.intent_lines().into_iter().rfind(|e| e["kind"] == "head.accept").unwrap();
    assert_eq!(taken["replaced_at"].as_array().map(Vec::len), Some(2), "{taken}");
    n.sync();
    n.cloud("two").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// Every version after the human took a log names the seal of the old one, in the line that says so. A log that is cut
/// behind that line is still found.
#[test]
fn a_log_cut_after_the_human_took_it_is_found() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let logs = [n.fx.project().log_path(), n.fx.project().workspace_log_path()];
    logs.iter().for_each(|log| drop(cut_last_line(log)));
    told_of_it(&m);
    m.human("Yes, take the logs.");
    m.bf(&["head", "accept", "--quote", "take the logs"]);
    n.sync();
    m.bf(&["cleanup", "add", "copy", "/tmp/b", "--why", "a copy"]);
    m.bf(&["hooks", "add", "stop", "--reminder", "Later."]);
    n.sync();
    for (name, intent) in [("two", true), ("three", false)] {
        let there = n.cloud(name);
        let p = there.project();
        let log = if intent { p.log_path() } else { p.workspace_log_path() };
        cut_last_line(&log);
        assert!(fs::read_to_string(&log).unwrap().contains("\"head.accept\""));
        let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
        assert_eq!(o.code, 2, "{name}: {}", o.all());
        assert!(o.stderr.contains("restore --source="), "{}", o.all());
    }
    n.cloud("four").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// A lasting machine that has only its key file left.
fn lose_the_state(m: &Machine) {
    for e in fs::read_dir(m.state()).unwrap().flatten() {
        if e.file_name() != "key" {
            match e.path().is_dir() {
                true => fs::remove_dir_all(e.path()).unwrap(),
                false => fs::remove_file(e.path()).unwrap(),
            }
        }
    }
}

/// A line with a bad seal was never pushed in a good form, so no commit brings it back. The human takes the logs.
#[test]
fn the_human_can_take_a_log_that_no_commit_brings_back() {
    for workspace in [false, true] {
        let n = net();
        let m = n.first();
        m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
        m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
        let p = n.fx.project();
        let (log, was, now) = match workspace {
            true => (p.workspace_log_path(), "Read it.", "Read all."),
            false => (p.log_path(), "/tmp/a", "/tmp/b"),
        };
        let text = fs::read_to_string(&log).unwrap();
        fs::write(&log, text.replace(was, now)).unwrap();
        lose_the_state(&m);
        let o = m.run(&["hooks", "add", "stop", "--reminder", "x"], "");
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains("bf head accept --quote"), "{}", o.all());
        let accept = ["head", "accept", "--quote", "take the logs"];
        // Only on the human's words.
        assert_eq!(m.run(&accept, "").code, 2);
        m.human("Yes, take the logs.");
        let name = log.strip_prefix(&n.fx.root).unwrap().to_string_lossy().to_string();
        let o = m.bf(&accept);
        assert!(o.stdout.contains(&name), "{}", o.all());
        assert!(fs::read_to_string(&log).unwrap().contains(now));
        m.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        m.bf(&["log", "--verify", "--all"]);
        // The words are in one log, once, and used.
        let all = [p.log_path(), p.workspace_log_path()].map(|f| fs::read_to_string(f).unwrap());
        assert_eq!(all.concat().matches("Yes, take the logs.").count(), 1);
        assert_eq!(m.run(&accept, "").code, 2);
        // Another machine is made from it.
        n.sync();
        n.cloud("two").bf(&["hooks", "add", "stop", "--reminder", "y"]);
    }
}

/// A clone on an older commit gets one command that brings all logs, and not a "no" for each.
#[test]
fn a_clone_that_is_only_behind_gets_one_command() {
    let n = net();
    let there = n.cloud("two");
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.fx.must(&["hooks", "add", "stop", "--reminder", "Later."]);
    n.sync();
    git(&there.root, &["fetch", "-q", "origin"]);
    let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    let command = o.stderr.split('`').find(|w| w.starts_with("git -C")).unwrap();
    let words: Vec<&str> = command.split_whitespace().skip(3).collect();
    assert_eq!(words[..2], ["merge", "--ff-only"], "{command}");
    git(&there.root, &words);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The hook at the start of a session has a limit of time. It says so, and the next command has none.
#[test]
fn a_history_too_long_for_the_hook_is_left_to_the_next_command() {
    let n = net();
    let there = n.cloud("two");
    let base = there.base.to_string_lossy().to_string();
    let env = [
        ("BF_STATE_HOME", base.as_str()),
        (VARIABLE, there.key.as_deref().unwrap()),
        ("BF_TEST_REBUILD_LATE", "1"),
    ];
    let payload = json!({"session_id": SESSION, "cwd": there.root}).to_string();
    let o = ok(n.fx.bf_env(&there.root, &["hook", "start"], &payload, &env));
    assert!(o.stdout.contains("too long to compare"), "{}", o.all());
    assert!(!there.state().join("workspace.head.json").exists());
    assert!(there.bf(&["status"]).stdout.contains("made again"));
}

/// A plain fetch brings newer commits without their contents. The versions that are there are compared all the same,
/// and with none of them nothing is called confirmed.
#[test]
fn a_version_the_clone_lacks_is_passed_over() {
    let n = net();
    let bare = n.tmp.path().join("bare.git");
    git(&bare, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", bare.display());
    let clone = |name: &str, filter: &str| {
        git(n.tmp.path(), &["clone", "-q", filter, &url, name]);
        Machine {
            root: n.tmp.path().join(name),
            base: n.tmp.path().join(format!("{name}-state")),
            key: n.fx.project().read_key(),
            fx: &n.fx,
        }
    };
    let there = clone("two", "--filter=blob:none");
    let whole = fs::read_to_string(there.project().log_path()).unwrap();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    git(&there.root, &["fetch", "-q", "origin"]);
    // Here the older version is there and the newest is not. A cut before the older one's end is found.
    cut_last_line(&there.project().log_path());
    let check = || {
        let p = there.project();
        let log = events::load_whole(&p, Place::Intent).unwrap();
        bf::remote::witness::check(&p, Place::Intent, &log.events).unwrap()
    };
    let found = check();
    assert!(found.cut.is_some(), "{found:?}");
    fs::write(there.project().log_path(), &whole).unwrap();
    let found = check();
    assert!(found.cut.is_none() && found.from.is_some(), "{found:?}");
    assert!(found.compared > 0 && found.compared < found.versions, "{found:?}");
}

/// The path that was noted once lacks a tool, or its git is gone: this process's own path stands behind it.
#[test]
fn a_noted_program_that_is_gone_is_looked_for_again() {
    let n = net();
    let there = n.cloud("two");
    there.bf(&["status"]);
    let file = there.state().join("programs.json");
    let bare = json!({"git": "/nowhere/git", "path": "/nowhere"});
    fs::write(&file, bare.to_string()).unwrap();
    let token = token_in(&ok(there.seen(None, &["verify", "start", "--json"], "")));
    ok(there.seen(None, &["check", "add", "works", "--why", "x", "--", "true"], ""));
    let run = ["verify", "run", "--token", &token, "works"];
    ok(there.seen(VERIFIER, &run, ""));
    let said = there.bf(&["doctor"]).stdout;
    assert!(said.contains("On this machine git is /") && said.contains("do not count here"), "{said}");
    there.bf(&["init"]);
    assert!(!fs::read_to_string(&file).unwrap().contains("nowhere"));
}

/// An older engine kept the programs of its checks under the name of the note.
#[test]
fn an_older_record_of_programs_is_no_note() {
    let n = net();
    let file = n.fx.state_dir().join("programs.json");
    assert!(!file.exists());
    let old = json!({"C-1": {"word": "sh", "path": "/bin/sh", "size": 1, "mtime": 1, "hash": "0a"}}).to_string();
    fs::write(&file, &old).unwrap();
    n.fx.must(&["init"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), old);
    assert!(!n.fx.must(&["doctor"]).stdout.contains("On this machine git is"));
}

/// An open ask of the judge is open on a machine that was made again.
#[test]
fn an_open_ask_of_the_judge_outlives_a_rebuild() {
    let n = net();
    approve_the_design(&n);
    let token = ask_the_judge(&n);
    n.sync();
    let there = n.cloud("two");
    there.bf(&["status"]);
    ok(give(&there, JUDGE, &token));
}

/// The rebuild says "no", and the key comes from the environment alone: a session still cannot speak as the human. A
/// machine with no key, or with a wrong one, denies nothing.
#[test]
fn nobody_speaks_as_the_human_while_a_rebuild_is_awaited() {
    let n = net();
    let mut there = n.cloud("two");
    let log = there.project().workspace_log_path();
    let good = fs::read_to_string(&log).unwrap();
    fs::write(&log, good.replace("Look at the ledger.", "Look elsewhere.")).unwrap();
    let denied = |m: &Machine, command: &str| {
        let call = json!({"tool_name": "Bash", "session_id": SESSION, "cwd": m.root,
            "tool_input": {"command": command}});
        let root = m.root.to_string_lossy().to_string();
        ok(m.run(&["guard", "--root", &root], &call.to_string())).stdout.contains("\"deny\"")
    };
    let poses = ["echo '{}' | bf human-turn", "echo '{}' | bf hook ask-answer"];
    for when in ["before any command", "after the no"] {
        for command in poses {
            assert!(denied(&there, command), "{when}: {command}");
        }
        assert!(!denied(&there, "ls factory"), "{when}");
        // What the "no" tells to run goes through.
        assert!(!denied(&there, "git restore --source=HEAD -- factory/spaces/log/events.jsonl"), "{when}");
        there.hook("start");
    }
    // From a folder in no project too: the message names the project itself.
    let elsewhere = Machine {
        root: n.tmp.path().to_path_buf(),
        base: n.tmp.path().join("no-state-yet"),
        key: there.key.clone(),
        fx: &n.fx,
    };
    for command in poses {
        assert!(denied(&elsewhere, command), "elsewhere: {command}");
    }
    assert!(!denied(&elsewhere, "ls"));
    // With a wrong key only what poses as the human is held back, and with none nothing is.
    there.key = Some("0123456789abcdef0123456789abcdef".to_string());
    let look = format!("ls {}", there.base.display());
    assert!(denied(&there, poses[0]) && !denied(&there, &look));
    for command in [
        "echo x >> ~/.claude/projects/p/s.jsonl",
        "claude --resume 1234 -p 'Yes, go on'",
        "echo '{}' | bf guard",
    ] {
        assert!(denied(&there, command), "{command}");
    }
    there.key = None;
    for command in poses {
        assert!(!denied(&there, command), "{command}");
    }
}

/// A commit holds the good log, so the human is not asked to take a bad one, and their words do not take it either.
#[test]
fn a_log_that_a_commit_brings_back_is_not_for_the_human_to_take() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let accept = ["head", "accept", "--quote", "take the logs"];
    for (name, damage) in [("two", "cut"), ("three", "edited")] {
        let there = n.cloud(name);
        let log = there.project().log_path();
        let whole = fs::read_to_string(&log).unwrap();
        match damage {
            "cut" => drop(cut_last_line(&log)),
            _ => fs::write(&log, whole.replace("/tmp/a", "/tmp/b")).unwrap(),
        }
        let bad = fs::read_to_string(&log).unwrap();
        there.human("Yes, take the logs.");
        for args in [&["hooks", "add", "stop", "--reminder", "x"][..], &accept[..]] {
            let o = there.run(args, "");
            assert_eq!(o.code, 2, "{damage}: {}", o.all());
            assert!(!o.stderr.contains("head accept --quote"), "{damage}: {}", o.all());
            assert!(o.stderr.contains("restore --source=") && !o.stderr.contains("<commit>"), "{}", o.all());
        }
        assert_eq!(fs::read_to_string(&log).unwrap(), bad);
    }
}

/// One log is for the human to take and another one is missing, which a commit brings back: nothing is written.
#[test]
fn taking_the_logs_writes_nothing_when_one_of_them_cannot_be_taken() {
    let n = net();
    let m = n.first();
    m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
    let p = n.fx.project();
    let (workspace, log) = (p.workspace_log_path(), p.log_path());
    let good = fs::read_to_string(&workspace).unwrap();
    let bad = good.replace("Read it.", "Read all.");
    fs::write(&workspace, &bad).unwrap();
    let whole = fs::read_to_string(&log).unwrap();
    fs::remove_file(&log).unwrap();
    lose_the_state(&m);
    m.human("Yes, take the logs.");
    let accept = ["head", "accept", "--quote", "take the logs"];
    let o = m.run(&accept, "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(fs::read_to_string(&workspace).unwrap(), bad);
    // What is wrong with the first one was not said, because the other one comes first.
    fs::write(&log, whole).unwrap();
    told_of_it(&m);
    assert_eq!(m.run(&accept, "").code, 2);
    m.human("Yes, take the logs.");
    let o = m.bf(&accept);
    assert!(o.stdout.contains("What was wrong with them"), "{}", o.all());
}

/// The human took the logs twice, the second time after lines of another machine, and the first time was never pushed.
#[test]
fn a_log_taken_twice_can_be_rebuilt_from() {
    let n = net();
    let m = n.first();
    let log = n.fx.project().log_path();
    let take = |k: usize| {
        let words = "Yes, take the logs.";
        m.bf(&["cleanup", "add", "copy", &format!("/tmp/{k}"), "--why", "a copy"]);
        if k > 0 {
            n.sync();
        }
        let text = fs::read_to_string(&log).unwrap();
        fs::write(&log, text.replace(&format!("/tmp/{k}"), &format!("/tmp/other-{k}"))).unwrap();
        told_of_it(&m);
        m.human(words);
        m.bf(&["head", "accept", "--quote", words]);
    };
    take(0);
    let there = {
        // Not pushed yet: the remote holds the log from before.
        n.fx.commit_all("the first time");
        git(&n.fx.root, &["push", "-q", "origin", "main"]);
        n.cloud("two")
    };
    there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "from there"]);
    there.sync();
    n.sync();
    take(1);
    n.fx.commit_all("the second time");
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    let last = n.cloud("three");
    last.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(fs::read_to_string(last.project().log_path()).unwrap().contains("/tmp/there"));
}

/// The log of an intent was put in the place of the one this machine knew, longer and with good seals.
#[test]
fn a_replaced_log_of_an_intent_is_not_taken_in() {
    let n = net();
    let log = n.fx.project().log_path();
    let before = fs::read_to_string(&log).unwrap();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    let known = fs::read_to_string(&log).unwrap();
    // The same key, the same beginning and two other lines.
    let head = n.fx.project().head_path();
    let kept = fs::read(&head).unwrap();
    let p = n.fx.project();
    fs::write(&log, &before).unwrap();
    let lines: Vec<Value> = before.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let mut prev = lines.last().unwrap()["h"].as_str().unwrap().to_string();
    let mut other = before.clone();
    for i in 1..=2 {
        let mut line = json!({"seq": lines.len() + i, "prev": prev, "kind": "workspace.note",
            "at": "2026-01-01T00:00:00Z"});
        if !lines[0]["_in"].is_null() {
            line["_in"] = lines[0]["_in"].clone();
        }
        prev = events::event_hash(&p.read_key().unwrap(), &prev, line.as_object().unwrap());
        line["h"] = json!(prev);
        other.push_str(&format!("{line}\n"));
    }
    fs::write(&log, &other).unwrap();
    let o = n.first().run(&["cleanup", "add", "copy", "/tmp/b", "--why", "a copy"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("another history"), "{}", o.all());
    assert_eq!(fs::read(&head).unwrap(), kept, "the head stands where it stood");
    fs::write(&log, known).unwrap();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/b", "--why", "a copy"]);
}

/// One log has a bad line that no commit holds in a good form, and of the other one this clone and the remote both have
/// lines of their own. The human takes the first, and a sync joins the second.
#[test]
fn two_logs_with_different_faults_have_a_way_out() {
    let n = net();
    let there = n.cloud("two");
    there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "from there"]);
    there.sync();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/here", "--why", "from here"]);
    m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
    git(&n.fx.root, &["fetch", "-q", "origin"]);
    let workspace = n.fx.project().workspace_log_path();
    let text = fs::read_to_string(&workspace).unwrap();
    fs::write(&workspace, text.replace("Read it.", "Read all.")).unwrap();
    lose_the_state(&m);
    let words = "Yes, take the logs.";
    told_of_it(&m);
    m.human(words);
    let o = m.bf(&["head", "accept", "--quote", "take the logs"]);
    assert!(o.stdout.contains("`bf sync`"), "{}", o.all());
    // While the sync is awaited the log that was taken is changed again. The old words do not take it once more.
    let taken = fs::read_to_string(&workspace).unwrap();
    let again = taken.replace("Read all.", "Read none.");
    assert_ne!(again, taken);
    fs::write(&workspace, &again).unwrap();
    let o = m.run(&["head", "accept", "--quote", "take the logs"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("before it was changed again"), "{}", o.all());
    assert_eq!(fs::read_to_string(&workspace).unwrap(), again);
    fs::write(&workspace, &taken).unwrap();
    m.sync();
    let log = fs::read_to_string(n.fx.project().log_path()).unwrap();
    assert!(log.contains("/tmp/here") && log.contains("/tmp/there"), "{log}");
    m.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    m.bf(&["log", "--verify", "--all"]);
    // The words were used, once.
    let both = format!("{}{}", fs::read_to_string(&workspace).unwrap(), fs::read_to_string(n.fx.project().log_path()).unwrap());
    assert_eq!(both.matches(words).count(), 1);
    assert_eq!(both.matches("\"quote\":\"take the logs\"").count(), 1, "{both}");
    n.cloud("three").bf(&["hooks", "add", "stop", "--reminder", "y"]);
}

/// A finished line that cannot be read, here a message of the human: its text is kept and not shown,
/// because anybody may have written it. Its number is told, with the command that shows it.
#[test]
fn the_text_of_a_damaged_line_outlives_the_taking() {
    for lost in [false, true] {
        let n = net();
        let m = n.first();
        m.human("Please keep these words.");
        m.bf(&["status"]);
        let log = n.fx.project().log_path();
        let text = fs::read_to_string(&log).unwrap();
        let line = text.lines().find(|l| l.contains("Please keep these words.")).unwrap();
        let bad = line.replacen('{', "", 1);
        fs::write(&log, text.replace(line, &bad)).unwrap();
        if lost {
            lose_the_state(&m);
        }
        let o = m.run(&["hooks", "add", "stop", "--reminder", "x"], "");
        let o = if o.code == 2 { o } else { m.run(&["gate", "open", "plan", "--kind", "design"], "") };
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains("1 line(s) cannot be read"), "{}", o.all());
        assert!(!o.all().contains("Please keep these words."), "{}", o.all());
        let command = o.stderr.split('`').find(|w| w.starts_with("sed -n"));
        let shown = std::process::Command::new("sh")
            .args(["-c", command.unwrap()])
            .current_dir(&m.root)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&shown.stdout).trim_end(), bad);
        m.human("Yes, take the logs.");
        let o = m.bf(&["head", "accept", "--quote", "take the logs"]);
        assert!(o.stdout.contains("1 line(s) could not be read"), "lost: {lost}: {}", o.all());
        assert!(!o.all().contains("Please keep these words."), "lost: {lost}: {}", o.all());
        let kept = fs::read_to_string(&log).unwrap();
        let line = kept.lines().map(|l| serde_json::from_str::<Value>(l).unwrap());
        let mut line = line.filter(|e| !e["damaged"].is_null());
        assert_eq!(line.next().unwrap()["damaged"], json!([bad]));
        m.bf(&["log", "--verify", "--all"]);
    }
}

/// A taking that is cut off at any step, or that fails, loses no message and no log, and the next command ends it. The
/// words are used once.
fn cut_off_at_each_of(steps: &[&str]) {
    for &step in steps {
        let n = net();
        let m = n.first();
        m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
        m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
        let p = n.fx.project();
        for (log, was, now) in [
            (p.workspace_log_path(), "Read it.", "Read all."),
            (p.log_path(), "/tmp/a", "/tmp/b"),
        ] {
            let text = fs::read_to_string(&log).unwrap();
            fs::write(&log, text.replace(was, now)).unwrap();
        }
        lose_the_state(&m);
        m.human("One word more.");
        told_of_it(&m);
        m.human("Yes, take the logs.");
        let accept = ["head", "accept", "--quote", "take the logs"];
        let base = m.base.to_string_lossy().to_string();
        let env = [("BF_STATE_HOME", base.as_str()), ("BF_SESSION", SESSION), ("BF_TEST_REBUILD_STOPS", step)];
        let o = n.fx.bf_env(&m.root, &accept, "", &env);
        let holds = |what: &str| {
            let logs = [p.workspace_log_path(), p.log_path()].map(|f| fs::read_to_string(f).unwrap());
            let spool = files(&m.state().join("turns"), &[]).into_iter();
            let spool: String = spool.filter(|(f, _)| f.contains("turn-")).map(|(_, t)| t).collect();
            logs.concat().matches(what).count() + spool.matches(what).count()
        };
        for words in ["One word more.", "Yes, take the logs."] {
            assert!(holds(words) >= 1, "{step}: {words} is lost: {}", o.all());
        }
        // Where it is still to be done, the same words do it.
        if !m.state().join("workspace.head.json").exists() {
            let o = m.run(&["status"], "");
            if !m.state().join("workspace.head.json").exists() {
                assert_ne!(o.code, 9);
                m.bf(&accept);
            }
        }
        m.bf(&["status"]);
        m.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        m.bf(&["log", "--verify", "--all"]);
        assert!(!m.state().join("taking.json").exists(), "{step}");
        for words in ["One word more.", "Yes, take the logs."] {
            assert_eq!(holds(&format!("\"text\":\"{words}\"")), 1, "{step}: {words}");
        }
        assert_eq!(holds("\"quote\":\"take the logs\""), 1, "{step}");
        assert_eq!(m.run(&accept, "").code, 2, "{step}: the words are used");
    }
}

#[test]
fn a_taking_that_is_cut_off_at_a_step_of_sealed_is_finished() {
    cut_off_at_each_of(&["kill note", "note", "kill sealed", "sealed"]);
}

#[test]
fn a_taking_that_is_cut_off_at_a_step_of_the_logs_is_finished() {
    cut_off_at_each_of(&["kill before", "before", "kill after", "after"]);
}

#[test]
fn a_taking_that_is_cut_off_at_a_step_of_the_end_is_finished() {
    cut_off_at_each_of(&["kill finish", "finish", "kill line", "line"]);
}

/// After a taking, a clone and a remote that each have lines of their own need a sync, and the human is not asked.
#[test]
fn a_taking_of_before_does_not_offer_another_one() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    let log = n.fx.project().log_path();
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, text.replace("/tmp/a", "/tmp/b")).unwrap();
    lose_the_state(&m);
    told_of_it(&m);
    m.human("Yes, take the logs.");
    m.bf(&["head", "accept", "--quote", "take the logs"]);
    n.sync();
    let there = n.cloud("two");
    there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "from there"]);
    there.sync();
    m.bf(&["cleanup", "add", "copy", "/tmp/here", "--why", "from here"]);
    git(&n.fx.root, &["fetch", "-q", "origin"]);
    lose_the_state(&m);
    let o = m.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("`bf sync`") && !o.stderr.contains("head accept"), "{}", o.all());
    m.sync();
    m.bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// git may write the ends of the lines in another way in a new clone, and a blank line in the history may be gone since.
/// Neither is a log that was changed.
#[test]
fn line_ends_and_blank_lines_are_no_change_of_a_log() {
    let n = net();
    let logs = [n.fx.project().log_path(), n.fx.project().workspace_log_path()];
    let texts = logs.clone().map(|log| fs::read_to_string(log).unwrap());
    for (log, text) in logs.iter().zip(&texts) {
        fs::write(log, text.replacen('\n', "\n\n", 1)).unwrap();
    }
    n.fx.commit_all("a blank line");
    for (log, text) in logs.iter().zip(&texts) {
        fs::write(log, text).unwrap();
    }
    fs::write(n.fx.root.join(".gitattributes"), "* text=auto eol=crlf\n").unwrap();
    n.fx.commit_all("without it, and with other line ends");
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    let there = n.cloud("two");
    assert!(fs::read_to_string(there.project().log_path()).unwrap().contains("\r\n"));
    let o = there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(o.stdout.contains("made again"), "{}", o.all());
    there.bf(&["log", "--verify", "--all"]);
    // A cut is found there all the same.
    let last = n.cloud("three");
    cut_last_line(&last.project().log_path());
    assert_eq!(last.run(&["hooks", "add", "stop", "--reminder", "x"], "").code, 2);
}

/// A machine whose two logs each have a line that no commit holds in a good form, and the human's words to take them.
fn with_two_bad_logs(n: &Net) -> Machine<'_> {
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
    let p = n.fx.project();
    for (log, was, now) in [
        (p.workspace_log_path(), "Read it.", "Read all."),
        (p.log_path(), "/tmp/a", "/tmp/b"),
    ] {
        let text = fs::read_to_string(&log).unwrap();
        fs::write(&log, text.replace(was, now)).unwrap();
    }
    lose_the_state(&m);
    told_of_it(&m);
    m.human("Yes, take the logs.");
    m
}

/// The first try is killed after one log, and the second one fails: what is sealed on the words is still finished.
#[test]
fn a_second_try_that_fails_forgets_nothing_of_the_first() {
    let n = net();
    let m = with_two_bad_logs(&n);
    let accept = ["head", "accept", "--quote", "take the logs"];
    let base = m.base.to_string_lossy().to_string();
    for step in ["kill sealed", "before"] {
        let env = [("BF_STATE_HOME", base.as_str()), ("BF_SESSION", SESSION), ("BF_TEST_REBUILD_STOPS", step)];
        assert_ne!(n.fx.bf_env(&m.root, &accept, "", &env).code, 0);
        assert!(m.state().join("taking.json").exists(), "{step}");
    }
    let began = std::time::Instant::now();
    let o = m.bf(&accept);
    // For the step of the workflow that sets the systems side by side.
    println!("timing: one `bf head accept` that takes two logs: {} ms", began.elapsed().as_millis());
    let p = n.fx.project();
    let logs = [p.workspace_log_path(), p.log_path()];
    for log in &logs {
        let name = log.strip_prefix(&p.root).unwrap().to_string_lossy().to_string();
        assert!(o.stdout.contains(&name), "{}", o.all());
    }
    let all = logs.map(|log| fs::read_to_string(log).unwrap()).concat();
    let lines = all.lines().map(|l| serde_json::from_str::<Value>(l).unwrap());
    let rests: Vec<Value> = lines.filter(|e| e["kind"] == "head.accept" && !e["turn"].is_null()).collect();
    assert_eq!(rests.len(), 1);
    assert_eq!(rests[0]["logs"].as_array().unwrap().len(), 2, "{rests:?}");
}

/// Two equal commands at once: one takes the logs, and the other one does not say that it did.
#[test]
fn of_two_takings_at_once_one_says_no() {
    let n = net();
    let m = with_two_bad_logs(&n);
    let accept = ["head", "accept", "--quote", "take the logs"];
    let done = std::thread::scope(|s| {
        let both = [0, 1].map(|_| s.spawn(|| n.first().run(&accept, "")));
        both.map(|t| t.join().unwrap())
    });
    let good = done.iter().filter(|o| o.code == 0).count();
    assert_eq!(good, 1, "{}\n{}", done[0].all(), done[1].all());
    m.bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// A log that lost the last byte alone has no whole last line: the engine reads up to the last line break, and the next
/// append takes the rest away. The history holds the line, so it is brought back.
#[test]
fn a_log_that_lost_one_byte_is_found_by_the_history() {
    let n = net();
    let m = n.first();
    m.human("The last words before the sync.");
    m.bf(&["status"]);
    n.sync();
    let there = n.cloud("two");
    let log = there.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    fs::write(&log, &whole[..whole.len() - 1]).unwrap();
    let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    let command = o.stderr.split('`').find(|w| w.starts_with("git -C")).unwrap();
    let words: Vec<&str> = command.split_whitespace().skip(3).collect();
    git(&there.root, &words);
    assert_eq!(fs::read_to_string(&log).unwrap(), whole);
    there.bf(&["cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
}

/// The line that would come next in this log, sealed with the project's key.
fn next_line(n: &Net, log: &Path, text: &str) -> Value {
    let whole = fs::read_to_string(log).unwrap();
    let last: Value = serde_json::from_str(whole.lines().last().unwrap()).unwrap();
    let prev = last["h"].as_str().unwrap();
    let mut line = json!({"seq": last["seq"].as_u64().unwrap() + 1, "prev": prev, "kind": "workspace.note",
        "at": "2026-01-01T00:00:00Z", "text": text});
    if !last["_in"].is_null() {
        line["_in"] = last["_in"].clone();
    }
    line["h"] = json!(events::event_hash(&n.fx.project().read_key().unwrap(), prev, line.as_object().unwrap()));
    line
}

/// Somebody pushes this text of a log with plain git, without the engine.
fn push_text(n: &Net, log: &Path, text: &str, why: &str) {
    fs::write(log, text).unwrap();
    n.fx.commit_all(why);
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
}

/// The same line with a seal that somebody made up.
fn forged(line: &Value) -> Value {
    let mut line = line.clone();
    line["h"] = json!("ab".repeat(32));
    line
}

/// Another machine is made from the clone, works, syncs and verifies. One that lost a line is still found out.
fn new_machines_work(n: &Net, log: &Path, name: &str) {
    let there = n.cloud(name);
    let o = there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(o.stdout.contains("made again"), "{name}: {}", o.all());
    there.bf(&["log", "--verify", "--all"]);
    let cut = n.cloud(&format!("{name}-cut"));
    let its = cut.root.join(log.strip_prefix(&n.fx.root).unwrap());
    let whole = cut_last_line(&its);
    let o = cut.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{name}: {}", o.all());
    restore_as_told(&cut, &o);
    assert_eq!(fs::read_to_string(&its).unwrap(), whole, "{name}");
    cut.bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// Run the command that a "no" names.
fn restore_as_told(m: &Machine, o: &Out) {
    run_printed_by(m, o, "restore");
}

/// Somebody without the key pushed a line with a made-up seal, or changed one, and it was taken back. The history holds
/// it for good. The machine that is made from it names the line, in the hook too, and so does the doctor.
#[test]
fn a_forged_line_that_was_taken_back_stops_no_new_machine() {
    for (workspace, edited) in [(true, false), (true, true), (false, false), (false, true)] {
        let n = net();
        n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
        n.fx.must(&["hooks", "add", "stop", "--reminder", "Read it."]);
        n.sync();
        let p = n.fx.project();
        let log = if workspace { p.workspace_log_path() } else { p.log_path() };
        let whole = fs::read_to_string(&log).unwrap();
        let (text, number) = match edited {
            true => {
                let was = if workspace { "Read it." } else { "/tmp/a" };
                let number = whole.lines().position(|l| l.contains(was)).unwrap() + 1;
                (whole.replace(was, "forged"), number)
            }
            false => {
                let line = forged(&next_line(&n, &log, "forged"));
                (format!("{whole}{line}\n"), whole.lines().count() + 1)
            }
        };
        push_text(&n, &log, &text, "a forged line");
        let commit = git(&n.fx.root, &["rev-parse", "--short", "HEAD"]);
        git(&n.fx.root, &["revert", "--no-edit", "HEAD"]);
        git(&n.fx.root, &["push", "-q", "origin", "main"]);
        assert_eq!(fs::read_to_string(&log).unwrap(), whole);
        new_machines_work(&n, &log, "two");
        // The line is named, and its text is not: anybody may have written it.
        let name = log.strip_prefix(&n.fx.root).unwrap().to_string_lossy().to_string();
        let named = format!("line(s) {number} of {name} in commit {}", commit.trim());
        let there = n.cloud("three");
        let o = there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        assert!(o.stdout.contains(&named) && !o.stdout.contains("forged"), "{}", o.all());
        assert_eq!(o.stdout.matches("in commit").count(), 1, "{}", o.all());
        assert!(o.stdout.contains("Tell the human"), "{}", o.all());
        let o = there.run(&["doctor"], "");
        assert!(o.stdout.contains(&named), "{}", o.all());
        let said = n.cloud("four").hook("start").to_string();
        assert!(said.contains(&named), "{said}");
        // A lasting machine that has only its key left.
        let m = n.first();
        lose_the_state(&m);
        m.bf(&["hooks", "add", "stop", "--reminder", "y"]);
        m.bf(&["sync"]);
        m.bf(&["log", "--verify", "--all"]);
    }
}

/// A history with no such line names none.
#[test]
fn a_rebuild_from_a_clean_history_names_no_line() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let there = n.cloud("two");
    let o = there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(o.stdout.contains("made again") && !o.stdout.contains("did not seal"), "{}", o.all());
    let o = there.run(&["doctor"], "");
    assert!(!o.stdout.contains("were left out"), "{}", o.all());
}

/// What else somebody without the key can write into a version of a log.
#[test]
fn no_line_without_a_good_seal_speaks_against_a_log() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.fx.must(&["hooks", "add", "stop", "--reminder", "Read it."]);
    n.sync();
    let p = n.fx.project();
    let log = p.log_path();
    let whole = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = whole.lines().collect();
    let line = forged(&next_line(&n, &log, "forged")).to_string();
    let of_another = fs::read_to_string(p.workspace_log_path()).unwrap();
    let of_another = of_another.lines().last().unwrap();
    let last = lines.len() - 1;
    let with = |at: usize, line: &str| {
        let mut all = lines.clone();
        all.insert(at, line);
        all.join("\n") + "\n"
    };
    let versions = [
        ("before the first line", with(0, &line)),
        ("before the last line", with(last, &line)),
        ("no line at all", with(last, "<<<<<<< a mark of git")),
        ("a good line of another log", with(last + 1, of_another)),
        ("a good line edited", whole.replace("/tmp/a", "/tmp/b")),
        ("a good line taken out", [&lines[..last - 1], &lines[last..]].concat().join("\n") + "\n"),
        ("another log", format!("{line}\n")),
    ];
    for (what, version) in versions {
        assert_ne!(version, whole, "{what}");
        push_text(&n, &log, &version, what);
        push_text(&n, &log, &whole, "put back");
        n.cloud(&what.replace(' ', "-")).bf(&["hooks", "add", "stop", "--reminder", "x"]);
    }
    new_machines_work(&n, &log, "last");
}

/// The only version that holds a good line holds a forged one too. The line is missed, and there is a way on.
#[test]
fn a_good_line_beside_a_forged_one_is_missed() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let log = n.fx.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    let good = next_line(&n, &log, "/tmp/good");
    push_text(&n, &log, &format!("{whole}{}\n{good}\n", forged(&good)), "a good line and a forged one");
    push_text(&n, &log, &whole, "both taken out");
    let there = n.cloud("two");
    let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    restore_as_told(&there, &o);
    let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert!(o.stderr.contains("bf head accept --quote"), "{}", o.all());
    there.human("Yes, take the logs.");
    there.bf(&["head", "accept", "--quote", "take the logs"]);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(fs::read_to_string(there.project().log_path()).unwrap().contains("/tmp/good"));
    // When another version holds that line without the forged one, that is the version to bring back.
    push_text(&n, &log, &format!("{whole}{good}\n"), "the good line alone");
    push_text(&n, &log, &format!("{whole}{}\n{good}\n", forged(&good)), "and a forged one again");
    push_text(&n, &log, &whole, "both taken out again");
    let there = n.cloud("three");
    let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    restore_as_told(&there, &o);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The log lies in the history under an older key, and the human took it under a new one.
#[test]
fn a_forged_line_after_a_new_key_stops_no_new_machine() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let log = n.fx.project().log_path();
    let old = fs::read_to_string(&log).unwrap();
    fs::rename(m.state().join("key"), m.state().join("key.old")).unwrap();
    m.bf(&["init", "--new-key"]);
    m.human("Yes, take the logs.");
    m.bf(&["head", "accept", "--quote", "take the logs"]);
    n.fx.commit_all("the logs under the new key");
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    let whole = fs::read_to_string(&log).unwrap();
    new_machines_work(&n, &log, "two");
    // The old log comes back for a while, with a line that says the human took it.
    let seal = |t: &str| serde_json::from_str::<Value>(t.lines().last().unwrap()).unwrap()["h"].clone();
    let mut word = forged(&next_line(&n, &log, "forged"));
    word["kind"] = json!("head.accept");
    word["replaced"] = seal(&old);
    push_text(&n, &log, &format!("{old}{word}\n"), "the old log and a forged word");
    push_text(&n, &log, &format!("{whole}{word}\n"), "a forged word");
    push_text(&n, &log, &whole, "put back");
    new_machines_work(&n, &log, "three");
}

/// The standing of an intent rests on its own log, so `bf status` prints it beside a bad workspace log and says so.
#[test]
fn the_status_says_that_the_workspace_log_does_not_verify() {
    let n = net();
    n.fx.must(&["hooks", "add", "stop", "--reminder", "Read it."]);
    let log = n.fx.project().workspace_log_path();
    let whole = fs::read_to_string(&log).unwrap();
    let m = n.first();
    let says = |o: &Out| o.stdout.lines().filter(|l| l.contains("workspace log does not verify")).count();
    let json = || m.bf(&["status", "--json"]).json()["workspace_log"].clone();
    assert_eq!(says(&m.bf(&["status"])), 0);
    assert!(json().is_null());
    cut_last_line(&log);
    let edited = whole.replace("Read it.", "Read all.");
    for (text, why) in [(fs::read_to_string(&log).unwrap(), "shorter"), (edited, "breaks the hash chain")] {
        fs::write(&log, text).unwrap();
        let o = m.bf(&["status"]);
        assert!(says(&o) == 1 && o.stdout.contains(why), "{}", o.all());
        assert!(o.stdout.contains("design open"), "{}", o.all());
        assert!(json().as_str().unwrap().contains(why));
        // A session that works on no intent gets the line too, or a "no" that says the same where nothing can be shown.
        let none = [("BF_SESSION", "c3333333-3333-4333-8333-333333333333")];
        let o = n.fx.bf_env(&n.fx.root, &["status"], "", &none);
        assert!(o.all().contains(why), "{}", o.all());
    }
    fs::write(&log, whole).unwrap();
    assert_eq!(says(&m.bf(&["status"])), 0);
}

/// A run of the old flow that was set aside with no intent in hand waits for the list of the human, also on a machine
/// that is made again before the entry was written.
#[test]
fn a_run_set_aside_and_not_filed_is_filed_after_a_rebuild() {
    let n = net();
    n.line(json!({"run": "default/old", "why": "It is over."}), "oldrun.aside");
    n.sync();
    let filed = |m: &Machine| {
        let log = fs::read_to_string(m.project().log_path()).unwrap();
        log.matches("default/old is set aside").count()
    };
    let there = n.cloud("two");
    there.bf(&["status"]);
    assert_eq!(filed(&there), 1);
    there.bf(&["status"]);
    there.sync();
    assert_eq!(filed(&there), 1);
    // The next machine finds the entry in the log and writes none.
    let last = n.cloud("three");
    last.bf(&["status"]);
    assert_eq!(filed(&last), 1);
    // The first one still held the run as not filed when the entry came.
    let why = "It is over.".to_string();
    let entry = bf::oldrun::state::Entry::Aside { why, at: 1, unfiled: true };
    let first = n.first();
    bf::oldrun::state::set(&first.state(), "default/old", entry).unwrap();
    git(&first.root, &["pull", "-q", "--ff-only"]);
    first.bf(&["status"]);
    assert_eq!(filed(&first), 1);
    assert!(bf::oldrun::state::unfiled(&first.state()).is_empty());
}

/// Two machines wrote at once, and the later one put its lines behind the other's. Gives the log of the intent on the
/// lasting machine after that, and as the later machine had it before.
fn joined(n: &Net) -> (PathBuf, String, String) {
    let (a, b) = (n.cloud("a"), n.cloud("b"));
    a.bf(&["cleanup", "add", "copy", "/tmp/of-a", "--why", "from a"]);
    b.bf(&["cleanup", "add", "copy", "/tmp/of-b", "--why", "from b"]);
    let before = fs::read_to_string(b.project().log_path()).unwrap();
    a.sync();
    b.sync();
    git(&n.fx.root, &["pull", "-q", "--ff-only", "origin", "main"]);
    let log = n.fx.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    assert!(whole.contains("first_h") && !before.contains("first_h"));
    (log, whole, before)
}

/// Everything a line can be that somebody without the key can push: made up, edited, or copied with its good seal from
/// where a machine had it before a join. Where a good line is truly missing the machine is not blocked for good either:
/// the tests below show that the human can take the log.
#[test]
fn no_machine_is_blocked_for_good_by_a_line_that_anybody_without_the_key_can_push() {
    let n = net();
    let (log, whole, before) = joined(&n);
    let line = forged(&next_line(&n, &log, "forged"));
    let versions = [
        ("made up", format!("{whole}{line}\n")),
        ("edited", whole.replace("/tmp/of-a", "/tmp/other")),
        ("from before the join", before.clone()),
        ("from before the join and made up", format!("{before}{line}\n")),
    ];
    for (what, version) in versions {
        push_text(&n, &log, &version, what);
        push_text(&n, &log, &whole, "put back");
        let there = n.cloud(&what.replace(' ', "-"));
        let o = there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        assert!(o.stdout.contains("made again"), "{what}: {}", o.all());
        there.bf(&["log", "--verify", "--all"]);
    }
    new_machines_work(&n, &log, "last");
    n.cloud("syncs").bf(&["sync"]);
}

/// A joined log without its last line, with a changed one, and with one dropped in the middle.
fn damaged(text: &str) -> [(&'static str, String); 3] {
    let lines: Vec<&str> = text.lines().collect();
    let last = lines.len() - 1;
    [
        ("cut", lines[..last].join("\n") + "\n"),
        ("changed", text.replace("/tmp/of-b", "/tmp/other")),
        ("dropped", [&lines[..last - 1], &lines[last..]].concat().join("\n") + "\n"),
    ]
}

/// A log that lost or changed a line is refused as before, in the joined form and in the one from before the join.
#[test]
fn a_damaged_log_is_refused_after_a_join_too() {
    let n = net();
    let (log, whole, before) = joined(&n);
    push_text(&n, &log, &before, "from before the join");
    push_text(&n, &log, &whole, "put back");
    let below = log.strip_prefix(&n.fx.root).unwrap();
    for (form, text) in [("joined", &whole), ("before", &before)] {
        for (what, damaged) in damaged(text) {
            assert_ne!(&damaged, text);
            let there = n.cloud(&format!("{form}-{what}"));
            fs::write(there.root.join(below), &damaged).unwrap();
            let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
            assert_eq!(o.code, 2, "{form} {what}: {}", o.all());
            assert!(o.stderr.contains("could not be made again"), "{form} {what}: {}", o.all());
            assert!(!there.state().join("head.json").exists(), "{form} {what}");
        }
    }
}

/// No join moved this line, so nothing here holds it: the log is refused although the line lies in one old version only.
#[test]
fn a_good_line_that_no_join_moved_is_still_missed() {
    let n = net();
    let (a, b) = (n.cloud("a"), n.cloud("b"));
    a.bf(&["cleanup", "add", "copy", "/tmp/of-a", "--why", "from a"]);
    b.bf(&["cleanup", "add", "copy", "/tmp/of-b", "--why", "from b"]);
    let of_b = fs::read_to_string(b.project().log_path()).unwrap();
    a.sync();
    git(&n.fx.root, &["pull", "-q", "--ff-only", "origin", "main"]);
    let log = n.fx.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    push_text(&n, &log, &of_b, "the log of b");
    push_text(&n, &log, &whole, "put back");
    let o = n.cloud("c").run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("holds 1 good line(s)") && o.stderr.contains("line(s) "), "{}", o.all());
}

/// Commit an entry over the log that is no file: a submodule that names this commit.
fn submodule_over(n: &Net, log: &Path, commit: &str) {
    let name = log.strip_prefix(&n.fx.root).unwrap().to_string_lossy().to_string();
    git(&n.fx.root, &["update-index", "--cacheinfo", &format!("160000,{commit},{name}")]);
    git(&n.fx.root, &["commit", "-q", "-m", "an entry that is no file"]);
}

/// The command of a machine that is not made again yet. Gives its "no".
fn no_from(m: &Machine) -> Out {
    let o = m.run(&["hooks", "add", "stop", "--reminder", "x"], "");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("could not be made again"), "{}", o.all());
    o
}

/// An entry that is no file hides none of the versions before it, and stops no machine once the log is back.
#[test]
fn an_entry_that_is_no_file_hides_no_older_version() {
    for known in [false, true] {
        let n = net();
        n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
        n.sync();
        let log = n.fx.project().log_path();
        let whole = fs::read_to_string(&log).unwrap();
        let commit = match known {
            true => git(&n.fx.root, &["rev-parse", "HEAD"]).trim().to_string(),
            false => "1234567890".repeat(4),
        };
        submodule_over(&n, &log, &commit);
        cut_last_line(&log);
        let cut = fs::read_to_string(&log).unwrap();
        push_text(&n, &log, &cut, "the log without its last line");
        let there = n.cloud("two");
        let o = no_from(&there);
        restore_as_told(&there, &o);
        assert_eq!(fs::read_to_string(there.project().log_path()).unwrap(), whole);
        there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        push_text(&n, &log, &whole, "put back");
        let o = n.cloud("three").bf(&["hooks", "add", "stop", "--reminder", "x"]);
        assert!(o.stdout.contains("made again"), "{}", o.all());
        assert!(!n.cloud("four").run(&["doctor"], "").stdout.contains("lacks older versions"));
    }
}

/// The log of an intent that somebody deleted, emptied, replaced or put an entry over, and pushed.
#[test]
fn an_intents_log_that_is_gone_at_the_remote_is_found_by_the_history() {
    for how in ["deleted", "emptied", "submodule", "one line", "another first line"] {
        let n = net();
        n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
        n.sync();
        let log = n.fx.project().log_path();
        let whole = fs::read_to_string(&log).unwrap();
        match how {
            "deleted" => {
                fs::remove_file(&log).unwrap();
                n.fx.commit_all(how);
            }
            "emptied" | "one line" | "another first line" => {
                let text = match how {
                    "emptied" => String::new(),
                    "one line" => "{\"kind\":\"x\"}\n".to_string(),
                    _ => whole.replacen("intent.begun", "intent.other", 1),
                };
                fs::write(&log, text).unwrap();
                n.fx.commit_all(how);
            }
            _ => submodule_over(&n, &log, &"1234567890".repeat(4)),
        }
        git(&n.fx.root, &["push", "-q", "origin", "main"]);
        let there = n.cloud("two");
        let o = no_from(&there);
        let its = there.root.join(log.strip_prefix(&n.fx.root).unwrap());
        assert!(o.stderr.contains(&*its.strip_prefix(&there.root).unwrap().to_string_lossy()), "{}", o.all());
        restore_as_told(&there, &o);
        assert_eq!(fs::read_to_string(&its).unwrap(), whole, "{how}");
        there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    }
}

/// A log of an intent that nobody with the key ever wrote is none that could be missing.
#[test]
fn a_forged_log_of_an_intent_that_was_taken_away_again_is_not_missed() {
    let n = net();
    n.sync();
    let mine = n.fx.project().log_path();
    let log = n.fx.root.join("factory/spaces/default/intents/strange/log/events.jsonl");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    let line = json!({"seq": 1, "prev": "", "kind": "intent.begun", "format": 1, "h": "ab".repeat(32)});
    // A good log of another intent is none of this one either.
    for text in [format!("{line}\n"), fs::read_to_string(mine).unwrap()] {
        push_text(&n, &log, &text, "a strange log");
        fs::remove_file(&log).unwrap();
        n.fx.commit_all("taken away");
        git(&n.fx.root, &["push", "-q", "origin", "main"]);
    }
    n.cloud("two").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The last lines alone lie in a newer version than the whole log. The whole log is the one to bring back.
#[test]
fn a_cut_log_is_brought_back_from_the_version_that_holds_all_of_it() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.fx.must(&["cleanup", "add", "copy", "/tmp/b", "--why", "a copy"]);
    n.sync();
    let log = n.fx.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = whole.lines().collect();
    let (start, end) = lines.split_at(lines.len() - 2);
    push_text(&n, &log, &(end.join("\n") + "\n"), "the last lines alone");
    push_text(&n, &log, &(start.join("\n") + "\n"), "and the rest without them");
    let there = n.cloud("two");
    let o = no_from(&there);
    restore_as_told(&there, &o);
    assert_eq!(fs::read_to_string(there.project().log_path()).unwrap(), whole);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    push_text(&n, &log, &whole, "put back");
    n.cloud("three").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// An old version holds a good line that the log lacks, no version holds both, and a sync would bring nothing. The "no"
/// says so, and the human can take the log as it stands.
#[test]
fn a_good_line_that_nothing_brings_back_is_for_the_human_to_decide() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let log = n.fx.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    // The line that another machine wrote on the same place, and that no join moved.
    let short = whole.lines().take(whole.lines().count() - 1).collect::<Vec<_>>().join("\n") + "\n";
    fs::write(&log, &short).unwrap();
    let other = next_line(&n, &log, "/tmp/other").to_string();
    for (k, version) in [format!("{short}{other}\n"), format!("{other}\n")].iter().enumerate() {
        push_text(&n, &log, version, "another line");
        push_text(&n, &log, &whole, "put back");
        let there = n.cloud(&format!("two-{k}"));
        let o = no_from(&there);
        assert!(o.stderr.contains("git -C") && o.stderr.contains("show"), "{}", o.all());
        assert!(!o.stderr.contains("restore --source=") && !o.stderr.contains("`bf sync`"), "{}", o.all());
        assert!(o.stderr.contains("bf head accept --quote"), "{}", o.all());
        let accept = ["head", "accept", "--quote", "take the logs"];
        assert_eq!(there.run(&accept, "").code, 2, "only on the human's words");
        there.human("Yes, take the logs.");
        there.bf(&accept);
        there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        there.bf(&["log", "--verify", "--all"]);
        // What the human took is what every later machine is made from.
        if k == 1 {
            there.bf(&["sync"]);
            n.cloud("later").bf(&["hooks", "add", "stop", "--reminder", "x"]);
        }
    }
}

/// The configuration on this branch names it as the one that carries the state.
fn name_branch(n: &Net, branch: &str) {
    let file = n.fx.root.join("factory/config.toml");
    let text = fs::read_to_string(&file).unwrap();
    let kept: Vec<&str> = text.lines().filter(|l| !l.starts_with("state_branch")).collect();
    fs::write(&file, format!("state_branch = \"{branch}\"\n{}\n", kept.join("\n"))).unwrap();
}

/// Somebody puts a log that was always short on a branch of its own and names that branch in the configuration.
#[test]
fn a_new_machine_takes_no_state_branch_that_no_sealed_line_names() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let log = n.fx.project().log_path();
    let clone = |name: &str, branch: &str| {
        git(n.tmp.path(), &["clone", "-q", "-b", branch, "bare.git", name]);
        Machine {
            fx: &n.fx,
            root: n.tmp.path().join(name),
            base: n.tmp.path().join(format!("{name}-state")),
            key: n.fx.project().read_key(),
        }
    };
    git(&n.fx.root, &["checkout", "-q", "--orphan", "other"]);
    cut_last_line(&log);
    name_branch(&n, "other");
    n.fx.commit_all("another beginning");
    git(&n.fx.root, &["push", "-q", "-u", "origin", "other"]);
    let there = clone("two", "other");
    let o = no_from(&there);
    assert!(o.stderr.contains("newest sealed line about it says main"), "{}", o.all());
    assert!(o.stderr.contains("git checkout refs/remotes/origin/other` there, and then `bf sync`"), "{}", o.all());
    // The human cannot take the logs of such a branch either.
    there.human("Yes, take the logs.");
    let accept = ["head", "accept", "--quote", "take the logs"];
    assert_eq!(there.run(&accept, "").code, 2);
    // With no name at all it is the same.
    let config = there.root.join("factory/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(&config, text.replace("state_branch = \"other\"\n", "")).unwrap();
    assert!(no_from(&there).stderr.contains("names no state branch"));
    // The branch that the line names works.
    n.cloud("three").bf(&["hooks", "add", "stop", "--reminder", "x"]);

    // A wanted change is recorded by a machine that works with the key.
    git(&n.fx.root, &["checkout", "-q", "main"]);
    git(&n.fx.root, &["checkout", "-q", "-b", "wanted"]);
    name_branch(&n, "wanted");
    n.fx.commit_all("the state moves");
    git(&n.fx.root, &["push", "-q", "-u", "origin", "wanted"]);
    no_from(&clone("four", "wanted"));
    n.sync();
    clone("five", "wanted").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The log of an old project has no line about the branch. It is rebuilt as before and gets the line at its next sync.
#[test]
fn a_log_without_a_line_about_the_branch_gets_one_at_the_next_sync() {
    let n = net();
    let names = |dir: &Path| {
        let text = text(dir, "factory/spaces/log/events.jsonl");
        text.lines().filter(|l| l.contains("\"state.branch\"")).count()
    };
    assert_eq!(names(&n.fx.root), 1);
    n.sync();
    assert_eq!(names(&n.fx.root), 1, "once is enough");
    // The project as an engine of before left it: the same log without that line, on a remote of its own.
    let old = net_with(false);
    assert_eq!(names(&old.fx.root), 0);
    let there = old.cloud("two");
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert_eq!(names(&there.root), 0);
    there.bf(&["sync"]);
    assert_eq!(names(&there.root), 1);
    old.cloud("three").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The workspace log rests on the log of an intent that nothing here holds.
#[test]
fn an_intent_whose_log_is_gone_everywhere_is_named() {
    let n = net();
    n.line(json!({"space": "default", "intent": "gone"}), "intent.created");
    n.sync();
    // Made and never used: it has no log yet, and nothing is missing.
    let o = n.cloud("two").bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(!o.stdout.contains("default/gone"), "{}", o.all());
    n.line(json!({"space": "default", "intent": "gone", "intent_lines": 5}), "intent.archived");
    n.sync();
    let there = n.cloud("three");
    let o = there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(o.stdout.contains("The log of default/gone is not here"), "{}", o.all());
    assert!(there.run(&["doctor"], "").stdout.contains("The log of default/gone is not here"));
    // A shallow clone cannot know, so it asks for the rest of the history.
    let url = format!("file://{}", n.tmp.path().join("bare.git").display());
    git(n.tmp.path(), &["clone", "-q", "--depth", "1", &url, "short"]);
    let short = Machine {
        fx: &n.fx,
        root: n.tmp.path().join("short"),
        base: n.tmp.path().join("short-state"),
        key: n.fx.project().read_key(),
    };
    let o = no_from(&short);
    let command = o.stderr.split('`').find(|w| w.contains("--unshallow")).unwrap();
    git(&short.root, &command.split_whitespace().skip(3).collect::<Vec<_>>());
    short.bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The human takes the logs of a machine that is still blocked after a sync, and only then it works.
fn the_human_takes_them(there: &Machine) {
    ok(there.run(&["sync"], ""));
    let o = no_from(there);
    assert!(o.stderr.contains("bf head accept --quote"), "{}", o.all());
    let accept = ["head", "accept", "--quote", "take the logs"];
    assert_eq!(there.run(&accept, "").code, 2, "only on the human's words");
    there.human("Yes, take the logs.");
    there.bf(&accept);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    there.bf(&["log", "--verify", "--all"]);
    let lines = there.intent_lines();
    let taken = lines.iter().find(|e| e["kind"] == "head.accept").expect("the log says that it was taken");
    assert!(taken["problem"].as_str().unwrap().contains("commit"), "{taken}");
}

/// A line was joined twice, and the text between the two joins came to the state branch and was put back.
#[test]
fn a_line_that_was_joined_twice_is_still_held() {
    let n = net();
    let (a, b) = (n.cloud("a"), n.cloud("b"));
    b.bf(&["cleanup", "add", "copy", "/tmp/of-b", "--why", "from b"]);
    a.bf(&["cleanup", "add", "copy", "/tmp/of-a", "--why", "from a"]);
    a.sync();
    b.bf(&["sync", "--waiting"]);
    let between = fs::read_to_string(b.project().log_path()).unwrap();
    assert!(between.contains("first_h"));
    // The other machine writes on before it takes the waiting branch in.
    a.bf(&["cleanup", "add", "copy", "/tmp/of-a2", "--why", "from a"]);
    a.sync();
    b.sync();
    git(&n.fx.root, &["pull", "-q", "--ff-only", "origin", "main"]);
    let log = n.fx.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    assert!(!between.lines().all(|l| whole.contains(l)), "the seal between the joins is not in the log");
    push_text(&n, &log, &between, "between the joins");
    push_text(&n, &log, &whole, "put back");
    let there = n.cloud("c");
    let o = there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(o.stdout.contains("made again"), "{}", o.all());
    there.bf(&["log", "--verify", "--all"]);
    // A log that lost or changed a line is a "no", in the joined form and in the one from between the joins.
    let below = log.strip_prefix(&n.fx.root).unwrap();
    for (form, text) in [("whole", &whole), ("between", &between)] {
        for (what, damaged) in damaged(text) {
            let there = n.cloud(&format!("{form}-{what}"));
            fs::write(there.root.join(below), &damaged).unwrap();
            no_from(&there);
        }
    }
}

/// Two good lines changed places in a version, or one stands there twice, and it was put back. No line is missing. The
/// order is still another one, so the machine asks the human.
#[test]
fn good_lines_in_another_order_are_for_the_human_to_decide() {
    for how in ["swapped", "doubled", "doubled last"] {
        let n = net();
        n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
        n.sync();
        let log = n.fx.project().log_path();
        let whole = fs::read_to_string(&log).unwrap();
        let mut lines: Vec<&str> = whole.lines().collect();
        let last = lines.len() - 1;
        match how {
            "swapped" => lines.swap(last - 1, last),
            "doubled" => lines.insert(last, lines[last - 1]),
            _ => lines.push(lines[last]),
        }
        push_text(&n, &log, &(lines.join("\n") + "\n"), how);
        push_text(&n, &log, &whole, "put back");
        let there = n.cloud("two");
        let o = no_from(&there);
        assert!(o.stderr.contains("in another order or more than once"), "{how}: {}", o.all());
        the_human_takes_them(&there);
        there.sync();
        n.cloud("three").bf(&["hooks", "add", "stop", "--reminder", "x"]);
    }
}

/// Without a sealed line about the state branch every branch of the remote is asked, whatever the configuration says.
#[test]
fn a_log_without_a_line_about_the_branch_is_held_to_every_branch() {
    for how in ["another branch", "no branch"] {
        let n = net_with(false);
        let log = n.fx.project().log_path();
        n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
        let whole = fs::read_to_string(&log).unwrap();
        push_text(&n, &log, &whole, "a line more");
        let there = match how {
            "another branch" => {
                git(&n.fx.root, &["checkout", "-q", "--orphan", "other"]);
                cut_last_line(&log);
                name_branch(&n, "other");
                n.fx.commit_all("another beginning");
                git(&n.fx.root, &["push", "-q", "-u", "origin", "other"]);
                let there = n.cloud("two");
                git(&there.root, &["checkout", "-q", "other"]);
                there
            }
            _ => {
                cut_last_line(&log);
                let cut = fs::read_to_string(&log).unwrap();
                push_text(&n, &log, &cut, "the log without its last line");
                let there = n.cloud("two");
                git(&there.root, &["checkout", "-q", "-b", "work"]);
                there
            }
        };
        let o = no_from(&there);
        restore_as_told(&there, &o);
        assert_eq!(fs::read_to_string(there.project().log_path()).unwrap(), whole, "{how}");
        there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    }
}

/// Commits that wait on a branch of their own stop a new machine only until its first sync, which takes them in.
#[test]
fn a_waiting_branch_stops_a_new_machine_only_until_it_syncs() {
    let n = net_with(false);
    name_branch(&n, "main");
    n.fx.commit_all("the branch has a name");
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    let b = n.cloud("b");
    b.bf(&["cleanup", "add", "copy", "/tmp/of-b", "--why", "from b"]);
    b.bf(&["sync", "--waiting"]);
    let there = n.cloud("c");
    let o = no_from(&there);
    assert!(o.stderr.contains("`bf sync`") && !o.stderr.contains("head accept --quote"), "{}", o.all());
    there.bf(&["sync"]);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    assert!(fs::read_to_string(there.project().log_path()).unwrap().contains("/tmp/of-b"));
    n.cloud("d").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The log on the state branch has a line with a bad seal, and a branch of work parted before it with a good line of its
/// own. The human gives that line up with the taking, so the "no" and the log name it.
#[test]
fn a_good_line_on_a_branch_of_work_is_named_beside_a_bad_seal() {
    let n = net_with(false);
    let log = n.fx.project().log_path();
    let start = fs::read_to_string(&log).unwrap();
    let (a, b) = (next_line(&n, &log, "/tmp/a"), next_line(&n, &log, "/tmp/b"));
    git(&n.fx.root, &["checkout", "-q", "-b", "work"]);
    fs::write(&log, format!("{start}{b}\n")).unwrap();
    n.fx.commit_all("work");
    git(&n.fx.root, &["push", "-q", "origin", "work"]);
    git(&n.fx.root, &["checkout", "-q", "main"]);
    push_text(&n, &log, &format!("{start}{a}\n"), "a good line");
    let c = next_line(&n, &log, "/tmp/c");
    push_text(&n, &log, &format!("{start}{a}\n{}\n", forged(&c)), "a bad line");
    let there = n.cloud("two");
    let o = no_from(&there);
    assert!(o.stderr.contains("does not verify") && o.stderr.contains("good line(s)"), "{}", o.all());
    let from = o.stderr.find(" show ").unwrap() + 1;
    let command = o.stderr[from..].split('`').next().unwrap();
    assert!(git(&there.root, &command.split(' ').collect::<Vec<_>>()).contains("/tmp/b"), "{command}");
    there.human("Yes, take the logs.");
    let o = there.bf(&["head", "accept", "--quote", "take the logs"]);
    assert!(o.stdout.contains("are not in it: line(s) "), "{}", o.all());
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    there.bf(&["log", "--verify", "--all"]);
    let lines = there.intent_lines();
    let taken = lines.iter().find(|e| e["kind"] == "head.accept").unwrap();
    assert!(taken["problem"].as_str().unwrap().contains("good line(s)"), "{taken}");
    there.sync();
    n.cloud("three").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// A branch of work holds an older log, a longer one, or one with a line of its own.
#[test]
fn a_branch_of_work_leaves_a_healthy_machine_a_way_on() {
    let n = net_with(false);
    let log = n.fx.project().log_path();
    let start = fs::read_to_string(&log).unwrap();
    let work = |text: &str, main: &str| {
        git(&n.fx.root, &["checkout", "-q", "-B", "work"]);
        fs::write(&log, text).unwrap();
        fs::write(n.fx.root.join("work.txt"), text).unwrap();
        n.fx.commit_all("work");
        git(&n.fx.root, &["push", "-q", "-f", "origin", "work"]);
        git(&n.fx.root, &["checkout", "-q", "main"]);
        if fs::read_to_string(&log).unwrap() != main {
            push_text(&n, &log, main, "main goes on");
        }
    };
    let (a, b) = (next_line(&n, &log, "/tmp/a"), next_line(&n, &log, "/tmp/b"));
    let on_main = format!("{start}{a}\n");
    // Older: nothing to say.
    work(&start, &on_main);
    n.cloud("two").bf(&["hooks", "add", "stop", "--reminder", "x"]);
    // Longer: the lines are brought back.
    fs::write(&log, &on_main).unwrap();
    let longer = format!("{on_main}{}\n", next_line(&n, &log, "/tmp/more"));
    work(&longer, &on_main);
    let there = n.cloud("three");
    let o = no_from(&there);
    restore_as_told(&there, &o);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    // A line of its own: a sync brings nothing from there, so the human decides.
    work(&format!("{start}{b}\n"), &on_main);
    let there = n.cloud("four");
    the_human_takes_them(&there);
    // From its next sync on the log names the state branch, and a branch of work says nothing any more.
    there.sync();
    n.cloud("five").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The human took the log, so its lines have other seals now. An honest version from before that, without its last line,
/// comes back for a while. Nothing tells that it is from before, and the human has a way on.
#[test]
fn an_older_version_from_before_the_human_took_the_log_leaves_a_way_on() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    m.bf(&["cleanup", "add", "copy", "/tmp/b", "--why", "a copy"]);
    n.sync();
    let log = n.fx.project().log_path();
    let before = fs::read_to_string(&log).unwrap();
    fs::write(&log, before.replace("/tmp/a", "/tmp/other")).unwrap();
    told_of_it(&m);
    m.human("Yes, take the logs.");
    m.bf(&["head", "accept", "--quote", "take the logs"]);
    n.fx.commit_all("the logs as they are");
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    n.cloud("two").bf(&["hooks", "add", "stop", "--reminder", "x"]);
    let whole = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = before.lines().collect();
    push_text(&n, &log, &(lines[..lines.len() - 1].join("\n") + "\n"), "an older version");
    push_text(&n, &log, &whole, "put back");
    let there = n.cloud("three");
    ok(there.run(&["sync"], ""));
    let o = no_from(&there);
    assert!(o.stderr.contains("bf head accept --quote"), "{}", o.all());
    there.human("Take the logs.");
    there.bf(&["head", "accept", "--quote", "Take the logs"]);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    there.bf(&["log", "--verify", "--all"]);
    there.sync();
    n.cloud("four").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// Only some versions are looked at for a good one, and the "no" does not claim more.
#[test]
fn a_no_does_not_say_that_no_commit_holds_a_good_log() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let log = n.fx.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    for k in 0..=bf::remote::witness::LOOKED_AT {
        fs::write(&log, whole.replace("/tmp/a", &format!("/tmp/forged-{k}"))).unwrap();
        n.fx.commit_all("a forged version");
    }
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    let o = no_from(&n.cloud("two"));
    let looked = format!("newest {} ", bf::remote::witness::LOOKED_AT);
    assert!(o.stderr.contains(&looked) && o.stderr.contains("git log -- "), "{}", o.all());
    assert!(!o.stderr.contains("No commit"), "{}", o.all());
}

/// Whose words take a log: a message that refuses, that speaks of something else, or that came before the engine said
/// what is wrong takes none. The same holds on a new machine and on one that has its state.
#[test]
fn only_an_answer_about_the_log_takes_it() {
    let yes = "Yes, take the logs.";
    let said = [
        ("No, do not take the logs.", "take the logs", "word of refusal"),
        ("Take the logs? Not now.", "Take the logs", "word of refusal"),
        ("Yes, approve the design.", "approve the design", "none of the sentences"),
        ("Yes, go on.", "Yes, go on", "none of the sentences"),
        ("ok", "ok", "none of the sentences"),
    ];
    for new in [true, false] {
        let n = net();
        let (log, whole, before) = joined(&n);
        let there = match new {
            true => {
                let other = before.lines().last().unwrap();
                let base: Vec<&str> = before.lines().collect();
                fs::write(&log, base[..base.len() - 1].join("\n") + "\n").unwrap();
                let strange = next_line(&n, &log, "/tmp/strange").to_string();
                assert_ne!(strange, other);
                push_text(&n, &log, &format!("{}{strange}\n", fs::read_to_string(&log).unwrap()), "a line of its own");
                push_text(&n, &log, &whole, "put back");
                n.cloud("c")
            }
            false => {
                n.sync();
                n.first()
            }
        };
        let its = there.project().log_path();
        // Words from before the "no", which name the logs and say yes.
        there.human(yes);
        if !new {
            let now = fs::read_to_string(&its).unwrap();
            fs::write(&its, now.replace("/tmp/of-b", "/tmp/other")).unwrap();
        }
        let take = |quote: &str| there.run(&["head", "accept", "--quote", quote], "");
        let o = take("take the logs");
        assert!(o.code == 2 && o.stderr.contains("before all of this was said"), "{}", o.all());
        assert_four_parts(&o.stderr);
        for (message, quote, why) in said {
            there.human(message);
            let o = take(quote);
            assert!(o.code == 2 && o.stderr.contains(why), "{message}: {}", o.all());
            assert_four_parts(&o.stderr);
        }
        // The old words are still too old, and new ones take it.
        assert_eq!(take("Yes, take the logs").code, 2);
        there.human("Yes, take the logs.");
        ok(take("take the logs"));
        there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        there.bf(&["log", "--verify", "--all"]);
        assert!(!there.state().join("log-told.json").exists(), "what was said is over");
    }
}

/// The log from before a join lies at the remote in place of the joined one. The joined version has each of its lines
/// under another number, so it is brought back and nobody is asked to give a line up.
#[test]
fn a_joined_version_that_holds_every_line_is_brought_back() {
    let n = net();
    let (log, whole, before) = joined(&n);
    push_text(&n, &log, &before, "from before the join, left there");
    let there = n.cloud("c");
    // A session on a branch of its own, with a commit that is not for the state branch.
    git(&there.root, &["checkout", "-q", "-b", "work"]);
    fs::write(there.root.join("work.txt"), "work").unwrap();
    git(&there.root, &["add", "work.txt"]);
    git(&there.root, &["commit", "-q", "-m", "work"]);
    let o = no_from(&there);
    assert!(!o.stderr.contains("head accept --quote"), "{}", o.all());
    there.human("Yes, take the logs.");
    assert_eq!(there.run(&["head", "accept", "--quote", "take the logs"], "").code, 2);
    run_printed(&there, &o);
    assert_eq!(fs::read_to_string(there.project().log_path()).unwrap(), whole);
    let at_remote = git(&there.root, &["ls-tree", "--name-only", "origin/main"]);
    assert!(!at_remote.contains("work.txt"), "{at_remote}");
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    there.bf(&["log", "--verify", "--all"]);
    there.sync();
    // A machine that worked all the time has nothing to put right.
    git(&n.fx.root, &["reset", "-q", "--hard", "HEAD~1"]);
    n.sync();
    n.cloud("d").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// A newer version holds a line of its own, and an older one holds the whole log and more. That one is brought back. When
/// no version is left that helps, every line that is given up is named, and not only those of the newest version.
#[test]
fn every_line_that_the_human_gives_up_is_named() {
    let n = net();
    n.sync();
    let log = n.fx.project().log_path();
    let start = fs::read_to_string(&log).unwrap();
    let line = |text: &str| next_line(&n, &log, text).to_string();
    let (a, x, y) = (line("/tmp/line-a"), line("/tmp/line-x"), line("/tmp/line-y"));
    push_text(&n, &log, &format!("{start}{a}\n"), "the log and a line more");
    push_text(&n, &log, &format!("{start}{x}\n"), "another line in its place");
    push_text(&n, &log, &start, "neither");
    // First the version that a restore brings back.
    let there = n.cloud("two");
    let o = no_from(&there);
    assert!(!o.stderr.contains("head accept --quote"), "{}", o.all());
    restore_as_told(&there, &o);
    // Now the log here has a line beside the other one.
    let o = no_from(&there);
    assert!(o.stderr.contains("holds 1 good line(s)"), "{}", o.all());
    // With a line of its own in the log, two versions hold a line that it lacks.
    push_text(&n, &log, &format!("{start}{y}\n"), "a third one");
    let there = n.cloud("three");
    let o = no_from(&there);
    let number = start.lines().count() + 1;
    assert!(o.stderr.contains("holds 2 good line(s)"), "{}", o.all());
    assert_eq!(o.stderr.matches(&format!("line(s) {number} of ")).count(), 2, "{}", o.all());
    there.human("Yes, take the logs.");
    there.bf(&["head", "accept", "--quote", "take the logs"]);
    let lines = there.intent_lines();
    let taken = lines.iter().find(|e| e["kind"] == "head.accept").unwrap();
    let said = taken["problem"].as_str().unwrap();
    assert_eq!(said.matches(&format!("line(s) {number} of ")).count(), 2, "{said}");
}

/// A blank first line hides neither the log nor that it lost lines.
#[test]
fn a_blank_first_line_hides_no_cut() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let log = n.fx.project().log_path();
    let whole = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = whole.lines().collect();
    for blank in ["\n".to_string(), " \n".repeat(100_000)] {
        let cut = lines[..lines.len() - 1].join("\n");
        push_text(&n, &log, &format!("{blank}{cut}\n"), "a blank line, and cut");
        let there = n.cloud(&format!("c{}", blank.len()));
        let o = no_from(&there);
        restore_as_told(&there, &o);
        assert!(fs::read_to_string(there.project().log_path()).unwrap() == whole, "{}", o.all());
        there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        push_text(&n, &log, &whole, "put back");
    }
}

/// The git commands of a "no" that begin so, without the folder.
fn commands(o: &Out, of: &str) -> Vec<Vec<String>> {
    let all = o.stderr.split('`').filter(|w| w.starts_with("git -C"));
    let words = all.map(|w| w.split_whitespace().skip(3).map(str::to_string).collect::<Vec<_>>());
    words.filter(|w| w[0] == of).collect()
}

fn run_git(m: &Machine, words: &[String]) {
    git(&m.root, &words.iter().map(String::as_str).collect::<Vec<_>>());
}

/// The steps back from a branch that no sealed line names work in the order in which they are printed.
#[test]
fn the_steps_back_to_the_recorded_branch_work_as_printed() {
    let n = net();
    git(&n.fx.root, &["checkout", "-q", "-b", "other"]);
    name_branch(&n, "other");
    n.fx.commit_all("another name");
    git(&n.fx.root, &["push", "-q", "-u", "origin", "other"]);
    let there = n.cloud("two");
    git(&there.root, &["checkout", "-q", "other"]);
    let o = no_from(&there);
    run_git(&there, &commands(&o, "switch")[0]);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The state branch has another name at the remote, and every machine that worked is gone.
#[test]
fn a_renamed_state_branch_leaves_a_new_machine_a_way_on() {
    for named in [false, true] {
        let n = net();
        n.sync();
        git(&n.fx.root, &["checkout", "-q", "-b", "trunk"]);
        if named {
            name_branch(&n, "trunk");
            n.fx.commit_all("another name");
        }
        git(&n.fx.root, &["push", "-q", "-u", "origin", "trunk"]);
        git(&n.tmp.path().join("bare.git"), &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
        git(&n.fx.root, &["push", "-q", "origin", ":main"]);
        let there = n.cloud("two");
        let config = there.root.join("factory/config.toml");
        let set = |from: &str, to: &str| {
            let text = fs::read_to_string(&config).unwrap();
            let line = |b: &str| format!("state_branch = \"{b}\"");
            fs::write(&config, text.replace(&line(from), &line(to))).unwrap();
        };
        let o = no_from(&there);
        run_git(&there, &commands(&o, "push")[0]);
        if named {
            set("trunk", "main");
        }
        there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        // The new name is recorded, and the next machine needs nothing of this.
        set("main", "trunk");
        there.sync();
        git(&there.root, &["push", "-q", "origin", ":main"]);
        n.cloud("three").bf(&["hooks", "add", "stop", "--reminder", "x"]);
    }
}

/// A machine that has its state takes in an intent that another one made, whatever a branch of work holds of it.
#[test]
fn a_branch_of_work_hides_no_new_intent_from_a_working_machine() {
    let n = net_with(false);
    let m = n.first();
    let there = n.cloud("two");
    there.human("Create the intent second.");
    there.bf(&["intent", "new", "second", "--quote", "Create the intent second"]);
    there.bf(&["--intent", "second", "cleanup", "add", "copy", "/tmp/x", "--why", "a copy"]);
    git(&there.root, &["add", "-A"]);
    git(&there.root, &["commit", "-q", "-m", "an intent"]);
    git(&there.root, &["push", "-q", "origin", "HEAD:main"]);
    there.bf(&["--intent", "second", "cleanup", "add", "copy", "/tmp/y", "--why", "only on the branch"]);
    git(&there.root, &["checkout", "-q", "-b", "work"]);
    git(&there.root, &["commit", "-q", "-am", "work"]);
    git(&there.root, &["push", "-q", "origin", "work"]);
    git(&n.fx.root, &["pull", "-q", "--ff-only", "origin", "main"]);
    git(&n.fx.root, &["fetch", "-q", "origin"]);
    m.bf(&["--intent", "second", "cleanup", "add", "copy", "/tmp/z", "--why", "from here"]);
    m.bf(&["log", "--verify", "--all"]);
}

const SAID_OF_THE_LOG: [(&str, &str, bool); 43] = [
    ("Leave the log as it is.", "Leave the log as it is", false),
    ("Take a look at the log and tell me more.", "Take a look at the log", false),
    ("Take the log back to the commit of yesterday.", "Take the log back to the commit of yesterday", false),
    ("Take the good log from the commit.", "Take the good log from the commit", false),
    ("Accept the design, and show me the log.", "show me the log", false),
    ("Accept the design, and show me the log.", "Accept the design, and show me the log", false),
    ("Bring the log back first.", "Bring the log back first", false),
    ("Keep the log as it was.", "Keep the log as it was", false),
    ("Approve the design, and show me the log.", "show me the log", false),
    ("What does the log say? Tell me more.", "What does the log say? Tell me more", false),
    ("Yes, the log.", "Yes, the log", false),
    ("Yes, the log as it stands.", "the log as it stands", false),
    ("Take the design as it is.", "Take the design as it is", false),
    ("Take the log? I would rather not.", "Take the log", false),
    ("Later. Then take the log.", "take the log", false),
    ("Nimm das Log so.", "Nimm das Log so", false),
    // The phrase is there, and the quote is another part of the message.
    ("Take the log. The design is good.", "The design is good", false),
    ("Take the log.", "Take the log", true),
    ("Yes, take the log, please.", "take the log", false),
    ("Take the log. The design is good.", "Take the log", false),
    ("Would you take the log, or not?", "take the log", false),
    ("Take the log?", "Take the log", false),
    ("Yes, take the log!", "take the log", false),
    ("Take the log as it is.", "Take the log", false),
    ("Yes, take the logs as they are.", "take the logs", false),
    ("Accept the log as it stands.", "Accept the log", false),
    ("  YES, take the log. ", "take the log", true),
    ("Take the logs.", "Take the logs", true),
    ("Take the logs  as they stand.", "Take the logs  as they stand", false),
    ("I refuse to accept the log.", "accept the log", false),
    ("Before I accept the log, tell me what line 5 says.", "I accept the log", false),
    ("It will take time to read the log.", "It will take time to read the log", false),
    ("Take the log first/second.", "Take the log first/second", false),
    ("Take the log back.", "Take the log back", false),
    ("Yes, take the log.", "take the log", true),
    ("Take the logs.", "Take the logs", true),
    ("Yes, take the logs.", "take the logs", true),
    ("Take the log default/first.", "Take the log default/first", true),
    ("Yes, take the log first.", "take the log first", false),
    ("Accept the log factory/log/events.jsonl.", "Accept the log factory/log/events.jsonl", true),
    ("I accept the log.", "I accept the log", false),
    ("accept the logs", "accept the logs", true),
    ("Accept the log.", "Accept the log", true),
];

/// Each message is said to a machine whose log lacks a line, with the quote that fits a taking best.
fn messages_take_the_log(new: bool, cases: &[(&str, &str, bool)]) {
    let n = net();
    n.sync();
    let log = n.fx.project().log_path();
    // The policy that came with the project would let more words take it. Nobody accepted that text.
    n.first().hook("prompt");
    let there = match new {
        true => {
            let whole = fs::read_to_string(&log).unwrap();
            let strange = next_line(&n, &log, "/tmp/strange").to_string();
            push_text(&n, &log, &format!("{whole}{strange}\n"), "one line");
            push_text(&n, &log, &format!("{whole}{}\n", next_line_after(&n, &whole, "/tmp/mine")), "another");
            n.cloud("c")
        }
        false => n.first(),
    };
    let policy = there.root.join("factory/policy.toml");
    let text = fs::read_to_string(&policy).unwrap();
    assert!(text.contains("taking_words = ["), "{text}");
    fs::write(&policy, text.replace("taking_words = [", "taking_words = [\"nimm das log so\", ")).unwrap();
    let its = there.project().log_path();
    for (k, &(message, quote, takes)) in cases.iter().enumerate() {
        if !new {
            // The one before took it, so it is cut again.
            if k == 0 || cases[k - 1].2 {
                there.bf(&["cleanup", "add", "copy", &format!("/tmp/{k}"), "--why", "a copy"]);
                cut_last_line(&its);
            }
        }
        there.run(&["status"], "");
        there.human(message);
        let o = there.run(&["head", "accept", "--quote", quote], "");
        assert_eq!(o.code == 0, takes, "new: {new}: {message}: {}", o.all());
        if !takes {
            assert_four_parts(&o.stderr);
        }
        if takes && new {
            break;
        }
    }
}

#[test]
fn a_message_takes_the_log_only_when_it_says_so_first_cases() {
    messages_take_the_log(false, &SAID_OF_THE_LOG[..22]);
}

#[test]
fn a_message_takes_the_log_only_when_it_says_so_other_cases() {
    messages_take_the_log(false, &SAID_OF_THE_LOG[22..]);
}

#[test]
fn a_message_takes_the_log_of_two_machines_only_when_it_says_so() {
    messages_take_the_log(true, &SAID_OF_THE_LOG);
}

/// The line that comes after this text, whatever the file holds now.
fn next_line_after(n: &Net, text: &str, what: &str) -> String {
    let at = n.tmp.path().join("text.jsonl");
    fs::write(&at, text).unwrap();
    next_line(n, &at, what).to_string()
}

/// A project adds the words of its own language. They count once the human accepted the policy that holds them.
#[test]
fn a_project_takes_a_log_in_its_own_language_once_its_policy_is_accepted() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.fx.set_policy("taking_words = [", "taking_words = [\"nimm das log so\", ");
    let log = n.fx.project().log_path();
    let accept = ["head", "accept", "--quote", "Nimm das Log so"];
    let is_refused = || {
        let whole = cut_last_line(&log);
        told_of_it(&m);
        m.human("Nimm das Log so.");
        let o = m.run(&accept, "");
        assert!(o.code == 2 && o.stderr.contains("`taking_words`"), "{}", o.all());
        whole
    };
    let whole = is_refused();
    fs::write(&log, whole).unwrap();
    // The first look at the rule files accepts them as they stand, and nobody asked for the words by that.
    m.hook("prompt");
    m.hook("stop");
    let whole = is_refused();
    fs::write(&log, whole).unwrap();
    // The human has them taken out, and then asks for them. The extra space keeps the text from being the one in git.
    policy_kept_by_the_human(&n.fx, "[\"nimm das log so\", ", "[ ");
    policy_kept_by_the_human(&n.fx, "taking_words = [ ", "taking_words = [\"nimm das log so\", ");
    cut_last_line(&log);
    told_of_it(&m);
    m.human("Nimm das Log so.");
    m.bf(&accept);
}

/// A word that takes the log does not outlive a newer message about it.
#[test]
fn a_newer_message_about_the_log_stops_an_older_one() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    cut_last_line(&n.fx.project().log_path());
    told_of_it(&m);
    m.human("Take the log.");
    m.human("Bring the log back first.");
    let accept = ["head", "accept", "--quote", "Take the log"];
    let o = m.run(&accept, "");
    assert!(o.code == 2 && o.stderr.contains("Bring the log back first."), "{}", o.all());
    m.human("Yes, take the log.");
    m.human("And then go on with the design.");
    m.bf(&["head", "accept", "--quote", "take the log"]);
}

/// Two logs lack good lines. The "no" before the taking names the lines of both, and so does the record.
#[test]
fn the_no_names_the_lines_of_every_log_that_a_taking_takes() {
    let n = net();
    n.sync();
    let p = n.fx.project();
    let logs = [p.workspace_log_path(), p.log_path()];
    let mut names = Vec::new();
    for log in &logs {
        let whole = fs::read_to_string(log).unwrap();
        let (one, two) = (next_line(&n, log, "/tmp/one"), next_line(&n, log, "/tmp/two"));
        push_text(&n, log, &format!("{whole}{one}\n"), "one");
        push_text(&n, log, &format!("{whole}{two}\n"), "two");
        let name = log.strip_prefix(&n.fx.root).unwrap().to_string_lossy();
        names.push(format!("line(s) {} of {name} in commit ", whole.lines().count() + 1));
    }
    let there = n.cloud("c");
    let o = no_from(&there);
    assert!(names.iter().all(|name| o.stderr.contains(name)), "{names:?}: {}", o.all());
    there.human("Yes, take the logs.");
    let o = there.bf(&["head", "accept", "--quote", "take the logs"]);
    assert!(names.iter().all(|name| o.stdout.contains(name)), "{names:?}: {}", o.all());
}

/// A log holds a damaged line and lost good ones behind it. A version has all of it, so that comes back first.
#[test]
fn a_damaged_log_that_was_cut_too_is_brought_back_before_it_is_taken() {
    let n = net();
    n.sync();
    let log = n.fx.project().log_path();
    let mut text = fs::read_to_string(&log).unwrap();
    for what in ["/tmp/bad", "/tmp/good-1", "/tmp/good-2", "/tmp/good-3"] {
        text = format!("{text}{}\n", next_line_after(&n, &text, what));
    }
    let text = text.replace("/tmp/bad", "/tmp/changed");
    push_text(&n, &log, &text, "a damaged line");
    let lines: Vec<&str> = text.lines().collect();
    push_text(&n, &log, &(lines[..lines.len() - 2].join("\n") + "\n"), "and cut");
    let there = n.cloud("c");
    let o = no_from(&there);
    assert!(!o.stderr.contains("head accept --quote"), "{}", o.all());
    restore_as_told(&there, &o);
    let o = no_from(&there);
    assert!(o.stderr.contains("head accept --quote"), "{}", o.all());
    there.human("Take the log.");
    there.bf(&["head", "accept", "--quote", "Take the log"]);
    assert!(fs::read_to_string(there.project().log_path()).unwrap().contains("/tmp/good-3"));
}

/// A session committed lines on a branch of its own, and the state branch moved. A sync from there joins them, on a new
/// machine too, and nothing is told to be left behind.
#[test]
fn lines_on_a_branch_of_its_own_go_along_with_a_sync() {
    let n = net();
    let work = n.cloud("work");
    git(&work.root, &["checkout", "-q", "-b", "work"]);
    work.bf(&["cleanup", "add", "copy", "/tmp/of-work", "--why", "from work"]);
    git(&work.root, &["commit", "-q", "-am", "work"]);
    git(&work.root, &["push", "-q", "-u", "origin", "work"]);
    n.fx.must(&["cleanup", "add", "copy", "/tmp/of-main", "--why", "from main"]);
    n.sync();
    let there = n.cloud("c");
    git(&there.root, &["checkout", "-q", "work"]);
    let o = no_from(&there);
    assert!(o.stderr.contains("with `bf sync`") && !o.stderr.contains(STAYS), "{}", o.all());
    for m in [&there, &work] {
        m.sync();
        m.bf(&["log", "--verify", "--all"]);
        let whole = at_the_remote(&n, "factory/log/events.jsonl");
        for words in ["\"/tmp/of-work\"", "\"/tmp/of-main\""] {
            assert_eq!(whole.matches(words).count(), 1, "{words}: {whole}");
        }
    }
}

/// The same on a machine that has its state: a command says "no" to one log, and the other one is named beside it.
#[test]
fn a_working_machine_names_each_log_that_is_wrong() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
    let p = n.fx.project();
    [p.log_path(), p.workspace_log_path()].iter().for_each(|log| drop(cut_last_line(log)));
    let o = m.run(&["status"], "");
    assert!(o.stderr.contains("factory/spaces/log/events.jsonl: the log is shorter"), "{}", o.all());
    assert!(o.stderr.contains("factory/log/events.jsonl: the log is shorter"), "{}", o.all());
    m.human("Take the logs.");
    m.bf(&["head", "accept", "--quote", "Take the logs"]);
    m.bf(&["log", "--verify", "--all"]);
}

/// After the word that takes the log, any message that refuses or puts off holds it back, whatever it names.
#[test]
fn a_newer_no_holds_the_taking_back() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    cut_last_line(&n.fx.project().log_path());
    told_of_it(&m);
    let accept = ["head", "accept", "--quote", "Take the log"];
    for no in ["Stop.", "Wait, don't do that.", "Later."] {
        m.human("Take the log.");
        m.human(no);
        let o = m.run(&accept, "");
        assert!(o.code == 2 && o.stderr.contains(no), "{no}: {}", o.all());
    }
    m.human("Take the log.");
    m.human("No problem, go on.");
    m.bf(&accept);
}

/// A name behind the sentence says that this log alone is taken. With two wrong ones that would not be true.
#[test]
fn the_name_of_one_log_takes_no_second_one() {
    let n = net();
    let m = with_two_bad_logs(&n);
    m.human("Take the log workspace.");
    assert_eq!(m.run(&["head", "accept", "--quote", "Take the log workspace"], "").code, 2);
    m.human("Take the logs.");
    m.bf(&["head", "accept", "--quote", "Take the logs"]);
}

/// The same way back in a clone whose own state branch stands behind the remote's.
#[test]
fn the_way_back_works_from_an_old_state_branch() {
    let n = net();
    let there = n.cloud("c");
    git(&there.root, &["checkout", "-q", "-b", "work"]);
    let (log, whole, before) = joined(&n);
    push_text(&n, &log, &before, "from before the join, left there");
    git(&there.root, &["fetch", "-q"]);
    git(&there.root, &["merge", "-q", "--ff-only", "origin/main"]);
    let o = no_from(&there);
    run_printed(&there, &o);
    assert_eq!(fs::read_to_string(there.project().log_path()).unwrap(), whole);
    // A second run stops before it touches the remote, and leaves no working copy behind.
    let bare = n.tmp.path().join("bare.git");
    let tip = git(&bare, &["rev-parse", "main"]);
    stops(again(&there, &o, ""));
    assert_eq!(git(&bare, &["rev-parse", "main"]), tip);
    assert_eq!(git(&there.root, &["worktree", "list"]).lines().count(), 1);
    assert_eq!(fs::read_to_string(there.project().log_path()).unwrap(), whole);
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    there.sync();
    n.cloud("later").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// The clone does not know which branch the remote names first. The command leaves the name open and says what to look at,
/// so no commit of the session goes to the state branch.
#[test]
fn a_renamed_branch_that_the_clone_cannot_name_is_left_open() {
    let n = net();
    n.sync();
    let bare = n.tmp.path().join("bare.git");
    git(&n.fx.root, &["push", "-q", "origin", "main:trunk", "main:work"]);
    git(&bare, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    git(&n.fx.root, &["push", "-q", "origin", ":main"]);
    let url = format!("file://{}", bare.display());
    git(n.tmp.path(), &["clone", "-q", "--single-branch", "-b", "work", &url, "c"]);
    let there = Machine {
        fx: &n.fx,
        root: n.tmp.path().join("c"),
        base: n.tmp.path().join("c-state"),
        key: n.fx.project().read_key(),
    };
    let o = no_from(&there);
    assert!(o.stderr.contains("refs/remotes/origin/<its new name>:refs/heads/main"), "{}", o.all());
    assert!(!o.stderr.contains("HEAD:refs/heads"), "{}", o.all());
    assert!(o.stderr.contains("never a branch of this session"), "{}", o.all());
}

/// A sync on a machine that is not made yet leaves the log out. The file has a line that no commit holds, and the message
/// says that the command to put it back keeps a copy of the file.
#[test]
fn a_sync_says_when_putting_a_log_back_loses_a_line() {
    let n = net();
    let (log, _, before) = joined(&n);
    push_text(&n, &log, &before, "from before the join, left there");
    let there = n.cloud("c");
    let its = there.project().log_path();
    let text = fs::read_to_string(&its).unwrap();
    fs::write(&its, format!("{text}{}\n", next_line(&n, &its, "/tmp/only-here"))).unwrap();
    no_from(&there);
    let o = there.run(&["sync"], "");
    assert!(o.all().contains("holds 1 line(s) that no commit here has"), "{}", o.all());
    let before = fs::read_to_string(&its).unwrap();
    assert!(before.contains("/tmp/only-here"));
    let step = crate::sync_remote::printed(&o.all(), "{ test -e ");
    crate::sync_remote::run_printed(&there.root, step.first().unwrap_or_else(|| panic!("{}", o.all())));
    assert!(!fs::read_to_string(&its).unwrap().contains("/tmp/only-here"));
    assert_eq!(crate::sync_remote::kept_copies(&there.root), [before]);
}

/// The branch names itself as the one of the state, or none, and it holds a line that the recorded branch lacks. The way
/// back leaves that line, so it is named.
#[test]
fn a_switch_back_to_the_recorded_branch_names_the_lines_it_leaves() {
    for named in [true, false] {
        let n = net();
        let work = n.cloud("work");
        git(&work.root, &["checkout", "-q", "-b", "other"]);
        work.bf(&["cleanup", "add", "copy", "/tmp/of-other", "--why", "from there"]);
        let config = work.root.join("factory/config.toml");
        let text = fs::read_to_string(&config).unwrap();
        let line = if named { "state_branch = \"other\"\n" } else { "" };
        fs::write(&config, text.replace("state_branch = \"main\"\n", line)).unwrap();
        git(&work.root, &["commit", "-q", "-am", "other"]);
        git(&work.root, &["push", "-q", "-u", "origin", "other"]);
        let there = n.cloud("c");
        git(&there.root, &["checkout", "-q", "other"]);
        let number = there.intent_lines().len();
        let o = no_from(&there);
        let left = format!(". The branch main lacks these lines of the logs here: line(s) {number} of factory/log/");
        assert!(o.stderr.contains("switch main") && o.stderr.contains(&left), "{}", o.all());
        // With nothing to leave nothing is said of it.
        git(&there.root, &["checkout", "-q", "main"]);
        there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    }
}

/// What `bf head accept` wrote about the log that it took.
fn the_record(m: &Machine, log: &Path) -> String {
    let its = m.root.join(log.strip_prefix(&m.fx.root).unwrap());
    let text = fs::read_to_string(its).unwrap();
    let mut lines = text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).rev();
    let taken = lines.find(|e| e["kind"] == "head.accept").expect("the log was taken");
    taken["problem"].as_str().unwrap().to_string()
}

pub const TAKE: [&str; 4] = ["head", "accept", "--quote", "Take the log"];

/// A working machine: one line was changed and the last two are gone. The remote holds all of them. The "no", the output
/// and the record say the same: what is wrong, and each line that goes.
#[test]
fn a_changed_and_cut_log_is_told_with_every_line_that_goes() {
    for pushed in [true, false] {
        let n = net();
        let m = n.first();
        for what in ["/tmp/a", "/tmp/b", "/tmp/c"] {
            m.bf(&["cleanup", "add", "copy", what, "--why", "x"]);
        }
        if pushed {
            n.sync();
        }
        let log = n.fx.project().log_path();
        let text = fs::read_to_string(&log).unwrap();
        let count = text.lines().count();
        fs::write(&log, text.replace("/tmp/a", "/tmp/z")).unwrap();
        cut_last_line(&log);
        cut_last_line(&log);
        let o = m.run(&["status"], "");
        let mut says = vec![
            format!("line {} breaks the hash chain", count - 2),
            format!("it has {} events and the state head says {count}", count - 2),
        ];
        if pushed {
            says.push("3 good line(s) of older versions are not in it".to_string());
            says.push(format!("line(s) {} to {count} of ", count - 2));
        }
        assert!(says.iter().all(|w| o.stderr.contains(w)), "{says:?}: {}", o.all());
        m.human("Take the log.");
        let o = m.bf(&TAKE);
        assert!(says.iter().all(|w| o.stdout.contains(w)), "{says:?}: {}", o.all());
        let record = the_record(&m, &log);
        assert!(says.iter().all(|w| record.contains(w)), "{says:?}: {record}");
        m.sync();
        m.bf(&["log", "--verify", "--all"]);
    }
}

/// A fault counts as told only when its own text was printed. A "no" about something else prints it too, and a fault that
/// comes after the first one is a new one.
#[test]
fn a_fault_counts_as_told_only_when_it_was_printed() {
    let n = net();
    let m = n.first();
    m.bf(&["cleanup", "add", "copy", "/tmp/a", "--why", "x"]);
    m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
    let p = n.fx.project();
    let told = |o: &Out, log: &Path| {
        let name = log.strip_prefix(&n.fx.root).unwrap().to_string_lossy().to_string();
        o.stderr.contains(&format!("{name}: the log is shorter than it was"))
    };
    let (ws, log) = (p.workspace_log_path(), p.log_path());
    cut_last_line(&ws);
    // A hook meets the fault and prints nothing of it, so nothing counts as told.
    m.hook("stop");
    assert!(!m.state().join("log-told.json").exists());
    let o = m.run(&["hooks", "remove", "nope"], "");
    assert!(o.code != 0 && told(&o, &ws), "{}", o.all());
    // It is printed once, and not behind every other "no".
    let o = m.run(&["hooks", "remove", "nope"], "");
    assert!(!o.stderr.contains("Everything that is wrong"), "{}", o.all());
    m.human("Take the log.");
    cut_last_line(&log);
    let o = m.run(&TAKE, "");
    assert!(o.code == 2 && told(&o, &ws) && told(&o, &log), "{}", o.all());
    assert!(o.stderr.contains("before all of this was said"), "{}", o.all());
    m.human("Take the log.");
    m.bf(&TAKE);
    assert!(the_record(&m, &ws).contains("shorter") && the_record(&m, &log).contains("shorter"));
}

/// The clone is behind the remote, and the log lacks a line that no version brings back. The printed reason is the first
/// one alone, so no taking is offered, and none is accepted.
#[test]
fn a_clone_that_is_behind_takes_nothing() {
    let n = net();
    n.sync();
    let log = n.fx.project().log_path();
    let start = fs::read_to_string(&log).unwrap();
    let (x, y) = (next_line(&n, &log, "/tmp/line-x"), next_line(&n, &log, "/tmp/line-y"));
    push_text(&n, &log, &format!("{start}{x}\n"), "x");
    push_text(&n, &log, &format!("{start}{y}\n"), "y");
    let there = n.cloud("two");
    fs::write(n.fx.root.join("readme.txt"), "x").unwrap();
    n.fx.commit_all("something else");
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    git(&there.root, &["fetch", "-q"]);
    let o = no_from(&there);
    assert!(o.stderr.contains("merge --ff-only") && !o.stderr.contains("head accept --quote"), "{}", o.all());
    there.human("Take the log.");
    let o = there.run(&TAKE, "");
    assert!(o.code == 2 && o.stderr.contains("merge --ff-only"), "{}", o.all());
    assert!(!there.state().join("log-told.json").exists());
    git(&there.root, &["merge", "-q", "--ff-only", "origin/main"]);
    let o = no_from(&there);
    assert!(o.stderr.contains("1 good line(s)"), "{}", o.all());
    // The words from before that say nothing to it.
    assert_eq!(there.run(&TAKE, "").code, 2);
    there.human("Take the log.");
    there.bf(&TAKE);
}

/// One log could be taken, and another one is brought back by a commit. That comes first, and nothing is offered.
#[test]
fn nothing_is_offered_while_a_commit_brings_another_log_back() {
    let n = net();
    n.fx.must(&["cleanup", "add", "copy", "/tmp/a", "--why", "a copy"]);
    n.sync();
    let p = n.fx.project();
    let ws = p.workspace_log_path();
    let start = fs::read_to_string(&ws).unwrap();
    let (x, y) = (next_line(&n, &ws, "/tmp/x"), next_line(&n, &ws, "/tmp/y"));
    push_text(&n, &ws, &format!("{start}{x}\n"), "x");
    push_text(&n, &ws, &format!("{start}{y}\n"), "y");
    let there = n.cloud("two");
    cut_last_line(&there.project().log_path());
    let o = no_from(&there);
    assert!(!o.stderr.contains("head accept --quote"), "{}", o.all());
    there.human("Take the logs.");
    assert_eq!(there.run(&["head", "accept", "--quote", "Take the logs"], "").code, 2);
    restore_as_told(&there, &o);
    let o = no_from(&there);
    assert!(o.stderr.contains("head accept --quote"), "{}", o.all());
    there.human("Take the logs.");
    there.bf(&["head", "accept", "--quote", "Take the logs"]);
}

/// A damaged line lies on both sides, and each side wrote on after it. Every printed step leads on to the next one.
#[test]
fn a_damaged_log_with_lines_on_both_sides_has_a_way_out() {
    let n = net();
    n.sync();
    let log = n.fx.project().log_path();
    let start = fs::read_to_string(&log).unwrap();
    let text = format!("{start}{}\n", next_line_after(&n, &start, "/tmp/bad"));
    let theirs = next_line_after(&n, &text, "/tmp/theirs");
    let mine = next_line_after(&n, &text, "/tmp/mine");
    let text = text.replace("/tmp/bad", "/tmp/changed");
    push_text(&n, &log, &text, "damaged");
    let there = n.cloud("two");
    fs::write(there.project().log_path(), format!("{text}{mine}\n")).unwrap();
    push_text(&n, &log, &format!("{text}{theirs}\n"), "theirs");
    git(&there.root, &["fetch", "-q"]);
    let o = no_from(&there);
    assert!(o.stderr.contains("1 good line(s) of older versions are not in it"), "{}", o.all());
    let take = |words: &str| {
        there.human(words);
        there.bf(&["head", "accept", "--quote", words])
    };
    let o = take("Take the logs.");
    assert!(o.stdout.contains("run `bf sync`"), "{}", o.all());
    // The sync does not throw the other side's line away, and its steps lead out.
    let o = there.run(&["sync"], "");
    assert!(o.code == 2 && !o.stderr.contains("no key"), "{}", o.all());
    run_printed_by(&there, &o, "restore");
    no_from(&there);
    take("Take the log.");
    there.sync();
    there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    let now = fs::read_to_string(there.project().log_path()).unwrap();
    assert!(now.contains("/tmp/theirs"), "{now}");
    n.cloud("three").bf(&["hooks", "add", "stop", "--reminder", "x"]);
}

/// Run the first commands that a "no" prints, all of them joined, as a person would.
fn run_printed(m: &Machine, o: &Out) {
    run_printed_by(m, o, "");
}

/// The same for the first commands that hold `part`.
pub fn run_printed_by(m: &Machine, o: &Out, part: &str) {
    let (code, said) = again(m, o, part);
    assert_eq!(code, 0, "{said}: {}", o.all());
}

/// The commands stopped at the look at the copy, and all they print is that the two files differ.
fn stops((code, said): (i32, String)) {
    assert_eq!((code, said.lines().count()), (1, 1), "{said}");
    assert!(said.contains("bf-kept-"), "{said}");
}

/// Run them, also when they were run before. Gives the code they end with and all that they print.
pub fn again(m: &Machine, o: &Out, part: &str) -> (i32, String) {
    let is_step = |w: &&str| w.starts_with("git -C") || w.starts_with("{ test -e ");
    let command = o.stderr.split('`').find(|w| is_step(w) && w.contains(part));
    let command = command.unwrap_or_else(|| panic!("no command: {}", o.all()));
    let done = std::process::Command::new("sh")
        .args(["-c", command])
        .envs([("GIT_AUTHOR_NAME", "T"), ("GIT_AUTHOR_EMAIL", "t@example.com")])
        .envs([("GIT_COMMITTER_NAME", "T"), ("GIT_COMMITTER_EMAIL", "t@example.com")])
        .current_dir(&m.root)
        .output()
        .unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    (done.status.code().unwrap(), said)
}

const STAYS: &str = "lacks these lines of the logs here";

/// A clone of the one branch a session works on lacks the state branch, and may lack older commits. The sync fetches what it
/// needs and joins the lines.
#[test]
fn a_sync_works_in_a_clone_of_one_branch() {
    let n = net();
    let work = n.cloud("work");
    git(&work.root, &["checkout", "-q", "-b", "work"]);
    work.bf(&["cleanup", "add", "copy", "/tmp/of-work", "--why", "x"]);
    git(&work.root, &["commit", "-q", "-am", "work"]);
    git(&work.root, &["push", "-q", "-u", "origin", "work"]);
    let url = format!("file://{}", n.tmp.path().join("bare.git").display());
    for (name, more) in [("one", &["--single-branch"][..]), ("short", &["--depth", "1"]), ("full", &[])] {
        let args = [&["clone", "-q", "-b", "work"], more, &[&url, name]].concat();
        git(n.tmp.path(), &args);
        let m = Machine {
            fx: &n.fx,
            root: n.tmp.path().join(name),
            base: n.tmp.path().join(format!("{name}-state")),
            key: n.fx.project().read_key(),
        };
        let mut o = m.run(&["sync"], "");
        // A new machine is made from the logs only once the clone holds the state branch, and says how it gets it.
        let steps = match name {
            "full" => 0,
            "one" => 1,
            _ => 2,
        };
        for _ in 0..steps {
            assert_eq!(o.code, 2, "{name}: {}", o.all());
            run_printed(&m, &o);
            o = m.run(&["sync"], "");
        }
        assert_eq!(o.code, 0, "{name}: {}", o.all());
        assert_eq!(at_the_remote(&n, "factory/log/events.jsonl").matches("/tmp/of-work").count(), 1, "{name}");
        m.bf(&["hooks", "add", "stop", "--reminder", "x"]);
    }
}

/// The state branch here holds lines that were not pushed. A machine without the key has nothing to carry, and is told only
/// of lines that the state branch lacks.
#[test]
fn a_reader_on_another_branch_is_told_what_the_state_branch_lacks() {
    let n = net();
    let m = n.first();
    for what in ["/tmp/a", "/tmp/b", "/tmp/c"] {
        m.bf(&["cleanup", "add", "copy", what, "--why", "x"]);
    }
    n.sync();
    let there = Machine { key: None, ..n.cloud("w") };
    git(&there.root, &["checkout", "-q", "-b", "work"]);
    let o = there.run(&["sync"], "");
    assert!(o.code == 2 && o.stderr.contains("work is checked out") && !o.stderr.contains(STAYS), "{}", o.all());
    let log = n.fx.project().log_path();
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, text.replace("/tmp/a", "/tmp/z")).unwrap();
    told_of_it(&m);
    m.human("Take the log.");
    m.bf(&TAKE);
    m.sync();
    git(&there.root, &["fetch", "-q"]);
    git(&there.root, &["branch", "-f", "main", "origin/main"]);
    let o = there.run(&["sync"], "");
    assert!(o.code == 2 && o.stderr.contains(STAYS), "{}", o.all());
    run_printed(&there, &o);
    there.bf(&["sync"]);
}

/// The way back of a joined log makes its commit on the remote's branch. A commit of this clone, on main or on another
/// branch, is not published with it, nothing is switched, and the lines written here go along with the next sync.
#[test]
fn the_way_back_of_a_joined_log_publishes_nothing_else() {
    for on in ["main", "work", "no branch"] {
        let n = net();
        let (log, whole, before) = joined(&n);
        push_text(&n, &log, &before, "from before the join, left there");
        let there = n.cloud("c");
        fs::write(there.root.join("private.txt"), "mine").unwrap();
        git(&there.root, &["add", "private.txt"]);
        git(&there.root, &["commit", "-q", "-m", "private"]);
        match on {
            "main" => {}
            "work" => drop(git(&there.root, &["checkout", "-q", "-b", "work"])),
            _ => drop(git(&there.root, &["checkout", "-q", "--detach"])),
        }
        let ws = there.project().workspace_log_path();
        let text = fs::read_to_string(&ws).unwrap();
        fs::write(&ws, format!("{text}{}\n", next_line(&n, &ws, "/tmp/ws-own"))).unwrap();
        let head = git(&there.root, &["rev-parse", "HEAD"]);
        let o = no_from(&there);
        run_printed(&there, &o);
        assert_eq!(git(&there.root, &["rev-parse", "HEAD"]), head, "{on}");
        let bare = n.tmp.path().join("bare.git");
        assert!(!git(&bare, &["ls-tree", "-r", "--name-only", "main"]).contains("private.txt"), "{on}");
        assert_eq!(at_the_remote(&n, "factory/log/events.jsonl").trim_end(), whole.trim_end(), "{on}");
        assert!(!git(&there.root, &["worktree", "list"]).contains("bf-back"), "{on}");
        there.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        if on == "no branch" {
            // The commit here is not on the remote: the sync changes nothing, and its printed way publishes the lines alone.
            let no = there.run(&["sync"], "");
            assert!(no.code == 2 && no.stderr.contains("private"), "{}", no.all());
            assert_eq!(git(&there.root, &["rev-parse", "HEAD"]), head, "{on}");
            run_printed(&there, &no);
            there.bf(&["sync"]);
        }
        if on == "main" {
            // The commit is on the state branch, and the sync stops over it until it is kept on a branch of its own.
            let no = there.run(&["sync"], "");
            assert!(no.code == 2 && no.stderr.contains("private.txt"), "{}", no.all());
            crate::sync_remote::run_printed(&there.root, &crate::sync_remote::printed(&no.stderr, "test ")[0]);
        }
        there.bf(&["sync"]);
        assert!(!git(&bare, &["ls-tree", "-r", "--name-only", "main"]).contains("private.txt"), "{on}");
        assert!(at_the_remote(&n, "factory/spaces/log/events.jsonl").contains("/tmp/ws-own"), "{on}");
    }
}

const OTHER: &str = "c4444444-4444-4444-8444-444444444444";

/// A command of another session on the same machine. Without a tie of its own it works on no intent.
fn by(m: &Machine, session: &str, args: &[&str], stdin: &str) -> Out {
    let base = m.base.to_string_lossy().to_string();
    let env = [
        ("BF_STATE_HOME", base.as_str()),
        ("BF_SESSION", session),
        ("BF_TEST_UNTIED", "1"),
    ];
    m.fx.bf_env(&m.root, args, stdin, &env)
}

fn says(m: &Machine, session: &str, words: &str) {
    let payload = json!({"session_id": session, "cwd": m.root,
        "hook_event_name": "UserPromptSubmit", "prompt": words});
    ok(by(m, session, &["human-turn"], &payload.to_string()));
}

/// Three lines in the intent's log that a test can change.
pub fn three_lines(m: &Machine) -> PathBuf {
    for w in ["/tmp/a", "/tmp/b", "/tmp/c"] {
        m.bf(&["cleanup", "add", "copy", w, "--why", "x"]);
    }
    m.fx.project().log_path()
}

fn change(log: &Path, from: &str, to: &str) {
    let text = fs::read_to_string(log).unwrap();
    assert!(text.contains(from));
    fs::write(log, text.replace(from, to)).unwrap();
}

/// A second intent with a session of its own.
pub fn second_intent(m: &Machine) {
    says(m, OTHER, "Please make an intent named second.");
    let args = ["intent", "new", "second", "--quote", "make an intent named second"];
    ok(by(m, OTHER, &args, ""));
}

pub const TAKEN: &str = "Take the log.";

/// What the human was told was about the log as it lay there. When it is changed again, it is told again.
#[test]
fn a_log_changed_again_after_it_was_told_is_not_taken_on_the_old_words() {
    for rebuilt in [false, true] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        change(&log, "/tmp/a", "/tmp/z");
        if rebuilt {
            lose_the_state(&m);
        }
        let said = m.run(&["hooks", "remove", "nope"], "").all();
        assert!(said.contains("line(s) 4 were not sealed"), "{said}");
        change(&log, "/tmp/c", "/tmp/y");
        let mut line = forged(&next_line(&n, &log, "MADE UP"));
        line["kind"] = json!("workspace.note");
        let text = fs::read_to_string(&log).unwrap();
        fs::write(&log, format!("{text}{line}\n")).unwrap();
        m.human(TAKEN);
        let no = m.run(&TAKE, "");
        assert_eq!(no.code, 2, "{}", no.all());
        assert!(no.stderr.contains("line(s) 4, 6 to 7 were not sealed"), "{}", no.all());
        m.human(TAKEN);
        m.bf(&TAKE);
        let taken = fs::read_to_string(&log).unwrap();
        assert!(taken.contains("4, 6 to 7 were not sealed"), "{taken}");
    }
}

/// A log whose file is gone is told as any other fault, with its lines, and the taking leaves a log that is there.
#[test]
fn a_log_whose_file_is_gone_is_told_and_then_taken() {
    for of_the_workspace in [false, true] {
        let n = net();
        let m = n.first();
        three_lines(&m);
        n.sync();
        let p = n.fx.project();
        let log = match of_the_workspace {
            true => p.workspace_log_path(),
            false => p.log_path(),
        };
        let lines = fs::read_to_string(&log).unwrap().lines().count();
        fs::remove_file(&log).unwrap();
        m.human(TAKEN);
        let no = m.run(&TAKE, "");
        assert_eq!(no.code, 2, "{}", no.all());
        for part in [
            format!("the file is gone, and it held {lines} line(s)"),
            format!("{lines} good line(s) of older versions are not in it: line(s) 1 to {lines}"),
        ] {
            assert!(no.stderr.contains(&part), "{part}: {}", no.all());
        }
        m.human(TAKEN);
        m.bf(&TAKE);
        let taken = fs::read_to_string(&log).unwrap();
        assert!(taken.contains("the file is gone"), "{taken}");
        m.bf(&["log", "--verify", "--all"]);
        m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
    }
}

/// The message waits in the spool while the workspace log is shorter than its head, and it counts from there.
#[test]
fn a_session_on_no_intent_takes_a_workspace_log_that_was_cut() {
    let n = net();
    let m = n.first();
    m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
    let log = n.fx.project().workspace_log_path();
    cut_last_line(&log);
    assert_eq!(by(&m, OTHER, &["status"], "").code, 2);
    says(&m, OTHER, TAKEN);
    let taken = by(&m, OTHER, &TAKE, "");
    assert_eq!(taken.code, 0, "{}", taken.all());
    let text = fs::read_to_string(&log).unwrap();
    assert_eq!(text.matches(TAKEN).count(), 1, "the message is in the log once: {text}");
    m.bf(&["log", "--verify", "--all"]);
}

/// Words count only in answer to what their own session was told.
#[test]
fn words_of_a_session_that_was_not_told_take_nothing() {
    let n = net();
    let m = n.first();
    second_intent(&m);
    m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
    says(&m, OTHER, TAKEN);
    ok(by(&m, OTHER, &["status"], ""));
    change(&n.fx.project().workspace_log_path(), "Read it.", "Read all.");
    m.bf(&["status"]);
    let no = by(&m, OTHER, &TAKE, "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(no.stderr.contains("before all of this was said"), "{}", no.all());
    // The refusal told it, so the next words of that session count.
    says(&m, OTHER, TAKEN);
    ok(by(&m, OTHER, &TAKE, ""));
}

/// The commands of a session whose own logs are right leave the note about another log alone.
#[test]
fn another_session_does_not_end_what_was_told() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    second_intent(&m);
    cut_last_line(&log);
    assert_eq!(m.run(&["status"], "").code, 2);
    ok(by(&m, OTHER, &["status"], ""));
    m.human(TAKEN);
    ok(by(&m, OTHER, &["status"], ""));
    m.bf(&TAKE);
    ok(by(&m, OTHER, &["status"], ""));
    assert!(!m.state().join("log-told.json").exists(), "the log is right again");
}

/// A clone that lacks older versions prints the fetch and no taking. After it the restore is printed, as in a full one.
#[test]
fn a_clone_without_older_versions_fetches_them_before_a_taking() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    n.sync();
    change(&log, "/tmp/a", "/tmp/z");
    n.fx.commit_all("changed");
    git(&n.fx.root, &["push", "-q", "origin", "main"]);
    let bare = n.tmp.path().join("bare.git");
    git(&bare, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", bare.display());
    for (name, how) in [("shallow", "--depth=1"), ("partial", "--filter=blob:none")] {
        git(n.tmp.path(), &["clone", "-q", how, &url, name]);
        let there = Machine {
            fx: &n.fx,
            root: n.tmp.path().join(name),
            base: n.tmp.path().join(format!("{name}-state")),
            key: n.fx.project().read_key(),
        };
        let no = no_from(&there);
        assert!(!no.stderr.contains("head accept"), "{}", no.all());
        there.human(TAKEN);
        assert_eq!(there.run(&TAKE, "").code, 2);
        run_printed(&there, &no);
        let no = no_from(&there);
        assert!(no.stderr.contains("restore --source="), "{name}: {}", no.all());
    }
}

/// Behind a new key no old line has a good seal. The lines that were cut are named all the same, and one answer is enough.
#[test]
fn a_log_that_was_cut_before_a_new_key_names_its_lines() {
    for lost in [false, true] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        n.sync();
        cut_last_line(&log);
        cut_last_line(&log);
        if lost {
            lose_the_state(&m);
        }
        fs::remove_file(m.state().join("key")).unwrap();
        let said = m.bf(&["init", "--new-key"]).all();
        assert!(said.contains("2 good line(s) of older versions are not in it: line(s) 5 to 6"), "{said}");
        m.human(TAKEN);
        m.bf(&TAKE);
        let taken = fs::read_to_string(&log).unwrap();
        assert!(taken.contains("line(s) 5 to 6"), "{taken}");
    }
}

/// What stands behind the last line break goes with a taking, so it is told before.
#[test]
fn a_last_line_without_its_end_is_told_before_the_taking() {
    for rebuilt in [false, true] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        change(&log, "/tmp/a", "/tmp/z");
        let text = fs::read_to_string(&log).unwrap();
        fs::write(&log, &text[..text.len() - 1]).unwrap();
        if rebuilt {
            lose_the_state(&m);
        }
        let said = m.run(&["hooks", "remove", "nope"], "").all();
        assert!(said.contains("behind the last line break"), "{said}");
        m.human(TAKEN);
        m.bf(&TAKE);
        let taken = fs::read_to_string(&log).unwrap();
        assert_eq!(taken.matches("/tmp/c").count(), 1, "its text is kept: {taken}");
    }
}

/// Each command that says a log does not verify tells all of it, so the first answer counts.
#[test]
fn every_command_that_calls_a_log_broken_tells_all_of_it() {
    let commands = [&["doctor"][..], &["log", "--verify"], &["log", "--verify", "--all"], &["status"]];
    for command in commands {
        for of_the_workspace in [false, true] {
            let n = net();
            let m = n.first();
            let mut log = three_lines(&m);
            if of_the_workspace {
                m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
                log = n.fx.project().workspace_log_path();
                change(&log, "Read it.", "Read all.");
            } else {
                change(&log, "/tmp/a", "/tmp/z");
            }
            let said = m.run(command, "").all();
            assert!(said.contains("Everything that is wrong"), "{command:?}: {said}");
            m.human(TAKEN);
            m.bf(&TAKE);
        }
    }
}

/// A byte that is no text in the first line is damage of the log and no sign of the old flow, whatever
/// the rest of the line says. The way back is printed.
#[test]
fn a_first_line_with_a_byte_that_is_no_text_is_damage_and_no_old_run() {
    for part in ["\"at\":\"", "\"kind\":\""] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        n.sync();
        let good = fs::read(&log).unwrap();
        let text = String::from_utf8(good.clone()).unwrap();
        let mut bad = good.clone();
        bad[text.find(part).unwrap() + part.len()] = 0xff;
        fs::write(&log, &bad).unwrap();
        for command in [&["status"][..], &["next"], &["doctor"], &["log", "--verify"]] {
            let said = m.run(command, "").all();
            assert!(!said.contains("oldrun") && !said.contains("earlier flow"), "{part} {command:?}: {said}");
        }
        m.human(TAKEN);
        let o = m.run(&TAKE, "");
        assert!(!o.all().contains("oldrun"), "{part}: {}", o.all());
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains("cannot be read. It says which flow"), "{}", o.all());
        run_printed(&m, &o);
        assert_eq!(fs::read(&log).unwrap(), good);
        m.bf(&["status"]);
    }
}

/// A first line that is no event of either flow is damage: every command names it, and none calls the log a run of the old
/// flow. Only a line that says so makes one.
#[test]
fn only_a_first_line_that_says_so_makes_an_old_run() {
    let behind = |first: &[u8], good: &str| {
        let rest = &good[good.find('\n').unwrap()..];
        [first, rest.as_bytes()].concat()
    };
    let half = |good: &str| good.as_bytes()[..good.find('\n').unwrap() / 2].to_vec();
    type Bad<'a> = &'a dyn Fn(&str) -> Vec<u8>;
    // Whether the line is there and cannot be read, so that a taking needs an older version of the log first.
    let rows: [(&str, bool, Bad); 10] = [
        ("an empty file", false, &|_| Vec::new()),
        ("blank lines", true, &|_| b"\n\n".to_vec()),
        ("zero bytes for a line", true, &|good| behind(&[0; 40], good)),
        ("zero bytes for the file", true, &|good| vec![0; good.len()]),
        ("half a line before the others", true, &|good| behind(&half(good), good)),
        ("half a line alone", true, &half),
        ("no JSON", true, &|good| behind(b"not json", good)),
        ("no event", true, &|good| behind(b"{\"seq\":1}", good)),
        ("a list", true, &|good| behind(b"[1]", good)),
        ("no text", true, &|good| behind(b"\xff\xfe", good)),
    ];
    for (name, is_unread, bad) in rows {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        n.sync();
        let good = fs::read_to_string(&log).unwrap();
        fs::write(&log, bad(&good)).unwrap();
        for command in [&["status"][..], &["next"], &["log", "--verify"], &["doctor"]] {
            let o = m.run(command, "");
            let said = o.all();
            assert!(!said.contains("oldrun") && !said.contains("earlier flow"), "{name} {command:?}: {said}");
            let is_named = ["does not verify", "chain", "shorter than it was", "cannot be read"];
            assert!(is_named.iter().any(|w| said.contains(w)), "{name} {command:?}: {said}");
            assert!(command == ["doctor"] || o.code != 0, "{name} {command:?}: {said}");
        }
        // The bytes stay as they are, whatever a command or a hook wants to write.
        m.human("One more word.");
        m.run(&["cleanup", "add", "copy", "/tmp/d", "--why", "x"], "");
        assert_eq!(fs::read(&log).unwrap(), bad(&good), "{name}");
        let said = m.run(&["intent", "list", "--all"], "").all();
        assert!(!said.contains("earlier flow"), "{name}: {said}");
        let said = m.run(&["oldrun", "list"], "").all();
        assert!(said.contains("There is no run started on the old flow"), "{name}: {said}");
        m.human(TAKEN);
        let o = m.run(&TAKE, "");
        assert!(!o.all().contains("oldrun"), "{name}: {}", o.all());
        if is_unread {
            assert_eq!(o.code, 2, "{name}: {}", o.all());
            assert!(o.all().contains("cannot be read. It says which flow"), "{name}: {}", o.all());
            run_printed(&m, &o);
            assert_eq!(fs::read_to_string(&log).unwrap(), good, "{name}");
            m.bf(&["status"]);
        }
    }
    // A whole line of either flow says which one it is.
    let old: Bad = &|good| behind(b"{\"seq\":1,\"prev\":\"\",\"kind\":\"project.init\",\"h\":\"00\"}", good);
    let new: Bad = &|good| good.as_bytes().to_vec();
    for (is_old, text) in [(true, old), (false, new)] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        let good = fs::read_to_string(&log).unwrap();
        fs::write(&log, text(&good)).unwrap();
        let said = m.run(&["status"], "").all();
        assert_eq!(said.contains("oldrun"), is_old, "{said}");
    }
}

/// Without its first line nothing says which flow a log belongs to. It is not called a run of the old flow, and the way
/// back is printed.
#[test]
fn a_log_whose_first_line_cannot_be_read_gets_the_way_back() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    n.sync();
    let good = fs::read_to_string(&log).unwrap();
    fs::write(&log, good.replacen('{', "", 1)).unwrap();
    m.human(TAKEN);
    let no = m.run(&TAKE, "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(!no.all().contains("oldrun"), "{}", no.all());
    assert_eq!(no.all().matches("cannot be read. It says which flow").count(), 1, "{}", no.all());
    run_printed(&m, &no);
    assert_eq!(fs::read_to_string(&log).unwrap(), good);
    m.bf(&["status"]);
}

/// After a restore that took a line out, the status names the copy that holds it, and only such a copy.
#[test]
fn the_status_names_the_copy_that_holds_the_lines_a_restore_took_out() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    n.sync();
    m.bf(&["cleanup", "add", "copy", "/tmp/not-sent", "--why", "x"]);
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, text.replacen('{', "", 1)).unwrap();
    m.human(TAKEN);
    run_printed(&m, &m.run(&TAKE, ""));
    let folder = m.root.join(".git");
    fs::write(folder.join("bf-kept-00000000-events.jsonl"), "{\"h\":\"another\"}\n").unwrap();
    // Every command says it, each time.
    let commands = [&["status"][..], &["status"], &["next"], &["log", "--verify"], &["decision", "list"]];
    let mut copy = String::new();
    for command in commands {
        let said = m.run(command, "").all();
        assert!(said.contains("the log is shorter than it was"), "{command:?}: {said}");
        let at = said.find("`.git/bf-kept-").unwrap_or_else(|| panic!("{command:?}: {said}"));
        copy = said[at + 6..].split('`').next().unwrap().to_string();
        assert!(!said.contains("0 line(s)"), "{said}");
        // The words can go into the log, so they name no folder of this machine.
        assert!(!said.contains(&format!("{}/.git/bf-kept-", m.root.display())), "{said}");
    }
    let held = fs::read_to_string(folder.join(&copy)).unwrap();
    assert!(held.contains("/tmp/not-sent"), "{held}");
    // git's own folder can lie elsewhere, here that of a workspace.
    fs::write(m.root.join("factory/workspace.toml"), "").unwrap();
    let elsewhere = n.tmp.path().join("the-git-folder");
    git(&m.root, &["init", "-q", "--separate-git-dir", elsewhere.to_str().unwrap()]);
    let said = m.run(&["status"], "").all();
    assert!(said.contains(&format!("`{copy}` in git's own folder")), "{said}");
    fs::remove_file(elsewhere.join(&copy)).unwrap();
    let said = m.run(&["status"], "").all();
    assert!(said.contains("the log is shorter than it was") && !said.contains("bf-kept-"), "{said}");
}

/// A copy that holds nothing more than the log brings nothing back, so it is not named.
#[test]
fn a_copy_that_holds_no_more_than_the_log_is_not_named() {
    for holds_more in [false, true] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        let text = fs::read_to_string(&log).unwrap();
        let mut lines: Vec<&str> = text.lines().collect();
        lines.remove(lines.len() - 2);
        let short = format!("{}\n", lines.join("\n"));
        fs::write(&log, &short).unwrap();
        let copy = m.root.join(".git/bf-kept-11111111-events.jsonl");
        fs::write(&copy, if holds_more { &text } else { &short }).unwrap();
        let said = m.run(&["status"], "").all();
        assert!(said.contains("the log is shorter than it was"), "{said}");
        assert_eq!(said.contains("bf-kept-11111111"), holds_more, "{said}");
        assert_eq!(said.contains("holds 1 line(s)"), holds_more, "{said}");
    }
}

/// A step that brings an older version back writes over lines that were not sent. Run as it is printed, it keeps them.
#[test]
fn no_printed_step_drops_a_line_that_was_not_sent() {
    for damage in ["first line", "edited", "another log"] {
        let n = net();
        let m = n.first();
        let log = three_lines(&m);
        n.sync();
        m.bf(&["cleanup", "add", "copy", "/tmp/not-sent", "--why", "x"]);
        let no = if damage == "first line" {
            let text = fs::read_to_string(&log).unwrap();
            fs::write(&log, text.replacen('{', "", 1)).unwrap();
            m.human(TAKEN);
            m.run(&TAKE, "")
        } else {
            lose_the_state(&m);
            match damage {
                "edited" => change(&log, "/tmp/a", "/tmp/z"),
                _ => change(&log, "intent.begun", "intent.bogus"),
            }
            m.run(&["hooks", "add", "stop", "--reminder", "x"], "")
        };
        assert_eq!(no.code, 2, "{damage}: {}", no.all());
        let before = fs::read_to_string(&log).unwrap();
        assert!(before.contains("/tmp/not-sent"));
        run_printed(&m, &no);
        let now = fs::read_to_string(&log).unwrap();
        assert!(!now.contains("/tmp/not-sent"), "{damage}: {}", no.all());
        assert_eq!(crate::sync_remote::kept_copies(&m.root), [&*before], "{damage}: {}", no.all());
        // Run once more, as somebody does who is not sure, it changes nothing, also when a new line came meanwhile.
        for new in ["", "{\"text\":\"a new line\"}\n"] {
            let later = format!("{now}{new}");
            fs::write(&log, &later).unwrap();
            stops(again(&m, &no, ""));
            assert_eq!(fs::read_to_string(&log).unwrap(), later, "{damage}");
            assert_eq!(crate::sync_remote::kept_copies(&m.root), [&*before], "{damage}");
        }
        // Nor does it go on from a copy that was cut short.
        fs::write(&log, &before).unwrap();
        let copies = fs::read_dir(m.root.join(".git")).unwrap().flatten().map(|e| e.path());
        let is_copy = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().starts_with("bf-kept-");
        let copy = copies.into_iter().find(is_copy).unwrap();
        fs::write(&copy, &before[..before.len() / 2]).unwrap();
        stops(again(&m, &no, ""));
        assert_eq!(fs::read_to_string(&log).unwrap(), before, "{damage}");
        assert!(no.all().contains("If `cmp` prints a line, the two files differ and it changed nothing"), "{}", no.all());
        fs::write(&log, &now).unwrap();
        // The state of this machine still knows of the line, and says so.
        if damage == "first line" {
            let o = m.run(&["log", "--verify"], "");
            assert!(o.all().contains("the log is shorter than it was"), "{}", o.all());
        } else {
            m.bf(&["hooks", "add", "stop", "--reminder", "x"]);
        }
    }
}

/// A taking takes the workspace log and one intent's, so after a new key only those two are told in full.
#[test]
fn a_new_key_tells_each_session_of_the_logs_that_it_takes() {
    let n = net();
    let m = n.first();
    second_intent(&m);
    fs::remove_file(m.state().join("key")).unwrap();
    let said = m.bf(&["init", "--new-key"]).all();
    let told = said.lines().find(|l| l.starts_with("Everything that is wrong")).unwrap();
    assert!(!told.contains("intents/second"), "{told}");
    let others = "each in a session that works on its own intent: factory/spaces/default/intents/second/log/events.jsonl.";
    assert!(said.contains(others), "{said}");
    m.human(TAKEN);
    m.bf(&TAKE);
    says(&m, OTHER, TAKEN);
    let no = by(&m, OTHER, &TAKE, "");
    assert_eq!(no.code, 2, "that session was not told: {}", no.all());
    says(&m, OTHER, TAKEN);
    ok(by(&m, OTHER, &TAKE, ""));
    m.bf(&["log", "--verify", "--all"]);
}

fn sh(m: &Machine, command: &str) {
    let done = std::process::Command::new("sh")
        .args(["-c", command])
        .current_dir(&m.root)
        .output()
        .unwrap();
    let _ = done;
}

fn at_the_remote(n: &Net, log: &str) -> String {
    git(&n.tmp.path().join("bare.git"), &["show", &format!("main:{log}")])
}

/// A machine that works on a branch of its own gives no line up: the sync joins its lines into the state branch from there,
/// each once, and both machines and a new one go on.
#[test]
fn a_sync_carries_the_lines_of_the_logs_from_another_branch() {
    for how in ["committed", "not committed", "no branch"] {
        let n = net();
        let there = n.cloud("there");
        there.bf(&["status"]);
        match how {
            "no branch" => git(&there.root, &["checkout", "-q", "--detach"]),
            _ => git(&there.root, &["checkout", "-q", "-b", "work"]),
        };
        there.human("Please keep these words.");
        there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "x"]);
        fs::write(there.root.join("private.txt"), "mine").unwrap();
        git(&there.root, &["add", "private.txt"]);
        if how == "committed" {
            git(&there.root, &["commit", "-q", "-am", "work"]);
        }
        let head = git(&there.root, &["rev-parse", "HEAD"]);
        n.first().bf(&["cleanup", "add", "copy", "/tmp/first", "--why", "x"]);
        n.sync();
        let said = there.bf(&["sync"]).stdout;
        assert!(said.contains("only the lines of the logs went to main"), "{how}: {said}");
        assert_eq!(git(&there.root, &["rev-parse", "HEAD"]), head, "{how}: nothing is committed here");
        let log = "factory/log/events.jsonl";
        let whole = at_the_remote(&n, log);
        for words in ["Please keep these words.", "\"/tmp/there\"", "\"/tmp/first\""] {
            assert_eq!(whole.matches(words).count(), 1, "{how}: {words}: {whole}");
        }
        assert_eq!(fs::read_to_string(there.root.join(log)).unwrap().trim_end(), whole.trim_end());
        let files = git(&n.tmp.path().join("bare.git"), &["ls-tree", "-r", "--name-only", "main"]);
        assert!(!files.contains("private.txt"), "{how}: {files}");
        // It goes on where it is, and a second sync has nothing to send.
        there.bf(&["log", "--verify", "--all"]);
        let tip = git(&n.tmp.path().join("bare.git"), &["rev-parse", "main"]);
        there.bf(&["sync"]);
        assert_eq!(git(&n.tmp.path().join("bare.git"), &["rev-parse", "main"]), tip, "{how}");
        there.bf(&["cleanup", "add", "copy", "/tmp/next", "--why", "x"]);
        there.bf(&["sync"]);
        let whole = at_the_remote(&n, log);
        assert_eq!(whole.matches("\"/tmp/there\"").count(), 1, "{how}: {whole}");
        assert_eq!(whole.matches("\"/tmp/next\"").count(), 1, "{how}: {whole}");
        n.sync();
        n.first().bf(&["log", "--verify", "--all"]);
        n.cloud("later").bf(&["hooks", "add", "stop", "--reminder", "x"]);
    }
}

/// After the sync the state branch of the clone holds the lines, so a switch to it is no way into a short log.
#[test]
fn a_switch_after_such_a_sync_leaves_a_log_that_works() {
    let n = net();
    let there = n.cloud("there");
    there.bf(&["status"]);
    git(&there.root, &["checkout", "-q", "-b", "work"]);
    there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "x"]);
    git(&there.root, &["commit", "-q", "-am", "work"]);
    there.bf(&["sync"]);
    git(&there.root, &["switch", "-q", "main"]);
    there.bf(&["cleanup", "add", "copy", "/tmp/next", "--why", "x"]);
    there.bf(&["log", "--verify", "--all"]);
    there.bf(&["sync"]);
}

/// The checks are those of a waiting branch: a line with no good seal goes nowhere, and neither does a log that was cut.
#[test]
fn a_sync_from_another_branch_carries_no_bad_line_and_no_short_log() {
    for cut in [false, true] {
        let n = net();
        let there = n.cloud("there");
        there.bf(&["status"]);
        git(&there.root, &["checkout", "-q", "-b", "work"]);
        there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "x"]);
        let log = there.root.join("factory/log/events.jsonl");
        match cut {
            true => {
                cut_last_line(&log);
            }
            false => change(&log, "/tmp/there", "/tmp/forged"),
        }
        let tip = git(&n.tmp.path().join("bare.git"), &["rev-parse", "main"]);
        let before = fs::read_to_string(&log).unwrap();
        let no = there.run(&["sync"], "");
        assert_eq!(no.code, 2, "{}", no.all());
        assert_eq!(git(&n.tmp.path().join("bare.git"), &["rev-parse", "main"]), tip);
        assert_eq!(fs::read_to_string(&log).unwrap(), before);
    }
}

/// The joined log is written over the one here, so a log whose lines cannot go along stops the sync before that. Once it is
/// mended its lines go, and a file that was moved away gives its place to the remote's.
fn a_sync_writes_over_no_such_log(part: Part) {
    let own = "factory/log/events.jsonl";
    let second = "factory/spaces/default/intents/second/log/events.jsonl";
    for (path, how) in part.cells([(own, "first line"), (own, "no text"), (second, "a file"), (second, "a loop"), (own, "no break"), (second, "no break"), (own, "no text, no break"), (second, "no text, no break"), (second, "a new line, no break")]) {
        let n = net();
        let there = n.cloud("there");
        there.bf(&["status"]);
        git(&there.root, &["checkout", "-q", "-b", "work"]);
        there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "x"]);
        second_intent(&n.first());
        n.first().bf(&["cleanup", "add", "copy", "/tmp/first", "--why", "x"]);
        n.sync();
        let log = there.root.join(path);
        let good = fs::read(&log).unwrap_or_default();
        let mut bad = good.clone();
        fs::create_dir_all(log.parent().unwrap()).unwrap();
        match how {
            "first line" => bad[0] = b'x',
            "no text" => bad.insert(2, 0xff),
            "no break" => bad = b"{\"kind\":\"My own text".to_vec(),
            "no text, no break" => bad = b"{\"kind\":\"My own \xfftext".to_vec(),
            "a new line, no break" => bad = b"{\"kind\":\"intent.begun\",\"at\":\"\xff\"}".to_vec(),
            _ => bad = b"My own text.\n".to_vec(),
        }
        match how {
            "a loop" => std::os::unix::fs::symlink(&log, &log).unwrap(),
            _ => fs::write(&log, &bad).unwrap(),
        }
        let tip = git(&n.tmp.path().join("bare.git"), &["rev-parse", "main"]);
        let no = there.run(&["sync"], "");
        assert_eq!(no.code, 2, "{how}: {}", no.all());
        assert!(no.stderr.contains(path), "{how}: {}", no.all());
        assert_eq!(git(&n.tmp.path().join("bare.git"), &["rev-parse", "main"]), tip);
        match how {
            "a loop" => assert!(fs::symlink_metadata(&log).unwrap().is_symlink()),
            _ => assert_eq!(fs::read(&log).unwrap(), bad, "{how}"),
        }
        match path == own {
            true => fs::write(&log, &good).unwrap(),
            false => fs::remove_file(&log).unwrap(),
        }
        there.bf(&["sync"]);
        there.bf(&["log", "--verify", "--all"]);
        assert_eq!(at_the_remote(&n, own).matches("\"/tmp/there\"").count(), 1, "{how}");
        assert_eq!(fs::read_to_string(&log).unwrap().trim_end(), at_the_remote(&n, path).trim_end());
    }
}

in_parts! {
    a_sync_from_another_branch_writes_over_no_log_that_it_cannot_carry [a b c] => a_sync_writes_over_no_such_log;
}

/// The other files of the factory stay on the branch, and the report names them.
#[test]
fn a_sync_from_another_branch_names_the_files_it_does_not_carry() {
    let n = net();
    let there = n.cloud("there");
    there.bf(&["status"]);
    git(&there.root, &["checkout", "-q", "-b", "work"]);
    there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "x"]);
    let design = there.project().records_dir().join("design.md");
    let text = fs::read_to_string(&design).unwrap();
    fs::write(&design, format!("{text}\nMore.\n")).unwrap();
    let said = there.bf(&["sync"]).stdout;
    assert!(said.contains("They were not carried: factory/records/design.md."), "{said}");
    assert!(fs::read_to_string(&design).unwrap().ends_with("More.\n"));
}

/// A name from the configuration, which nobody sealed, is one word of a printed command, or in none.
#[test]
fn a_name_of_a_branch_is_quoted_in_a_printed_command() {
    let n = net();
    let there = n.cloud("there");
    let config = there.root.join("factory/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    for name in ["main;touch${IFS}pwned", "main;touch pwned", "--detach"] {
        for state in [false, true] {
            fs::write(&config, &text).unwrap();
            if state {
                there.bf(&["status"]);
            }
            fs::write(&config, text.replace("\"main\"", &format!("\"{name}\""))).unwrap();
            for args in [&["sync"][..], &["hooks", "add", "stop", "--reminder", "x"]] {
                let o = there.run(args, "");
                for command in o.stderr.split('`').filter(|w| w.starts_with("git ")) {
                    sh(&there, command);
                }
                assert!(!there.root.join("pwned").exists(), "{name}: {}", o.all());
                assert!(!o.stderr.contains("switch --detach"), "{name}: {}", o.all());
            }
            lose_the_state(&there);
        }
    }
}

/// With no state branch named and none checked out, the "no" asks for the name. A command would lead to a branch that the
/// next sync takes for the state branch.
#[test]
fn a_sync_on_no_branch_asks_for_the_name_and_prints_no_command() {
    let n = net_with(false);
    let there = n.cloud("there");
    there.bf(&["status"]);
    git(&there.root, &["checkout", "-q", "--detach"]);
    there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "x"]);
    let no = there.run(&["sync"], "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert!(no.stderr.contains("Ask the human which branch"), "{}", no.all());
    assert!(!no.stderr.contains("git -C"), "{}", no.all());
    let number = there.intent_lines().len();
    assert!(no.stderr.contains(&format!("line(s) {number} of factory/log/")), "{}", no.all());
    // With the name the lines go from where they are.
    let config = there.root.join("factory/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("state_branch = \"main\"\n{text}")).unwrap();
    there.bf(&["sync"]);
    assert!(at_the_remote(&n, "factory/log/events.jsonl").contains("/tmp/there"));
}

/// The clone stands on an old branch while the remote's log is the one that the human took. The way on brings that one
/// here, and nothing goes to the remote.
#[test]
fn the_way_back_of_a_moved_log_never_undoes_a_taking_at_the_remote() {
    for take in [false, true] {
        let n = net();
        let m = n.first();
        m.bf(&["cleanup", "add", "copy", "/tmp/early", "--why", "x"]);
        n.sync();
        let (log, whole, before) = joined(&n);
        git(&m.root, &["checkout", "-q", "-b", "work"]);
        fs::write(&log, &before).unwrap();
        n.fx.commit_all("work");
        git(&m.root, &["push", "-q", "origin", "work"]);
        git(&m.root, &["checkout", "-q", "main"]);
        if take {
            m.bf(&["status"]);
            fs::write(&log, whole.replace("/tmp/early", "/tmp/zarly")).unwrap();
            told_of_it(&m);
            m.human(TAKEN);
            m.bf(&TAKE);
            m.sync();
            m.bf(&["cleanup", "add", "copy", "/tmp/later", "--why", "x"]);
        }
        m.sync();
        let there = n.cloud("there");
        git(&there.root, &["checkout", "-q", "work"]);
        let tip = git(&n.tmp.path().join("bare.git"), &["rev-parse", "main"]);
        for _ in 0..3 {
            let o = there.run(&["hooks", "add", "stop", "--reminder", "x"], "");
            assert!(!o.all().contains("Somebody put an older log"), "take {take}: {}", o.all());
            if o.code == 0 {
                break;
            }
            run_printed(&there, &o);
        }
        there.bf(&["log", "--verify", "--all"]);
        assert_eq!(git(&n.tmp.path().join("bare.git"), &["rev-parse", "main"]), tip, "take {take}");
    }
}

/// A switch to a branch from before the last sync brings an older form of the logs here. The remote holds all of their
/// lines, so a sync brings the newer form back, and the machine goes on.
#[test]
fn a_sync_brings_the_logs_back_after_a_switch_to_an_older_branch() {
    let n = net();
    let there = n.cloud("there");
    there.bf(&["status"]);
    git(&there.root, &["checkout", "-q", "-b", "work"]);
    there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "x"]);
    git(&there.root, &["commit", "-q", "-am", "work"]);
    n.first().bf(&["cleanup", "add", "copy", "/tmp/first", "--why", "x"]);
    n.sync();
    there.bf(&["sync"]);
    git(&there.root, &["restore", "--", "factory"]);
    let no = there.run(&["cleanup", "add", "copy", "/tmp/next", "--why", "x"], "");
    assert_eq!(no.code, 2, "{}", no.all());
    there.bf(&["sync"]);
    there.bf(&["cleanup", "add", "copy", "/tmp/next", "--why", "x"]);
    there.bf(&["log", "--verify", "--all"]);
    there.bf(&["sync"]);
    let whole = at_the_remote(&n, "factory/log/events.jsonl");
    for words in ["\"/tmp/there\"", "\"/tmp/first\"", "\"/tmp/next\""] {
        assert_eq!(whole.matches(words).count(), 1, "{words}: {whole}");
    }
}

/// Its messages lie in the workspace log. With the intent named on the command they take that intent's log too, once they
/// answer what this session was told.
#[test]
fn a_session_on_no_intent_takes_the_log_of_the_intent_it_names() {
    for of_the_workspace in [true, false] {
        let n = net();
        let m = n.first();
        let mut log = three_lines(&m);
        m.bf(&["hooks", "add", "stop", "--reminder", "Read it."]);
        if of_the_workspace {
            log = n.fx.project().workspace_log_path();
        }
        cut_last_line(&log);
        let take = ["head", "accept", "--intent", "first", "--quote", "Take the log"];
        says(&m, OTHER, TAKEN);
        let no = by(&m, OTHER, &take, "");
        assert!(no.code == 2 && no.stderr.contains("before all of this was said"), "{}", no.all());
        says(&m, OTHER, TAKEN);
        ok(by(&m, OTHER, &take, ""));
        m.bf(&["log", "--verify", "--all"]);
    }
}

fn try_to_approve(m: &Machine) -> Out {
    m.run(&["gate", "approve", "plan", "--quote", "I approve the plan"], "")
}

fn ask_for_the_plan(m: &Machine) {
    m.bf(&["gate", "open", "plan", "--kind", "design"]);
    m.bf(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
}

/// The older form of a joined log comes back at the remote once more, after the joined one did. A word that a join had put
/// behind a gate, which it never saw, does not get before that mark is lost.
#[test]
fn an_older_form_that_comes_back_twice_makes_no_old_word_approve() {
    let n = net();
    let (a, b, working) = (n.cloud("a"), n.cloud("b"), n.cloud("working"));
    [&a, &b, &working].iter().for_each(|m| drop(m.bf(&["status"])));
    a.human("Yes, I approve the plan.");
    a.bf(&["sync"]);
    ask_for_the_plan(&b);
    let before = fs::read_to_string(b.project().log_path()).unwrap();
    b.bf(&["sync"]);
    assert_ne!(try_to_approve(&b).code, 0, "the word is older than the gate");
    let log = n.fx.project().log_path();
    git(&n.fx.root, &["pull", "-q", "--ff-only", "origin", "main"]);
    push_text(&n, &log, &before, "the older form");
    let there = n.cloud("there");
    run_printed(&there, &no_from(&there));
    there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "x"]);
    git(&n.fx.root, &["pull", "-q", "--ff-only", "origin", "main"]);
    push_text(&n, &log, &before, "the older form again");
    working.run(&["sync"], "");
    working.run(&["cleanup", "add", "copy", "/tmp/working", "--why", "x"], "");
    working.run(&["sync"], "");
    there.run(&["sync"], "");
    for m in [&there, &working, &b] {
        assert_ne!(try_to_approve(m).code, 0);
    }
}

/// Somebody without the key puts a copy of a good line before the first one. The log then begins as one of the old flow, and
/// no machine may take it in for that.
#[test]
fn a_copied_line_before_the_first_one_reaches_no_working_machine() {
    let n = net();
    let m = n.first();
    let log = three_lines(&m);
    n.sync();
    let good = fs::read_to_string(&log).unwrap();
    let second = good.lines().nth(1).unwrap();
    let there = n.cloud("there");
    there.bf(&["status"]);
    push_text(&n, &log, &format!("{second}\n{good}"), "a copied line");
    let no = there.run(&["sync"], "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert_eq!(fs::read_to_string(there.project().log_path()).unwrap(), good);
    there.bf(&["cleanup", "add", "copy", "/tmp/y", "--why", "y"]);
    push_text(&n, &log, &good, "put back");
    there.bf(&["sync"]);
    there.bf(&["log", "--verify", "--all"]);
}

/// A machine that wrote nothing of its own took the older form in. When the joined one comes back it follows, and works on.
#[test]
fn a_machine_that_only_follows_works_on_after_a_joined_log_came_back() {
    let n = net();
    let there = n.cloud("there");
    there.bf(&["status"]);
    let (log, whole, before) = joined(&n);
    push_text(&n, &log, &before, "from before the join, left there");
    there.bf(&["sync"]);
    let new = n.cloud("new");
    run_printed(&new, &no_from(&new));
    there.bf(&["sync"]);
    assert_eq!(fs::read_to_string(there.project().log_path()).unwrap(), whole);
    there.bf(&["log", "--verify", "--all"]);
    there.bf(&["cleanup", "add", "copy", "/tmp/z", "--why", "z"]);
    there.bf(&["sync"]);
}

/// A taking seals every line anew, but it makes no word of the human of one that had no good seal, or that is a copy of an
/// older word. The human is told which lines those are. A real word is no answer to a made-up gate before it.
#[test]
fn a_taking_makes_no_word_of_the_human() {
    for (how, rebuilt) in [("made up", false), ("made up", true), ("copied", false), ("copied", true)] {
        let n = net();
        let m = n.first();
        m.human("Yes, I approve the plan.");
        ask_for_the_plan(&m);
        n.sync();
        let log = n.fx.project().log_path();
        let good = fs::read_to_string(&log).unwrap();
        let word = good.lines().find(|l| l.contains("I approve the plan")).unwrap();
        let line = match how {
            "copied" => word.to_string(),
            _ => {
                let last: Value = serde_json::from_str(good.lines().last().unwrap()).unwrap();
                let mut e: Value = serde_json::from_str(word).unwrap();
                e["seq"] = json!(last["seq"].as_u64().unwrap() + 1);
                e["prev"] = last["h"].clone();
                e["at"] = last["at"].clone();
                e["h"] = json!("0".repeat(64));
                e.to_string()
            }
        };
        fs::write(&log, format!("{good}{line}\n")).unwrap();
        if rebuilt {
            lose_the_state(&m);
        }
        let number = good.lines().count() + 1;
        let said = [m.run(&["status"], ""), m.run(&["hooks", "remove", "nope"], "")].map(|o| o.all()).concat();
        assert!(said.contains(&format!("count for nothing: {number} (human.turn)")), "{how} {rebuilt}: {said}");
        m.human(TAKEN);
        m.bf(&TAKE);
        let o = try_to_approve(&m);
        assert_ne!(o.code, 0, "{how} {rebuilt}: {}", o.all());
        m.bf(&["log", "--verify", "--all"]);
        // The human's own word after it counts.
        m.human("Yes, I approve the plan.");
        ok(try_to_approve(&m));
    }
}

/// Lines name each other by their numbers. A taking keeps the number of every good line, whatever was put between them or
/// was lost, so an old word still knows of no gate that it never saw, and a given approval stays.
fn a_taking_keeps_what_is_said(approved: bool) {
    for how in ["put in", "unreadable", "nothing"] {
        let n = net();
        n.first().bf(&["cleanup", "add", "copy", "/tmp/q", "--why", "q"]);
        n.sync();
        let (a, b) = (n.cloud("a"), n.cloud("b"));
        [&a, &b].iter().for_each(|m| drop(m.bf(&["status"])));
        ask_for_the_plan(&a);
        if approved {
            a.human("Yes, I approve the plan.");
            ok(try_to_approve(&a));
        }
        a.bf(&["sync"]);
        let m = match approved {
            true => &a,
            false => {
                b.human("Yes, I approve the plan.");
                b.bf(&["sync"]);
                &b
            }
        };
        let log = m.project().log_path();
        let good = fs::read_to_string(&log).unwrap();
        let mut lines: Vec<String> = good.lines().map(str::to_string).collect();
        match how {
            "put in" => {
                let mut e = forged(&serde_json::from_str(&lines[1]).unwrap());
                e["kind"] = json!("cleanup.stays");
                (0..2).for_each(|_| lines.insert(2, e.to_string()));
            }
            "unreadable" => lines[2].insert(0, '{'),
            _ => {}
        }
        fs::write(&log, lines.join("\n") + "\n").unwrap();
        if how != "nothing" {
            m.run(&["status"], "");
            m.run(&["hooks", "remove", "nope"], "");
            m.human(TAKEN);
            m.bf(&TAKE);
        }
        let gates = m.bf(&["gate", "list"]).stdout;
        assert_eq!(gates.contains("waiting for the human's word"), !approved, "{how}: {gates}");
        if !approved {
            let o = try_to_approve(m);
            assert_ne!(o.code, 0, "{how}: {}", o.all());
            m.human("Yes, I approve the plan.");
            ok(try_to_approve(m));
        }
        m.bf(&["log", "--verify", "--all"]);
        // Each good line is there under its own number.
        let now = m.intent_lines();
        for (line, was) in good.lines().enumerate().filter(|(i, _)| *i != 2) {
            let was: Value = serde_json::from_str(was).unwrap();
            assert_eq!(now[line]["kind"], was["kind"], "{how}: line {}", line + 1);
        }
    }
}

#[test]
fn a_taking_keeps_what_the_lines_say_of_an_approved_plan() {
    a_taking_keeps_what_is_said(true);
}

#[test]
fn a_taking_keeps_what_the_lines_say_of_a_plan_that_waits() {
    a_taking_keeps_what_is_said(false);
}

/// Whatever a line without a good seal gives, a session that may set rules or a proof of the work, a taking gives it no
/// seal. The human is told the kind of the line, and the log keeps what it said.
fn a_taking_gives_no_right_to(of_the_workspace: bool, kinds: &[&str]) {
    for &kind in kinds {
        for rebuilt in [false, true] {
            let n = net();
            let m = n.first();
            let p = n.fx.project();
            let log = match of_the_workspace {
                true => p.workspace_log_path(),
                false => p.log_path(),
            };
            let mut line = forged(&next_line(&n, &log, "x"));
            line["kind"] = json!(kind);
            line["session"] = json!(OTHER);
            let text = fs::read_to_string(&log).unwrap();
            fs::write(&log, format!("{text}{line}\n")).unwrap();
            if rebuilt {
                lose_the_state(&m);
            }
            let said = [m.run(&["status"], ""), m.run(&["gate", "open", "x", "--kind", "design"], "")];
            let said = said.map(|o| o.all()).concat();
            assert!(said.contains("count for nothing"), "{kind} {rebuilt}: {said}");
            assert!(!said.contains("a.kind.of.nobody"), "{said}");
            m.human(TAKEN);
            m.bf(&TAKE);
            let now = fs::read_to_string(&log).unwrap();
            let all: Vec<Value> = now.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
            assert!(all.iter().all(|e| e["kind"] != kind || e["session"] != OTHER), "{kind}: {now}");
            let kept = all.iter().filter_map(|e| e["unsealed"].as_array()).flatten();
            assert!(kept.filter_map(Value::as_str).any(|l| l.contains(kind)), "{kind}: {now}");
            m.bf(&["log", "--verify", "--all"]);
        }
    }
}

#[test]
fn a_taking_gives_no_right_to_a_made_up_line_of_the_workspace() {
    a_taking_gives_no_right_to(true, &["hook.setter.added", "session.switched"]);
}

#[test]
fn a_taking_gives_no_right_to_a_made_up_line_of_an_intent() {
    let kinds = ["verify.recorded", "word.recorded", "judge.verdict.given", "a.kind.of.nobody"];
    a_taking_gives_no_right_to(false, &kinds);
}

/// A line that says that a space or an intent was made stays at a taking, because the log could not be read without it. It
/// brings its name and nothing else, and the human is told its kind.
#[test]
fn a_taking_keeps_only_the_name_on_a_line_that_nobody_sealed() {
    for rebuilt in [false, true] {
        let n = net();
        let m = n.first();
        let p = n.fx.project();
        let log = p.workspace_log_path();
        let base = next_line(&n, &log, "x")["seq"].as_u64().unwrap();
        let made = |i: u64, kind: &str, more: Value| {
            let mut line = forged(&next_line(&n, &log, "x"));
            (line["seq"], line["kind"]) = (json!(base + i), json!(kind));
            for (k, v) in more.as_object().unwrap() {
                line[k] = v.clone();
            }
            line
        };
        let hashes = json!({"rules/organisation.md": "ab".repeat(32)});
        let lines = [
            made(0, "space.created", json!({"space": "default", "hashes": hashes, "sizes": {"rules/organisation.md": 5}})),
            made(1, "space.created", json!({"space": "../out", "hashes": {}})),
            made(2, "intent.created", json!({"space": "default", "intent": "made-up", "main": {"app": "ff"}, "turn": 1})),
            made(3, "project.init", json!({"project": "other"})),
        ];
        let mut text = fs::read_to_string(&log).unwrap();
        lines.iter().for_each(|l| text.push_str(&format!("{l}\n")));
        fs::write(&log, &text).unwrap();
        if rebuilt {
            lose_the_state(&m);
        }
        let said = [m.run(&["status"], ""), m.run(&["gate", "open", "x", "--kind", "design"], "")];
        let said = said.map(|o| o.all()).concat();
        let stay = format!("nothing else of them, no accepted text either: {} (intent.created), {base} (space.created)", base + 2);
        assert!(said.contains(&stay), "{rebuilt}: {said}");
        let out = format!("count for nothing: {} (project.init), {} (space.created)", base + 3, base + 1);
        assert!(said.contains(&out), "{rebuilt}: {said}");
        m.human(TAKEN);
        m.bf(&TAKE);
        let now = fs::read_to_string(&log).unwrap();
        let all: Vec<Value> = now.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let keys = |kind: &str| -> Vec<Vec<String>> {
            let own = ["_in", "at", "h", "kind", "prev", "seq"];
            let of = all.iter().filter(|e| e["kind"] == kind && e["seq"].as_u64() >= Some(base));
            of.map(|e| e.as_object().unwrap().keys().filter(|k| !own.contains(&k.as_str())).cloned().collect()).collect()
        };
        assert_eq!(keys("space.created"), [vec!["space"]], "{now}");
        assert_eq!(keys("intent.created"), [vec!["intent", "space"]], "{now}");
        assert!(keys("project.init").is_empty(), "{now}");
        m.bf(&["log", "--verify", "--all"]);
    }
}

/// The first line of a damaged log says what log it is and how strict the judge was. It accepts nothing.
#[test]
fn a_first_line_that_nobody_sealed_keeps_what_the_log_is() {
    for (mode, kept) in [("strict", true), ("normal", false)] {
        let n = net();
        let m = n.first();
        let log = n.fx.project().log_path();
        let text = fs::read_to_string(&log).unwrap();
        let (first, rest) = text.split_once('\n').unwrap();
        let mut first: Value = serde_json::from_str(first).unwrap();
        (first["judge_mode"], first["more"]) = (json!(mode), json!("made up"));
        fs::write(&log, format!("{first}\n{rest}")).unwrap();
        let said = [m.run(&["status"], ""), m.run(&["hooks", "remove", "nope"], "")].map(|o| o.all()).concat();
        assert!(said.contains("no accepted text either: 1 (intent.begun)"), "{said}");
        m.human(TAKEN);
        m.bf(&TAKE);
        let first = m.intent_lines()[0].clone();
        assert_eq!((&first["kind"], &first["format"]), (&json!("intent.begun"), &json!(1)), "{first}");
        assert_eq!(first["judge_mode"] == "strict", kept, "{first}");
        assert!(first["more"].is_null() && (kept || first["judge_mode"].is_null()), "{first}");
        m.bf(&["log", "--verify", "--all"]);
    }
}

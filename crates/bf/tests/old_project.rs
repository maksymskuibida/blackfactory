//! A project made by the engine as it was before the new engine: the fixture in
//! `tests/fixtures/old_project/` (the project folder and the engine's state folder beside it).
//! Beside it, `old_project_flight` holds a unit in flight in the middle of a wave and `old_project_fix`
//! a checkpoint whose review filed a high finding; each keeps the outputs the old engine printed
//! (`stored/`) and its repository as a bundle. The tests prove that the new engine reads each as the
//! first intent of the default space, rewrites no file by reading, prints every field the old engine
//! printed, lands the unit in flight where the old engine put it, and builds a second intent beside it.

mod common;
use common::*;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::TempDir;

/// The seconds a minute after the last event of the fixture's log.
fn fixture_clock(src: &Path) -> String {
    let log = fs::read_to_string(src.join("project/factory/log/events.jsonl")).unwrap();
    let last: serde_json::Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    (bf::util::parse_rfc3339(last["at"].as_str().unwrap()) + 60).to_string()
}

/// The path of every file below `dir` (relative, with `/`) and its SHA-256, in path order.
pub fn hash_tree(dir: &Path) -> BTreeMap<String, String> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel = p
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, bf::util::sha256_file(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// The fixture as shipped in the repository.
pub fn old_project_fixture() -> PathBuf {
    fixture("old_project")
}

/// A copy of the fixture in a temporary folder: the project and the engine's state folder.
pub struct OldProject {
    _tmp: TempDir,
    /// The copy of the project (`factory/` and the files beside it).
    pub root: PathBuf,
    /// The copy of the state folder, given to the engine as `BF_STATE_HOME`.
    pub state_base: PathBuf,
    fixture: PathBuf,
    /// The clock the engine is told (`BF_TEST_NOW`): a minute after the last event of the fixture's
    /// log, so a unit in flight is not idle for the limit of its policy however old the fixture is.
    now: String,
}

impl OldProject {
    pub fn copy() -> OldProject {
        OldProject::copy_of("old_project")
    }

    /// A copy of the fixture folder `name`. A fixture that holds a `repo.bundle` gets its git
    /// repository back: the branches the old engine made, with the names and the commits it gave them
    /// (the project's own `.git` is not kept in the fixture, a repository cannot nest in one).
    pub fn copy_of(name: &str) -> OldProject {
        let tmp = TempDir::new().unwrap();
        let base = fs::canonicalize(tmp.path()).unwrap();
        let src = fixture(name);
        for part in ["project", "state"] {
            let st = Command::new("cp")
                .arg("-R")
                .arg(src.join(part))
                .arg(base.join(part))
                .status()
                .unwrap();
            assert!(st.success());
        }
        let p = OldProject {
            root: base.join("project"),
            state_base: base.join("state"),
            now: fixture_clock(&src),
            fixture: src.clone(),
            _tmp: tmp,
        };
        if src.join("repo.bundle").is_file() {
            p.restore_repository();
        }
        p
    }

    /// The repository of a fixture made with a bundle: init, take the branches, keep every file of
    /// the project as it is (a mixed reset moves the index only).
    fn restore_repository(&self) {
        git(&self.root, &["init", "-q", "-b", "main"]);
        git(&self.root, &["config", "gc.auto", "0"]);
        let bundle = self.fixture.join("repo.bundle");
        git(
            &self.root,
            &[
                "fetch",
                "-q",
                "--update-head-ok",
                bundle.to_str().unwrap(),
                "+refs/heads/*:refs/heads/*",
            ],
        );
        git(&self.root, &["reset", "-q"]);
    }

    /// Give a unit its working copy again, as the old engine left it, with one file written in it.
    pub fn restore_working_copy(
        &self,
        name: &str,
        branch: &str,
        file: &str,
        text: &str,
    ) -> PathBuf {
        let wc = self.root.join(".bf/work").join(name);
        git(
            &self.root,
            &["worktree", "add", "-q", wc.to_str().unwrap(), branch],
        );
        fs::create_dir_all(wc.join(file).parent().unwrap()).unwrap();
        fs::write(wc.join(file), text).unwrap();
        wc
    }

    /// The output the old engine stored for a command, with the old project's folder named as this copy.
    pub fn stored(&self, file: &str) -> String {
        fs::read_to_string(self.fixture.join("stored").join(file))
            .unwrap()
            .replace("{ROOT}", self.root.to_str().unwrap())
    }

    /// Run the engine at `bin` in the project copy.
    pub fn run_with(&self, bin: &str, args: &[&str]) -> Out {
        let empty_home = self.state_base.parent().unwrap().join("account-home");
        fs::create_dir_all(&empty_home).unwrap();
        let o = Command::new(bin)
            .env("BF_STATE_HOME", &self.state_base)
            // Today's engine reads the old project; the new engine, run from a harness session, must
            // not tie that session to anything here (C-3): neither the harness's files nor variables.
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("BF_SESSION")
            .env("BF_TEST_ACCOUNT_HOME", &empty_home)
            .env("BF_TEST_NOW", &self.now)
            .args(args)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        Out {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            stderr: String::from_utf8_lossy(&o.stderr).to_string(),
        }
    }

    /// Run the engine under test.
    pub fn run(&self, args: &[&str]) -> Out {
        self.run_with(bin(), args)
    }

    /// The hash of every file of the copy, project and state folder.
    pub fn hashes(&self) -> BTreeMap<String, String> {
        let mut all = BTreeMap::new();
        for (part, dir) in [("project", &self.root), ("state", &self.state_base)] {
            for (k, v) in hash_tree(dir) {
                all.insert(format!("{part}/{k}"), v);
            }
        }
        all
    }

    /// The same without `.git/` and `.bf/` of the project: for a fixture whose repository and working
    /// copies the test itself made (they are git's and the engine's own, not files of the project).
    pub fn project_hashes(&self) -> BTreeMap<String, String> {
        let mut all = self.hashes();
        all.retain(|k, _| !k.starts_with("project/.git/") && !k.starts_with("project/.bf/"));
        all
    }
}

fn print_hashes(label: &str, h: &BTreeMap<String, String>) {
    println!("hashes {label}:");
    for (k, v) in h {
        println!("  {v}  {k}");
    }
}

#[test]
fn fixture_is_what_the_old_engine_made_and_holds_no_private_text() {
    for name in CASES {
        let dir = fixture(name);
        let h = hash_tree(&dir);
        let third = if name == "old_project" {
            Some("project/factory/receipts/rc-00003.toml")
        } else {
            None
        };
        for must in third.into_iter().chain([
            "project/factory/log/events.jsonl",
            "project/factory/policy.toml",
            "project/factory/receipts/rc-00001.toml",
            "project/factory/records/K-1.toml",
            "stored/status.json",
            "stored/next.json",
            "stored/log-verify.txt",
        ]) {
            assert!(h.contains_key(must), "the fixture {name} lacks {must}");
        }
        assert!(
            !h.keys().any(|k| k.contains(".bf/")),
            "the fixture {name} holds session files"
        );
        for k in h.keys().filter(|k| !k.ends_with(".bundle")) {
            let text = fs::read(dir.join(k)).unwrap();
            let text = String::from_utf8_lossy(&text);
            assert!(!text.contains("/Users/"), "{name}/{k} holds a home path");
            assert!(!text.contains("/home/"), "{name}/{k} holds a home path");
        }
    }
}

#[test]
fn todays_engine_reads_the_old_project_and_changes_no_file() {
    let p = OldProject::copy();
    let before = p.hashes();
    assert_eq!(before, {
        let mut want = BTreeMap::new();
        for (part, name) in [("project", "project"), ("state", "state")] {
            for (k, v) in hash_tree(&old_project_fixture().join(name)) {
                want.insert(format!("{part}/{k}"), v);
            }
        }
        want
    });
    print_hashes("before", &before);

    let st = p.run(&["status", "--json"]);
    assert_eq!(st.code, 0, "{}", st.all());
    let st = st.json();
    assert_eq!(st["run"], "run-1");
    let units = st["units"].to_string();
    assert!(units.contains("U-1") && units.contains("U-2"), "{st}");
    let gates = st["gates"].as_array().unwrap();
    assert!(
        gates
            .iter()
            .any(|g| g["id"] == "plan-r1" && g["status"] == "approved"),
        "{st}"
    );

    let next = p.run(&["next", "--json"]);
    assert_eq!(next.code, 0, "{}", next.all());
    next.json();

    let log = p.run(&["log", "--verify"]);
    assert_eq!(log.code, 0, "{}", log.all());
    assert!(log.stdout.contains("chain ok (27 events)"), "{}", log.all());

    let after = p.hashes();
    print_hashes("after", &after);
    assert_eq!(
        before, after,
        "an old project's files changed by being read"
    );
}

/// A plan approved before the tests rule reads as today: no unit is faulted for naming no `tests`.
#[test]
fn a_plan_approved_before_the_tests_rule_is_not_faulted_for_unnamed_tests() {
    let p = OldProject::copy();
    let o = p.run(&["plan", "check"]);
    assert!(
        !o.all().contains("neither names its `tests`"),
        "{}",
        o.all()
    );
}

impl OldProject {
    /// Run the engine under test with text on its standard input.
    pub fn run_stdin(&self, args: &[&str], stdin: &str) -> Out {
        use std::io::Write;
        let empty_home = self.state_base.parent().unwrap().join("account-home");
        fs::create_dir_all(&empty_home).unwrap();
        let mut c = Command::new(bin())
            .env("BF_STATE_HOME", &self.state_base)
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("BF_SESSION")
            .env("BF_TEST_ACCOUNT_HOME", &empty_home)
            .env("BF_TEST_NOW", &self.now)
            .args(args)
            .current_dir(&self.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(stdin.as_bytes()).ok();
        let o = c.wait_with_output().unwrap();
        Out {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            stderr: String::from_utf8_lossy(&o.stderr).to_string(),
        }
    }

    /// The same, run in `dir` (a unit's working copy).
    pub fn run_in(&self, dir: &Path, args: &[&str]) -> Out {
        let empty_home = self.state_base.parent().unwrap().join("account-home");
        fs::create_dir_all(&empty_home).unwrap();
        let o = Command::new(bin())
            .env("BF_STATE_HOME", &self.state_base)
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("BF_SESSION")
            .env("BF_TEST_ACCOUNT_HOME", &empty_home)
            .env("BF_TEST_NOW", &self.now)
            .args(args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        Out {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            stderr: String::from_utf8_lossy(&o.stderr).to_string(),
        }
    }

    /// The words of the human, delivered as the harness's hook delivers them, to the intent named. The
    /// hook command acts on the project's current intent; the library call names the intent itself.
    pub fn human(&self, intent: &str, text: &str) {
        let mut pr = bf::store::Project::discover_in(&self.root, "default", intent).unwrap();
        pr.state_base = Some(self.state_base.clone());
        pr.reload_policy().unwrap();
        let payload = serde_json::json!({
            "session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab",
            "transcript_path": self.root.join("t.jsonl").to_string_lossy(),
            "cwd": self.root.to_string_lossy(),
            "permission_mode": "default",
            "hook_event_name": "UserPromptSubmit",
            "prompt": text
        });
        let (recorded, _) = bf::gates::human_turn(&pr, &payload).unwrap();
        assert!(recorded);
    }

    /// Put a record into an intent.
    pub fn put(&self, intent: &str, kind: &str, text: &str) {
        let f = self.root.join("rec-in.toml");
        fs::write(&f, text).unwrap();
        let o = self.run(&[
            "--intent",
            intent,
            "record",
            "put",
            kind,
            "--file",
            f.to_str().unwrap(),
        ]);
        fs::remove_file(&f).unwrap();
        assert_eq!(o.code, 0, "{}", o.all());
    }
}

// ---- reading the outputs of the old engine against the new ----

/// The fixtures made by the old engine: a finished checkpoint, a unit in flight in the middle of a
/// wave, and a checkpoint whose review filed a high finding and whose fix is open.
const CASES: [&str; 3] = ["old_project", "old_project_flight", "old_project_fix"];

/// The paths of the fields `new` holds that `old` does not (arrays of objects as `name[].field`).
/// A field `old` holds that is missing in `new`, or holds with another value, is a failure.
fn compare(path: &str, old: &serde_json::Value, new: &serde_json::Value, added: &mut Vec<String>) {
    use serde_json::Value::*;
    match (old, new) {
        (Object(a), Object(b)) => {
            for (k, v) in a {
                let at = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                match b.get(k) {
                    None => panic!("the new output lacks the field `{at}` of today's output"),
                    Some(w) => compare(&at, v, w, added),
                }
            }
            for k in b.keys().filter(|k| !a.contains_key(*k)) {
                added.push(if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                });
            }
        }
        (Array(a), Array(b)) => {
            assert_eq!(a.len(), b.len(), "the list `{path}` has another length");
            for (v, w) in a.iter().zip(b) {
                compare(&format!("{path}[]"), v, w, added);
            }
        }
        _ => assert_eq!(old, new, "the field `{path}` has another value"),
    }
}

fn listed_fields(key: &str) -> Vec<String> {
    let text = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/old-project-added-fields.toml"),
    )
    .unwrap();
    let v: toml::Value = toml::from_str(&text).unwrap();
    let mut l: Vec<String> = v[key]
        .as_array()
        .unwrap_or_else(|| panic!("the list of fields has no `{key}`"))
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect();
    l.sort();
    l
}

/// The fixture as a copy, with the working copy of a unit in flight given back.
fn open_case(name: &str) -> OldProject {
    let p = OldProject::copy_of(name);
    if name == "old_project_flight" {
        p.restore_working_copy("U-2", "bf/U-2", "src/bye.txt", "U-2 content\n");
    }
    p
}

#[test]
fn fields_every_field_of_todays_status_and_next_has_its_name_and_value() {
    for name in CASES {
        let p = open_case(name);
        for (args, stored) in [
            (["status", "--json"], "status.json"),
            (["next", "--json"], "next.json"),
        ] {
            let o = p.run(&args);
            assert_eq!(o.code, 0, "{name} {args:?}: {}", o.all());
            let old: serde_json::Value = serde_json::from_str(&p.stored(stored)).unwrap();
            compare("", &old, &o.json(), &mut Vec::new());
        }
    }
}

#[test]
fn fields_the_new_engine_adds_are_exactly_those_the_documents_list() {
    for (cmd, stored) in [("status", "status.json"), ("next", "next.json")] {
        let mut seen: Vec<String> = Vec::new();
        for name in CASES {
            let p = open_case(name);
            let o = p.run(&[cmd, "--json"]);
            assert_eq!(o.code, 0, "{}", o.all());
            let new = o.json();
            let old: serde_json::Value = serde_json::from_str(&p.stored(stored)).unwrap();
            let mut added = Vec::new();
            compare("", &old, &new, &mut added);
            added.sort();
            let listed = listed_fields(cmd);
            // The space as `default` and the intent among them.
            assert_eq!(new["space"], "default", "{name} {cmd}");
            assert_eq!(new["intent"], "first", "{name} {cmd}");
            for a in &added {
                assert!(
                    listed.contains(a),
                    "{name}: `bf {cmd}` adds `{a}` and the list names only {listed:?}"
                );
            }
            seen.extend(added);
        }
        seen.sort();
        seen.dedup();
        assert_eq!(
            seen,
            listed_fields(cmd),
            "`bf {cmd}` does not add a field the list names"
        );
    }
}

// ---- no file is rewritten, no acceptance is asked ----

#[test]
fn read_a_sequence_of_reading_commands_rewrites_no_file_and_asks_for_no_acceptance() {
    for name in CASES {
        let p = open_case(name);
        let before = p.project_hashes();
        let log_lines = |p: &OldProject| {
            fs::read_to_string(p.root.join("factory/log/events.jsonl"))
                .unwrap()
                .lines()
                .count()
        };
        let n = log_lines(&p);
        for args in [
            vec!["status"],
            vec!["status", "--json"],
            vec!["next"],
            vec!["next", "--json"],
            vec!["log", "--verify"],
            vec!["log", "--verify", "--all"],
            vec!["plan", "check"],
            vec!["record", "list", "--json"],
            vec!["status", "--json"],
        ] {
            let o = p.run(&args);
            assert!(
                o.code == 0 || args == ["plan", "check"],
                "{name} {args:?} exit {}: {}",
                o.code,
                o.all()
            );
            let text = o.all().to_lowercase();
            assert!(
                !text.contains("accept the policy") && !text.contains("policy accept"),
                "{name} {args:?} asks for a new acceptance of the policy: {}",
                o.all()
            );
        }
        let st = p.run(&["status", "--json"]).json();
        assert_eq!(st["policy"], "Accepted", "{name}");
        assert_eq!(
            before,
            p.project_hashes(),
            "{name}: a file of the project changed by being read"
        );
        assert_eq!(n, log_lines(&p), "{name}");
    }
}

#[test]
fn read_the_log_of_every_fixture_verifies_with_the_events_the_old_engine_counted() {
    for (name, events) in [
        ("old_project", 27),
        ("old_project_flight", 26),
        ("old_project_fix", 35),
    ] {
        let p = open_case(name);
        let o = p.run(&["log", "--verify"]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(
            o.stdout.contains(&format!("chain ok ({events} events)")),
            "{}",
            o.all()
        );
        let stored = p.stored("log-verify.txt");
        assert!(o.stdout.contains(stored.trim()), "{}\n{stored}", o.all());
    }
}

#[test]
fn read_the_policy_of_the_project_is_the_accepted_policy_of_the_default_space() {
    for name in CASES {
        let p = open_case(name);
        let st = p.run(&["status", "--json"]).json();
        assert_eq!(st["space"], "default");
        assert_eq!(st["policy"], "Accepted", "{name}");
        // The budget cap of the policy is the budget of the space, and no step asked for either.
        assert_eq!(st["budget_cap"], 0.0);
    }
}

// ---- the name of the first intent ----

#[test]
fn name_the_first_intent_has_one_name_in_every_read() {
    for name in CASES {
        let p = open_case(name);
        for args in [vec!["status", "--json"], vec!["next", "--json"]] {
            assert_eq!(p.run(&args).json()["intent"], "first", "{name} {args:?}");
        }
        for args in [vec!["status"], vec!["next"], vec!["log", "--verify"]] {
            let o = p.run(&args);
            assert!(
                o.stdout.starts_with("space: default  intent: first"),
                "{name} {args:?}: {}",
                o.all()
            );
        }
        let all = p.run(&["log", "--verify", "--all", "--json"]);
        assert!(
            all.stdout.contains("default/first"),
            "{name}: {}",
            all.all()
        );
    }
}

// ---- the unit in flight lands where the old engine put it ----

#[test]
fn flight_the_unit_in_flight_reports_is_reviewed_and_lands_on_its_own_branch_and_working_copy() {
    let p = open_case("old_project_flight");
    let wc = p.root.join(".bf/work/U-2");
    assert!(wc.join("src/bye.txt").is_file());
    let before = p.project_hashes();
    let old_log = fs::read_to_string(p.root.join("factory/log/events.jsonl")).unwrap();
    let next = p.run(&["next", "--json"]).json();
    let d = &next["directives"][0];
    assert_eq!(d["unit"], "U-2");
    assert_eq!(d["working_copy"], wc.to_str().unwrap());

    for args in [
        vec!["report", "U-2", "--result", "built"],
        vec!["report", "U-2", "--result", "built", "--role", "reviewer"],
    ] {
        let o = p.run(&args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    }
    let o = p.run(&["unit", "land", "U-2"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("U-2 landed on bf/K-1"), "{}", o.all());
    assert!(o.stdout.contains(wc.to_str().unwrap()), "{}", o.all());

    let st = p.run(&["status", "--json"]).json();
    let u2 = st["units"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == "U-2")
        .unwrap()
        .clone();
    assert_eq!(u2["state"], "landed");
    // The branch keeps its name, and the checkpoint branch holds the unit's file.
    let branches = git(&p.root, &["branch", "--format=%(refname:short)"]);
    for b in ["bf/K-1", "bf/U-1", "bf/U-2", "main"] {
        assert!(
            branches.lines().any(|l| l == b),
            "branch {b} missing: {branches}"
        );
    }
    assert_eq!(git(&p.root, &["show", "bf/K-1:src/bye.txt"]), "U-2 content");
    assert!(!branches.contains("default/"), "{branches}");

    // The old log is the start of the new one; the old files besides the log, the head and the guard
    // table stay as they were.
    let new_log = fs::read_to_string(p.root.join("factory/log/events.jsonl")).unwrap();
    assert!(
        new_log.starts_with(&old_log),
        "the old events were rewritten"
    );
    let after = p.project_hashes();
    for (k, v) in &before {
        let moves = k.ends_with("factory/log/events.jsonl")
            || k.ends_with("/head.json")
            || k.ends_with("/guard.gen");
        if !moves {
            assert_eq!(after.get(k), Some(v), "{k} was rewritten");
        }
    }
    let v = p.run(&["log", "--verify"]);
    assert_eq!(v.code, 0, "{}", v.all());
    assert!(v.stdout.contains("chain ok (30 events)"), "{}", v.all());
}

// ---- the fix of a checkpoint ----

#[test]
fn fix_a_checkpoint_with_a_high_finding_stands_with_a_result_for_every_check() {
    let p = open_case("old_project_fix");
    let st = p.run(&["status", "--json"]).json();
    assert_eq!(st["checkpoint_fix"]["open"]["checkpoint"], "K-1");
    // A result for every check of the checkpoint: the command check X-3 has its receipt, and the review
    // check X-4 has its round, which filed the high finding.
    let rc = fs::read_dir(p.root.join("factory/receipts"))
        .unwrap()
        .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        rc.contains("check = \"X-3\"") && rc.contains("exit = 0"),
        "{rc}"
    );
    let round = &st["checkpoint_reviews"][0]["rounds"][0];
    assert_eq!(round["result"], "findings");
    assert_eq!(round["outcomes"][0]["severity"], "high");
    let next = p.run(&["next", "--json"]).json();
    let d = &next["directives"][0];
    assert_eq!(d["checkpoint"], "K-1");
    assert_eq!(d["findings"][0]["severity"], "high");
    // FU-92: the directive of the fix designer (R-64) is not built yet; unit U-25 changes this
    // assertion to the new step. Today's step is `fix-checkpoint` for the builder.
    assert_eq!(d["action"], "fix-checkpoint");
}

// ---- a second intent beside the first ----

#[test]
fn second_an_intent_created_beside_the_first_builds_while_the_first_builds() {
    second_intent_builds("old_project_flight");
}

/// The first intent has a checkpoint fix open: the second intent builds, and an amendment approval in
/// it (which writes the guard's overlay of the open fix) leaves the first intent's `ckfix.json` alone.
#[test]
fn second_an_intent_beside_an_open_fix_leaves_the_files_of_the_fix_alone() {
    second_intent_builds("old_project_fix");
}

fn second_intent_builds(case: &str) {
    let flight = case == "old_project_flight";
    let p = open_case(case);
    fs::create_dir_all(p.root.join("factory/spaces/default/intents/second/records")).unwrap();
    let mut pr = bf::store::Project::discover_in(&p.root, "default", "second").unwrap();
    pr.state_base = Some(p.state_base.clone());
    bf::events::create_head(&pr).unwrap();
    let first_before = p.project_hashes();

    let second = ["--intent", "second"];
    let r = |a: &[&str]| {
        let mut v = second.to_vec();
        v.extend_from_slice(a);
        p.run(&v)
    };
    let must = |a: &[&str]| {
        let o = r(a);
        assert_eq!(o.code, 0, "{a:?}: {}", o.all());
        o
    };
    p.human(
        "second",
        "yes, make this a test run with simulated approvals",
    );
    must(&[
        "test-mode",
        "grant",
        "--quote",
        "yes, make this a test run with simulated approvals",
    ]);
    p.put("second", "requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A thing\"\nacceptance=[\"src/thing.txt exists\"]\n");
    p.put("second", "unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"Thing\"\ndelivers=[\"R-1\"]\nfiles=[\"src/thing.txt\"]\ncheckpoint=\"K-1\"\nestimate=1\nfull_suite=\"fixture\"\n");
    p.put("second", "check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"file\"\nhow=\"command\"\ncommand=\"test -f src/thing.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n");
    p.put("second", "checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test.\"\ntitle=\"K\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-1\"]\n");
    let names: Vec<String> = [
        "accessibility",
        "amendment-review",
        "architecture-review",
        "built-uiux-verification",
        "checkpoint-review",
        "dependency-licence-check",
        "design-uiux-verification",
        "idea-review",
        "legal-audit",
        "markets-statement",
        "plan-review",
        "requirements-review",
        "secret-scan",
        "security-audit",
        "threat-model",
    ]
    .iter()
    .map(|c| format!("{c}=off:the test does not exercise it"))
    .collect();
    let mut a: Vec<&str> = vec!["checks", "propose"];
    a.extend(names.iter().map(|s| s.as_str()));
    must(&a);
    p.human("second", "Yes, switch those checks off for this test.");
    must(&[
        "checks",
        "set",
        "--quote",
        "Yes, switch those checks off for this test.",
    ]);
    must(&["run", "start"]);
    must(&["checks", "wave", "propose", "none"]);
    p.human("second", "No wave checks for this run.");
    must(&["checks", "wave", "set", "--quote", "No wave checks"]);
    must(&["checks", "unit", "propose", "none"]);
    p.human("second", "No checks for every unit in this run.");
    must(&[
        "checks",
        "unit",
        "set",
        "--quote",
        "No checks for every unit",
    ]);
    must(&["gate", "open", "plan"]);
    must(&["gate", "approve", "plan", "--simulated"]);
    let o = must(&["unit", "start", "U-1", "--json"]);
    let wc2 = PathBuf::from(o.json()["working_copy"].as_str().unwrap());
    assert!(wc2.starts_with(p.root.join(".bf")), "{}", wc2.display());
    assert_ne!(wc2, p.root.join(".bf/work/U-2"));
    fs::create_dir_all(wc2.join("src")).unwrap();
    fs::write(wc2.join("src/thing.txt"), "thing\n").unwrap();

    let e2 = p.run_in(
        &wc2,
        &[
            "--intent",
            "second",
            "evidence",
            "run",
            "X-1",
            "--unit",
            "U-1",
            "--",
            "test",
            "-f",
            "src/thing.txt",
        ],
    );
    assert_eq!(e2.code, 0, "{}", e2.all());
    must(&["report", "U-1", "--result", "built"]);

    // Every file of the first intent that its own work did not change is as it was: its records,
    // receipts, log and head before the first intent's own report.
    let after = p.project_hashes();
    for (k, v) in &first_before {
        // The guard table (`guard.gen` here, `.bf/guard.json` outside this hash) is the workspace's, and
        // is written again whenever an intent acts. Its per-intent sections belong to U-14 (K-11); today
        // `write_guard` lists only the acting intent's working copies, so the first intent's in-flight
        // copies drop out of `.bf/guard.json` whenever a second intent acts (follow-up FU-93).
        // `judge-pass.json` stays one file for the workspace until U-15 (K-12). The files of the
        // second intent are its own.
        if k.ends_with("/guard.gen") || k.contains("/intents/") {
            continue;
        }
        assert_eq!(after.get(k), Some(v), "{k} of the first intent changed");
    }
    // No file is new outside the second intent's own folders (state and project): a file the second
    // intent put into the first intent's folders would be a collision between the two.
    for k in after.keys().filter(|k| !first_before.contains_key(*k)) {
        let own = k.contains("/intents/default/second/")
            || k.contains("factory/spaces/default/intents/second/")
            // The check settings the second intent decided are kept for its space, beside the intents
            // folder; the first intent's own `factory/checks.json` is a different file and stays as it was.
            || k == "project/factory/spaces/default/checks.json"
            // The default of the space is kept in the state folder of the space (R-18): the second
            // intent's decision on the check settings changes it for the intents made after it. The
            // first intent's own settings stay in its log, which is checked above.
            || (k.starts_with("state/") && k.ends_with("/spaces/default/checks.default.json"));
        assert!(
            own,
            "{k} is new and lies outside the second intent's folders"
        );
    }

    if !flight {
        // What an amendment approval in the second intent does to the guard's overlay.
        let fix_file = p.state_base.join(
            fs::read_dir(&p.state_base)
                .unwrap()
                .flatten()
                .find(|e| e.path().join("ckfix.json").is_file())
                .expect("the first intent's open fix has its overlay")
                .file_name(),
        );
        let overlay = fix_file.join("ckfix.json");
        let kept = fs::read(&overlay).unwrap();
        let mut second_project =
            bf::store::Project::discover_in(&p.root, "default", "second").unwrap();
        second_project.state_base = Some(p.state_base.clone());
        second_project.reload_policy().unwrap();
        bf::ckfix::write_overlay(&second_project).unwrap();
        assert_eq!(
            fs::read(&overlay).unwrap(),
            kept,
            "the first intent's overlay changed"
        );
        assert_ne!(second_project.intent_state_file("ckfix.json"), overlay);
    }
    if !flight {
        let branches = git(&p.root, &["branch", "--format=%(refname:short)"]);
        assert!(
            branches.lines().any(|l| l == "bf/default/second/U-1"),
            "{branches}"
        );
        return;
    }
    // The first intent still builds, and reports its unit as the old engine left it.
    let wc1 = p.root.join(".bf/work/U-2");
    assert!(wc1.join("src/bye.txt").is_file());
    let o = p.run(&["report", "U-2", "--result", "built"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let s1 = p.run(&["status", "--json"]).json();
    let s2 = r(&["status", "--json"]).json();
    assert_eq!(
        (s1["space"].as_str(), s1["intent"].as_str()),
        (Some("default"), Some("first"))
    );
    assert_eq!(
        (s2["space"].as_str(), s2["intent"].as_str()),
        (Some("default"), Some("second"))
    );
    let state_of = |s: &serde_json::Value, id: &str| {
        s["units"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["id"] == id)
            .unwrap()["state"]
            .clone()
    };
    assert_eq!(state_of(&s1, "U-2"), "review");
    assert_eq!(state_of(&s2, "U-1"), "review");
    let branches = git(&p.root, &["branch", "--format=%(refname:short)"]);
    assert!(branches.lines().any(|l| l == "bf/U-2"), "{branches}");
    assert!(
        branches.lines().any(|l| l == "bf/default/second/U-1"),
        "{branches}"
    );
}

// ---- the folders of the default space ----

#[test]
fn space_the_folders_of_the_default_space_start_empty_with_no_step_and_no_note_is_asked_for() {
    for name in CASES {
        let p = open_case(name);
        for args in [
            vec!["status", "--json"],
            vec!["next", "--json"],
            vec!["next"],
        ] {
            let o = p.run(&args);
            assert_eq!(o.code, 0, "{}", o.all());
            assert!(
                !o.all().to_lowercase().contains("knowledge"),
                "{name} {args:?} asks for a note of code knowledge: {}",
                o.all()
            );
        }
        // Nothing of the default space's own folders is made or filled by reading the project.
        assert!(
            !p.root.join("factory/spaces").exists(),
            "{name}: a space folder appeared"
        );
    }
}

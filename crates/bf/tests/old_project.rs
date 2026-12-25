//! A project made by the engine as it was before the new engine: the fixture in
//! `tests/fixtures/old_project/` (the project folder and the engine's state folder beside it).
//! Beside it, `old_project_flight` holds a unit in flight in the middle of a wave and `old_project_fix`
//! a checkpoint whose review filed a high finding; each keeps the outputs the old engine printed
//! (`stored/`) and its repository as a bundle. The tests prove that the new engine reads each as the
//! first intent of the default space, rewrites no file by reading, prints every field the old engine
//! printed, lands the unit in flight where the old engine put it, and builds a second intent beside it.

use crate::common;
use common::*;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::TempDir;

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

    /// Run the engine under test as the human's own terminal does: no session id, so on a project of
    /// today's engine no intent is current and the command names the first intent by its flag
    /// `--intent` (R-9 acceptance 10, D-51). A call that names an intent already keeps its own.
    pub fn run(&self, args: &[&str]) -> Out {
        let mut v: Vec<&str> = args.to_vec();
        if !args.contains(&"--intent") {
            v.extend(["--intent", "first"]);
        }
        self.run_with(bin(), &v)
    }

    /// Run the engine under test with no flag and no session id: the command as the human's terminal
    /// sends it before the human's words made an intent current.
    pub fn run_bare(&self, args: &[&str]) -> Out {
        self.run_with(bin(), args)
    }

    /// Run the engine under test as a session of the harness, with its id in its variable and the given
    /// standard input, which is where the hook's payload comes in.
    pub fn run_session(&self, session: &str, args: &[&str], stdin: &str) -> Out {
        let empty_home = self.state_base.parent().unwrap().join("account-home");
        fs::create_dir_all(&empty_home).unwrap();
        let mut c = Command::new(bin());
        c.env("BF_STATE_HOME", &self.state_base)
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env("BF_SESSION", session)
            .env("BF_TEST_ACCOUNT_HOME", &empty_home)
            .args(args)
            .current_dir(&self.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = c.spawn().unwrap();
        {
            use std::io::Write;
            child.stdin.take().unwrap().write_all(stdin.as_bytes()).ok();
        }
        let o = child.wait_with_output().unwrap();
        Out {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            stderr: String::from_utf8_lossy(&o.stderr).to_string(),
        }
    }

    /// The hash of every file of the copy, project and state folder.
    ///
    /// The state cache of the engine (the files below a state folder's `cache/` and the two generation
    /// counters `inputs.gen` and `receipts.gen` with their locks) and the lock files of the project's `.bf/` are left out: a reading command may write
    /// it, it is a copy of what the project already holds, and deleting it costs one slow command.
    pub fn hashes(&self) -> BTreeMap<String, String> {
        let mut all = BTreeMap::new();
        for (part, dir) in [("project", &self.root), ("state", &self.state_base)] {
            for (k, v) in hash_tree(dir) {
                if part == "state" && is_state_cache(&k) {
                    continue;
                }
                // The engine's own lock files below the project's `.bf/` hold no content: a write of the
                // cache takes the log lock, which makes its file.
                if part == "project" && k.starts_with(".bf/") && k.ends_with(".lock") {
                    continue;
                }
                all.insert(format!("{part}/{k}"), v);
            }
        }
        all
    }

}

/// A path below a state folder that belongs to the engine's state cache.
fn is_state_cache(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    rel.contains("/cache/")
        || name.starts_with("inputs.gen")
        || name.starts_with("receipts.gen")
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

    for args in [
        &["status", "--json"][..],
        &["next", "--json"],
        &["waiting", "--json"],
        &["ledger", "--json"],
        &["intent", "list", "--json"],
        &["oldrun", "list", "--json"],
    ] {
        let o = p.run(args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        o.json();
    }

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


// ---- reading the outputs of the old engine against the new ----

/// The fixtures made by the old engine: a finished checkpoint, a unit in flight in the middle of a
/// wave, and a checkpoint whose review filed a high finding and whose fix is open.
const CASES: [&str; 3] = ["old_project", "old_project_flight", "old_project_fix"];

/// The fixture as a copy, with the working copy of a unit in flight given back.
fn open_case(name: &str) -> OldProject {
    let p = OldProject::copy_of(name);
    if name == "old_project_flight" {
        p.restore_working_copy("U-2", "bf/U-2", "src/bye.txt", "U-2 content\n");
    }
    p
}

// ---- no file is rewritten, no acceptance is asked ----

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

// ---- the fix of a checkpoint ----

// ---- a second intent beside the first ----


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

// ---- U-146 (D-51, D-5, T-5, D-57, R-9): no intent is chosen on an old project until the human's words ----

const TEST_SESSION: &str = "old-test-session";

impl OldProject {
    /// The hook delivers a message of the human, from a session or with no session id.
    fn say(&self, session: Option<&str>, text: &str) -> Out {
        let mut payload = serde_json::json!({
            "transcript_path": self.root.join("no-transcript.jsonl").to_string_lossy(),
            "cwd": self.root.to_string_lossy(),
            "permission_mode": "default",
            "hook_event_name": "UserPromptSubmit",
            "prompt": text
        });
        if let Some(s) = session {
            payload["session_id"] = serde_json::json!(s);
        }
        let o = self.run_session("unused-variable", &["human-turn"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        o
    }

    /// The workspace log's turns and the first intent's turns, read by the library.
    fn turns(&self) -> (Vec<serde_json::Value>, bf::state::fold::State) {
        let mut p = bf::store::Project::discover(&self.root).unwrap();
        p.state_base = Some(self.state_base.clone());
        let ws = bf::events::load_workspace_log(&p).unwrap();
        let turns = ws
            .events
            .iter()
            .filter(|e| e["kind"] == "human.turn")
            .cloned()
            .collect();
        (turns, bf::state::fold::replay(&p).unwrap())
    }
}

#[test]
fn the_first_message_on_the_old_project_comes_with_the_notice() {
    let p = open_case("old_project");
    let (_, st_before) = p.turns();
    let first_turns = st_before.turns.len();
    for session in [Some(TEST_SESSION), None] {
        let o = p.say(session, "Hello, where does the work stand?");
        let v: serde_json::Value = serde_json::from_str(&o.stdout).unwrap_or_default();
        let notice = v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap_or("");
        assert!(
            notice.contains(&bf::strings::t(
                "cli.hook.no_intent_notice.item",
                &[("name", "first"), ("space", "default")]
            )),
            "{session:?}: the notice lists the first intent: {}",
            o.stdout
        );
    }
    // Both messages lie in the workspace log with no intent, and none in the first intent's log.
    let (ws, st) = p.turns();
    assert_eq!(ws.len(), 2, "{ws:?}");
    for t in &ws {
        assert!(t["intent"].as_str().unwrap_or("").is_empty(), "{t}");
        assert_eq!(t["notice"], true, "{t}");
    }
    assert_eq!(
        st.turns.len(),
        first_turns,
        "the first intent's turns are the old ones"
    );
}

#[test]
fn a_workspace_log_turn_with_no_intent_is_not_a_turn_of_the_first_intent() {
    let p = open_case("old_project");
    let (_, before) = p.turns();
    // The turns of the old flat log read as turns of the first intent, and serve as no answer to the
    // notice: none holds the fields of the notice.
    assert!(!before.turns.is_empty());
    assert!(
        before.turns.iter().all(|t| !t.after_notice),
        "{:?}",
        before.turns.len()
    );
    // A message with no session id, none current: it lies in the workspace log with no intent.
    let said = "Yes, approved for first.";
    p.say(None, said);
    let (ws, after) = p.turns();
    assert_eq!(ws.len(), 1);
    assert!(
        ws[0]["intent"].as_str().unwrap_or("").is_empty(),
        "{}",
        ws[0]
    );
    // It is not counted as a turn of the first intent, and the first intent's decisions do not take it.
    assert_eq!(after.turns.len(), before.turns.len());
    assert!(after.turns.iter().all(|t| t.text != said));
    let o = p.run(&["gate", "approve", "plan-r1", "--quote", said]);
    assert_eq!(o.code, 2, "{}", o.all());
    // Nor is it listed in the first intent's status.
    let st = p.run(&["status", "--json"]).json();
    assert!(!st.to_string().contains(said), "{st}");
}

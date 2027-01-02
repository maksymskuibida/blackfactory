//! `bf watch`, the engine action `pulse` and the checklist's line on a build that nobody watches.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const LEAD: &str = "11111111-aaaa-bbbb-cccc-1234567890ab";
const OTHER: &str = "22222222-aaaa-bbbb-cccc-1234567890ab";
/// The first message of a session that another session started.
const BRIEF: &str = "Task (from the session that started this one):\n\nBuild the parser.";
const UNWATCHED: &str = "a build runs with no watch";
const OLD: &str = "at: 2026-01-01T00:00:00Z\n";

fn write(dir: PathBuf, name: &str, text: &str) {
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name), text).unwrap();
}

fn job(fx: &Fx, name: &str) {
    write(fx.project().layout.jobs_dir(), name, "Fix the door.\n");
}

fn hand_back(fx: &Fx, name: &str, text: &str) {
    write(fx.project().layout.handbacks_dir(), name, text);
}

fn take_back(fx: &Fx, name: &str) {
    fs::remove_file(fx.project().layout.handbacks_dir().join(name)).unwrap();
}

/// A branch from `main` with one commit, and no change of the checkout.
fn branch(dir: &Path, name: &str) {
    let tree = git(dir, &["rev-parse", "main^{tree}"]);
    let commit = git(dir, &["commit-tree", &tree, "-p", "main", "-m", "work"]);
    git(dir, &["update-ref", &format!("refs/heads/{name}"), &commit]);
}

/// A call of `session` that the clock of the engine sees `later` minutes from now.
fn call(fx: &Fx, session: &str, later: u64, args: &[&str]) -> Out {
    let now = (bf::util::now_secs() + later * 60).to_string();
    let all = [args, &["--intent", "first"]].concat();
    let env = [("CLAUDE_CODE_SESSION_ID", session), ("BF_TEST_NOW", &now)];
    let o = fx.bf_env(&fx.root, &all, "", &env);
    assert_eq!(o.code, 0, "bf {args:?}: {}", o.all());
    o
}

/// One look of a watch: it ends at once.
fn look_at(fx: &Fx, session: &str, later: u64, more: &[&str]) -> Value {
    let args = [&["watch", "--wake", "time", "--minutes", "0", "--json"], more].concat();
    call(fx, session, later, &args).json()
}

fn look(fx: &Fx) -> Value {
    look_at(fx, LEAD, 0, &[])
}

fn reason(v: &Value) -> &str {
    v["reason"].as_str().unwrap()
}

/// A watch in the background. It is stopped when the test ends.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn marks(fx: &Fx) -> usize {
    let dir = fx.project().intent_state_file("watch");
    let files = fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter(|e| e.file_name().to_string_lossy().ends_with(".mark.json"))
        .count()
}

fn within(what: &str, mut is: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !is() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn start(fx: &Fx, session: &str) -> Running {
    let before = marks(fx);
    let child = hermetic(Command::new(bin()))
        .args(["watch", "--wake", "time", "--minutes", "5", "--intent", "first"])
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("CLAUDE_CODE_SESSION_ID", session)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    within("the watch leaves its mark", || marks(fx) > before);
    Running(child)
}

#[test]
fn watch_ends_when_its_time_is_up() {
    let fx = Fx::light_intent();
    // It looks at the start and once more when the time is up.
    add(&fx, &["--command", "echo look >> looks"]);
    let looks = || fs::read_to_string(fx.root.join("looks")).unwrap().lines().count();
    call(&fx, LEAD, 0, &["watch", "--wake", "time", "--minutes", "0"]);
    assert_eq!(looks(), 1);
    let o = call(&fx, LEAD, 0, &["watch", "--wake", "time", "--minutes", "0.02"]);
    assert_eq!(looks(), 3);
    let mut lines = o.stdout.lines().skip(1);
    assert!(lines.next().unwrap().starts_with("The time is up"), "{}", o.stdout);
    assert!(lines.next().unwrap().starts_with("Landed"), "{}", o.stdout);
    assert_eq!(marks(&fx), 0, "a watch that ended leaves no mark");
    assert_eq!(look(&fx)["ended"], "time");
    for bad in [["--minutes", "soon"], ["--slow-after", "-1"], ["--minutes", "nan"]] {
        assert_eq!(fx.bf(&["watch", "--wake", "time", bad[0], bad[1]]).code, 1, "{bad:?}");
    }
}

#[test]
fn watch_ends_on_each_default_slow_place() {
    // 1. Finished work that did not land.
    let fx = Fx::light_intent();
    job(&fx, "door");
    branch(&fx.root, "door-work");
    hand_back(&fx, "door", "branch: door-work\n");
    assert_eq!(look_at(&fx, LEAD, 19, &[])["ended"], "time");
    let v = look_at(&fx, LEAD, 21, &[]);
    assert_eq!(v["ended"], "slow", "{v}");
    let said = "The finished work of the job door on door-work has not landed for 2";
    assert!(reason(&v).contains(said) && v["slow"].as_array().unwrap().len() == 1, "{v}");
    // Another limit.
    assert_eq!(look_at(&fx, OTHER, 5, &["--slow-after", "3"])["ended"], "slow");

    // 2. A wait.
    let fx = Fx::light_intent();
    fx.must(&["decision", "add", "--important", "--what", "Use blue", "--why", "It is calm",
        "--undo", "Paint it", "--redo-cost", "small"]);
    assert_eq!(look_at(&fx, LEAD, 19, &[])["ended"], "time");
    let v = look_at(&fx, LEAD, 25, &[]);
    assert!(reason(&v).contains("Waiting for 25 min: The decision D-1 "), "{v}");

    // 3. The last two runs of one check in one repository.
    let fx = Fx::light_intent();
    let receipt = |command: &str, minute: u32, exit: i32| {
        let v = json!({"type": "run", "check": "x", "repo": "code", "command": command,
            "exit": exit, "seconds": 1.0, "at": format!("2026-01-01T00:{minute:02}:00Z")});
        bf::evidence::write_receipt(&fx.project(), v).unwrap();
    };
    receipt("make test", 1, 1);
    receipt("make test", 2, 0);
    receipt("make test", 3, 1);
    receipt("make lint", 4, 1);
    assert_eq!(look(&fx)["ended"], "time");
    receipt("make test", 5, 1);
    let v = look(&fx);
    assert!(reason(&v).contains("The last 2 runs of `make test` failed."), "{v}");

    // 4. Nothing moves while a job is open.
    let fx = Fx::light_intent();
    assert_eq!(look_at(&fx, LEAD, 25, &[])["ended"], "time", "no job is open");
    job(&fx, "door");
    assert_eq!(look_at(&fx, LEAD, 19, &[])["ended"], "time");
    let v = look_at(&fx, LEAD, 25, &[]);
    assert!(reason(&v).contains("Nothing has moved for 25 min while a job is open: door."), "{v}");
}

/// Puts this many commits on the main branch, all at one moment.
fn commits(fx: &Fx, many: usize, at: u64) {
    let tree = git(&fx.root, &["rev-parse", "main^{tree}"]);
    let mut tip = git(&fx.root, &["rev-parse", "main"]);
    let date = format!("@{at} +0000");
    for _ in 0..many {
        let o = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
            .args(["commit-tree", &tree, "-p", &tip, "-m", "work"])
            .current_dir(&fx.root)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        tip = String::from_utf8(o.stdout).unwrap().trim().to_string();
    }
    git(&fx.root, &["update-ref", "refs/heads/main", &tip]);
}

/// A look five hours after the intent began, when this many commits came in each hour of it, the oldest first.
fn look_after(hours: [usize; 5], open: bool, more: &[&str]) -> (Fx, Value) {
    let fx = Fx::light_intent();
    if open {
        job(&fx, "door");
    }
    let now = bf::util::now_secs();
    for (n, many) in hours.into_iter().enumerate() {
        // The last ones are minutes old, so that nothing else is slow.
        commits(&fx, many, now + n as u64 * 3600 + 3500);
    }
    let v = look_at(&fx, LEAD, 300, more);
    (fx, v)
}

#[test]
fn watch_ends_when_the_work_fell_off() {
    let fell = |v: &Value| v["slow"].to_string().contains("The work fell off");
    // Less than half of the hour before.
    let (fx, v) = look_after([0, 0, 0, 20, 8], true, &[]);
    assert_eq!(v["ended"], "slow", "{v}");
    assert!(reason(&v).contains("in the last hour: 8, in the hour before it: 20. Open: door."), "{v}");
    // It is told again after the same time has passed, and not before.
    assert_eq!(look_at(&fx, LEAD, 301, &[])["ended"], "time");
    let v = look_at(&fx, LEAD, 321, &[]);
    assert!(fell(&v), "{v}");
    // Less than a quarter of the busiest hour, and another limit of minutes changes nothing about it.
    let (_, v) = look_after([40, 0, 0, 3, 3], true, &["--slow-after", "600"]);
    assert!(reason(&v).contains("in the last hour: 3, in the busiest hour of this intent: 4"), "{v}");
    // Small numbers are no fall.
    let (_, v) = look_after([0, 0, 0, 3, 0], true, &["--slow-after", "600"]);
    assert_eq!(v["ended"], "time", "{v}");
    // A steady rate is not slow, and neither is a build with no open job.
    let (_, v) = look_after([0, 0, 0, 10, 9], true, &[]);
    assert_eq!(v["ended"], "time", "{v}");
    let (_, v) = look_after([0, 0, 0, 20, 8], false, &[]);
    assert_eq!(v["ended"], "time", "{v}");
    // A job that is handed back is not open work.
    let (fx, _) = look_after([0, 0, 0, 20, 8], true, &[]);
    hand_back(&fx, "door", "state: done\n");
    assert!(!fell(&look_at(&fx, OTHER, 300, &[])));
}

#[test]
fn watch_tells_a_slow_place_once() {
    let fx = Fx::light_intent();
    job(&fx, "door");
    branch(&fx.root, "door-work");
    let old = format!("branch: door-work\n{OLD}");
    hand_back(&fx, "door", &old);
    assert_eq!(look(&fx)["ended"], "slow");
    let v = look(&fx);
    assert_eq!(v["ended"], "time", "{v}");
    assert!(reason(&v).contains("door-work"), "what is still slow is named: {v}");
    // Another session has not heard it.
    assert_eq!(look_at(&fx, OTHER, 0, &[])["ended"], "slow");
    // The same time once more.
    assert_eq!(look_at(&fx, LEAD, 19, &[])["ended"], "time");
    assert_eq!(look_at(&fx, LEAD, 21, &[])["ended"], "slow");
    // It went away and came back.
    let jobs = fx.project().layout.jobs_dir();
    write(jobs, "door", "state: closed\n");
    assert_eq!(look_at(&fx, LEAD, 21, &[])["ended"], "time");
    job(&fx, "door");
    assert_eq!(look_at(&fx, LEAD, 21, &[])["ended"], "slow");
    // It came back while nobody looked.
    hand_back(&fx, "door", "branch: door-work\nat: 2026-01-02T00:00:00Z\n");
    assert_eq!(look_at(&fx, LEAD, 21, &[])["ended"], "slow");
}

#[test]
fn two_sessions_watch_one_intent() {
    let fx = Fx::light_intent();
    let mut first = start(&fx, LEAD);
    let mut second = start(&fx, OTHER);
    assert_eq!(marks(&fx), 2);
    std::thread::sleep(Duration::from_millis(1200));
    assert!(first.0.try_wait().unwrap().is_none(), "the second ended the first");
    // A new watch of the same session ends that session's older one, and no other.
    look(&fx);
    within("the older watch ends", || first.0.try_wait().unwrap().is_some());
    assert!(first.0.try_wait().unwrap().unwrap().success());
    let mut said = String::new();
    std::io::Read::read_to_string(first.0.stdout.as_mut().unwrap(), &mut said).unwrap();
    assert!(said.contains("Another watch of this session"), "{said}");
    assert!(second.0.try_wait().unwrap().is_none());
}

fn add(fx: &Fx, args: &[&str]) {
    fx.must(&[&["hooks", "add", "watch"], args].concat());
}

#[test]
fn watch_runs_the_projects_own_rules() {
    let fx = Fx::light_intent();
    add(&fx, &["--reminder", "Ask who is blocked."]);
    add(&fx, &["--command", "echo said nothing useful; exit 3"]);
    add(&fx, &["--command", "sleep 30; echo late"]);
    let queue = fx.root.join("queue");
    add(&fx, &["--command", "cat queue 2>/dev/null; true"]);
    let env = [("CLAUDE_CODE_SESSION_ID", LEAD), ("BF_TEST_RULE_LIMIT_MS", "300")];
    let look = || {
        let args = ["watch", "--wake", "time", "--minutes", "0", "--json", "--intent", "first"];
        let o = fx.bf_env(&fx.root, &args, "", &env);
        assert_eq!(o.code, 0, "{}", o.all());
        o.json()
    };
    let v = look();
    assert_eq!(v["ended"], "time", "a failing or slow command is only named: {v}");
    assert_eq!(v["reminders"], json!(["Ask who is blocked."]));
    let notes = v["notes"].to_string();
    assert!(notes.contains("H-2 failed") && notes.contains("H-3 ran longer"), "{v}");
    fs::write(&queue, "the queue is 3 long\n\nthe disk is full\n").unwrap();
    let v = look();
    assert_eq!(v["slow"], json!(["the queue is 3 long", "the disk is full"]), "{v}");
    // The same line with another number is the same place, and another line is a new one.
    fs::write(&queue, "the queue is 4 long\nthe disk is full\n").unwrap();
    assert_eq!(look()["ended"], "time");
    fs::write(&queue, "the queue is 4 long\nthe disk is gone\n").unwrap();
    assert_eq!(look()["slow"], json!(["the disk is gone"]));

    // A machine without the key shows the reminder and runs no command.
    let state = tempfile::tempdir().unwrap();
    let state = state.path().to_string_lossy().to_string();
    let args = ["watch", "--wake", "time", "--minutes", "0", "--json", "--intent", "first"];
    let v = fx.bf_env(&fx.root, &args, "", &[("BF_STATE_HOME", &state)]).json();
    assert_eq!((&v["ended"], v["reminders"].as_array().unwrap().len()), (&json!("time"), 1), "{v}");
    assert!(v["reminders"][0].as_str().unwrap().contains("not checked here"), "{v}");

    // Other actions do not fit the event, and an entry that speaks once goes when it has spoken.
    fx.refused(&["hooks", "add", "watch", "--engine", "checklist"]);
    fx.refused(&["hooks", "add", "watch", "--notice", "x"]);
    add(&fx, &["--reminder", "Only once.", "--end", "once"]);
    assert!(look()["reminders"].to_string().contains("Only once."));
    assert!(!look()["reminders"].to_string().contains("Only once."));

    // The example checks run as they are.
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../harness/claude/skills/ways-to-build/scripts/load-high.sh");
    let line = |limit: &str| format!("sh '{}' {limit}", script.display());
    add(&fx, &["--command", &line("100000")]);
    assert_eq!(look()["ended"], "time");
    add(&fx, &["--command", &line("0")]);
    assert!(look()["slow"].to_string().contains("the load is"));
}

#[test]
fn watch_fetches_only_with_remote() {
    let fx = Fx::light_intent();
    let place = tempfile::tempdir().unwrap();
    let (bare, clone) = (place.path().join("bare"), place.path().join("clone"));
    let at = |p: &Path| p.to_string_lossy().to_string();
    job(&fx, "door");
    fx.commit_all("a job");
    git(place.path(), &["init", "-q", "--bare", "-b", "main", &at(&bare)]);
    git(&fx.root, &["remote", "add", "origin", &at(&bare)]);
    git(&fx.root, &["push", "-q", "origin", "main"]);
    // A worker on another machine hands back.
    git(place.path(), &["clone", "-q", &at(&bare), &at(&clone)]);
    git(&clone, &["checkout", "-q", "-b", "door-work"]);
    let folder = fx.project().layout.handbacks_dir();
    let folder = clone.join(folder.strip_prefix(&fx.root).unwrap());
    write(folder, "door", &format!("branch: door-work\n{OLD}\nFixed.\n"));
    git(&clone, &["add", "-A", "-f"]);
    git(&clone, &["commit", "-q", "-m", "hand back"]);
    git(&clone, &["push", "-q", "origin", "door-work"]);

    let refs = |dir: &Path, below: &str| git(dir, &["for-each-ref", below]);
    let here = || (git(&fx.root, &["rev-parse", "HEAD"]), refs(&fx.root, "refs/heads"));
    let (before, there) = (here(), refs(&bare, "refs"));
    let v = look(&fx);
    assert_eq!(v["ended"], "time", "{v}");
    assert!(!refs(&fx.root, "refs/remotes").contains("door-work"), "it fetched without the flag");

    let v = look_at(&fx, LEAD, 0, &["--remote"]);
    assert_eq!(v["ended"], "slow", "{v}");
    assert!(reason(&v).contains("the job door on door-work has not landed"), "{v}");
    let notes = v["notes"].to_string();
    assert!(notes.contains("hand-backs 1, branches 2") && notes.contains("not here yet: door"), "{v}");
    // Nothing is merged and nothing is pushed.
    assert_eq!((before, there), (here(), refs(&bare, "refs")));
    assert!(!fx.project().layout.handbacks_dir().join("door").exists());

    // A failed fetch is one line of the report.
    git(&fx.root, &["remote", "set-url", "origin", &at(&place.path().join("gone"))]);
    let v = look_at(&fx, LEAD, 0, &["--remote"]);
    assert!(v["notes"].to_string().contains("The fetch from origin failed"), "{v}");
}

fn end_of_turn(fx: &Fx, session: &str) -> Out {
    let payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy()});
    let o = fx.bf_stdin(&fx.root, &["hook", "stop"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

#[test]
fn the_action_pulse_hands_over_a_slow_place_once() {
    let fx = Fx::light_intent();
    fx.must(&["hooks", "add", "stop", "--engine", "pulse"]);
    assert_eq!(end_of_turn(&fx, LEAD).stdout.trim(), "");
    job(&fx, "door");
    branch(&fx.root, "door-work");
    hand_back(&fx, "door", &format!("branch: door-work\n{OLD}"));
    // A stop that cannot be turned back uses nothing up.
    let payload = json!({"session_id": LEAD, "cwd": fx.root.to_string_lossy(), "stop_hook_active": true});
    let o = fx.bf_stdin(&fx.root, &["hook", "stop"], &payload.to_string());
    assert!(!o.stdout.contains("door-work"), "{}", o.all());
    let v = end_of_turn(&fx, LEAD).json();
    assert_eq!(v["decision"], "block", "{v}");
    assert!(v["reason"].as_str().unwrap().contains("door-work has not landed"), "{v}");
    std::thread::sleep(Duration::from_secs(5));
    assert!(!end_of_turn(&fx, LEAD).stdout.contains("door-work"));
    // The session was told, so its watch does not end on it.
    assert_eq!(look(&fx)["ended"], "time");
}

/// Whether the checklist of a session carries the line.
fn unwatched(fx: &Fx, session: &str) -> bool {
    let v = call(fx, session, 0, &["next", "--json"]).json();
    let lines = v["checklist"].as_array().unwrap();
    lines.iter().any(|l| l == UNWATCHED)
}

#[test]
fn checklist_names_a_build_with_no_watch() {
    let fx = Fx::light_intent();
    let payload = json!({"session_id": OTHER, "cwd": fx.root.to_string_lossy(), "prompt": BRIEF});
    fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert!(!unwatched(&fx, LEAD), "no job is open");
    job(&fx, "door");
    assert!(unwatched(&fx, LEAD));
    assert!(!unwatched(&fx, OTHER), "a session under another is not told");
    let conductor = start(&fx, OTHER);
    assert!(unwatched(&fx, LEAD), "the lead keeps a look of its own");
    let lead = start(&fx, LEAD);
    assert!(!unwatched(&fx, LEAD));
    // A killed watch leaves its mark, and a mark whose process is gone is no watch.
    drop(lead);
    assert_eq!(marks(&fx), 2);
    assert!(unwatched(&fx, LEAD));
    hand_back(&fx, "door", "state: done\n");
    assert!(!unwatched(&fx, LEAD));
    drop(conductor);
    // Nothing is refused for it, and a machine without the key says nothing.
    take_back(&fx, "door");
    assert!(unwatched(&fx, LEAD));
    let state = tempfile::tempdir().unwrap();
    let state = state.path().to_string_lossy().to_string();
    let env = [("BF_STATE_HOME", state.as_str())];
    let o = fx.bf_env(&fx.root, &["next", "--intent", "first"], "", &env);
    assert!(o.code == 0 && !o.stdout.contains(UNWATCHED), "{}", o.all());
    // Its watch keeps the mark in the local folder of the project.
    let o = fx.bf_env(&fx.root, &["watch", "--wake", "time", "--minutes", "0", "--intent", "first"], "", &env);
    assert!(o.code == 0 && o.stdout.contains("The time is up"), "{}", o.all());
    assert!(fx.project().layout.intent_bf().join("watch").is_dir());
}

#[test]
fn the_watch_of_an_agent_is_not_its_sessions() {
    let fx = Fx::light_intent();
    job(&fx, "door");
    // The guard sees the agent's call and names it. The process itself knows its session alone.
    let call = json!({"session_id": LEAD, "cwd": fx.root.to_string_lossy(), "agent_id": "a1",
        "agent_type": "builder", "hook_event_name": "PreToolUse", "tool_name": "Bash",
        "tool_input": {"command": "cd . && bf watch --wake time --minutes 5 --intent first", "run_in_background": true}});
    let root = fx.root.to_string_lossy().to_string();
    let o = fx.bf_stdin(&fx.root, &["guard", "--root", &root], &call.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let mut agent = start(&fx, LEAD);
    assert!(unwatched(&fx, LEAD), "an agent is under its session, so the lead does not watch");
    // The session's own watch takes the line off and leaves the agent's running.
    let _own = start(&fx, LEAD);
    assert!(!unwatched(&fx, LEAD));
    assert_eq!(marks(&fx), 2);
    std::thread::sleep(Duration::from_millis(1200));
    assert!(agent.0.try_wait().unwrap().is_none(), "the session ended its agent's watch");
}

#[test]
fn the_watch_of_a_worker_tied_to_no_intent_is_no_leads() {
    // One that its first message tells to be started by another session.
    let fx = Fx::light_intent();
    job(&fx, "door");
    let payload = json!({"session_id": OTHER, "cwd": fx.root.to_string_lossy(), "prompt": BRIEF});
    let env = [("BF_TEST_UNTIED", "1")];
    fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &env);
    let _worker = start(&fx, OTHER);
    assert!(unwatched(&fx, LEAD) && !unwatched(&fx, OTHER));

    // One that stands on the cleanup list with a maker.
    let fx = Fx::light_intent();
    job(&fx, "door");
    call(&fx, LEAD, 0, &["cleanup", "add", "session", OTHER, "--why", "a worker"]);
    let _worker = start(&fx, OTHER);
    assert!(unwatched(&fx, LEAD) && !unwatched(&fx, OTHER));
}

//! `bf pulse`: how the build of the intent in hand is doing, in numbers.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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

/// A branch from `main` with one commit, and the checkout back where it was.
fn branch(dir: &Path, name: &str) {
    git(dir, &["branch", name, "main"]);
    let tree = git(dir, &["rev-parse", "main^{tree}"]);
    let subject = format!("work of {name}");
    let commit = git(dir, &["commit-tree", &tree, "-p", "main", "-m", &subject]);
    git(dir, &["update-ref", &format!("refs/heads/{name}"), &commit]);
}

/// Lands `from` on `to`, with no change of the checkout's files.
fn land(dir: &Path, from: &str, to: &str) {
    let commit = git(dir, &["rev-parse", from]);
    git(dir, &["update-ref", &format!("refs/heads/{to}"), &commit]);
}

fn pulse(fx: &Fx) -> Value {
    fx.must(&["pulse", "--json"]).json()
}

fn branches(v: &Value) -> Vec<&str> {
    let rows = v["finished"].as_array().unwrap();
    rows.iter().map(|f| f["branch"].as_str().unwrap()).collect()
}

#[test]
fn pulse_moves_a_branch_from_finished_to_landed() {
    let fx = Fx::light_intent();
    job(&fx, "door", "for: builder\n\nFix the door.\n");
    branch(&fx.root, "door-work");
    let v = pulse(&fx);
    assert_eq!((branches(&v).len(), &v["running"]), (0, &json!(["door"])), "{v}");
    assert_eq!(v["landed"][0]["other_branches"], 1, "{v}");

    hand_back(&fx, "door", "branch: door-work\nat: 2026-01-01T00:00:00Z\n\nFixed.\n");
    let v = pulse(&fx);
    assert_eq!(branches(&v), ["door-work"], "{v}");
    let row = &v["finished"][0];
    assert_eq!((&row["commits"], &row["since"]), (&json!(1), &json!("2026-01-01T00:00:00Z")));
    assert_eq!((&v["running"], &v["landed"][0]["other_branches"]), (&json!([]), &json!(0)));
    let text = fx.must(&["pulse"]).stdout;
    assert!(text.contains("commits that the trunk lacks: 1"), "{text}");
    assert!(text.contains("The job door is handed back and still open."), "{text}");

    // On the main branch, without a line that names another trunk.
    land(&fx.root, "door-work", "main");
    let v = pulse(&fx);
    assert!(branches(&v).is_empty(), "{v}");
    let newest = v["landed"][0]["newest"].to_string();
    assert!(newest.contains("work of door-work"), "{v}");

    // With the line, only that branch counts.
    git(&fx.root, &["branch", "dev", "main~1"]);
    let way = "## The way of building\n\nAll lands on one branch.\ntrunk: dev\n";
    fs::write(fx.root.join("factory/policy.md"), way).unwrap();
    let v = pulse(&fx);
    assert_eq!((branches(&v), &v["landed"][0]["trunk"]), (vec!["door-work"], &json!("dev")));
    land(&fx.root, "door-work", "dev");
    let v = pulse(&fx);
    assert!(branches(&v).is_empty(), "{v}");
    assert!(v["landed"][0]["newest"].to_string().contains("work of door-work"), "{v}");

    // A closed job is no work that waits, and a branch that is not here is said to be unknown.
    branch(&fx.root, "late");
    hand_back(&fx, "door", "branch: late\n");
    assert_eq!(branches(&pulse(&fx)), ["late"]);
    assert_eq!(pulse(&fx)["finished"][0]["since_from"], "file");
    hand_back(&fx, "door", "branch: elsewhere\n");
    let text = fx.must(&["pulse"]).stdout;
    assert!(text.contains("whether elsewhere landed is not known here"), "{text}");
    job(&fx, "door", "state: closed\n");
    assert!(branches(&pulse(&fx)).is_empty());
}

fn receipt(fx: &Fx, command: &str, at: &str, exit: i32, seconds: f64) {
    let v = json!({"type": "run", "check": "x", "repo": "code", "command": command,
        "exit": exit, "seconds": seconds, "at": at, "verification": "V-1"});
    bf::evidence::write_receipt(&fx.project(), v).unwrap();
}

#[test]
fn pulse_counts_receipts_and_recorded_remote_checks() {
    let fx = Fx::light_intent();
    assert_eq!(pulse(&fx)["checks"], json!([]));
    receipt(&fx, "make test", "2026-01-01T00:00:00Z", 0, 60.0);
    receipt(&fx, "make test", "2026-01-01T01:00:00Z", 1, 30.0);
    receipt(&fx, "make lint", "2026-01-01T01:00:00Z", 0, 2.5);
    fx.must(&["pulse", "record", "cloud build", "failed", "--minutes", "12"]);
    fx.must(&["pulse", "record", "cloud build", "failed", "--minutes", "3.5"]);
    fx.must(&["pulse", "record", "cloud build", "passed"]);
    let v = pulse(&fx);
    let row = |command: &str| {
        let all = v["checks"].as_array().unwrap();
        let c = all.iter().find(|c| c["command"] == command).unwrap();
        ["runs", "failed", "seconds", "failed_in_a_row"].map(|k| c[k].as_f64().unwrap())
    };
    assert_eq!(row("make test"), [2.0, 1.0, 90.0, 1.0]);
    assert_eq!(row("make lint"), [1.0, 0.0, 2.5, 0.0]);
    assert_eq!(row("cloud build"), [3.0, 2.0, 930.0, 0.0]);
    let text = fx.must(&["pulse"]).stdout;
    assert!(text.contains("`cloud build`, on a remote machine: runs 3, failed 2, 15 min in all"), "{text}");
    // It is one sealed line, and a wrong call writes none.
    let lines = || {
        let all = fx.intent_log_lines();
        all.iter().filter(|e| e["kind"] == "check.remote").count()
    };
    assert_eq!(lines(), 3);
    for bad in [
        &["pulse", "record", "x"][..],
        &["pulse", "record", "x", "maybe"],
        &["pulse", "record", "", "passed"],
        &["pulse", "record", "x", "passed", "--minutes", "-1"],
        &["pulse", "record", "x", "passed", "--minutes", "soon"],
        &["pulse", "record", "x", "passed", "--repo", "other"],
    ] {
        assert_eq!(fx.bf(bad).code, 1, "{bad:?}");
    }
    assert_eq!(fx.bf(&["pulse", "nonsense"]).code, 2);
    assert_eq!(lines(), 3);
    // A machine without the key cannot record one, and says so with the fixed "no".
    let o = reader(&fx, &["pulse", "record", "x", "passed", "--intent", "first"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
}

fn reader(fx: &Fx, args: &[&str]) -> Out {
    let state = tempfile::tempdir().unwrap();
    let state = state.path().to_string_lossy().to_string();
    fx.bf_env(&fx.root, args, "", &[("BF_STATE_HOME", &state)])
}

/// Every file below `dir`, with its content and the time it was written.
fn files(dir: &Path, out: &mut BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let (path, meta) = (e.path(), e.metadata().unwrap());
        if meta.is_dir() {
            files(&path, out);
        } else {
            let at = meta.modified().unwrap();
            out.insert(path.clone(), (fs::read(&path).unwrap(), at));
        }
    }
}

#[test]
fn pulse_writes_nothing_and_needs_no_network() {
    let fx = Fx::light_intent();
    job(&fx, "door", "Fix the door.\n");
    branch(&fx.root, "door-work");
    hand_back(&fx, "door", "branch: door-work\n");
    let ledger = "# Stands\n\n## Now\n\n- L-1 | task | Pick a name.\n  waits: you\n";
    fs::write(fx.project().layout.intent_git().join("ledger.md"), ledger).unwrap();
    // A remote that answers nobody.
    git(&fx.root, &["remote", "add", "origin", "https://localhost:1/none"]);
    let look = || {
        let mut all = BTreeMap::new();
        files(&fx.root, &mut all);
        files(&fx.state_base, &mut all);
        all
    };
    let before = look();
    for args in [&["pulse"][..], &["pulse", "--json"]] {
        let o = fx.must(args);
        assert!(o.stdout.contains("L-1: Pick a name."), "{}", o.stdout);
    }
    let after = look();
    let changed: Vec<&PathBuf> = after
        .iter()
        .filter(|(k, v)| before.get(*k) != Some(v))
        .map(|(k, _)| k)
        .collect();
    assert!(changed.is_empty() && before.len() == after.len(), "{changed:?}");
}

#[test]
fn pulse_says_what_it_does_not_know_here_and_names_each_repository() {
    let fx = Fx::workspace(&["app", "web"]).light();
    fx.human("a first word");
    let text = fx.must(&["pulse"]).stdout;
    assert!(text.contains("Commits on main in app") && text.contains("Commits on main in web"), "{text}");
    let o = fx.bf(&["pulse", "record", "x", "passed"]);
    assert!(o.code == 1 && o.stderr.contains("app, web"), "{}", o.all());
    fx.must(&["pulse", "record", "x", "passed", "--repo", "web"]);
    assert!(fx.must(&["pulse"]).stdout.contains("`x` in web, on a remote machine"));
    // A clone without the key and without one of the repositories.
    fs::remove_dir_all(fx.repo_dir("web")).unwrap();
    let o = reader(&fx, &["pulse", "--intent", "first"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("main in web: not known here"), "{}", o.stdout);
    assert!(o.stdout.contains("not synced: not known here"), "{}", o.stdout);
}

#[test]
fn pulse_says_since_when_the_human_is_waited_for() {
    let fx = Fx::light_intent();
    let add = ["decision", "add", "--important", "--what", "Use blue", "--why", "It is calm",
        "--undo", "Paint it", "--redo-cost", "small"];
    fx.must(&add);
    let v = pulse(&fx);
    let row = &v["waits"][0];
    assert_eq!((&row["for"], &row["since_from"]), (&json!("human"), &json!("said")), "{v}");
    let line = fx.intent_log_lines().into_iter().find(|e| e["kind"] == "decision.added");
    assert_eq!(row["since"], line.unwrap()["at"], "{v}");
}

/// A commit on top of `parents` at a moment, with no change of the checkout.
fn commit_at(dir: &Path, parents: &[&str], at: u64) -> String {
    let tree = git(dir, &["rev-parse", "main^{tree}"]);
    let mut c = std::process::Command::new("git");
    c.args(["-c", "user.name=t", "-c", "user.email=t@localhost", "commit-tree", &tree, "-m", "work"]);
    parents.iter().for_each(|p| {
        c.args(["-p", p]);
    });
    let date = format!("@{at} +0000");
    let o = c.current_dir(dir).env("GIT_AUTHOR_DATE", &date).env("GIT_COMMITTER_DATE", &date).output();
    let o = o.unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().trim().to_string()
}

/// A call that the engine's clock sees at `now`.
fn pulse_after(fx: &Fx, now: u64, args: &[&str]) -> Out {
    let now = now.to_string();
    let o = fx.bf_env(&fx.root, args, "", &[("BF_TEST_NOW", &now)]);
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

#[test]
fn pulse_counts_the_last_four_hours_and_the_busiest_one() {
    let fx = Fx::light_intent();
    let began = bf::util::now_secs();
    let hour = |n: u64| began + n * 3600 + 1800;
    let main = git(&fx.root, &["rev-parse", "main"]);
    // Two commits in each of three hours.
    let mut tip = main;
    for n in [1, 2, 3] {
        tip = commit_at(&fx.root, &[&tip], hour(n));
        tip = commit_at(&fx.root, &[&tip], hour(n) + 1);
    }
    let set = |tip: &str| git(&fx.root, &["update-ref", "refs/heads/main", tip]);
    set(&tip);
    let now = began + 5 * 3600;
    let look = || pulse_after(&fx, now, &["pulse", "--json"]).json();
    let count = |v: &Value, k: &str| -> Vec<u64> {
        let hours = v["hours"].as_array().unwrap();
        hours.iter().map(|h| h[k].as_u64().unwrap()).collect()
    };
    assert_eq!(count(&look(), "commits"), [0, 2, 2, 2]);

    // A branch from the start merges the trunk, which is then its second parent, and becomes the new trunk. What
    // others landed before stays in its hours.
    let base = git(&fx.root, &["rev-parse", &format!("{tip}~6")]);
    let own = commit_at(&fx.root, &[&base], hour(4));
    set(&commit_at(&fx.root, &[&own, &tip], hour(4) + 1));
    let v = look();
    let counts = (count(&v, "commits"), count(&v, "merges"));
    assert_eq!(counts, (vec![2, 2, 2, 2], vec![1, 0, 0, 0]), "{v}");
    assert_eq!(v["landed"][0]["hours"], v["hours"], "{v}");
    assert!(v["busiest_hour"]["commits"].as_u64().unwrap() >= 2, "{v}");
    let text = pulse_after(&fx, now, &["pulse"]).stdout;
    assert!(text.contains("the newest first: 2, 2, 2, 2 (merges among them: 1, 0, 0, 0)"), "{text}");
    assert!(text.contains("The busiest hour since the intent began: "), "{text}");
}

#[test]
fn pulse_says_what_finished_work_waits_for_and_the_longest_wait() {
    let fx = Fx::light_intent();
    let longest = || {
        let text = fx.must(&["pulse"]).stdout;
        text.lines().find(|l| l.starts_with("Longest wait: ")).unwrap().to_string()
    };
    assert!(longest().contains("nothing waits"), "{}", longest());
    job(&fx, "door", "Fix the door.\n");
    branch(&fx.root, "door-work");
    hand_back(&fx, "door", "branch: door-work\nat: 2026-01-02T00:00:00Z\n");
    assert!(fx.must(&["pulse"]).stdout.contains("what it waits for is not said"));
    assert_eq!(pulse(&fx)["finished"][0]["waits_for"], Value::Null);
    // A note in the job says it, and the word of the hand-back wins.
    job(&fx, "door", "waits: a check\n\nFix the door.\n");
    assert_eq!(pulse(&fx)["finished"][0]["waits_for"], "a check");
    hand_back(&fx, "door", "branch: door-work\nwaits: a reader\nat: 2026-01-02T00:00:00Z\n");
    let text = fx.must(&["pulse"]).stdout;
    assert!(text.contains("commits that the trunk lacks: 1, waits for: a reader"), "{text}");
    assert!(longest().contains("the job door on door-work, waits for: a reader"), "{}", longest());

    // An older question with no branch waits longer.
    job(&fx, "ask", "Which colour?\n");
    hand_back(&fx, "ask", "waits: a ruling\nat: 2026-01-01T00:00:00Z\n");
    let line = longest();
    assert!(line.contains("since 2026-01-01T00:00:00Z") && line.contains("The job ask "), "{line}");
    assert!(line.contains("It waits for: a ruling"), "{line}");
    assert_eq!(pulse(&fx)["longest_wait"]["since"], "2026-01-01T00:00:00Z");

    // Work that landed waits no more, and neither does a closed job.
    job(&fx, "ask", "state: closed\n");
    land(&fx.root, "door-work", "main");
    assert_eq!(pulse(&fx)["longest_wait"], Value::Null);
}

#[test]
fn pulse_prints_the_open_lines_of_the_list_of_slowness() {
    let fx = Fx::light_intent();
    let head = "Slow and still open, from `factory/slowness.md`:";
    assert!(!fx.must(&["pulse"]).stdout.contains(head));
    assert_eq!(pulse(&fx)["slowness"], Value::Null);
    let list = "# What costs time\n\nFree words.\n\n\
        - the first build | 90 s | no cache | a cache was added | 20 s\n\
        - the whole suite | 9 min | one queue | split in two |\n\
        - a ruling | 40 min\n";
    let file = fx.root.join("factory/slowness.md");
    fs::write(&file, list).unwrap();
    let text = fx.must(&["pulse"]).stdout;
    let open = "  the whole suite | 9 min | one queue | split in two |\n  a ruling | 40 min\n";
    assert!(text.contains(&format!("{head}\n{open}")), "{text}");
    assert!(!text.contains("the first build") && !text.contains("Free words"), "{text}");
    assert_eq!(pulse(&fx)["slowness"].as_array().unwrap().len(), 2);
    // A list with nothing open says so.
    fs::write(&file, "- x | 1 s | y | z | left as it is\n").unwrap();
    assert!(fx.must(&["pulse"]).stdout.contains(&format!("{head}\n  nothing")));
}

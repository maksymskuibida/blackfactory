//! One command reads and checks the intent log a bounded number of times, and a log remembered inside
//! one process is never stale: an append by the same process or by another one is seen at the next load.
//!
//! The test build of `bf` writes how many log loads a command asked for and how many of them really
//! read and checked the file, to the file `BF_TEST_LOAD_STATS` names.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// `n` checkpoints; the first has its unit landed and a review round that reported findings.
fn project(fx: &Fx, n: usize) {
    let mut recs: Vec<(&str, String)> = vec![(
        "requirement",
        "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".into(),
    )];
    for i in 1..=n {
        let (x, r) = (i * 10, i * 10 + 1);
        recs.push(("unit", format!("id=\"U-{i}\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a{i}.txt\"]\ncheckpoint=\"K-{i}\"\n")));
        recs.push(("check", format!("id=\"X-{i}\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a{i}.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-{i}\"\n")));
        recs.push(("check", format!("id=\"X-{x}\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a{i}.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n")));
        recs.push(("check", format!("id=\"X-{r}\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n")));
        recs.push(("checkpoint", format!("id=\"K-{i}\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-{i}\"]\nproves=[\"R-1\"]\nchecks=[\"X-{x}\",\"X-{r}\"]\n")));
    }
    for (k, t) in recs {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
    fx.must(&[
        "checks",
        "propose",
        "checkpoint-review=on",
        "idea-review=off:the test does not exercise it",
        "requirements-review=off:the test does not exercise it",
        "architecture-review=off:the test does not exercise it",
        "plan-review=off:the test does not exercise it",
        "--scope",
        "default",
    ]);
    fx.human("Yes, the checkpoint review is on.");
    fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    // Each checkpoint builds on the one before and only the first can land without closing, so the
    // others are planned: they cost status their share of every pass, as they do in a live run.
    for i in 1..=1 {
        let u = format!("U-{i}");
        let wc = PathBuf::from(
            fx.must(&["unit", "start", &u, "--json"]).json()["working_copy"]
                .as_str()
                .unwrap(),
        );
        fs::create_dir_all(wc.join("src")).unwrap();
        let file = format!("src/a{i}.txt");
        fs::write(wc.join(&file), "from the unit\n").unwrap();
        fx.must_in(
            &wc,
            &["evidence", "run", &format!("X-{i}"), "--unit", &u, "--", "test", "-f", &file],
        );
        fx.must(&["report", &u, "--result", "built"]);
        fx.must(&["report", &u, "--result", "built", "--role", "reviewer"]);
        fx.must(&["unit", "land", &u]);
    }
    for i in 1..=1 {
        let k = format!("K-{i}");
        fx.must(&["brief", &k, "--role", "reviewer", "--json"]);
        let body = json!({
            "areas": [{"area": "the close rule", "how": "read"}, {"area": "the file check", "how": "built and run"}],
            "findings": [{"title": "no edge case", "severity": "high", "where": "src/a.txt:1", "action": "handle it"}],
            "confirmed": [],
        });
        let o = fx.bf_stdin(
            &fx.root,
            &["report", &k, "--role", "reviewer", "--result", "findings", "--findings", "-"],
            &body.to_string(),
        );
        assert_eq!(o.code, 0, "{}", o.all());
        fx.must(&["checkpoint", "fix", &k, "--abort"]);
    }
}

/// Run a read-only command with the counters on: (log loads asked for, log files really read).
fn loads(fx: &Fx, args: &[&str]) -> (u64, u64) {
    let tmp = tempfile::tempdir().unwrap();
    let stats = tmp.path().join("loads.json");
    let o = fx.bf_env(&fx.root, args, "", &[("BF_TEST_LOAD_STATS", stats.to_str().unwrap())]);
    assert!(o.code == 0, "{args:?}: {}", o.all());
    let v: Value = serde_json::from_str(&fs::read_to_string(&stats).expect("stats written")).unwrap();
    (v["loads"].as_u64().unwrap(), v["reads"].as_u64().unwrap())
}

#[test]
fn a_command_reads_the_log_a_bounded_number_of_times() {
    let fx = Fx::new();
    project(&fx, 4);
    // The ceilings are what the commands cost today with a few checkpoints. They are a ledger of
    // regressions, not a goal: the loads asked for fall when one state object serves a command.
    let (l, r) = loads(&fx, &["status", "--json"]);
    assert!(l <= 200, "status asked for {l} loads");
    assert!(r <= 4, "status read the log {r} times");
    let (l, r) = loads(&fx, &["next", "--json"]);
    assert!(l <= 200, "next asked for {l} loads");
    assert!(r <= 4, "next read the log {r} times");
    let (l, r) = loads(&fx, &["view", "index"]);
    assert!(l <= 200, "the view index asked for {l} loads");
    assert!(r <= 4, "the view index read the log {r} times");
}

#[test]
fn the_rounds_of_every_checkpoint_come_from_one_load() {
    let fx = Fx::new();
    project(&fx, 2);
    let (few, _) = loads(&fx, &["status", "--json"]);
    let fx = Fx::new();
    project(&fx, 5);
    let (many, _) = loads(&fx, &["status", "--json"]);
    // Each planned checkpoint may add a load of its own elsewhere; its rounds add none. Only the first
    // checkpoint has rounds here, so this bounds the growth rather than proving the pass.
    // Three more checkpoints add no load of the log for their rounds.
    assert!(many <= few + 3, "loads grew with the checkpoints: {few} then {many}");
}

#[test]
fn a_load_sees_an_append_of_the_same_process_and_of_another_process() {
    let fx = Fx::new();
    project(&fx, 1);
    let p = fx.project();
    let first = bf::events::load_log(&p).unwrap();
    // Loaded again with nothing changed: the same log.
    assert_eq!(bf::events::load_log(&p).unwrap().events.len(), first.events.len());
    // Its own append.
    bf::events::append(&p, "amend.open", json!({"amend": "A-1", "ids": ["R-1"], "impact": null, "impact_ids": []})).unwrap();
    let second = bf::events::load_log(&p).unwrap();
    assert_eq!(second.events.len(), first.events.len() + 1);
    assert!(second.chain_ok && second.head_error.is_none(), "{:?}", second.chain_error);
    // Another process's append, between two loads of this one.
    fx.human("A message from the human between two reads.");
    let third = bf::events::load_log(&p).unwrap();
    assert!(third.events.len() > second.events.len(), "the append of another process went unseen");
    let lines = fs::read_to_string(p.log_path()).unwrap().lines().count();
    assert_eq!(third.events.len(), lines);
    assert!(third.chain_ok && third.head_error.is_none(), "{:?}", third.chain_error);
}

#[test]
fn a_log_changed_behind_the_process_is_read_and_refused_again() {
    let fx = Fx::new();
    project(&fx, 1);
    let p = fx.project();
    let good = bf::events::load_log(&p).unwrap();
    assert!(good.chain_ok);
    // Cut the last line off the file: the same process must see a log that disagrees with its head.
    let path = p.log_path();
    let text = fs::read_to_string(&path).unwrap();
    let cut = text.trim_end().rfind('\n').unwrap() + 1;
    fs::write(&path, &text[..cut]).unwrap();
    let bad = bf::events::load_log(&p).unwrap();
    assert!(bad.head_error.is_some(), "the roll back went unseen");
}

#[test]
fn an_edit_of_the_same_length_is_read_and_refused_again() {
    let fx = Fx::new();
    project(&fx, 1);
    let p = fx.project();
    assert!(bf::events::load_log(&p).unwrap().chain_ok);
    // Change one byte near the start and keep the length: the file's modified time moves, so the
    // load reads and checks the file again and the seal no longer agrees.
    let path = p.log_path();
    let mut bytes = fs::read(&path).unwrap();
    let at = bytes.iter().position(|b| *b == b'a').unwrap();
    bytes[at] = b'b';
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, &bytes).unwrap();
    assert!(!bf::events::load_log(&p).unwrap().chain_ok, "the edit went unseen");
}

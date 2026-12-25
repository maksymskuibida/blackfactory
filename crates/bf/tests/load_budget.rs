//! One command reads and checks the intent log a bounded number of times, and a log remembered inside
//! one process is never stale: an append by the same process or by another one is seen at the next load.
//!
//! The test build of `bf` writes how many log loads a command asked for and how many of them really
//! read and checked the file, to the file `BF_TEST_LOAD_STATS` names.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;

/// Run a read-only command with the counters on: (log loads asked for, log files really read).
fn loads(fx: &Fx, args: &[&str]) -> (u64, u64) {
    let tmp = tempfile::tempdir().unwrap();
    let stats = tmp.path().join("loads.json");
    let o = fx.bf_env(&fx.root, args, "", &[("BF_TEST_LOAD_STATS", stats.to_str().unwrap())]);
    assert!(o.code == 0, "{args:?}: {}", o.all());
    let v: Value = serde_json::from_str(&fs::read_to_string(&stats).expect("stats written")).unwrap();
    (v["loads"].as_u64().unwrap(), v["reads"].as_u64().unwrap())
}

/// An intent with a filled log: twelve gates, as many promises and entries of the list, and everything that fills
/// the state. A command that reads the log once for each of them passes no ceiling.
fn full_log() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    let held = bf::events::load_log(&p).unwrap().events.len() as u64;
    let mut rows = lines_that_fill_the_state(held);
    for n in 0..12 {
        let gate = format!("part-{n}");
        rows.push(("gate.opened".into(), json!({"gate": gate, "gate_kind": "design"})));
        let page = json!({"name": format!("gate-{gate}"), "url": "https://example.com/pages/x"});
        rows.push(("page.published".into(), page));
        let entry = bf::flowcmd::events::decision_added(
            &format!("D-{}", n + 2), true, "One table.", "Less code.", "Split it.", "An hour.", "s1",
        );
        rows.push(("decision.added".into(), entry));
    }
    bf::context::record::append_many_at(&p, bf::events::Place::Intent, rows).unwrap();
    fs::create_dir_all(p.records_dir()).unwrap();
    let promises: String = (1..=12)
        .map(|n| format!("- N-{n} | promise | Page {n} loads in a second.\n"))
        .collect();
    fs::write(p.records_dir().join("design.md"), format!("# Design\n\n## Requirements\n\n{promises}")).unwrap();
    let asker = bf::context::caller::Caller {
        session: "asker".into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    bf::verify::start::start(&mut bf::statecache::Cx::new(&p), &asker, &[]).unwrap();
    fx
}

#[test]
fn a_command_reads_the_log_a_bounded_number_of_times() {
    let fx = full_log();
    let (l, r) = loads(&fx, &["status", "--json"]);
    assert!(l <= 20, "status asked for {l} loads");
    assert!(r <= 4, "status read the log {r} times");
    let (l, r) = loads(&fx, &["next", "--json"]);
    assert!(l <= 20, "next asked for {l} loads");
    assert!(r <= 4, "next read the log {r} times");
}

#[test]
fn a_load_sees_an_append_of_the_same_process_and_of_another_process() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let first = bf::events::load_log(&p).unwrap();
    // Loaded again with nothing changed: the same log.
    assert_eq!(bf::events::load_log(&p).unwrap().events.len(), first.events.len());
    // Its own append.
    bf::context::record::append(&p, "page.published", json!({"name": "plan", "url": "https://example.com/pages/plan"})).unwrap();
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
    let fx = Fx::light_intent();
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
    let fx = Fx::light_intent();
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

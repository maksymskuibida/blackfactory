//! The context of a command reads the log warm: from the sealed part when it holds and the log goes on after its
//! head, and from the whole log otherwise, with the same answer. A line changed after the head is refused on
//! both ways. What another process wrote is read alone, also under the lock of the log.

use crate::common;
use bf::events::{self, Item, Place};
use bf::loadstats::{get, get_at, Kind};
use bf::lock::guards;
use bf::statecache::parts::{self, Identity};
use bf::statecache::Cx;
use bf::store::Project;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// An event that no reader makes anything of, so that a test counts lines and nothing else.
const FILLER: &str = "human.turn.rejected";

fn setup() -> (Fx, Project) {
    let fx = Fx::light_intent();
    let p = fx.project();
    (fx, p)
}

fn fill(p: &Project, n: usize) {
    let items = (0..n).map(|i| (FILLER.to_string(), json!({"n": i}))).collect();
    bf::context::record::append_many_at(p, Place::Intent, items).unwrap();
}

/// Whole reads of the intent's log, events read after a head, and replays.
fn counts() -> [u64; 3] {
    [
        get_at(Kind::LogWholeReads, Place::Intent),
        get_at(Kind::LogEventsAfterHead, Place::Intent),
        get(Kind::Replays),
    ]
}

fn text(st: &bf::state::fold::State) -> Value {
    serde_json::to_value(st).unwrap()
}

/// The state as a new context gives it.
fn view(p: &Project) -> Value {
    text(Cx::new(p).state().unwrap())
}

/// The same from the log itself, with no cache.
fn raw(p: &Project) -> Value {
    text(&bf::state::fold::replay(p).unwrap())
}

fn part(p: &Project) -> PathBuf {
    bf::statecache::cache_dir(p).join("state.json")
}

#[test]
fn a_log_that_extends_the_cached_head_checks_and_folds_only_the_tail() {
    for n in [1usize, 10, 100] {
        let (_fx, p) = setup();
        view(&p);
        fill(&p, n);
        let before = counts();
        let got = view(&p);
        let after = counts();
        assert_eq!(after[0], before[0], "no whole read for {n}");
        assert_eq!(after[1] - before[1], n as u64, "exactly the tail for {n}");
        assert_eq!(after[2], before[2], "no replay for {n}");
        assert_eq!(got, raw(&p), "same output for {n}");
    }
}

#[test]
fn a_tail_in_which_one_event_was_changed_is_refused() {
    let (_fx, p) = setup();
    view(&p);
    fill(&p, 3);
    let log = fs::read_to_string(p.log_path()).unwrap();
    let mut lines: Vec<String> = log.lines().map(String::from).collect();
    let at = lines.len() - 2;
    assert!(lines[at].contains("\"n\":1"), "{}", lines[at]);
    lines[at] = lines[at].replace("\"n\":1", "\"n\":7");
    fs::write(p.log_path(), format!("{}\n", lines.join("\n"))).unwrap();
    assert!(Cx::new(&p).state().is_err());
}

#[test]
fn a_context_with_a_deleted_or_garbled_part_throws_it_away_and_gives_the_same_output() {
    type Spoil = fn(&Project);
    let causes: [(&str, Spoil); 4] = [
        ("missing", |p| fs::remove_file(part(p)).unwrap()),
        ("garbled", |p| {
            let mut b = fs::read(part(p)).unwrap();
            let at = b.len() / 2;
            b[at] ^= 0x55;
            fs::write(part(p), b).unwrap();
        }),
        ("empty", |p| fs::write(part(p), b"").unwrap()),
        ("folder gone", |p| {
            fs::remove_dir_all(bf::statecache::cache_dir(p)).unwrap();
        }),
    ];
    for (name, spoil) in causes {
        let (_fx, p) = setup();
        view(&p);
        assert!(part(&p).is_file(), "the part was written");
        spoil(&p);
        assert_eq!(view(&p), raw(&p), "{name}");
    }
}

#[test]
fn a_cached_head_not_found_in_the_log_takes_the_cold_path() {
    let (_fx, p) = setup();
    view(&p);
    // A sealed part whose head names a hash the log does not hold.
    let id = Identity::of(&p, Cx::new(&p).origin());
    let held = parts::read(&p, &id).expect("the part holds");
    let mut head = held.head.clone();
    head.last_hash = "f".repeat(64);
    assert!(parts::write(&p, &id, &head, held.body));
    let before = counts();
    let got = view(&p);
    assert_eq!(counts()[0] - before[0], 1, "the whole log is checked once");
    assert_eq!(got, raw(&p));
}

#[test]
fn a_log_cut_short_after_the_cache_takes_the_cold_path_with_the_same_output() {
    let (_fx, p) = setup();
    fill(&p, 5);
    view(&p);
    let log = fs::read_to_string(p.log_path()).unwrap();
    let mut lines: Vec<&str> = log.lines().collect();
    lines.truncate(lines.len() - 3);
    fs::write(p.log_path(), format!("{}\n", lines.join("\n"))).unwrap();
    let mut cx = Cx::new(&p);
    let st = cx.state().unwrap();
    assert!(st.head_error.is_some(), "rolled back, as the whole check says");
    assert_eq!(text(st), raw(&p));
}

#[test]
fn a_renewal_folds_what_another_process_wrote_and_reads_only_the_changed_files() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    cx.state().unwrap();
    fill(&p, 4);
    let before = counts();
    cx.renew().unwrap();
    let got = text(cx.state().unwrap());
    let after = counts();
    assert_eq!(after[0], before[0], "no whole read");
    assert_eq!(after[1] - before[1], 4, "the tail only");
    assert_eq!(got, raw(&p));
}

#[test]
fn an_append_a_record_put_and_a_receipt_sealed_through_the_context_leave_nothing_to_read() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    cx.state().unwrap();
    cx.append(vec![Item::new(FILLER, json!({"n": 1}))]).unwrap();
    let before = counts();
    let got = text(cx.state().unwrap());
    cx.renew().unwrap();
    cx.state().unwrap();
    assert_eq!(counts(), before, "the context folded its own line in");
    assert_eq!(got, raw(&p));
}

#[test]
fn a_second_miss_of_the_append_section_in_a_row_is_refused_after_one_cold_path() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    cx.state().unwrap();
    let log = fs::read(p.log_path()).unwrap();
    let before = counts();
    let line = |n: u64| vec![Item::new(FILLER, json!({"n": n}))];
    let mut calls = 0;
    let err = cx
        .append_through(line(1), |_, _, _| {
            calls += 1;
            Ok(events::Appended::NotExtending)
        })
        .expect_err("the second miss in a row is refused");
    assert_eq!(calls, 2, "the section was called again once, not more");
    assert_eq!(counts()[0] - before[0], 1, "one cold path between the two calls");
    let why = bf::strings::t("events.tail.moved_twice", &[]);
    assert!(err.to_string().contains(&why), "{err}");
    assert_eq!(fs::read(p.log_path()).unwrap(), log, "nothing written");
    // A miss followed by a hit lands, once.
    let mut n = 0;
    let out = cx
        .append_through(line(2), |p, items, head| {
            n += 1;
            if n == 1 {
                Ok(events::Appended::NotExtending)
            } else {
                bf::context::record::append_items_at(p, Place::Intent, items, head)
            }
        })
        .unwrap();
    assert_eq!((out.len(), n), (1, 2));
}

#[test]
fn the_log_guard_renews_and_parses_only_the_new_events() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    cx.state().unwrap();
    fill(&p, 3);
    let before = counts();
    drop(guards::intent_log(&mut cx, "x").unwrap());
    let after = counts();
    assert_eq!(after[0], before[0], "no whole read");
    assert_eq!(after[1] - before[1], 3, "only the new events");
    drop(guards::intent_log(&mut cx, "x").unwrap());
    assert_eq!(counts(), after, "nothing new, nothing read");
}

#[test]
fn a_fresh_context_under_a_held_log_lock_is_refused_not_read_with_no_lock() {
    let (_fx, p) = setup();
    let mut a = Cx::new(&p);
    let mut b = Cx::new(&p);
    let _log = guards::intent_log(&mut a, "x").unwrap();
    let before = counts();
    // The workspace's lock ranks before the one held, so the fill of the second context is refused.
    assert!(guards::intent_log(&mut b, "x").is_err());
    assert_eq!(counts(), before);
}

#[test]
fn a_new_context_with_the_parts_current_reads_no_whole_log_scan_or_file() {
    let (_fx, p) = setup();
    let want = view(&p);
    let before = counts();
    assert_eq!(view(&p), want);
    assert_eq!(counts(), before, "no line of the log is read again");
}

#[test]
fn a_context_made_from_the_files_reads_and_writes_no_part() {
    let (_fx, p) = setup();
    let _ = fs::remove_dir_all(bf::statecache::cache_dir(&p));
    let got = text(Cx::uncached(&p).state().unwrap());
    assert!(!part(&p).exists());
    assert_eq!(got, raw(&p));
    // Nor is one that is there looked at: a spoiled part stays as it lies.
    view(&p);
    fs::write(part(&p), b"spoiled").unwrap();
    assert_eq!(text(Cx::uncached(&p).state().unwrap()), raw(&p));
    assert_eq!(fs::read(part(&p)).unwrap(), b"spoiled");
}

#[test]
fn the_part_lies_in_the_state_folder_and_in_no_commit() {
    let (fx, p) = setup();
    view(&p);
    assert!(part(&p).is_file());
    assert!(part(&p).starts_with(&fx.state_base), "{}", part(&p).display());
    assert!(!part(&p).starts_with(&fx.root));
}

#[test]
fn the_log_guard_reads_no_workspace_log_and_the_workspace_guard_does() {
    let (_fx, p) = setup();
    let ws = || get_at(Kind::LogWholeReads, Place::Workspace);
    // A fresh context reads the workspace's log before the lock is taken, and nothing of it under the lock.
    let mut cx = Cx::new(&p);
    let mut log = guards::intent_log(&mut cx, "x").unwrap();
    let held = ws();
    log.state().unwrap();
    log.log_lines().unwrap();
    assert_eq!(ws(), held);
    drop(log);
    let items = vec![(FILLER.to_string(), json!({"n": 1}))];
    bf::context::record::append_many_at(&p, Place::Workspace, items).unwrap();
    let before = ws();
    drop(guards::intent_log(&mut cx, "x").unwrap());
    assert_eq!(ws(), before, "the order of the locks allows no read of it");
}

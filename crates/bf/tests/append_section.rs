//! The append's short section checks only the tail after a cached head, writes nothing on a head that does not
//! extend, marks the guard inputs in the head, and refuses the quiet mark on any event but a human turn. A head
//! that lies behind the log is healed by the next append.

use crate::common;
use bf::events::{self, Appended, CachedHead, Item, Place};
use bf::loadstats::{get_at, Kind};
use bf::statecache::Cx;
use bf::store::Project;
use common::*;
use serde_json::{json, Value};
use std::fs;

fn cached(p: &Project) -> CachedHead {
    let log = events::load_whole(p, Place::Intent).unwrap();
    CachedHead {
        count: log.events.len() as u64,
        len: log.file_len as u64,
        last_hash: log.last_hash.clone(),
        first_seq: 1,
    }
}

fn note(p: &Project, n: u64) {
    bf::context::record::append(p, "human.turn.rejected", json!({"n": n})).unwrap();
}

fn done(a: Appended) -> Vec<Value> {
    match a {
        Appended::Done(v) => v,
        Appended::NotExtending => panic!("the head should extend"),
    }
}

fn setup() -> (Fx, Project) {
    let fx = Fx::light_intent();
    let p = fx.project();
    for n in 1..=3 {
        note(&p, n);
    }
    (fx, p)
}

#[test]
fn the_section_parses_only_the_tail_after_the_cached_head() {
    let (_fx, p) = setup();
    let head = cached(&p);
    note(&p, 4);
    note(&p, 5);
    let parsed = get_at(Kind::LogEventsAfterHead, Place::Intent);
    let before = get_at(Kind::LogFirstLineBytes, Place::Intent);
    let whole = get_at(Kind::LogWholeReads, Place::Intent);
    let out = done(
        bf::context::record::append_items_at(
            &p,
            Place::Intent,
            vec![Item::new("human.turn.rejected", json!({"n": 6}))],
            &head,
        )
        .unwrap(),
    );
    assert_eq!(out[0]["seq"], head.count + 3);
    assert_eq!(get_at(Kind::LogEventsAfterHead, Place::Intent) - parsed, 2);
    // The first line of the open part is read to see where it begins, and counted; nothing more.
    let prefix = get_at(Kind::LogFirstLineBytes, Place::Intent) - before;
    assert!(prefix > 0 && prefix <= 1024, "the first line only: {prefix}");
    assert_eq!(get_at(Kind::LogWholeReads, Place::Intent), whole);
    let log = events::load_whole(&p, Place::Intent).unwrap();
    assert!(log.chain_ok, "{:?}", log.chain_error);
    assert_eq!(log.events.len() as u64, head.count + 3);
}

/// Rotate the log of the workspace by hand: its events go to closed part 1 and the open log holds the
/// `log.rotated` event that carries the part's hash.
fn rotate(p: &Project, place: Place) {
    let key = p.read_key().unwrap();
    let path = place.log_path(p);
    let bytes = fs::read(&path).unwrap();
    let log = events::load_whole(p, place).unwrap();
    let last = log.events.len() as u64;
    let parts = path.parent().unwrap().join("parts");
    fs::create_dir_all(&parts).unwrap();
    fs::write(parts.join("000001.jsonl"), &bytes).unwrap();
    let mut m = serde_json::Map::new();
    m.insert("seq".into(), json!(last + 1));
    m.insert("prev".into(), json!(log.last_hash));
    m.insert("at".into(), json!("2026-12-01T10:00:00Z"));
    m.insert("kind".into(), json!("log.rotated"));
    m.insert("part".into(), json!(1));
    m.insert("first_seq".into(), json!(1));
    m.insert("last_seq".into(), json!(last));
    m.insert("sha256".into(), json!(bf::util::sha256_hex(&bytes)));
    m.insert("length".into(), json!(bytes.len()));
    m.insert("last_hash".into(), json!(log.last_hash));
    if let Some(name) = place.seal_name(p) {
        m.insert("_in".into(), json!(name));
    }
    let h = events::event_hash(&key, &log.last_hash, &m);
    m.insert("h".into(), json!(h));
    fs::write(&path, format!("{}\n", serde_json::to_string(&m).unwrap())).unwrap();
    let mut head = events::read_head_at(p, place).unwrap();
    head.count = last + 1;
    head.last_hash = h;
    events::write_head_at(p, place, &head).unwrap();
}

/// No engine closes a part of a log, so a rotated log is one that somebody else wrote. Nothing is written to it
/// from a head that is older than the rotation, and the log of an intent then reads as an old run.
#[test]
fn a_head_older_than_a_rotation_writes_nothing() {
    let (_fx, p) = setup();
    let line = |n: u64| ("human.turn.rejected".to_string(), json!({"n": n}));
    bf::context::record::append_many_at(&p, Place::Workspace, vec![line(1)]).unwrap();
    for at in [Place::Workspace, Place::Intent] {
        let log = events::load_whole(&p, at).unwrap();
        let stale = CachedHead {
            count: log.events.len() as u64,
            len: log.file_len as u64,
            last_hash: log.last_hash.clone(),
            first_seq: 1,
        };
        rotate(&p, at);
        assert!(events::load_whole(&p, at).unwrap().chain_ok);
        let open = fs::read(at.log_path(&p)).unwrap();
        let head = events::read_head_at(&p, at).unwrap().count;
        let (kind, data) = line(9);
        let r = bf::context::record::append_items_at(&p, at, vec![Item::new(&kind, data)], &stale);
        match at {
            Place::Workspace => assert!(matches!(r, Ok(Appended::NotExtending)), "{r:?}"),
            Place::Intent => assert!(r.is_err(), "{r:?}"),
        }
        assert_eq!(fs::read(at.log_path(&p)).unwrap(), open, "nothing written");
        assert_eq!(events::read_head_at(&p, at).unwrap().count, head);
    }
}

fn input_of(p: &Project) -> Option<u64> {
    events::read_head(p).unwrap().input_seq
}

fn quiet_turn(data: Value) -> Item {
    Item {
        kind: "human.turn".into(),
        data,
        quiet: true,
    }
}

fn one(p: &Project, item: Item) -> Vec<Value> {
    let head = cached(p);
    done(bf::context::record::append_items_at(p, Place::Intent, vec![item], &head).unwrap())
}

#[test]
fn input_seq_moves_for_the_right_kinds_only() {
    let (_fx, p) = setup();
    one(&p, Item::new("human.turn.rejected", json!({"n": 1})));
    let start = input_of(&p);
    assert!(start.is_some(), "a head with none counts its count as the input");
    assert_eq!(input_of(&p), start, "a rejected turn moves no input");
    one(&p, Item::new("human.turn.rejected", json!({"text": "x"})));
    assert_eq!(input_of(&p), start, "a rejected turn moves no input");
    one(&p, quiet_turn(json!({"text": "quiet", "session": "s"})));
    assert_eq!(input_of(&p), start, "a quiet turn moves no input");
    let e = one(&p, Item::new("human.turn", json!({"text": "loud", "session": "s"})));
    assert_eq!(input_of(&p), e[0]["seq"].as_u64());
    assert_eq!(
        events::read_head(&p).unwrap().input_hash.as_deref(),
        e[0]["h"].as_str()
    );
    let e = one(&p, Item::new("run.note", json!({"note": "n"})));
    assert_eq!(input_of(&p), e[0]["seq"].as_u64());
    // Several in one append: the last that may change the table.
    let head = cached(&p);
    let out = done(
        bf::context::record::append_items_at(
            &p,
            Place::Intent,
            vec![
                Item::new("run.note", json!({"note": "a"})),
                Item::new("human.turn.rejected", json!({"n": 2})),
            ],
            &head,
        )
        .unwrap(),
    );
    assert_eq!(input_of(&p), out[0]["seq"].as_u64());
}

#[test]
fn the_quiet_mark_is_refused_on_any_other_kind() {
    let (_fx, p) = setup();
    let head = cached(&p);
    let before = fs::read(p.log_path()).unwrap();
    let r = bf::context::record::append_items_at(
        &p,
        Place::Intent,
        vec![Item {
            kind: "run.note".into(),
            data: json!({"note": "n"}),
            quiet: true,
        }],
        &head,
    );
    assert!(r.is_err());
    assert_eq!(fs::read(p.log_path()).unwrap(), before);
}

#[test]
fn a_head_with_no_input_seq_gets_its_count_when_no_guard_input_is_written() {
    let (_fx, p) = setup();
    let mut head = events::read_head(&p).unwrap();
    let (count, last) = (head.count, head.last_hash.clone());
    head.input_seq = None;
    head.input_hash = None;
    events::write_head(&p, &head).unwrap();
    one(&p, Item::new("human.turn.rejected", json!({"n": 7})));
    one(&p, Item::new("human.turn.rejected", json!({"text": "x"})));
    one(&p, quiet_turn(json!({"text": "q", "session": "s"})));
    let h = events::read_head(&p).unwrap();
    assert_eq!(h.input_seq, Some(count));
    assert_eq!(h.input_hash.as_deref(), Some(last.as_str()));
    assert_eq!(h.count, count + 3);
}

/// A rotated open log that is longer than the stale cached length, with a valid event at that length
/// that follows the cached hash: only the check of the open part's first sequence refuses it.
#[test]
fn the_first_sequence_check_alone_refuses_a_rotated_log_that_looks_like_an_extension() {
    let (_fx, p) = setup();
    let stale = cached(&p);
    let key = p.read_key().unwrap();
    let mut a = serde_json::Map::new();
    a.insert("seq".into(), json!(50));
    a.insert("prev".into(), json!("0".repeat(64)));
    a.insert("at".into(), json!("2026-12-01T10:00:00Z"));
    a.insert("kind".into(), json!("human.turn.rejected"));
    let ha = events::event_hash(&key, &"0".repeat(64), &a);
    a.insert("h".into(), json!(ha));
    let first = format!("{}\n", serde_json::to_string(&a).unwrap());
    // Make the first line exactly as long as the cached length.
    let pad = (stale.len as usize).saturating_sub(first.len());
    assert!(first.len() <= stale.len as usize, "the fixture's first line is short enough");
    a.insert("pad".into(), json!("x".repeat(pad.saturating_sub(10))));
    let mut line = String::new();
    for extra in 0..20usize {
        let mut m = a.clone();
        m.remove("h");
        m.insert("pad".into(), json!("x".repeat(pad.saturating_sub(10) + extra)));
        let h = events::event_hash(&key, &"0".repeat(64), &m);
        m.insert("h".into(), json!(h));
        line = format!("{}\n", serde_json::to_string(&m).unwrap());
        if line.len() == stale.len as usize {
            break;
        }
    }
    assert_eq!(line.len(), stale.len as usize, "first line fits the cached length");
    let first_hash: String = serde_json::from_str::<Value>(&line).unwrap()["h"]
        .as_str()
        .unwrap()
        .to_string();
    let mut b = serde_json::Map::new();
    b.insert("seq".into(), json!(stale.count + 1));
    b.insert("prev".into(), json!(stale.last_hash));
    b.insert("at".into(), json!("2026-12-01T10:00:01Z"));
    b.insert("kind".into(), json!("human.turn.rejected"));
    let hb = events::event_hash(&key, &stale.last_hash, &b);
    b.insert("h".into(), json!(hb));
    fs::write(
        p.log_path(),
        format!("{line}{}\n", serde_json::to_string(&b).unwrap()),
    )
    .unwrap();
    let mut head = events::read_head(&p).unwrap();
    head.count = stale.count + 1;
    head.last_hash = hb;
    events::write_head(&p, &head).unwrap();
    let _ = first_hash;
    // The line at the cached length would extend the cached head, but the open part begins at 50.
    let r = events::load_tail(&p, Place::Intent, &stale).unwrap();
    assert!(matches!(r, events::Tail::NotExtending));
    // The same log with the first sequence the cache knew extends: the check is the only difference.
    let as_known = CachedHead {
        first_seq: 50,
        ..stale.clone()
    };
    assert!(matches!(
        events::load_tail(&p, Place::Intent, &as_known).unwrap(),
        events::Tail::Extends(_)
    ));
}

fn holds() -> Vec<u64> {
    bf::loadstats::totals()["hold_events_parsed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect()
}

#[test]
fn a_reading_hold_parses_no_more_than_the_tail() {
    let (_fx, p) = setup();
    let head = cached(&p);
    note(&p, 4);
    note(&p, 5);
    let seen = holds().len();
    let t = events::load_tail(&p, Place::Intent, &head).unwrap();
    assert!(matches!(t, events::Tail::Extends(ref r) if r.events.len() == 2));
    events::load_whole(&p, Place::Intent).unwrap();
    let h = holds();
    assert!(h.len() >= seen + 2, "every shared hold is recorded: {h:?}");
    assert!(h[seen..].iter().all(|n| *n <= 2), "no hold parses more than the tail: {h:?}");
}

/// A hold counts every event parsed inside it, whatever the path: a whole parse inside a hold records
/// the whole log, so the test above can fail.
#[test]
fn a_whole_parse_inside_a_hold_is_recorded_in_it() {
    let (_fx, p) = setup();
    let total = events::load_whole(&p, Place::Intent).unwrap().events.len() as u64;
    let seen = holds().len();
    {
        let _outer = bf::loadstats::hold();
        events::load_whole(&p, Place::Intent).unwrap();
    }
    let h = holds();
    assert_eq!(h.len(), seen + 1, "one hold: {h:?}");
    assert!(h[seen] >= total, "the whole parse is in the hold: {h:?} for {total} events");
}

/// The warm section reads the whole log inside itself when an item needs the log's events; that read
/// is recorded in its hold, so a reading hold that parsed the whole log would show it.
#[test]
fn the_warm_section_records_the_whole_read_it_does_for_a_judged_item() {
    let (_fx, p) = setup();
    let head = cached(&p);
    let total = head.count;
    let big = |h: &[u64]| h.iter().filter(|n| **n >= total).count();
    let seen = big(&holds());
    // On a thread of its own, so no copy of the log is remembered and the section must parse it.
    std::thread::scope(|s| {
        s.spawn(|| {
            let _ = bf::context::record::append_items_at(
                &p,
                Place::Intent,
                vec![Item::new("word.recorded", json!({"turn": 1}))],
                &head,
            );
        });
    });
    let h = holds();
    assert!(
        big(&h) > seen,
        "the section read the whole log inside its hold: {h:?} for {total}"
    );
}

#[test]
fn every_log_hold_is_recorded() {
    let (_fx, p) = setup();
    let seen = holds().len();
    events::load_log(&p).unwrap();
    bf::state::workspace::replay_workspace(&p).unwrap();
    let h = holds();
    assert!(h.len() >= seen + 2, "the shared holds of the readers are recorded: {h:?}");
}

#[test]
fn the_append_section_is_a_hold_that_parses_only_the_tail() {
    let (_fx, p) = setup();
    let head = cached(&p);
    note(&p, 4);
    note(&p, 5);
    let seen = holds().len();
    one_from(&p, &head);
    let h = holds();
    assert_eq!(h.len(), seen + 1, "one hold for the section: {h:?}");
    assert_eq!(h[seen], 2, "the section parsed the two events of the tail");
}

fn one_from(p: &Project, head: &CachedHead) {
    done(
        bf::context::record::append_items_at(
            p,
            Place::Intent,
            vec![Item::new("human.turn.rejected", json!({"n": 6}))],
            head,
        )
        .unwrap(),
    );
}

#[test]
fn an_append_that_moved_the_input_renews_the_guard_table_and_one_that_did_not_does_not() {
    let (_fx, p) = setup();
    let _ = fs::remove_file(p.guard_path());
    one(&p, Item::new("human.turn.rejected", json!({"n": 1})));
    assert!(!p.guard_path().exists(), "a rejected turn renews no guard table");
    one(&p, quiet_turn(json!({"text": "q", "session": "s"})));
    assert!(!p.guard_path().exists(), "a quiet turn renews no guard table");
    one(&p, Item::new("run.note", json!({"note": "n"})));
    assert!(p.guard_path().exists(), "an input-moving append renews the guard table");
}

#[test]
fn a_failed_guard_renewal_is_not_a_failed_append() {
    let (_fx, p) = setup();
    let _ = fs::remove_file(p.guard_path());
    fs::create_dir_all(p.guard_path()).unwrap();
    let head = cached(&p);
    let out = bf::context::record::append_items_at(
        &p,
        Place::Intent,
        vec![Item::new("run.note", json!({"note": "n"}))],
        &head,
    )
    .expect("the events are durable, so the append is not a failure");
    let out = done(out);
    assert_eq!(out.len(), 1);
    let log = events::load_whole(&p, Place::Intent).unwrap();
    assert_eq!(log.events.len() as u64, head.count + 1, "written once");
    // The renewal is left due and reported at the end of the command.
    assert!(bf::context::record::after_command().is_err());
    assert!(bf::context::record::after_command().is_ok(), "reported once");
    fs::remove_dir_all(p.guard_path()).unwrap();
}

#[test]
fn the_command_ends_with_the_after_append_work() {
    let src = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/cli.rs")).unwrap();
    let at = src.find("fn run_command(").expect("run_command");
    let body = &src[at..at + 600];
    assert!(
        body.contains(".and(crate::context::record::after_command())"),
        "`cli::run_command` ends the command with `context::record::after_command()`"
    );
}

/// A process killed after it wrote its lines and before it moved the head leaves the log one event ahead
/// of the head file. The base path accepts that and the next append moves the head; so does the append
/// through the context, and the context after it reads warm.
#[test]
fn an_append_through_the_context_heals_a_head_one_event_behind_the_log() {
    let (_fx, p) = setup();
    let _ = Cx::new(&p).state().unwrap();
    let before = events::read_head_at(&p, Place::Intent).unwrap();
    note(&p, 4);
    events::write_head_at(&p, Place::Intent, &before).unwrap();
    let mut cx = Cx::new(&p);
    let out = cx
        .append(vec![Item::new("human.turn.rejected", json!({"n": 5}))])
        .unwrap();
    assert_eq!(out[0]["seq"], before.count + 2);
    let log = events::load_whole(&p, Place::Intent).unwrap();
    assert!(log.chain_ok && log.head_error.is_none(), "{:?}", log.head_error);
    assert_eq!(
        events::read_head_at(&p, Place::Intent).unwrap().count,
        log.events.len() as u64,
        "the head file reaches the log's count"
    );
    let whole = get_at(Kind::LogWholeReads, Place::Intent);
    let mut next = Cx::new(&p);
    let read = next.state().unwrap().clone();
    assert_eq!(get_at(Kind::LogWholeReads, Place::Intent), whole, "warm");
    let fresh = bf::state::fold::replay(&p).unwrap();
    assert!(read.chain_ok && read.head_error.is_none());
    assert_eq!(format!("{read:?}"), format!("{fresh:?}"));
}

/// The same kill, two events behind: the head names an event of the open part, and the appends after it bring
/// the head to the end of the log.
#[test]
fn a_head_several_events_behind_the_log_is_healed_by_the_section() {
    let (_fx, p) = setup();
    let _ = Cx::new(&p).state().unwrap();
    let before = events::read_head_at(&p, Place::Intent).unwrap();
    note(&p, 4);
    note(&p, 5);
    events::write_head_at(&p, Place::Intent, &before).unwrap();
    let mut cx = Cx::new(&p);
    cx.state().unwrap();
    cx.append(vec![Item::new("human.turn.rejected", json!({"n": 6}))])
        .unwrap();
    cx.append(vec![Item::new("human.turn.rejected", json!({"n": 7}))])
        .unwrap();
    let log = events::load_whole(&p, Place::Intent).unwrap();
    assert!(log.chain_ok && log.head_error.is_none());
    assert_eq!(
        events::read_head_at(&p, Place::Intent).unwrap().count,
        log.events.len() as u64
    );
}

/// The section writes lines, and what stands beside them is known by the door alone. A second caller would write lines
/// that leave a waiting message behind or a quick copy out of date.
#[test]
fn the_section_that_writes_lines_has_one_caller() {
    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut named = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if std::fs::read_to_string(&path).is_ok_and(|text| text.contains("append_lines")) {
                named.push(path.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap().display().to_string());
            }
        }
    }
    named.sort();
    assert_eq!(named, ["src/context/record.rs", "src/log/append.rs"]);
}

/// A command writes the messages that wait before it does anything. One that comes in after that is still waiting when the
/// command writes its own line from the head it holds: it is asked for once more under the lock, and it goes first.
#[test]
fn a_message_that_came_in_meanwhile_goes_before_the_line_of_the_command() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    let before = cx.state().unwrap().turns.len();
    let line = |n: u64| vec![Item::new("human.turn.rejected", json!({"n": n}))];
    // With nothing waiting, only the lines after the held head are read.
    let whole = get_at(Kind::LogWholeReads, Place::Intent);
    cx.append(line(4)).unwrap();
    assert_eq!(get_at(Kind::LogWholeReads, Place::Intent), whole);

    let said = json!({"text": "And one more thing.", "session": "s-1"});
    bf::turn_spool::put(&p, "human.turn", said, false).unwrap();
    let own = cx.append(line(5)).unwrap();
    assert_eq!((own.len(), &own[0]["n"]), (1, &json!(5)), "the command gets its own line back");
    let log = events::load_whole(&p, Place::Intent).unwrap();
    let last: Vec<&str> = log.events.iter().rev().take(2).map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(last, ["human.turn.rejected", "human.turn"], "the message stands before the line");
    assert!(log.chain_ok && log.head_error.is_none());
    assert_eq!(cx.state().unwrap().turns.len(), before + 1, "and the command sees it");
}

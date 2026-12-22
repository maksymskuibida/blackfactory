//! U-207 (C-48, R-113 acceptances 2, 3 and 6, R-124 acceptance 5): the warm read of a log's tail after a
//! cached head, the cold read across closed parts and snapshot files, and the refusals between them.

mod common;
use bf::events::{self, CachedHead, Place, Tail};
use bf::loadstats::{get_at, Kind};
use bf::store::Project;
use common::*;
use serde_json::{json, Value};
use std::fs;

fn say(p: &Project, n: u64) {
    events::append(p, "cost.recorded", json!({"n": n})).unwrap();
}

/// The cached head of the log as it is now.
fn cached(p: &Project) -> CachedHead {
    let log = events::load_whole(p, Place::Intent).unwrap();
    CachedHead {
        count: log.events.len() as u64,
        len: log.file_len as u64,
        last_hash: log.last_hash.clone(),
        first_seq: 1,
    }
}

fn extends(t: Tail) -> events::TailRead {
    match t {
        Tail::Extends(r) => r,
        Tail::NotExtending => panic!("the log should extend the cached head"),
    }
}

fn setup() -> (Fx, Project) {
    let fx = Fx::tiny_project();
    let p = fx.project();
    for n in 1..=3 {
        say(&p, n);
    }
    (fx, p)
}

#[test]
fn the_tail_after_a_cached_head_is_read_and_nothing_before_it() {
    let (_fx, p) = setup();
    let head = cached(&p);
    say(&p, 4);
    say(&p, 5);
    let before = get_at(Kind::LogEventsAfterHead, Place::Intent);
    let before_bytes = get_at(Kind::LogFirstLineBytes, Place::Intent);
    let r = extends(events::load_tail(&p, Place::Intent, &head).unwrap());
    assert_eq!(r.events.len(), 2);
    assert_eq!(r.events[0]["seq"], head.count + 1);
    assert_eq!(r.head.count, head.count + 2);
    assert_eq!(
        get_at(Kind::LogEventsAfterHead, Place::Intent) - before,
        2,
        "only the tail is parsed"
    );
    // Only the first line is read before the cached length, to see where the open part begins.
    let first_line = get_at(Kind::LogFirstLineBytes, Place::Intent) - before_bytes;
    assert!(
        first_line > 0 && first_line <= 1024,
        "the first line only: {first_line}"
    );
    // The head it gives is the next cached head: nothing is new after it.
    let again = extends(events::load_tail(&p, Place::Intent, &r.head).unwrap());
    assert!(again.events.is_empty());
}

#[test]
fn one_changed_event_in_the_tail_is_refused() {
    let (_fx, p) = setup();
    let head = cached(&p);
    say(&p, 4);
    say(&p, 5);
    let path = p.log_path();
    let text = fs::read_to_string(&path).unwrap();
    // Change the second new event's data, keeping its seal.
    let changed = text.replacen("\"n\":5", "\"n\":6", 1);
    assert_ne!(changed, text);
    fs::write(&path, changed).unwrap();
    assert!(events::load_tail(&p, Place::Intent, &head).is_err());
}

#[test]
fn a_changed_first_new_event_is_refused_not_taken_for_a_rewrite() {
    let (_fx, p) = setup();
    let head = cached(&p);
    say(&p, 4);
    let path = p.log_path();
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replacen("\"n\":4", "\"n\":9", 1)).unwrap();
    assert!(events::load_tail(&p, Place::Intent, &head).is_err());
}

#[test]
fn a_log_shorter_than_the_cached_length_does_not_extend() {
    let (_fx, p) = setup();
    let head = cached(&p);
    let path = p.log_path();
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    assert!(matches!(
        events::load_tail(&p, Place::Intent, &head).unwrap(),
        Tail::NotExtending
    ));
}

#[test]
fn a_log_whose_event_does_not_follow_the_cached_hash_does_not_extend() {
    let (_fx, p) = setup();
    let mut head = cached(&p);
    say(&p, 4);
    head.last_hash = "0".repeat(64);
    assert!(matches!(
        events::load_tail(&p, Place::Intent, &head).unwrap(),
        Tail::NotExtending
    ));
}

fn part_path(p: &Project, n: u64) -> std::path::PathBuf {
    p.log_path()
        .parent()
        .unwrap()
        .join("parts")
        .join(format!("{n:06}.jsonl"))
}

/// The `log.rotated` event that names part 1 of the log as it is now, sealed by hand.
fn rotated_line(p: &Project, bytes: &[u8]) -> (String, String, u64) {
    let key = p.read_key().unwrap();
    let log = events::load_whole(p, Place::Intent).unwrap();
    let last = log.events.len() as u64;
    let last_hash = log.last_hash.clone();
    let mut m = serde_json::Map::new();
    m.insert("seq".into(), json!(last + 1));
    m.insert("prev".into(), json!(last_hash));
    m.insert("at".into(), json!("2026-12-01T10:00:00Z"));
    m.insert("kind".into(), json!("log.rotated"));
    m.insert("part".into(), json!(1));
    m.insert("first_seq".into(), json!(1));
    m.insert("last_seq".into(), json!(last));
    m.insert("sha256".into(), json!(bf::util::sha256_hex(bytes)));
    m.insert("length".into(), json!(bytes.len()));
    m.insert("last_hash".into(), json!(last_hash));
    let h = events::event_hash(&key, &last_hash, &m);
    m.insert("h".into(), json!(h));
    (
        format!("{}\n", serde_json::to_string(&m).unwrap()),
        h,
        last + 1,
    )
}

/// Rotate the log by hand: its events go to closed part 1 and the open log holds the `log.rotated`
/// event that carries the part's hash.
fn rotate(p: &Project) -> (u64, u64) {
    let bytes = fs::read(p.log_path()).unwrap();
    let last = events::load_whole(p, Place::Intent).unwrap().events.len() as u64;
    fs::create_dir_all(part_path(p, 1).parent().unwrap()).unwrap();
    fs::write(part_path(p, 1), &bytes).unwrap();
    let (line, h, count) = rotated_line(p, &bytes);
    fs::write(p.log_path(), line).unwrap();
    let mut head = events::read_head(p).unwrap();
    head.count = count;
    head.last_hash = h;
    events::write_head(p, &head).unwrap();
    (1, last)
}

/// A cut rotation: part 1 written, and the `log.rotated` event appended to the whole open log, which
/// is not yet replaced (with the event) or has not even got the event (without it).
fn cut_rotation(p: &Project, with_event: bool) {
    let bytes = fs::read(p.log_path()).unwrap();
    fs::create_dir_all(part_path(p, 1).parent().unwrap()).unwrap();
    fs::write(part_path(p, 1), &bytes).unwrap();
    if with_event {
        let (line, h, count) = rotated_line(p, &bytes);
        let mut text = String::from_utf8(bytes).unwrap();
        text.push_str(&line);
        fs::write(p.log_path(), text).unwrap();
        let mut head = events::read_head(p).unwrap();
        head.count = count;
        head.last_hash = h;
        events::write_head(p, &head).unwrap();
    }
}

/// Write one more event after a rotation by hand: the engine's own append learns the parts later.
fn seal_after(p: &Project, n: u64) {
    let key = p.read_key().unwrap();
    let head = events::read_head(p).unwrap();
    let mut m = serde_json::Map::new();
    m.insert("seq".into(), json!(head.count + 1));
    m.insert("prev".into(), json!(head.last_hash));
    m.insert("at".into(), json!("2026-12-01T10:00:01Z"));
    m.insert("kind".into(), json!("cost.recorded"));
    m.insert("n".into(), json!(n));
    let h = events::event_hash(&key, &head.last_hash, &m);
    m.insert("h".into(), json!(h));
    let mut text = fs::read_to_string(p.log_path()).unwrap();
    text.push_str(&serde_json::to_string(&m).unwrap());
    text.push('\n');
    fs::write(p.log_path(), text).unwrap();
    let mut head = head;
    head.count += 1;
    head.last_hash = h;
    events::write_head(p, &head).unwrap();
}

#[test]
fn a_log_rotated_since_the_cache_does_not_extend() {
    let (_fx, p) = setup();
    let head = cached(&p);
    rotate(&p);
    assert!(matches!(
        events::load_tail(&p, Place::Intent, &head).unwrap(),
        Tail::NotExtending
    ));
}

#[test]
fn the_whole_read_walks_the_closed_parts_and_the_open_part() {
    let (_fx, p) = setup();
    let base = events::load_whole(&p, Place::Intent).unwrap().events.len() as u64;
    rotate(&p);
    seal_after(&p, 7);
    let open_len = fs::metadata(p.log_path()).unwrap().len() as usize;
    let before = get_at(Kind::LogBytesClosed, Place::Intent);
    let log = events::load_whole(&p, Place::Intent).unwrap();
    assert!(log.chain_ok && log.head_error.is_none(), "{:?}", log.chain_error);
    assert_eq!(log.events.len() as u64, base + 2, "the rotation and one more");
    assert_eq!(log.valid_len, open_len, "the length of the open part");
    assert!(get_at(Kind::LogBytesClosed, Place::Intent) > before);
    // Every position still reads: in the closed part and in the open one.
    let two: Value = events::event_at(&p, Place::Intent, 2).unwrap().unwrap();
    assert_eq!(two["seq"], 2);
    let last = events::event_at(&p, Place::Intent, base + 2).unwrap().unwrap();
    assert_eq!(last["data"]["n"].as_u64().or(last["n"].as_u64()), Some(7));
    assert!(events::event_at(&p, Place::Intent, base + 3).unwrap().is_none());
}

#[test]
fn a_closed_part_changed_by_one_byte_breaks_the_whole_check() {
    let (_fx, p) = setup();
    rotate(&p);
    let part = part_path(&p, 1);
    let good = fs::read(&part).unwrap();
    assert!(events::load_whole(&p, Place::Intent).unwrap().chain_ok);
    // Every event still chains and verifies (one space added after a line's last brace) but the
    // part's bytes are not the ones the `log.rotated` event sealed: only the hash comparison sees it.
    let mut spaced = good.clone();
    let at = spaced.iter().position(|b| *b == b'\n').unwrap();
    spaced.insert(at, b' ');
    fs::write(&part, &spaced).unwrap();
    let log = events::load_whole(&p, Place::Intent).unwrap();
    assert!(!log.chain_ok);
    assert!(
        log.chain_error.unwrap().contains("does not match the hash"),
        "the hash comparison is what refuses"
    );
    // The same length, other bytes: two letters of one line swapped (the line count, every line's
    // length and the part's length stay), so only the SHA-256 comparison tells it from the sealed part.
    let mut swapped = good.clone();
    let at = swapped.iter().position(|b| b.is_ascii_lowercase()).unwrap();
    let other = swapped[at + 1..]
        .iter()
        .position(|b| b.is_ascii_lowercase() && *b != swapped[at])
        .unwrap()
        + at
        + 1;
    swapped.swap(at, other);
    assert_ne!(swapped, good);
    assert_eq!(swapped.len(), good.len());
    fs::write(&part, &swapped).unwrap();
    let log = events::load_whole(&p, Place::Intent).unwrap();
    assert!(!log.chain_ok);
    assert!(
        log.chain_error.unwrap().contains("does not match the hash"),
        "the hash comparison refuses a part of the same length"
    );
    // One event's data changed: broken too.
    let text = String::from_utf8(good.clone())
        .unwrap()
        .replacen("\"n\":2", "\"n\":3", 1);
    fs::write(&part, text).unwrap();
    assert!(!events::load_whole(&p, Place::Intent).unwrap().chain_ok);
    // A part holding fewer lines than its range is reported as cut.
    let cut: Vec<u8> = good
        .split_inclusive(|b| *b == b'\n')
        .take(2)
        .flatten()
        .copied()
        .collect();
    fs::write(&part, cut).unwrap();
    let log = events::load_whole(&p, Place::Intent).unwrap();
    assert!(!log.chain_ok);
    assert!(log
        .chain_error
        .unwrap()
        .contains("does not hold that many events"));
    // A part removed is reported too.
    fs::remove_file(&part).unwrap();
    let log = events::load_whole(&p, Place::Intent).unwrap();
    assert!(!log.chain_ok);
    assert!(log.chain_error.unwrap().contains("is missing"));
}

#[test]
fn a_cut_rotation_reads_as_one_history_with_and_without_its_log_rotated_event() {
    for with_event in [false, true] {
        let (_fx, p) = setup();
        let whole = events::load_whole(&p, Place::Intent).unwrap();
        cut_rotation(&p, with_event);
        let log = events::load_whole(&p, Place::Intent).unwrap();
        assert!(
            log.chain_ok && log.head_error.is_none(),
            "{with_event}: {:?}",
            log.chain_error
        );
        let seqs: Vec<u64> = log.events.iter().map(|e| e["seq"].as_u64().unwrap()).collect();
        let want = whole.events.len() as u64 + u64::from(with_event);
        assert_eq!(seqs, (1..=want).collect::<Vec<u64>>(), "no event twice");
        // The open log is still whole: its length is the open file's.
        assert_eq!(log.valid_len, log.file_len);
    }
}

#[test]
fn a_stray_part_does_not_stop_the_tail_read_from_extending() {
    let (_fx, p) = setup();
    let head = cached(&p);
    say(&p, 4);
    cut_rotation(&p, false);
    let r = extends(events::load_tail(&p, Place::Intent, &head).unwrap());
    assert_eq!(r.events.len(), 1);
}

#[test]
fn the_tail_read_never_touches_the_bytes_before_the_cached_length() {
    let (_fx, p) = setup();
    let head = cached(&p);
    say(&p, 4);
    // Change a byte inside the cached prefix, keeping every length: a read of the prefix would
    // refuse or not extend, a read of the tail alone does not see it.
    let path = p.log_path();
    let mut bytes = fs::read(&path).unwrap();
    bytes[10] = if bytes[10] == b'x' { b'y' } else { b'x' };
    fs::write(&path, &bytes).unwrap();
    let before = get_at(Kind::LogFirstLineBytes, Place::Intent);
    let r = extends(events::load_tail(&p, Place::Intent, &head).unwrap());
    assert_eq!(r.events.len(), 1);
    let first_line = get_at(Kind::LogFirstLineBytes, Place::Intent) - before;
    assert!(first_line <= 1024, "the first line only: {first_line}");
}

#[test]
fn bf_log_verify_checks_the_workspace_log_and_the_closed_parts() {
    let (fx, p) = setup();
    events::append_to(
        &p,
        &events::Scope::Workspace,
        events::Event::new("space.created", json!({"space": "docs"})),
    )
    .unwrap();
    let o = fx.bf(&["log", "--verify"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // A changed event of the workspace log makes it exit 2 and name the error.
    let ws = p.workspace_log_path();
    let good = fs::read_to_string(&ws).unwrap();
    fs::write(&ws, good.replacen("docs", "dogs", 1)).unwrap();
    let o = fx.bf(&["log", "--verify"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.all().contains("breaks the hash chain"),
        "the chain error is named: {}",
        o.all()
    );
    fs::write(&ws, good).unwrap();
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
    // A changed closed part of the intent's log does the same.
    rotate(&p);
    let o = fx.bf(&["log", "--verify"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let part = part_path(&p, 1);
    let mut b = fs::read(&part).unwrap();
    let at = b.iter().position(|c| *c == b'\n').unwrap();
    b.insert(at, b' ');
    fs::write(&part, b).unwrap();
    let o = fx.bf(&["log", "--verify"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("does not match the hash"), "{}", o.all());
}

#[test]
fn a_snapshot_file_is_checked_against_its_hash_and_never_through_a_link() {
    let (_fx, p) = setup();
    let key = p.read_key().unwrap();
    let body = b"the sealed snapshot";
    let hash = bf::util::sha256_hex(body);
    let dir = p
        .log_path()
        .parent()
        .unwrap()
        .join("snapshots")
        .join(&hash[..2]);
    let file = dir.join(format!("{hash}.json"));
    fs::create_dir_all(&dir).unwrap();
    fs::write(&file, body).unwrap();
    // An event naming the snapshot, sealed by hand as the fourth event.
    let log = events::load_whole(&p, Place::Intent).unwrap();
    let mut m = serde_json::Map::new();
    let n = log.events.len() as u64;
    m.insert("seq".into(), json!(n + 1));
    m.insert("prev".into(), json!(log.last_hash));
    m.insert("at".into(), json!("2026-12-01T10:00:00Z"));
    m.insert("kind".into(), json!("cost.recorded"));
    m.insert(
        "snapshot_file".into(),
        json!({"sha256": hash, "length": body.len()}),
    );
    let h = events::event_hash(&key, &log.last_hash, &m);
    m.insert("h".into(), json!(h));
    let mut text = fs::read_to_string(p.log_path()).unwrap();
    text.push_str(&serde_json::to_string(&m).unwrap());
    text.push('\n');
    fs::write(p.log_path(), text).unwrap();
    let mut head = events::read_head(&p).unwrap();
    head.count = n + 1;
    head.last_hash = h;
    events::write_head(&p, &head).unwrap();
    let l = events::load_whole(&p, Place::Intent).unwrap();
    assert!(l.chain_ok, "{:?}", l.chain_error);
    // Changed bytes.
    fs::write(&file, b"another").unwrap();
    assert!(!events::load_whole(&p, Place::Intent).unwrap().chain_ok);
    fs::write(&file, body).unwrap();
    assert!(events::load_whole(&p, Place::Intent).unwrap().chain_ok);
    // The file's bytes hash to its name, but a second sealed event names the same file with another
    // length: only the sealed length refuses it.
    let log = events::load_whole(&p, Place::Intent).unwrap();
    let mut m = serde_json::Map::new();
    m.insert("seq".into(), json!(log.events.len() as u64 + 1));
    m.insert("prev".into(), json!(log.last_hash));
    m.insert("at".into(), json!("2026-12-01T10:00:01Z"));
    m.insert("kind".into(), json!("cost.recorded"));
    m.insert(
        "snapshot_file".into(),
        json!({"sha256": hash, "length": body.len() + 1}),
    );
    let h2 = events::event_hash(&key, &log.last_hash, &m);
    m.insert("h".into(), json!(h2));
    let good_log = fs::read_to_string(p.log_path()).unwrap();
    let mut text = good_log.clone();
    text.push_str(&serde_json::to_string(&m).unwrap());
    text.push('\n');
    fs::write(p.log_path(), text).unwrap();
    let good_head = events::read_head(&p).unwrap();
    let mut head = good_head.clone();
    head.count += 1;
    head.last_hash = h2;
    events::write_head(&p, &head).unwrap();
    let l = events::load_whole(&p, Place::Intent).unwrap();
    assert!(!l.chain_ok, "a wrong sealed length is refused");
    assert!(
        l.chain_error.unwrap().contains("does not match the hash that names it"),
        "the snapshot check names it"
    );
    // Back to the log that holds only the right length.
    fs::write(p.log_path(), good_log).unwrap();
    events::write_head(&p, &good_head).unwrap();
    assert!(events::load_whole(&p, Place::Intent).unwrap().chain_ok);
    // The right bytes behind a link.
    fs::remove_file(&file).unwrap();
    fs::write(dir.join("elsewhere"), body).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("elsewhere"), &file).unwrap();
        assert!(!events::load_whole(&p, Place::Intent).unwrap().chain_ok);
    }
}

#[test]
fn the_list_of_whole_check_steps_names_every_signed_step() {
    for step in [
        "bf log --verify",
        "bf doctor",
        "bf gate approve",
        "bf gate reject",
        "bf checkpoint close",
        "bf run stop",
        "bf log rotate",
    ] {
        assert!(events::WHOLE_CHECK_STEPS.contains(&step), "{step}");
    }
}

/// A head file behind the checked tail that names an event of the log is accepted, as the base path
/// accepts it; one that names another hash, or lies ahead of the log, is not (r1.1).
#[test]
fn a_head_that_names_an_event_of_the_log_is_accepted_and_one_that_does_not_is_not() {
    let (_fx, p) = setup();
    let from = cached(&p);
    say(&p, 4);
    say(&p, 5);
    let good = events::read_head_at(&p, Place::Intent).unwrap();
    let log = events::load_whole(&p, Place::Intent).unwrap();
    let named = |n: usize| log.events[n - 1]["h"].as_str().unwrap().to_string();
    // The head at the cached count, then inside the tail, then at the end: all of the log.
    for n in [from.count as usize, from.count as usize + 1, log.events.len()] {
        let mut h = good.clone();
        h.count = n as u64;
        h.last_hash = named(n);
        events::write_head_at(&p, Place::Intent, &h).unwrap();
        let r = extends(events::load_tail(&p, Place::Intent, &from).unwrap());
        assert_eq!(r.head.count, log.events.len() as u64, "the cached head is the log's");
        assert!(events::load_whole(&p, Place::Intent).unwrap().head_error.is_none());
    }
    // A head before the cached head names an event of the open part, read from the file.
    let at = cached(&p);
    for n in [1usize, 2] {
        let mut h = good.clone();
        h.count = n as u64;
        h.last_hash = named(n);
        events::write_head_at(&p, Place::Intent, &h).unwrap();
        let r = extends(events::load_tail(&p, Place::Intent, &at).unwrap());
        assert_eq!(r.head.count, at.count);
    }
    // Another hash at a count of the log, and a head ahead of the log, do not extend, and the whole read
    // reports the head.
    for (count, hash) in [
        (log.events.len() as u64, "0".repeat(64)),
        (from.count + 1, "0".repeat(64)),
        (from.count, "0".repeat(64)),
        (1, "0".repeat(64)),
        (log.events.len() as u64 + 1, named(log.events.len())),
    ] {
        let mut h = good.clone();
        h.count = count;
        h.last_hash = hash;
        events::write_head_at(&p, Place::Intent, &h).unwrap();
        assert!(
            matches!(
                events::load_tail(&p, Place::Intent, &from).unwrap(),
                Tail::NotExtending
            ),
            "count {count}"
        );
        assert!(
            events::load_whole(&p, Place::Intent)
                .unwrap()
                .head_error
                .is_some(),
            "the cold path reports the head error at {count}"
        );
    }
}

// ---- event_at takes its parts from the log.rotated events and checks the seal (r1.9) ----

#[test]
fn event_at_does_not_read_a_part_file_that_no_log_rotated_event_names() {
    let (_fx, p) = setup();
    rotate(&p);
    seal_after(&p, 7);
    assert!(events::event_at(&p, Place::Intent, 2).unwrap().is_some());
    // Part 1 is named by the open part's first line; the same bytes under the number 9 are named by none.
    fs::rename(part_path(&p, 1), part_path(&p, 9)).unwrap();
    assert!(events::event_at(&p, Place::Intent, 2).unwrap().is_none());
}

#[test]
fn event_at_gives_none_for_a_line_of_the_open_part_that_was_changed_in_place() {
    let (_fx, p) = setup();
    let (_, last) = rotate(&p);
    seal_after(&p, 7);
    assert!(events::event_at(&p, Place::Intent, last + 2).unwrap().is_some());
    let text = fs::read_to_string(p.log_path()).unwrap();
    let changed = text.replacen("\"n\":7", "\"n\":8", 1);
    assert_ne!(text, changed);
    fs::write(p.log_path(), changed).unwrap();
    assert!(events::event_at(&p, Place::Intent, last + 2).unwrap().is_none());
    // Not a hole in the log: the line before it, the `log.rotated` event, still reads.
    assert!(events::event_at(&p, Place::Intent, last + 1).unwrap().is_some());
}

#[test]
fn event_at_gives_none_for_a_part_whose_bytes_are_not_the_ones_its_event_sealed() {
    let (_fx, p) = setup();
    rotate(&p);
    seal_after(&p, 7);
    let part = part_path(&p, 1);
    let good = fs::read(&part).unwrap();
    // The same length, other bytes: only the SHA-256 comparison tells it from the sealed part.
    let mut swapped = good.clone();
    let at = swapped.iter().position(|b| b.is_ascii_lowercase()).unwrap();
    swapped[at] = if swapped[at] == b'z' { b'y' } else { swapped[at] + 1 };
    fs::write(&part, &swapped).unwrap();
    assert!(events::event_at(&p, Place::Intent, 2).unwrap().is_none());
    // A longer part is not the sealed one either.
    let mut spaced = good.clone();
    spaced.insert(0, b' ');
    fs::write(&part, &spaced).unwrap();
    assert!(events::event_at(&p, Place::Intent, 2).unwrap().is_none());
    fs::write(&part, &good).unwrap();
    assert_eq!(events::event_at(&p, Place::Intent, 2).unwrap().unwrap()["seq"], 2);
}

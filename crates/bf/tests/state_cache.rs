//! U-212 (C-49, R-113 acceptances 2 to 4 and 6): the command's context fills each cell once, from the
//! sealed parts when they hold and the log extends their head, and from the files otherwise, with the
//! same answer. A cell asked twice reads no file again, also after an append, a record put and a receipt
//! sealed through the context.

mod common;
use bf::events::{self, Item, Place};
use bf::loadstats::{get, get_at, Kind};
use bf::statecache::parts::Part;
use bf::statecache::{Asks, Cx};
use bf::store::Project;
use common::*;
use serde_json::{json, Value};
use std::fs;

const HASHED: [&str; 5] = [
    "ck_human_seqs",
    "ck_abort_ignored",
    "ck_unconfirming",
    "ck_round_source",
    "ck_levels",
];

fn canon(mut v: Value) -> Value {
    for key in HASHED {
        if let Some(list) = v.get_mut(key).and_then(|l| l.as_array_mut()) {
            list.sort_by_key(|e| e.to_string());
        }
    }
    v
}

fn state_json(st: &events::State) -> Value {
    canon(serde_json::to_value(st).unwrap())
}

fn setup() -> (Fx, Project) {
    let fx = Fx::tiny_project();
    let p = fx.project();
    (fx, p)
}

fn cost(p: &Project, n: usize) {
    let items = (0..n)
        .map(|i| ("cost.recorded".to_string(), json!({"n": i})))
        .collect();
    events::append_many_at(p, Place::Intent, items).unwrap();
}

/// Everything the loads counters see of the intent's cells.
fn counts() -> Vec<u64> {
    vec![
        get_at(Kind::LogLoads, Place::Intent),
        get_at(Kind::LogWholeReads, Place::Intent),
        get_at(Kind::LogEventsAfterHead, Place::Intent),
        get(Kind::Replays),
        get(Kind::PlanLoads),
        get(Kind::RecordScans),
        get(Kind::ReceiptScans),
        get(Kind::RecordFilesRead),
        get(Kind::ReceiptFilesRead),
        get(Kind::StatWalks),
    ]
}

/// The state, plan, records and receipts a context gives, as one value.
fn view(cx: &mut Cx) -> Value {
    let st = cx.state().unwrap().clone();
    let pl = cx.plan().unwrap();
    let units: Vec<String> = pl
        .units
        .iter()
        .map(|u| u["id"].as_str().unwrap().to_string())
        .collect();
    let problems = pl.problems.clone();
    let waves: std::collections::BTreeMap<String, u32> =
        pl.wave.iter().map(|(k, v)| (k.clone(), *v)).collect();
    let recs = cx.records(None).unwrap();
    let rcs: Vec<Value> = cx
        .receipts()
        .unwrap()
        .iter()
        .map(|r| json!([r.v, r.seal_ok, r.stale, r.how]))
        .collect();
    json!({"state": state_json(&st), "units": units, "problems": problems, "waves": waves,
        "records": recs, "receipts": rcs})
}

/// The same from the raw loaders.
fn raw_view(p: &Project) -> Value {
    let st = events::replay(p).unwrap();
    let pl = bf::plan::load(p).unwrap();
    let units: Vec<String> = pl
        .units
        .iter()
        .map(|u| u["id"].as_str().unwrap().to_string())
        .collect();
    let waves: std::collections::BTreeMap<String, u32> =
        pl.wave.iter().map(|(k, v)| (k.clone(), *v)).collect();
    let rcs: Vec<Value> = bf::evidence::load_receipts(p)
        .unwrap()
        .iter()
        .map(|r| json!([r.v, r.seal_ok, r.stale, r.how]))
        .collect();
    json!({"state": state_json(&st), "units": units, "problems": pl.problems, "waves": waves,
        "records": p.list_records(None).unwrap(), "receipts": rcs})
}

fn receipt(p: &Project) -> Value {
    bf::evidence::write_receipt(
        p,
        json!({"check": "X-1", "type": "command", "unit": "U-1", "exit": 0,
            "at": "2026-01-01T00:00:00Z", "content_hash": "abc"}),
    )
    .unwrap()
}

fn part(p: &Project, which: Part) -> std::path::PathBuf {
    which.path(p)
}

#[test]
fn a_cell_asked_twice_reads_no_file_again_and_the_first_fill_writes_the_parts() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    let first = view(&mut cx);
    for which in [
        Part::Log,
        Part::State,
        Part::Records,
        Part::Receipts,
        Part::Files,
    ] {
        assert!(part(&p, which).is_file(), "{which:?} written");
    }
    let before = counts();
    let second = view(&mut cx);
    assert_eq!(counts(), before, "the second ask reads nothing");
    assert_eq!(first, second);
    assert_eq!(first, raw_view(&p));
}

#[test]
fn a_new_context_with_the_parts_current_reads_no_whole_log_scan_or_file() {
    let (_fx, p) = setup();
    let want = view(&mut Cx::new(&p));
    let before = counts();
    let got = view(&mut Cx::new(&p));
    let after = counts();
    assert_eq!(got, want);
    // Index 1: whole reads. 2: events after the head. 5, 6: scans. 7, 8: files read.
    for i in [1, 2, 3, 5, 6, 7, 8] {
        assert_eq!(after[i], before[i], "counter {i} stays");
    }
}

#[test]
fn a_log_that_extends_the_cached_head_checks_and_folds_only_the_tail() {
    for n in [1usize, 10, 100] {
        let (_fx, p) = setup();
        let _ = view(&mut Cx::new(&p));
        cost(&p, n);
        let before = counts();
        let got = view(&mut Cx::new(&p));
        let after = counts();
        assert_eq!(after[1], before[1], "no whole read for {n}");
        assert_eq!(after[2] - before[2], n as u64, "exactly the tail for {n}");
        assert_eq!(after[3], before[3], "no replay for {n}");
        assert_eq!(got, raw_view(&p), "same output for {n}");
    }
}

#[test]
fn a_tail_in_which_one_event_was_changed_is_refused() {
    let (_fx, p) = setup();
    let _ = view(&mut Cx::new(&p));
    cost(&p, 3);
    let text = fs::read_to_string(p.log_path()).unwrap();
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let last = lines.len() - 2;
    lines[last] = lines[last].replace("\"n\":1", "\"n\":7");
    fs::write(p.log_path(), format!("{}\n", lines.join("\n"))).unwrap();
    let mut cx = Cx::new(&p);
    assert!(
        cx.state().is_err(),
        "a changed event of the tail is refused"
    );
}

#[test]
fn a_record_receipt_added_or_changed_is_read_alone_with_no_scan() {
    let (_fx, p) = setup();
    let _ = view(&mut Cx::new(&p));
    // A record rewritten, one receipt added.
    let mut u = p.get_record("U-2").unwrap().unwrap();
    u["title"] = json!("Farewell, changed");
    p.write_record(&u).unwrap();
    receipt(&p);
    let before = counts();
    let mut cx = Cx::new(&p);
    let got = view(&mut cx);
    let after = counts();
    assert_eq!(after[7] - before[7], 1, "one record file read");
    assert_eq!(after[8] - before[8], 1, "one receipt file read");
    assert_eq!(after[5], before[5], "no record scan");
    assert_eq!(after[6], before[6], "no receipt scan");
    assert_eq!(after[1], before[1], "no whole read of the log");
    assert_eq!(got, raw_view(&p));
    // A record removed and one added.
    assert!(p.remove_record("H-1").unwrap());
    let mut k = p.get_record("U-1").unwrap().unwrap();
    k["id"] = json!("U-9");
    p.write_record(&k).unwrap();
    let got = view(&mut Cx::new(&p));
    assert_eq!(got, raw_view(&p));
    assert!(got["units"].as_array().unwrap().iter().any(|u| u == "U-9"));
}

#[test]
fn a_context_with_a_deleted_or_garbled_part_throws_it_away_and_gives_the_same_output() {
    type Spoil = fn(&Project);
    let causes: Vec<(&str, Spoil)> = vec![
        ("missing", |p| {
            fs::remove_file(Part::State.path(p)).unwrap();
        }),
        ("garbled", |p| {
            let path = Part::State.path(p);
            let mut b = fs::read(&path).unwrap();
            let at = b.len() / 2;
            b[at] ^= 0x55;
            fs::write(&path, b).unwrap();
        }),
        ("empty", |p| {
            fs::write(Part::Log.path(p), b"").unwrap();
        }),
        ("records missing", |p| {
            fs::remove_file(Part::Records.path(p)).unwrap();
        }),
        ("cache folder gone", |p| {
            fs::remove_dir_all(bf::statecache::cache_dir(p)).unwrap();
        }),
    ];
    for (name, spoil) in causes {
        let (_fx, p) = setup();
        let _ = view(&mut Cx::new(&p));
        spoil(&p);
        let got = view(&mut Cx::new(&p));
        assert_eq!(got, raw_view(&p), "{name}");
    }
}

#[test]
fn a_part_of_another_form_or_version_is_thrown_away() {
    let (_fx, p) = setup();
    let _ = view(&mut Cx::new(&p));
    let path = Part::State.path(&p);
    let raw = fs::read_to_string(&path).unwrap();
    let body = raw.split_once('\n').unwrap().1.replace(
        &format!("\"form\":{}", bf::statecache::parts::FORM),
        "\"form\":99",
    );
    let tag = bf::util::HmacKey::new(p.read_key().unwrap().as_bytes()).hex(body.as_bytes());
    fs::write(&path, format!("{tag}\n{body}")).unwrap();
    let before = counts();
    let got = view(&mut Cx::new(&p));
    assert_eq!(counts()[1] - before[1], 1, "the whole log is checked once");
    assert_eq!(got, raw_view(&p));
}

#[test]
fn a_cached_head_not_found_in_the_log_takes_the_cold_path() {
    let (_fx, p) = setup();
    let _ = view(&mut Cx::new(&p));
    // A sealed part whose head names a hash the log does not hold.
    let origin = Cx::new(&p).origin();
    let id = bf::statecache::parts::Identity::of(&p, origin);
    let sp = bf::statecache::parts::read(&p, Part::State, &id).expect("the part holds");
    let mut head = sp.head.clone();
    head.last_hash = "f".repeat(64);
    for which in [Part::State, Part::Log] {
        let body = bf::statecache::parts::read(&p, which, &id).unwrap().body;
        assert!(bf::statecache::parts::write(&p, which, &id, &head, body));
    }
    let before = counts();
    let got = view(&mut Cx::new(&p));
    assert_eq!(counts()[1] - before[1], 1, "the whole log is checked once");
    assert_eq!(got, raw_view(&p));
}

#[test]
fn a_log_cut_short_after_the_cache_takes_the_cold_path_with_the_same_output() {
    let (_fx, p) = setup();
    cost(&p, 5);
    let _ = view(&mut Cx::new(&p));
    let text = fs::read_to_string(p.log_path()).unwrap();
    let mut lines: Vec<&str> = text.lines().collect();
    lines.truncate(lines.len() - 3);
    fs::write(p.log_path(), format!("{}\n", lines.join("\n"))).unwrap();
    let before = counts();
    let mut cx = Cx::new(&p);
    let st = cx.state().unwrap().clone();
    assert_eq!(counts()[1] - before[1], 1);
    assert_eq!(state_json(&st), state_json(&events::replay(&p).unwrap()));
    assert!(
        st.head_error.is_some(),
        "rolled back, as the whole check says"
    );
}

fn part_dir(p: &Project) -> std::path::PathBuf {
    p.log_path().parent().unwrap().join("parts")
}

/// Rotate the log by hand, as the append tests do.
fn rotate(p: &Project) {
    let key = p.read_key().unwrap();
    let bytes = fs::read(p.log_path()).unwrap();
    let log = events::load_whole(p, Place::Intent).unwrap();
    let last = log.events.len() as u64;
    fs::create_dir_all(part_dir(p)).unwrap();
    fs::write(part_dir(p).join("000001.jsonl"), &bytes).unwrap();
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
    let h = events::event_hash(&key, &log.last_hash, &m);
    m.insert("h".into(), json!(h));
    fs::write(
        p.log_path(),
        format!("{}\n", serde_json::to_string(&m).unwrap()),
    )
    .unwrap();
    let mut head = events::read_head(p).unwrap();
    head.count = last + 1;
    head.last_hash = h;
    events::write_head(p, &head).unwrap();
}

#[test]
fn a_part_written_before_a_rotation_does_not_extend_the_log_after_it() {
    let (_fx, p) = setup();
    let _ = view(&mut Cx::new(&p));
    rotate(&p);
    let before = counts();
    let mut cx = Cx::new(&p);
    let st = cx.state().unwrap().clone();
    assert_eq!(counts()[1] - before[1], 1, "the whole log, once");
    assert_eq!(
        counts()[2],
        before[2],
        "no tail was folded onto the old parts"
    );
    assert!(st.chain_ok, "{:?}", st.chain_error);
    let whole = events::replay_log(&events::load_whole(&p, Place::Intent).unwrap());
    assert_eq!(state_json(&st), state_json(&whole));
}

#[test]
fn an_append_a_record_put_and_a_receipt_sealed_through_the_context_leave_nothing_to_read() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    let _ = view(&mut cx);
    cx.append(vec![Item::new("cost.recorded", json!({"n": 1}))])
        .unwrap();
    let mut u = p.get_record("U-2").unwrap().unwrap();
    u["title"] = json!("Through the context");
    cx.write_record(&u).unwrap();
    let sealed = cx
        .write_receipt(json!({"check": "X-1", "type": "command", "unit": "U-1",
        "exit": 0, "at": "2026-01-01T00:00:00Z", "content_hash": "abc"}))
        .unwrap();
    let before = counts();
    let first = view(&mut cx);
    let mut mid = counts();
    // The plan is rebuilt from the cached records: no file, no log.
    assert_eq!(mid[4], before[4] + 1);
    mid[4] = before[4];
    assert_eq!(mid, before, "no file is read");
    let after_first = counts();
    let second = view(&mut cx);
    assert_eq!(counts(), after_first, "nothing is read again");
    assert_eq!(first, second);
    assert_eq!(first, raw_view(&p));
    assert!(first["receipts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r[0]["id"] == sealed["id"]));
    // And a renewal with nothing written meanwhile reads two heads and two counters.
    let steady = counts();
    cx.renew().unwrap();
    assert_eq!(counts(), steady);
    assert_eq!(view(&mut cx), raw_view(&p));
}

#[test]
fn a_renewal_folds_what_another_process_wrote_and_reads_only_the_changed_files() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    let _ = view(&mut cx);
    cost(&p, 4);
    let mut u = p.get_record("U-2").unwrap().unwrap();
    u["title"] = json!("Written by another");
    p.write_record(&u).unwrap();
    receipt(&p);
    let before = counts();
    cx.renew().unwrap();
    let got = view(&mut cx);
    let after = counts();
    assert_eq!(after[1], before[1], "no whole read");
    assert_eq!(after[2] - before[2], 4, "the tail only");
    assert_eq!(after[7] - before[7], 1);
    assert_eq!(after[8] - before[8], 1);
    assert_eq!(after[5], before[5]);
    assert_eq!(after[6], before[6]);
    assert_eq!(got, raw_view(&p));
}

#[test]
fn an_append_after_the_log_was_rotated_by_another_process_retries_once_and_lands() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    let _ = cx.state().unwrap();
    rotate(&p);
    let out = cx
        .append(vec![Item::new("cost.recorded", json!({"n": 9}))])
        .unwrap();
    assert_eq!(out.len(), 1);
    let log = events::load_whole(&p, Place::Intent).unwrap();
    assert!(log.chain_ok);
    assert_eq!(log.events.last().unwrap()["n"], 9);
    let whole = events::replay_log(&events::load_whole(&p, Place::Intent).unwrap());
    assert_eq!(state_json(cx.state().unwrap()), state_json(&whole));
}

#[test]
fn the_cold_form_checks_the_whole_log_once_and_reads_every_file() {
    let (_fx, p) = setup();
    receipt(&p);
    let _ = view(&mut Cx::new(&p));
    let mut cx = Cx::new(&p);
    let _ = view(&mut cx);
    let before = counts();
    let cold = cx.cold().unwrap();
    let after = counts();
    assert_eq!(
        after[1] - before[1],
        1,
        "one whole read of the intent's log"
    );
    assert_eq!(
        after[7] - before[7],
        p.list_records(None).unwrap().len() as u64,
        "every record read from its file"
    );
    assert_eq!(after[8] - before[8], 1, "every receipt read from its file");
    assert_eq!(
        state_json(cold.state()),
        state_json(&events::replay(&p).unwrap())
    );
    assert_eq!(cold.receipts().len(), 1);
}

#[test]
fn a_context_made_from_the_files_reads_and_writes_no_part() {
    let (_fx, p) = setup();
    let _ = fs::remove_dir_all(bf::statecache::cache_dir(&p));
    let mut cold = Cx::cold_from_files(&p).unwrap();
    assert_eq!(
        state_json(&cold.ask_state().unwrap()),
        state_json(&events::replay(&p).unwrap())
    );
    assert!(!bf::statecache::cache_dir(&p).exists());
    assert_eq!(
        cold.ask_records(None).unwrap(),
        p.list_records(None).unwrap()
    );
}

// ---- one walk, one scan (R-111, R-112 acceptance 6) ----

const RECORD_SCANS: usize = 5;
const RECEIPT_SCANS: usize = 6;
const STAT_WALKS: usize = 9;

#[test]
fn a_fill_with_no_parts_counts_one_scan_of_each_folder_and_no_walk() {
    let (_fx, p) = setup();
    receipt(&p);
    let _ = fs::remove_dir_all(bf::statecache::cache_dir(&p));
    let before = counts();
    let got = view(&mut Cx::new(&p));
    let after = counts();
    assert_eq!(
        after[RECORD_SCANS] - before[RECORD_SCANS],
        1,
        "one scan of the records"
    );
    assert_eq!(
        after[RECEIPT_SCANS] - before[RECEIPT_SCANS],
        1,
        "one scan of the receipts"
    );
    assert_eq!(
        after[STAT_WALKS], before[STAT_WALKS],
        "a full read is a scan, not a walk"
    );
    assert_eq!(got, raw_view(&p));
}

#[test]
fn a_fill_from_the_parts_counts_one_walk_of_both_folders_and_no_scan() {
    let (_fx, p) = setup();
    receipt(&p);
    let _ = view(&mut Cx::new(&p));
    let before = counts();
    let got = view(&mut Cx::new(&p));
    let after = counts();
    assert_eq!(
        after[STAT_WALKS] - before[STAT_WALKS],
        1,
        "one walk lists both folders"
    );
    assert_eq!(after[RECORD_SCANS], before[RECORD_SCANS]);
    assert_eq!(after[RECEIPT_SCANS], before[RECEIPT_SCANS]);
    assert_eq!(got, raw_view(&p));
}

#[test]
fn a_renewal_that_finds_a_changed_record_counts_one_walk() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    let _ = view(&mut cx);
    let mut u = p.get_record("U-2").unwrap().unwrap();
    u["title"] = json!("Changed by another");
    p.write_record(&u).unwrap();
    let before = counts();
    cx.renew().unwrap();
    let after = counts();
    assert_eq!(after[STAT_WALKS] - before[STAT_WALKS], 1);
    assert_eq!(after[RECORD_SCANS], before[RECORD_SCANS]);
    assert_eq!(view(&mut cx), raw_view(&p));
}

#[test]
fn a_run_of_a_warm_fill_and_the_cold_form_counts_at_most_one_walk() {
    let (_fx, p) = setup();
    receipt(&p);
    let _ = view(&mut Cx::new(&p));
    let before = counts();
    let mut cx = Cx::new(&p);
    let _ = view(&mut cx);
    let cold = cx.cold().unwrap();
    let after = counts();
    assert!(
        after[STAT_WALKS] - before[STAT_WALKS] <= 1,
        "one walk in the run"
    );
    assert_eq!(
        after[RECORD_SCANS] - before[RECORD_SCANS],
        1,
        "the cold form scans the records once"
    );
    assert_eq!(
        after[RECEIPT_SCANS] - before[RECEIPT_SCANS],
        1,
        "and the receipts once"
    );
    assert_eq!(cold.receipts().len(), 1);
}

#[test]
fn a_cold_form_over_files_that_did_not_change_moves_no_guard_input_counter() {
    let (_fx, p) = setup();
    let _ = view(&mut Cx::new(&p));
    let mut cx = Cx::new(&p);
    let _ = view(&mut cx);
    let gen = (bf::inputsgen::inputs(&p), bf::inputsgen::receipts(&p));
    {
        let _cold = cx.cold().unwrap();
    }
    assert_eq!(
        (bf::inputsgen::inputs(&p), bf::inputsgen::receipts(&p)),
        gen,
        "no record changed, so the guard table is not renewed for nothing"
    );
    // A cold form of a context that held nothing compares with the parts, and moves nothing either.
    let mut other = Cx::new(&p);
    {
        let _cold = other.cold().unwrap();
    }
    assert_eq!(bf::inputsgen::inputs(&p), gen.0);
    // A record that did change moves it.
    let mut u = p.get_record("U-2").unwrap().unwrap();
    u["title"] = json!("Changed");
    fs::write(
        p.records_dir().join("U-2.toml"),
        toml::to_string_pretty(&u).unwrap(),
    )
    .unwrap();
    let mut third = Cx::new(&p);
    {
        let _cold = third.cold().unwrap();
    }
    assert!(bf::inputsgen::inputs(&p) > gen.0);
}

// ---- the parts of one writer (F-870) ----

#[test]
fn a_records_part_of_another_write_is_not_paired_with_the_facts_of_this_one() {
    let (_fx, p) = setup();
    let _ = view(&mut Cx::new(&p));
    let old = fs::read(Part::Records.path(&p)).unwrap();
    let mut u = p.get_record("U-2").unwrap().unwrap();
    u["title"] = json!("Newer value");
    p.write_record(&u).unwrap();
    let _ = view(&mut Cx::new(&p));
    // A slower writer lands its older records part last: sealed, current head, but not the set the files
    // part describes. Its facts say the record is unchanged, so only the seals tell.
    fs::write(Part::Records.path(&p), old).unwrap();
    let before = counts();
    let got = view(&mut Cx::new(&p));
    let scans = counts()[RECORD_SCANS] - before[RECORD_SCANS];
    assert_eq!(scans, 1, "rebuilt from the files");
    assert_eq!(got, raw_view(&p), "the answer of the files");
    assert_eq!(
        got["records"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["title"] == "Newer value")
            .count(),
        1
    );
}

#[test]
fn a_receipts_part_of_another_write_is_not_paired_with_the_facts_of_this_one() {
    let (_fx, p) = setup();
    let _ = view(&mut Cx::new(&p));
    let old = fs::read(Part::Receipts.path(&p)).unwrap();
    receipt(&p);
    let _ = view(&mut Cx::new(&p));
    fs::write(Part::Receipts.path(&p), old).unwrap();
    let got = view(&mut Cx::new(&p));
    assert_eq!(got["receipts"].as_array().unwrap().len(), 1);
    assert_eq!(got, raw_view(&p));
}

#[test]
fn a_state_part_folded_by_another_writer_is_not_paired_with_this_log_part() {
    let (_fx, p) = setup();
    let _ = view(&mut Cx::new(&p));
    let origin = Cx::new(&p).origin();
    let id = bf::statecache::parts::Identity::of(&p, origin);
    let sp = bf::statecache::parts::read(&p, Part::State, &id).expect("the part holds");
    // The same head, a state folded with other words: the head and the words of the log part both hold.
    let mut body = sp.body.clone();
    body["st"]["cost"] = json!(987.5);
    assert!(bf::statecache::parts::write(
        &p,
        Part::State,
        &id,
        &sp.head,
        body
    ));
    let got = view(&mut Cx::new(&p));
    assert_eq!(got, raw_view(&p), "the answer of the files");
    assert_ne!(got["state"]["cost"], json!(987.5));
}

// ---- the workspace file facts and the content-hash memo (F-871) ----

fn note(p: &Project, name: &str, text: &str) {
    let dir = p.records_dir();
    let dir = dir.parent().unwrap().join("documents");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name), text).unwrap();
}

#[test]
fn a_workspace_file_changed_is_read_alone_with_no_scan_and_no_whole_read() {
    let (_fx, p) = setup();
    for i in 0..4 {
        note(&p, &format!("n{i}.md"), &format!("note {i}\n"));
    }
    let mut first = Cx::new(&p);
    let hashes = first.workspace_files().unwrap().clone();
    assert!(hashes.contains_key("documents/n0.md"), "{hashes:?}");
    assert!(
        hashes.keys().all(|k| !k.starts_with("records/")
            && !k.starts_with("receipts/")
            && !k.starts_with("log/")),
        "the records, receipts and log have cells of their own: {hashes:?}"
    );
    assert!(
        first.workspace_files_read() >= 4,
        "the first walk reads them all"
    );
    // One changed (at another size), one added, one removed.
    note(&p, "n1.md", "a different and longer note\n");
    note(&p, "n9.md", "new\n");
    fs::remove_file(p.records_dir().parent().unwrap().join("documents/n2.md")).unwrap();
    let before = counts();
    let walks = get(Kind::FileFactWalks);
    let mut cx = Cx::new(&p);
    let got = cx.workspace_files().unwrap().clone();
    let after = counts();
    assert_eq!(
        get(Kind::FileFactWalks) - walks,
        1,
        "one walk of the file facts"
    );
    assert_eq!(
        cx.workspace_files_read(),
        2,
        "the changed and the added file, read alone"
    );
    assert_eq!(after[1], before[1], "no whole read of the log");
    assert_eq!(
        after[RECORD_SCANS], before[RECORD_SCANS],
        "no scan of the records"
    );
    assert_eq!(
        after[RECEIPT_SCANS], before[RECEIPT_SCANS],
        "no scan of the receipts"
    );
    assert_eq!(after[7], before[7], "no record file read");
    assert!(!got.contains_key("documents/n2.md"));
    assert_eq!(got["documents/n9.md"], bf::util::sha256_hex(b"new\n"));
    assert_eq!(
        got["documents/n1.md"],
        bf::util::sha256_hex(b"a different and longer note\n")
    );
    assert_eq!(got["documents/n0.md"], hashes["documents/n0.md"]);
    // Asked again, the cell is read no more.
    let walks = get(Kind::FileFactWalks);
    let _ = cx.workspace_files().unwrap();
    let _ = cx.facts().unwrap();
    assert_eq!(get(Kind::FileFactWalks), walks);
}

#[test]
fn the_content_hash_memo_is_kept_in_the_files_part_and_used_by_the_next_context() {
    let (_fx, p) = setup();
    // A working copy whose files are older than the margin of the same-tick rule.
    let dir = p
        .records_dir()
        .parent()
        .unwrap()
        .join("..")
        .join("memo-copy");
    fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let o = bf::gitx::run(&dir, args, &[]).unwrap();
        assert!(o.ok, "{args:?}: {}", o.stderr);
    };
    git(&["init", "-q"]);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2300));
    let mut first = Cx::new(&p);
    let h = first.content_hash(&dir, true).unwrap();
    let hashes = get(Kind::ContentHashes);
    // A second context finds the memo in the part: no hash is taken.
    let mut second = Cx::new(&p);
    assert_eq!(second.content_hash(&dir, true).unwrap(), h);
    assert_eq!(get(Kind::ContentHashes), hashes, "no content hash taken");
    // A changed file changes the digest, and the hash is taken anew and differs.
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    let mut third = Cx::new(&p);
    let h2 = third.content_hash(&dir, true).unwrap();
    assert_ne!(h2, h);
    assert_eq!(get(Kind::ContentHashes), hashes + 1);
    let _ = fs::remove_dir_all(&dir);
}

// ---- the summary cell (F-874) ----

#[test]
fn a_summary_is_read_once_and_read_again_after_a_renewal_that_saw_a_write() {
    // An intent with a summary file (the flat first intent keeps none, F-880). The summary is made whole
    // first, so the context's read writes nothing and its key is stable.
    let two = TwoIntents::new();
    let p = two.project("default", "alpha");
    let (space, intent) = (p.space().to_string(), p.intent().to_string());
    cost(&p, 1);
    bf::summary::read(&p, &space, &intent).unwrap();
    let mut cx = Cx::new(&p);
    let _ = view(&mut cx);
    let reads = get(Kind::SummaryReads);
    let a = cx.summary(&space, &intent).unwrap();
    let b = cx.summary(&space, &intent).unwrap();
    assert_eq!(
        get(Kind::SummaryReads) - reads,
        1,
        "read once by the context"
    );
    assert_eq!(a.head_count, b.head_count);
    // A renewal that saw nothing written keeps the cell.
    cx.renew().unwrap();
    let _ = cx.summary(&space, &intent).unwrap();
    assert_eq!(
        get(Kind::SummaryReads) - reads,
        1,
        "nothing written, nothing read again"
    );
    // Another process writes; the renewal drops the cell, so a decision under the lock reads it anew.
    cost(&p, 2);
    cx.renew().unwrap();
    let c = cx.summary(&space, &intent).unwrap();
    assert_eq!(
        get(Kind::SummaryReads) - reads,
        2,
        "read again after a write"
    );
    assert_ne!(c.head_count, a.head_count);
}

/// Another intent's summary is written after an append to that intent's own log, which moves neither of
/// this context's heads nor its counters; the renewal still drops the summary held (F-877).
#[test]
fn a_summary_written_with_no_write_to_this_intent_or_the_workspace_is_read_again_after_a_renewal() {
    let two = TwoIntents::new();
    let (mine, other) = (
        two.project("default", "alpha"),
        two.project("default", "beta"),
    );
    // Beta's own append writes its summary file; one read makes it whole, so the read below finds it
    // sealed and writes nothing, and the key taken before the read stays the key of the file.
    cost(&other, 1);
    bf::summary::read(&mine, "default", "beta").unwrap();
    let mut cx = Cx::new(&mine);
    let _ = view(&mut cx);
    let reads = get(Kind::SummaryReads);
    let first = cx.summary("default", "beta").unwrap();
    cx.renew().unwrap();
    let again = cx.summary("default", "beta").unwrap();
    assert_eq!(get(Kind::SummaryReads) - reads, 1, "nothing written, kept");
    assert_eq!(first.head_count, again.head_count);
    // The other intent appends to its own log, and its append writes its summary.
    cost(&other, 1);
    cx.renew().unwrap();
    let after = cx.summary("default", "beta").unwrap();
    assert_eq!(
        get(Kind::SummaryReads) - reads,
        2,
        "read again after the other intent wrote"
    );
    assert_eq!(after.head_count, first.head_count + 1);
}

/// The flat first intent keeps no summary file, so a summary of it held by another intent's context has no
/// file key; the head of its log and its record generation show a later write of it (F-880, r1.5).
#[test]
fn a_flat_first_intents_summary_is_read_again_after_a_renewal_when_only_it_wrote() {
    let (_fx, flat) = setup();
    assert!(flat.layout.flat_exists, "the fixture is a flat project");
    let (space, first) = (flat.space().to_string(), flat.intent().to_string());
    let mine = flat.clone().with_intent(&space, "beta").unwrap();
    let mut cx = Cx::new(&mine);
    let reads = get(Kind::SummaryReads);
    let before = cx.summary(&space, &first).unwrap();
    cx.renew().unwrap();
    let _ = cx.summary(&space, &first).unwrap();
    assert_eq!(
        get(Kind::SummaryReads) - reads,
        1,
        "nothing written, so the renewal keeps the summary: its log head and record generation are as they were"
    );
    // Only the flat intent writes: its log moves, this context's heads and counters do not.
    cost(&flat, 1);
    cx.renew().unwrap();
    let after = cx.summary(&space, &first).unwrap();
    assert_eq!(
        after.head_count,
        before.head_count + 1,
        "the new summary of the flat intent, not the old one"
    );
}

// ---- the second miss ----

#[test]
fn a_second_miss_of_the_append_section_in_a_row_is_refused_after_one_cold_path() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    let _ = cx.state().unwrap();
    let events_before = events::load_whole(&p, Place::Intent).unwrap().events.len();
    let before = counts();
    let mut calls = 0;
    let err = cx
        .append_through(
            vec![Item::new("cost.recorded", json!({"n": 1}))],
            |_, _, _| {
                calls += 1;
                Ok(events::Appended::NotExtending)
            },
        )
        .expect_err("the second miss in a row is refused");
    assert_eq!(calls, 2, "the section was called again once, not more");
    assert_eq!(
        counts()[1] - before[1],
        1,
        "one cold path between the two calls"
    );
    // The refusal is the moved-twice one: its text carries the rendered key.
    let moved_twice = bf::strings::t("events.tail.moved_twice", &[]);
    assert!(
        !moved_twice.is_empty() && !moved_twice.starts_with("events."),
        "the key resolves"
    );
    let text = format!("{err}");
    assert!(
        matches!(err, bf::refusal::Fail::Refused(_)) && text.contains(&moved_twice),
        "the second miss is refused as moved twice: {text}"
    );
    // Nothing was written: the log holds as many events as before the call.
    assert_eq!(
        events::load_whole(&p, Place::Intent).unwrap().events.len(),
        events_before,
        "a refused append writes nothing"
    );
    // A miss followed by a hit lands, once.
    let mut n = 0;
    let out = cx
        .append_through(
            vec![Item::new("cost.recorded", json!({"n": 2}))],
            |p, items, head| {
                n += 1;
                if n == 1 {
                    Ok(events::Appended::NotExtending)
                } else {
                    events::append_items_at(p, Place::Intent, items, head)
                }
            },
        )
        .unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(n, 2);
}

// ---- the review of K-23 (r1.5 to r1.8) ----

/// A summary that was not trusted is built and stored by the read itself; its file key then changes, and
/// the renewals after it keep it all the same, with no read to hide that beforehand (r1.5).
#[test]
fn a_summary_built_and_stored_by_the_read_is_kept_by_the_renewals_that_follow() {
    let two = TwoIntents::new();
    let (mine, other) = (
        two.project("default", "alpha"),
        two.project("default", "beta"),
    );
    cost(&other, 2);
    let mut cx = Cx::new(&mine);
    let _ = cx.state().unwrap();
    let reads = get(Kind::SummaryReads);
    let first = cx.summary("default", "beta").unwrap();
    cx.renew().unwrap();
    cx.renew().unwrap();
    let again = cx.summary("default", "beta").unwrap();
    assert_eq!(
        get(Kind::SummaryReads) - reads,
        1,
        "read once over two renewals"
    );
    assert_eq!(first.head_count, again.head_count);
    // A write meanwhile is still seen.
    cost(&other, 1);
    cx.renew().unwrap();
    let after = cx.summary("default", "beta").unwrap();
    assert_eq!(get(Kind::SummaryReads) - reads, 2);
    assert_eq!(after.head_count, first.head_count + 1);
}

/// The flat first intent keeps no summary file: its summary, a replay of its log, is kept over renewals
/// that saw nothing written, and its log is read once (r1.5).
#[test]
fn a_flat_first_intents_summary_and_log_are_read_once_over_renewals_with_nothing_written() {
    let (_fx, flat) = setup();
    assert!(flat.layout.flat_exists);
    let (space, first) = (flat.space().to_string(), flat.intent().to_string());
    let mine = flat.clone().with_intent(&space, "beta").unwrap();
    let mut cx = Cx::new(&mine);
    let reads = get(Kind::SummaryReads);
    let whole = get_at(Kind::LogWholeReads, Place::Intent);
    let a = cx.summary(&space, &first).unwrap();
    cx.renew().unwrap();
    cx.renew().unwrap();
    let b = cx.summary(&space, &first).unwrap();
    assert_eq!(get(Kind::SummaryReads) - reads, 1);
    assert_eq!(
        get_at(Kind::LogWholeReads, Place::Intent) - whole,
        1,
        "its log is read once"
    );
    assert_eq!(a.head_count, b.head_count);
    cost(&flat, 1);
    cx.renew().unwrap();
    assert_eq!(
        cx.summary(&space, &first).unwrap().head_count,
        a.head_count + 1
    );
}

/// A record of the other intent written between the summary's read and the counter read keeps no stale
/// summary: the counter is taken before the read, so the next renewal sees it move and reads again
/// (r1.5, the same race F-881 guards for the file stamp).
#[test]
fn a_record_written_between_the_summary_read_and_the_counter_read_is_seen_by_the_next_renewal() {
    let two = TwoIntents::new();
    let (mine, other) = (
        two.project("default", "alpha"),
        two.project("default", "beta"),
    );
    bf::summary::read(&other, "default", "beta").unwrap();
    let mut cx = Cx::new(&mine);
    let _ = cx.state().unwrap();
    let writer = other.clone();
    bf::statecache::loaded::seam::set_after_summary_read(Some(Box::new(move || {
        let mut u = writer.get_record("U-1").unwrap().unwrap();
        u["title"] = json!("changed between the read and the counter");
        writer.write_record(&u).unwrap();
    })));
    let reads = get(Kind::SummaryReads);
    let first = cx.summary("default", "beta").unwrap();
    bf::statecache::loaded::seam::set_after_summary_read(None);
    assert_eq!(get(Kind::SummaryReads) - reads, 1);
    cx.renew().unwrap();
    let again = cx.summary("default", "beta").unwrap();
    assert_eq!(
        get(Kind::SummaryReads) - reads,
        2,
        "the summary is read again after the record write"
    );
    assert_eq!(first.head_count, again.head_count);
}

fn hold_parses() -> Vec<u64> {
    bf::loadstats::totals()["hold_events_parsed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect()
}

fn workspace_events(p: &Project, from: usize, n: usize) -> Vec<(String, Value)> {
    (from..from + n)
        .map(|i| {
            (
                "space.created".to_string(),
                json!({"space": format!("w{i}"), "hashes": {"rules/a.md": format!("h{i}")}, "sizes": {"rules/a.md": i}}),
            )
        })
        .collect::<Vec<_>>()
        .into_iter()
        .inspect(|_| {
            let _ = p;
        })
        .collect()
}

/// The command's own workspace appends go through the short section from the memo's head and fold into its
/// workspace state: no whole read of the workspace log, and no hold parses more than the tail (r1.6).
#[test]
fn an_append_to_the_workspace_log_through_the_context_is_a_short_section_that_folds_in() {
    let (_fx, p) = setup();
    events::append_many_at(&p, Place::Workspace, workspace_events(&p, 0, 40)).unwrap();
    let mut cx = Cx::new(&p);
    let _ = cx.workspace().unwrap();
    let whole = get_at(Kind::LogWholeReads, Place::Workspace);
    let seen = hold_parses().len();
    let out = cx.append_workspace(workspace_events(&p, 100, 2)).unwrap();
    assert_eq!(out.len(), 2);
    let out2 = cx.append_workspace(workspace_events(&p, 200, 1)).unwrap();
    assert_eq!(out2.len(), 1);
    assert_eq!(
        get_at(Kind::LogWholeReads, Place::Workspace),
        whole,
        "no whole read of the workspace log"
    );
    let holds = hold_parses();
    assert!(
        holds[seen..].iter().all(|n| *n <= 2),
        "no hold parses more than the tail: {:?}",
        &holds[seen..]
    );
    // What the cell holds is what a replay of the log gives, and asking again reads nothing.
    let got = cx.workspace().unwrap().clone();
    let want = events::replay_workspace(&p).unwrap();
    assert_eq!(got.count, want.count);
    assert_eq!(got.count, 43);
    assert_eq!(
        got.spaces.keys().collect::<Vec<_>>(),
        want.spaces.keys().collect::<Vec<_>>()
    );
    assert_eq!(got.accepted, want.accepted);
    assert_eq!(get_at(Kind::LogWholeReads, Place::Workspace), whole);
}

/// A workspace append that finds the log moved takes it whole once and tries again; a second miss refuses.
#[test]
fn a_second_miss_of_the_workspace_section_is_refused_after_one_cold_read() {
    let (_fx, p) = setup();
    events::append_many_at(&p, Place::Workspace, workspace_events(&p, 0, 3)).unwrap();
    let mut cx = Cx::new(&p);
    let _ = cx.workspace().unwrap();
    let mut calls = 0;
    let before = events::load_whole(&p, Place::Workspace)
        .unwrap()
        .events
        .len();
    let err = cx
        .append_workspace_through(workspace_events(&p, 50, 1), |_, _, _| {
            calls += 1;
            Ok(events::Appended::NotExtending)
        })
        .expect_err("refused");
    assert_eq!(calls, 2);
    assert!(
        format!("{err}").contains(&bf::strings::t("events.tail.moved_twice", &[])),
        "{err}"
    );
    assert_eq!(
        events::load_whole(&p, Place::Workspace)
            .unwrap()
            .events
            .len(),
        before,
        "nothing written"
    );
    // A miss and then a hit lands, once.
    let mut n = 0;
    let out = cx
        .append_workspace_through(workspace_events(&p, 60, 1), |p, items, head| {
            n += 1;
            if n == 1 {
                Ok(events::Appended::NotExtending)
            } else {
                events::append_items_at(p, Place::Workspace, items, head)
            }
        })
        .unwrap();
    assert_eq!((out.len(), n), (1, 2));
}

fn summary_file(p: &Project) -> std::path::PathBuf {
    p.layout.intent_bf().join(bf::summary::FILE)
}

/// A warm context that appends and then ends the command writes the summary from the state it holds: no
/// whole read of the intent's log, and the summary is trusted at the new head (r1.7).
#[test]
fn the_end_of_a_command_writes_the_summary_from_the_state_the_context_holds() {
    let two = TwoIntents::new();
    let p = two.project("default", "alpha");
    cost(&p, 1);
    let mut cx = Cx::new(&p);
    let _ = cx.state().unwrap();
    let whole = get_at(Kind::LogWholeReads, Place::Intent);
    cx.append(vec![Item::new("cost.recorded", json!({"n": 9}))])
        .unwrap();
    events::after_command().unwrap();
    assert_eq!(
        get_at(Kind::LogWholeReads, Place::Intent),
        whole,
        "no whole read"
    );
    let count = events::load_whole(&p, Place::Intent).unwrap().events.len() as u64;
    let s = bf::summary::trusted(&p, "default", "alpha").expect("trusted at the new head");
    assert_eq!(s.head_count, count);
}

/// With another writer's append between the fold and the end of the command, nothing is written, and the
/// next read of the summary builds it.
#[test]
fn a_summary_is_not_written_from_a_state_the_log_has_moved_past() {
    let two = TwoIntents::new();
    let p = two.project("default", "alpha");
    cost(&p, 1);
    let mut cx = Cx::new(&p);
    let _ = cx.state().unwrap();
    cx.append(vec![Item::new("cost.recorded", json!({"n": 9}))])
        .unwrap();
    // Another writer appends through the base path, which writes the summary at its own head; that file
    // is taken away so a write by the end of the command would show.
    cost(&p, 1);
    let _ = fs::remove_file(summary_file(&p));
    events::after_command().unwrap();
    assert!(
        !summary_file(&p).exists(),
        "nothing written from the older state"
    );
    let count = events::load_whole(&p, Place::Intent).unwrap().events.len() as u64;
    let rebuilt = bf::summary::read(&p, "default", "alpha").unwrap();
    assert_eq!(rebuilt.head_count, count);
}

/// A cold form on a fresh context with no workspace memo reads each log whole exactly once (r1.8).
#[test]
fn the_cold_form_of_a_fresh_context_without_a_memo_reads_each_log_whole_once() {
    let (_fx, p) = setup();
    events::append_many_at(&p, Place::Workspace, workspace_events(&p, 0, 3)).unwrap();
    let memo = p.state_dir().join("workspace.replay");
    let _ = fs::remove_file(&memo);
    let mut cx = Cx::new(&p);
    let ws = get_at(Kind::LogWholeReads, Place::Workspace);
    let it = get_at(Kind::LogWholeReads, Place::Intent);
    let _ = cx.cold().unwrap();
    assert_eq!(
        get_at(Kind::LogWholeReads, Place::Workspace) - ws,
        1,
        "workspace log"
    );
    assert_eq!(
        get_at(Kind::LogWholeReads, Place::Intent) - it,
        1,
        "intent log"
    );
}

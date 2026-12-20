//! The load counters (C-47): each rises by exactly one when its load is done once, the log counters
//! apart for the intent's log and the workspace log, and the scan and hash counts on folders of known
//! files. The counters are per thread, so a test reads the difference on its own thread.

mod common;
use bf::events::Place;
use bf::loadstats::{get, get_at, Kind};
use common::*;
use std::fs;

fn delta<T>(kinds: &[(Kind, Place)], f: impl FnOnce() -> T) -> Vec<u64> {
    let before: Vec<u64> = kinds.iter().map(|(k, p)| get_at(*k, *p)).collect();
    f();
    kinds
        .iter()
        .zip(before)
        .map(|((k, p), b)| get_at(*k, *p) - b)
        .collect()
}

fn one(kind: Kind, f: impl FnOnce()) -> u64 {
    delta(&[(kind, Place::Intent)], f)[0]
}

#[test]
fn the_intent_log_and_the_workspace_log_count_apart() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let both = [
        (Kind::LogLoads, Place::Intent),
        (Kind::LogLoads, Place::Workspace),
    ];
    let d = delta(&both, || {
        bf::events::load_log(&p).unwrap();
    });
    assert_eq!(d, vec![1, 0]);
    let d = delta(&both, || {
        bf::events::load_workspace_log(&p).unwrap();
    });
    assert_eq!(d, vec![0, 1]);
}

#[test]
fn a_whole_read_counts_once_and_a_remembered_log_counts_none() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let kinds = [
        (Kind::LogWholeReads, Place::Intent),
        (Kind::LogWholeReads, Place::Workspace),
    ];
    let first = delta(&kinds, || {
        bf::events::load_log(&p).unwrap();
    });
    assert_eq!(first, vec![1, 0]);
    let again = delta(&kinds, || {
        bf::events::load_log(&p).unwrap();
    });
    assert_eq!(again, vec![0, 0]);
    let ws = delta(&kinds, || {
        bf::events::load_workspace_log(&p).unwrap();
    });
    assert_eq!(ws, vec![0, 1]);
}

#[test]
fn a_replay_counts_once() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    assert_eq!(
        one(Kind::Replays, || {
            bf::events::replay(&p).unwrap();
        }),
        1
    );
}

#[test]
fn a_plan_load_counts_once_and_scans_the_records_once() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let kinds = [
        (Kind::PlanLoads, Place::Intent),
        (Kind::RecordScans, Place::Intent),
        (Kind::RecordFilesRead, Place::Intent),
    ];
    let known = fs::read_dir(p.records_dir())
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "toml"))
        .count() as u64;
    assert!(known > 0);
    let d = delta(&kinds, || {
        bf::plan::load(&p).unwrap();
    });
    assert_eq!(d, vec![1, 1, known]);
}

#[test]
fn a_record_scan_reads_every_record_file_once() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let known = fs::read_dir(p.records_dir()).unwrap().flatten().count() as u64;
    let kinds = [
        (Kind::RecordScans, Place::Intent),
        (Kind::RecordFilesRead, Place::Intent),
    ];
    let d = delta(&kinds, || {
        p.scan_records(None).unwrap();
    });
    assert_eq!(d, vec![1, known]);
}

#[test]
fn a_receipt_scan_reads_every_receipt_file_once() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    fs::create_dir_all(p.receipts_dir()).unwrap();
    for n in 1..=3 {
        fs::write(p.receipts_dir().join(format!("rc-{n:05}.toml")), "x = 1\n").unwrap();
    }
    let kinds = [
        (Kind::ReceiptScans, Place::Intent),
        (Kind::ReceiptFilesRead, Place::Intent),
    ];
    let d = delta(&kinds, || {
        let _ = bf::evidence::load_receipts(&p);
    });
    assert_eq!(d, vec![1, 3]);
}

#[test]
fn a_content_hash_counts_once_with_its_three_git_calls() {
    let fx = Fx::tiny_project();
    let kinds = [
        (Kind::ContentHashes, Place::Intent),
        (Kind::GitCalls, Place::Intent),
    ];
    let d = delta(&kinds, || {
        bf::gitx::content_hash(&fx.root).unwrap();
    });
    assert_eq!(d, vec![1, 3]);
}

#[test]
fn a_summary_read_counts_once() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let (space, intent) = (p.space().to_string(), p.intent().to_string());
    assert_eq!(
        one(Kind::SummaryReads, || {
            let _ = bf::summary::read(&p, &space, &intent);
        }),
        1
    );
}

#[test]
fn a_guard_parse_counts_its_steps() {
    let before = get(Kind::GuardParseSteps);
    let cmds = bf::shellparse::commands("echo a; echo $(echo b)");
    assert!(cmds.len() >= 2);
    assert!(get(Kind::GuardParseSteps) > before);
}

#[test]
fn the_totals_name_the_workspace_counters_beside_the_intent_ones() {
    let v = bf::loadstats::totals();
    for k in [
        "log_loads",
        "workspace_log_loads",
        "workspace_log_whole_reads",
        "workspace_log_events_after_head",
        "workspace_log_bytes_before_cached",
        "replays",
        "plan_loads",
        "record_scans",
        "receipt_scans",
        "record_files_read",
        "receipt_files_read",
        "stat_walks",
        "summary_reads",
        "guard_parses",
        "content_hashes",
        "git_calls",
        "file_fact_walks",
        "hold_events_parsed",
    ] {
        assert!(v.get(k).is_some(), "{k} missing in {v}");
    }
}

#[test]
fn one_guard_decision_counts_one_guard_parse() {
    let table = serde_json::json!({"root": "/nonexistent-root"});
    let before = get(Kind::GuardParses);
    let _ = bf::guard::decide(
        &serde_json::json!({
            "tool_name": "Bash",
            "tool_input": {"command": "echo a"},
            "cwd": "/nonexistent-root"
        }),
        &table,
    );
    assert_eq!(get(Kind::GuardParses) - before, 1);
}

#[test]
fn a_known_command_gives_an_exact_count_of_guard_parse_steps() {
    let steps = |cmd: &str| {
        let before = get(Kind::GuardParseSteps);
        let _ = bf::shellparse::commands(cmd);
        get(Kind::GuardParseSteps) - before
    };
    let one_cmd = steps("echo a");
    assert!(one_cmd >= 1);
    // The same text parsed again counts the same steps: the count is a function of the text.
    assert_eq!(steps("echo a"), one_cmd);
    // Each nested `$( )` is one more step.
    assert_eq!(steps("echo $(echo b)"), one_cmd + 1);
    assert_eq!(steps("echo $(echo $(echo b))"), one_cmd + 2);
}

#[test]
fn the_workspace_log_counters_rise_through_replay_workspace() {
    use serde_json::json;
    let fx = Fx::tiny_project();
    let p = fx.project();
    let put = |from: usize, n: usize| {
        let items = (from..from + n)
            .map(|i| {
                (
                    "space.created".to_string(),
                    json!({"space": format!("s{i}"), "hashes": {"rules/a.md": "h"}, "sizes": {"rules/a.md": 1}}),
                )
            })
            .collect();
        bf::events::append_many_at(&p, Place::Workspace, items).unwrap();
    };
    let whole = (Kind::LogWholeReads, Place::Workspace);
    let after = (Kind::LogEventsAfterHead, Place::Workspace);
    let before = (Kind::LogBytesBeforeCached, Place::Workspace);
    let intent_whole = (Kind::LogWholeReads, Place::Intent);
    let all = [whole, after, before, intent_whole];
    put(0, 3);
    // The log was empty when the project was made, and the first ask of the registry left a memo of it
    // (a head of count zero, C-48). So the first replay after three events is a warm one: no whole
    // read, the three events after the memo's head, and no byte before the cached length. Reading
    // them as a tail from byte 0 costs the same bytes as a whole read would, but they are bytes after
    // the cached length, so the prefix counter stays at zero. Before U-209 the counter held the whole
    // log (806 bytes here), because the memo's tag hashed the whole prefix on every replay; the warm
    // path of D-228 hashes none.
    let first = delta(&all, || {
        bf::events::replay_workspace(&p).unwrap();
    });
    assert_eq!(first, vec![0, 3, 0, 0], "from the memo of the empty log: {first:?}");
    // A second replay is a memo hit: no whole read, no event after the memo, no byte before it.
    let second = delta(&all, || {
        bf::events::replay_workspace(&p).unwrap();
    });
    assert_eq!(second, vec![0, 0, 0, 0], "a memo hit: {second:?}");
    // Two events appended after the memo: the hit counts exactly those two events after it and reads
    // no byte before the cached length.
    put(3, 2);
    let third = delta(&all, || {
        bf::events::replay_workspace(&p).unwrap();
    });
    assert_eq!(third, vec![0, 2, 0, 0], "a memo hit over two new events: {third:?}");
}

#[test]
fn a_lock_hold_gives_its_events_parsed() {
    let before: Vec<u64> = bf::loadstats::totals()["hold_events_parsed"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_u64())
        .collect();
    bf::loadstats::hold_begin();
    bf::loadstats::bump_at(Kind::LogEventsAfterHead, Place::Intent, 4);
    bf::loadstats::bump_at(Kind::LogEventsAfterHead, Place::Workspace, 3);
    bf::loadstats::hold_end();
    let after: Vec<u64> = bf::loadstats::totals()["hold_events_parsed"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_u64())
        .collect();
    assert_eq!(after.len(), before.len() + 1);
    assert!(after.contains(&7));
}

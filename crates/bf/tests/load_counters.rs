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
    let fx = Fx::tiny_project();
    let p = fx.project();
    let whole = (Kind::LogWholeReads, Place::Workspace);
    let after = (Kind::LogEventsAfterHead, Place::Workspace);
    let before = (Kind::LogBytesBeforeCached, Place::Workspace);
    let first = delta(&[whole, after, before], || {
        bf::events::replay_workspace(&p).unwrap();
    });
    assert_eq!(first[0], 1, "a full check counts one whole read: {first:?}");
    // The intent's place is untouched by a workspace replay.
    let intent_whole = one(Kind::LogWholeReads, || {
        bf::events::replay_workspace(&p).unwrap();
    });
    assert_eq!(intent_whole, 0);
    // A second replay is a memo hit: no whole read, and the prefix it trusts is counted as bytes read
    // before the cached length.
    let second = delta(&[whole, after, before], || {
        bf::events::replay_workspace(&p).unwrap();
    });
    if second[0] == 0 {
        assert!(second[2] > 0, "a memo hit hashes its prefix: {second:?}");
    } else {
        assert_eq!(second[0], 1, "{second:?}");
    }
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

//! The load counters (C-47): each rises by exactly one when its load is done once, the log counters
//! apart for the intent's log and the workspace log, and the scan and hash counts on folders of known
//! files. The counters are per thread, so a test reads the difference on its own thread.

use bf::events::Place;
use bf::loadstats::{get, Kind};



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

//! T-15: the replay of the workspace log remembered between commands. It gives the state a full replay
//! gives, and it never hides a line changed after it was made.

use crate::common;
use common::*;
use serde_json::json;
use std::fs;

use bf::events::{self, Place};
use bf::state::workspace::replay_log;
use bf::state::workspace::WorkspaceState;
use bf::store::Project;

fn put(p: &Project, items: &[(&str, serde_json::Value)]) {
    let items = items
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    bf::context::record::append_many_at(p, Place::Workspace, items).unwrap();
}

/// A workspace log of a few spaces, one archived, a change that waits and a write put back.
fn some_events(p: &Project, from: usize) {
    let mut items = Vec::new();
    for i in from..from + 30 {
        let space = format!("s{i}");
        items.push((
            "space.created",
            json!({"space": space, "hashes": {"rules/a.md": format!("h{i}")}, "sizes": {"rules/a.md": i}}),
        ));
        items.push(("space.edit.put_back", json!({"space": space, "path": "rules/a.md"})));
    }
    items.push(("space.archived", json!({"space": format!("s{from}")})));
    items.push((
        "space.edit.listed",
        json!({"space": format!("s{}", from + 1), "change": "c1", "paths": ["x.md"], "at": "now"}),
    ));
    put(p, &items);
}

fn full(p: &Project) -> WorkspaceState {
    replay_log(&events::load_workspace_log(p).unwrap())
}

fn same(a: &WorkspaceState, b: &WorkspaceState) {
    assert_eq!(a.spaces, b.spaces);
    assert_eq!(a.intents, b.intents);
    assert_eq!(a.accepted, b.accepted);
    assert_eq!(a.accepted_sizes, b.accepted_sizes);
    assert_eq!(a.waiting, b.waiting);
    assert_eq!(a.notes, b.notes);
    assert_eq!(a.put_back, b.put_back);
    assert_eq!(a.count, b.count);
    assert_eq!(
        (a.chain_ok, &a.chain_error, &a.head_error),
        (b.chain_ok, &b.chain_error, &b.head_error)
    );
}

fn memo(fx: &Fx) -> std::path::PathBuf {
    fx.state_dir().join("workspace.replay")
}

#[test]
fn workspace_memo_gives_the_state_of_a_full_replay() {
    let fx = Fx::new();
    let p = fx.project();
    some_events(&p, 0);
    let first = bf::state::workspace::replay_workspace(&p).unwrap();
    same(&first, &full(&p));
    assert!(memo(&fx).is_file(), "no memo was written");
    // The same log again, from the memo alone.
    same(&bf::state::workspace::replay_workspace(&p).unwrap(), &full(&p));
    // New lines after the memo are checked and replayed on top of it.
    some_events(&p, 100);
    let later = bf::state::workspace::replay_workspace(&p).unwrap();
    same(&later, &full(&p));
    assert!(later.chain_ok && later.count > first.count);
}

#[test]
fn workspace_memo_a_line_changed_after_the_memo_breaks_the_chain() {
    let fx = Fx::new();
    let p = fx.project();
    some_events(&p, 0);
    assert!(bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
    assert!(memo(&fx).is_file());
    // An old line changed in place, its length kept.
    let path = p.workspace_log_path();
    let text = fs::read_to_string(&path).unwrap();
    let changed = text.replacen("\"h0\"", "\"h9\"", 1);
    assert_ne!(text, changed);
    assert_eq!(text.len(), changed.len());
    fs::write(&path, &changed).unwrap();
    // A warm command reads no byte before the cached length (C-48); the whole check finds the line.
    assert!(bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
    assert!(!events::load_whole(&p, Place::Workspace).unwrap().chain_ok);
    // A line changed in the tail after the memo is found by the warm command.
    fs::write(&path, &text).unwrap();
    assert!(bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
    some_events(&p, 100);
    let grown = fs::read_to_string(&path).unwrap();
    fs::write(&path, grown.replacen("\"h100\"", "\"h9\"", 1)).unwrap();
    assert!(!bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
}

#[test]
fn workspace_memo_a_changed_memo_is_not_used() {
    let fx = Fx::new();
    let p = fx.project();
    some_events(&p, 0);
    bf::state::workspace::replay_workspace(&p).unwrap();
    let text = fs::read_to_string(memo(&fx)).unwrap();
    let forged = text.replace("\"archived\":true", "\"archived\":false");
    assert_ne!(text, forged);
    fs::write(memo(&fx), forged).unwrap();
    let st = bf::state::workspace::replay_workspace(&p).unwrap();
    assert!(st.spaces["s0"].archived, "the changed memo was used");
    same(&st, &full(&p));
}

#[test]
fn workspace_memo_a_log_cut_short_is_still_refused() {
    let fx = Fx::new();
    let p = fx.project();
    some_events(&p, 0);
    bf::state::workspace::replay_workspace(&p).unwrap();
    let path = p.workspace_log_path();
    let text = fs::read_to_string(&path).unwrap();
    let kept: String = text.lines().take(10).map(|l| format!("{l}\n")).collect();
    fs::write(&path, kept).unwrap();
    let st = bf::state::workspace::replay_workspace(&p).unwrap();
    assert!(st.head_error.is_some(), "the cut log was not refused");
    same(&st, &full(&p));
}

//! The remembered part of the workspace log: only what was appended after it is read, and a changed part is
//! thrown away.

use crate::common;
use bf::events::{self, Place};
use bf::state::workspace::WorkspaceState;
use bf::loadstats::{get_at, Kind};
use bf::store::Project;
use bf::util;
use common::*;
use serde_json::{json, Value};
use std::fs;

fn put(p: &Project, items: Vec<(&str, Value)>) {
    let items = items.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    bf::context::record::append_many_at(p, Place::Workspace, items).unwrap();
}

/// `n` events of the workspace log that change the spaces' files.
fn filler(p: &Project, from: usize, n: usize) {
    let mut done = 0;
    while done < n {
        let step = (n - done).min(500);
        let items = (0..step)
            .map(|i| {
                let k = from + done + i;
                (
                    "space.edit.put_back",
                    json!({"space": format!("s{}", k % 40), "path": format!("rules/{k}.md")}),
                )
            })
            .collect();
        put(p, items);
        done += step;
    }
}

fn memo(fx: &Fx) -> std::path::PathBuf {
    fx.state_dir().join("workspace.replay")
}

fn same(a: &WorkspaceState, b: &WorkspaceState) {
    assert_eq!(a.spaces, b.spaces);
    assert_eq!(a.intents, b.intents);
    assert_eq!(a.accepted, b.accepted);
    assert_eq!(a.put_back, b.put_back);
    assert_eq!(a.count, b.count);
    assert_eq!(a.used, b.used);
    assert_eq!(a.last_human_seq, b.last_human_seq);
    assert_eq!(a.moved_first, b.moved_first);
    assert_eq!(a.decisions, b.decisions);
    assert_eq!(a.turns, b.turns);
    assert_eq!(
        (a.chain_ok, &a.chain_error, &a.head_error),
        (b.chain_ok, &b.chain_error, &b.head_error)
    );
}

fn full(p: &Project) -> WorkspaceState {
    bf::state::workspace::replay_log(&events::load_workspace_log(p).unwrap())
}

/// A log of 20,000 events and the few that `bf init` wrote, with the count of them all.
fn big() -> (Fx, Project, u64) {
    let fx = Fx::new();
    let p = fx.project();
    let made = bf::state::workspace::workspace_count(&p).unwrap();
    filler(&p, 0, 20_000);
    (fx, p, made + 20_000)
}

#[test]
fn workspace_log_warm_reads_and_hashes_nothing_before_the_cached_length() {
    let (fx, p, count) = big();
    let cold = bf::state::workspace::replay_workspace(&p).unwrap();
    assert_eq!(cold.count, count);
    assert!(memo(&fx).is_file());
    let whole = get_at(Kind::LogWholeReads, Place::Workspace);
    let before = get_at(Kind::LogBytesBeforeCached, Place::Workspace);
    let parsed = get_at(Kind::LogEventsAfterHead, Place::Workspace);
    let warm = bf::state::workspace::replay_workspace(&p).unwrap();
    assert_eq!(get_at(Kind::LogWholeReads, Place::Workspace), whole);
    assert_eq!(get_at(Kind::LogBytesBeforeCached, Place::Workspace), before);
    assert_eq!(get_at(Kind::LogEventsAfterHead, Place::Workspace), parsed);
    same(&warm, &full(&p));
}

#[test]
fn workspace_log_warm_parses_exactly_what_another_process_appended() {
    let (_fx, p, count) = big();
    bf::state::workspace::replay_workspace(&p).unwrap();
    let mut at = 20_000;
    for n in [1usize, 10, 100] {
        filler(&p, at, n);
        at += n;
        let whole = get_at(Kind::LogWholeReads, Place::Workspace);
        let parsed = get_at(Kind::LogEventsAfterHead, Place::Workspace);
        let st = bf::state::workspace::replay_workspace(&p).unwrap();
        assert_eq!(
            get_at(Kind::LogEventsAfterHead, Place::Workspace) - parsed,
            n as u64
        );
        assert_eq!(get_at(Kind::LogWholeReads, Place::Workspace), whole);
        assert_eq!(st.count, count + (at as u64 - 20_000));
        // The one after it parses none.
        let parsed = get_at(Kind::LogEventsAfterHead, Place::Workspace);
        bf::state::workspace::replay_workspace(&p).unwrap();
        assert_eq!(get_at(Kind::LogEventsAfterHead, Place::Workspace), parsed);
    }
}

#[test]
fn workspace_memo_changed_of_form_two_or_of_a_rewritten_tail_is_thrown_away() {
    let fx = Fx::new();
    let p = fx.project();
    filler(&p, 0, 200);
    bf::state::workspace::replay_workspace(&p).unwrap();
    let good = fs::read(memo(&fx)).unwrap();
    let want = full(&p);
    // One byte changed.
    let mut bad = good.clone();
    let last = bad.len() - 3;
    bad[last] ^= 1;
    fs::write(memo(&fx), &bad).unwrap();
    let whole = get_at(Kind::LogWholeReads, Place::Workspace);
    same(&bf::state::workspace::replay_workspace(&p).unwrap(), &want);
    assert_eq!(get_at(Kind::LogWholeReads, Place::Workspace), whole + 1);
    // Of form 2, tagged with the key as the engine tags it.
    let cut = good.iter().position(|b| *b == b'\n').unwrap();
    let body = String::from_utf8(good[cut + 1..].to_vec())
        .unwrap()
        .replacen("\"form\":3", "\"form\":2", 1);
    let key = p.read_key().unwrap();
    let tag = util::HmacKey::new(key.as_bytes()).hex(body.as_bytes());
    fs::write(memo(&fx), format!("{tag}\n{body}")).unwrap();
    let whole = get_at(Kind::LogWholeReads, Place::Workspace);
    same(&bf::state::workspace::replay_workspace(&p).unwrap(), &want);
    assert_eq!(get_at(Kind::LogWholeReads, Place::Workspace), whole + 1);
    // A log rewritten in its tail after the memo.
    fs::write(memo(&fx), &good).unwrap();
    filler(&p, 200, 5);
    let path = p.workspace_log_path();
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replacen("rules/203.md", "rules/999.md", 1)).unwrap();
    let st = bf::state::workspace::replay_workspace(&p).unwrap();
    assert!(!st.chain_ok);
    same(&st, &full(&p));
}

/// The text pass of an earlier engine over the workspace log's file.
fn text_pass(p: &Project, space: &str, intent: &str) -> bool {
    let text = fs::read_to_string(p.workspace_log_path()).unwrap();
    let evs: Vec<Value> = text
        .lines()
        .filter(|l| l.contains("human.turn") || l.contains("intent.created"))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    let Some(from) = evs.iter().rev().find_map(|ev| {
        (ev["kind"] == "intent.created"
            && ev["space"].as_str() == Some(space)
            && ev["intent"].as_str() == Some(intent)
            && ev["log"] == "workspace")
            .then(|| ev["turn"].as_u64())
            .flatten()
    }) else {
        return false;
    };
    evs.iter().any(|ev| {
        matches!(
            ev["kind"].as_str(),
            Some("human.turn") | Some("human.turn.rejected")
        ) && ev["seq"].as_u64().is_some_and(|n| n >= from)
    })
}

fn turn(p: &Project, text: &str, space: &str, intent: &str) -> u64 {
    put(
        p,
        vec![(
            "human.turn",
            json!({"text": text, "session": "s1", "space": space, "intent": intent}),
        )],
    );
    bf::state::workspace::workspace_count(p).unwrap()
}

fn created(p: &Project, space: &str, intent: &str, t: u64) {
    put(
        p,
        vec![(
            "intent.created",
            json!({"space": space, "intent": intent, "log": "workspace", "turn": t, "quote": "make it",
                   "message": "make it"}),
        )],
    );
}

#[test]
fn workspace_log_warm_human_elsewhere_is_the_text_pass_before_and_after_the_cached_length() {
    let fx = Fx::new();
    let p = fx.project();
    filler(&p, 0, 50);
    let t1 = turn(&p, "first", "a", "x");
    created(&p, "a", "one", t1);
    created(&p, "a", "two", t1);
    bf::state::workspace::replay_workspace(&p).unwrap();
    assert!(memo(&fx).is_file());
    let check = |st: &WorkspaceState| {
        for (s, i) in [("a", "one"), ("a", "two"), ("a", "none"), ("b", "one")] {
            assert_eq!(st.human_elsewhere(s, i), text_pass(&p, s, i), "{s}/{i}");
        }
    };
    check(&bf::state::workspace::replay_workspace(&p).unwrap());
    // A later turn, after the cached length, moves the answer for the intents created before it.
    let t2 = turn(&p, "second", "a", "x");
    check(&bf::state::workspace::replay_workspace(&p).unwrap());
    // An intent created on the latest turn, then a rejected turn after it.
    created(&p, "a", "three", t2);
    check(&bf::state::workspace::replay_workspace(&p).unwrap());
    assert!(!text_pass(&p, "a", "three") || bf::state::workspace::replay_workspace(&p).unwrap().human_elsewhere("a", "three"));
    put(
        &p,
        vec![("human.turn.rejected", json!({"text": "no", "session": "s1"}))],
    );
    let st = bf::state::workspace::replay_workspace(&p).unwrap();
    check(&st);
    assert!(st.human_elsewhere("a", "three"));
}

fn words(p: &Project) -> events::Words {
    p.policy.human.words()
}

type Marks = (Vec<(u64, String, bool)>, Vec<(u64, (String, String, String))>);

/// The messages and the first marks `bf::state::fold::replay_log_with` gives over the whole workspace log.
fn marks_of_replay(p: &Project) -> Marks {
    let st = bf::state::fold::replay_log_with(&events::load_workspace_log(p).unwrap(), &words(p));
    (
        st.turns.iter().map(|t| (t.seq, t.text.clone(), t.used)).collect(),
        st.marked_first.into_iter().collect(),
    )
}

fn marks_of_state(st: &WorkspaceState) -> Marks {
    (
        st.turns.iter().map(|t| (t.seq, t.text.clone(), t.used)).collect(),
        st.marked_first.clone().into_iter().collect(),
    )
}

fn marked(p: &Project, t: u64, thing: &str) {
    put(
        p,
        vec![(
            "message.used",
            json!({"turn": t, "decision": "intent.create", "thing": thing, "hash": "h"}),
        )],
    );
}

#[test]
fn workspace_log_warm_turn_marks_are_what_replay_log_with_gives() {
    let fx = Fx::new();
    let p = fx.project();
    filler(&p, 0, 20);
    let t1 = turn(&p, "one", "a", "x");
    let t2 = turn(&p, "two", "a", "x");
    let t3 = turn(&p, "three", "a", "x");
    let t4 = turn(&p, "four", "a", "x");
    // Before the cached length: a mark of a message, a decision that names one, a batch.
    marked(&p, t1, "a/one");
    put(
        &p,
        vec![(
            "testmode.grant",
            json!({"turn": t2, "quote": "yes", "log": "workspace"}),
        )],
    );
    put(
        &p,
        vec![
            ("message.used", json!({"turn": t3, "decision": "d", "thing": "t", "hash": "h3", "batch": t3})),
            ("message.used", json!({"turn": t3, "decision": "d", "thing": "t", "hash": "h3", "batch": t3})),
        ],
    );
    let cold = bf::state::workspace::replay_workspace(&p).unwrap();
    assert_eq!(marks_of_state(&cold), marks_of_replay(&p));
    assert!(cold.turns.iter().any(|t| t.seq == t1 && t.used));
    assert!(cold.marked_first.contains_key(&t1));
    // After the cached length: a mark of another message, a repeated mark, more messages.
    marked(&p, t4, "a/four");
    marked(&p, t1, "other");
    let t5 = turn(&p, "five", "a", "x");
    filler(&p, 100, 3);
    let warm = bf::state::workspace::replay_workspace(&p).unwrap();
    assert_eq!(marks_of_state(&warm), marks_of_replay(&p));
    assert!(warm.turns.iter().any(|t| t.seq == t4 && t.used));
    assert!(warm.turns.iter().any(|t| t.seq == t5 && !t.used));
    // A command after that reads the memo and gives the same.
    assert_eq!(
        marks_of_state(&bf::state::workspace::replay_workspace(&p).unwrap()),
        marks_of_replay(&p)
    );
}

#[test]
fn workspace_log_warm_a_memo_over_the_limit_is_not_written() {
    let fx = Fx::new();
    let p = fx.project();
    filler(&p, 0, 5);
    bf::state::workspace::replay_workspace(&p).unwrap();
    assert!(memo(&fx).is_file());
    // One message so large that the memo, which keeps the text, passes 64 MiB.
    let big = "w".repeat(40 * 1024 * 1024);
    turn(&p, &big, "a", "x");
    let st = bf::state::workspace::replay_workspace(&p).unwrap();
    assert_eq!(st.turns.len(), 1);
    assert!(!memo(&fx).exists(), "a memo no command can read was written");
}

/// A kill between the line write and the head write leaves the workspace log one event ahead of its head
/// file: the warm read accepts that, as the base path does, and stays warm.
#[test]
fn workspace_log_warm_a_head_one_event_behind_the_log_is_still_read_warm() {
    let fx = Fx::new();
    let p = fx.project();
    filler(&p, 0, 5);
    assert!(bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
    let before = events::read_head_at(&p, Place::Workspace).unwrap();
    filler(&p, 100, 1);
    events::write_head_at(&p, Place::Workspace, &before).unwrap();
    let whole = get_at(Kind::LogWholeReads, Place::Workspace);
    let a = bf::state::workspace::replay_workspace(&p).unwrap();
    let b = bf::state::workspace::replay_workspace(&p).unwrap();
    assert_eq!(a.count, before.count + 1);
    assert_eq!(b.count, before.count + 1);
    assert_eq!(
        get_at(Kind::LogWholeReads, Place::Workspace),
        whole,
        "both reads are warm"
    );
}

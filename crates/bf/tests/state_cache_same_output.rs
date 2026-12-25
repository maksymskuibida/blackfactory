//! The outputs of a command are the same with the state cache written, current, extended by a tail of events
//! and changed files, deleted, and deleted between every two commands. Each output of a context of the cache is
//! compared with the one the raw loaders give (`bf::state::fold::replay`, `events::load_log`, `evidence::load_receipts`
//! and `Registry::load`), which share no code with the context.

use crate::common;
use bf::events::{self, Place};
use bf::intents::Registry;
use bf::statecache::Cx;
use bf::store::Project;
use common::*;
use serde_json::{json, Value};
use std::fs;

fn receipts_text(rs: &[bf::evidence::Receipt]) -> String {
    let rows: Vec<Value> = rs
        .iter()
        .map(|r| json!([r.v, r.seal_ok, r.stale]))
        .collect();
    json!(rows).to_string()
}

fn state_text(s: &bf::state::fold::State) -> String {
    serde_json::to_value(s).unwrap().to_string()
}

/// The outputs of the raw loaders: the state, the lines of the log, the receipts and the registry.
fn raw(p: &Project) -> Vec<String> {
    vec![
        state_text(&bf::state::fold::replay(p).unwrap()),
        json!(events::load_log(p).unwrap().events).to_string(),
        receipts_text(&bf::evidence::load_receipts(p).unwrap()),
        format!("{:?}", Registry::load(p).unwrap()),
    ]
}

type Command = fn(&mut Cx) -> String;

const COMMANDS: [Command; 4] = [
    |c| state_text(c.state().unwrap()),
    |c| json!(c.log_lines().unwrap()).to_string(),
    |c| receipts_text(&c.receipts().unwrap()),
    |c| format!("{:?}", c.registry().unwrap()),
];

/// The outputs of every command, each with a context of its own that uses the cache.
fn outputs(p: &Project, between: impl Fn(&Project)) -> Vec<String> {
    COMMANDS
        .iter()
        .map(|f| {
            between(p);
            f(&mut Cx::new(p))
        })
        .collect()
}

fn uncached(p: &Project) -> Vec<String> {
    COMMANDS.iter().map(|f| f(&mut Cx::uncached(p))).collect()
}

fn part(p: &Project) -> std::path::PathBuf {
    bf::statecache::cache_dir(p).join("state.json")
}

fn drop_cache(p: &Project) {
    let _ = fs::remove_dir_all(bf::statecache::cache_dir(p));
}

#[test]
fn on_a_log_that_fills_every_field_the_outputs_are_those_of_the_raw_loaders() {
    let fx = Fx::light_intent();
    for words in ["please build the parser", "I approve the plan.", "go on"] {
        let o = fx.human(words);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let p = fx.project();
    let held = events::load_log(&p).unwrap().events.len() as u64;
    bf::context::record::append_many_at(&p, Place::Intent, lines_that_fill_the_state(held)).unwrap();
    drop_cache(&p);
    let want = raw(&p);
    // Every field of the state holds something, so one that the cache loses is seen. `human_elsewhere` is only
    // read for a log with no message of the human: the test below.
    let filled: Value = serde_json::from_str(&want[0]).unwrap();
    assert_eq!(empty_fields(&filled), ["chain_error", "head_error", "human_elsewhere"], "{filled:#}");
    assert_eq!(outputs(&p, |_| {}), want, "the first command, the part written");
    assert!(part(&p).is_file(), "the first command writes the part");
    assert_eq!(outputs(&p, |_| {}), want, "the cache current");
    // Other sessions append events and a message, and seal a receipt.
    let items = (0..10)
        .map(|i| {
            (
                "page.published".to_string(),
                json!({"name": format!("page-{i}"), "url": format!("https://example.com/{i}")}),
            )
        })
        .collect();
    bf::context::record::append_many_at(&p, Place::Intent, items).unwrap();
    let o = fx.human("a later word");
    assert_eq!(o.code, 0, "{}", o.all());
    bf::evidence::write_receipt(
        &p,
        json!({"check": "X-1", "type": "command", "exit": 0,
            "at": "2026-01-01T00:00:00Z", "content_hash": "abc"}),
    )
    .unwrap();
    let before = want;
    let want = raw(&p);
    for (i, (a, b)) in before.iter().zip(&want).take(3).enumerate() {
        assert_ne!(a, b, "output {i} did not change, so the tail proves nothing");
    }
    assert_eq!(outputs(&p, |_| {}), want, "the cache extended");
    assert_eq!(uncached(&p), want, "a context that uses no cache");
    drop_cache(&p);
    assert_eq!(outputs(&p, |_| {}), want, "the cache deleted");
    assert_eq!(
        outputs(&p, drop_cache),
        want,
        "the cache deleted between every two commands"
    );
}

#[test]
fn a_message_of_the_human_in_another_log_is_seen_with_and_without_the_cache() {
    let fx = Fx::new().light();
    let p = fx.project();
    let page = json!({"name": "plan", "url": "https://example.com/pages/plan"});
    bf::context::record::append_many_at(&p, Place::Intent, vec![("page.published".into(), page)]).unwrap();
    // The intent was made on a message of the workspace log.
    let made = json!({"space": p.space(), "intent": p.intent(), "log": "workspace", "turn": 2});
    bf::context::record::append_many_at(&p, Place::Workspace, vec![("intent.created".into(), made)]).unwrap();
    drop_cache(&p);
    assert!(!bf::state::fold::replay(&p).unwrap().human_elsewhere);
    assert_eq!(outputs(&p, |_| {}), raw(&p));
    let turn = json!({"text": "elsewhere", "session": "s3"});
    bf::context::record::append_many_at(&p, Place::Workspace, vec![("human.turn".into(), turn)]).unwrap();
    let want = raw(&p);
    assert!(bf::state::fold::replay(&p).unwrap().human_elsewhere);
    // The intent's log did not move, so its part of the cache is current, and the workspace log did.
    assert_eq!(outputs(&p, |_| {}), want, "the cache current");
    assert_eq!(outputs(&p, drop_cache), want, "the cache deleted");
}

//! The signed steps check the whole workspace log, so an event changed before the remembered part is found.

use crate::common;
use bf::events::{self, Place};
use common::*;
use serde_json::json;
use std::fs;

#[test]
fn bf_doctor_finds_a_workspace_event_changed_before_the_memo() {
    let fx = Fx::new();
    let p = fx.project();
    let items = (0..5)
        .map(|i| {
            (
                "space.created".to_string(),
                json!({"space": format!("s{i}"), "hashes": {"rules/a.md": format!("h{i}")}, "sizes": {"rules/a.md": i}}),
            )
        })
        .collect();
    bf::context::record::append_many_at(&p, Place::Workspace, items).unwrap();
    assert!(bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
    let clean = fx.bf(&["doctor"]);
    let path = p.workspace_log_path();
    let text = fs::read_to_string(&path).unwrap();
    let changed = text.replacen("\"h0\"", "\"h9\"", 1);
    assert_ne!(text, changed);
    fs::write(&path, &changed).unwrap();
    assert!(!events::load_whole(&p, Place::Workspace).unwrap().chain_ok);
    let after = fx.bf(&["doctor"]);
    assert!(
        after.code != clean.code || after.all().contains("breaks the hash chain"),
        "bf doctor did not report the changed workspace event: code {} then {}\n{}",
        clean.code,
        after.code,
        after.all()
    );
}

// The signed steps of `events::whole_check_steps` take the whole check of the workspace log: each refuses a
// workspace event changed in place, and passes the gate on the clean log.

/// A project whose workspace log has five events, the memo current, and the first one changed in place
/// when `changed`.
fn fixture(changed: bool) -> Fx {
    let fx = Fx::new();
    let p = fx.project();
    let items = (0..5)
        .map(|i| {
            (
                "space.created".to_string(),
                json!({"space": format!("s{i}"), "hashes": {"rules/a.md": format!("h{i}")}, "sizes": {"rules/a.md": i}}),
            )
        })
        .collect();
    bf::context::record::append_many_at(&p, Place::Workspace, items).unwrap();
    assert!(bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
    if changed {
        let path = p.workspace_log_path();
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replacen("\"h0\"", "\"h9\"", 1)).unwrap();
        assert!(!events::load_whole(&p, Place::Workspace).unwrap().chain_ok);
    }
    fx
}

const BROKEN: &str = "the hash chain of";

fn gated(words: &[&str]) {
    let broken = fixture(true).bf(words);
    assert_ne!(broken.code, 0, "{words:?}: {}", broken.all());
    assert!(
        broken.all().contains(BROKEN),
        "{words:?} names the broken workspace log: {}",
        broken.all()
    );
    let clean = fixture(false).bf(words);
    assert!(
        !clean.all().contains(BROKEN),
        "{words:?} passes the gate on the clean log: {}",
        clean.all()
    );
}

#[test]
fn bf_gate_approve_takes_the_whole_check_of_the_workspace_log() {
    gated(&["gate", "approve", "requirements"]);
}

#[test]
fn bf_doctor_passes_its_gate_on_the_clean_workspace_log() {
    let broken = fixture(true).bf(&["doctor"]);
    assert_ne!(broken.code, 0, "{}", broken.all());
    let clean = fixture(false).bf(&["doctor"]);
    assert!(!clean.all().contains(BROKEN), "{}", clean.all());
}

#[test]
fn bf_doctor_with_an_extra_word_is_still_gated() {
    gated(&["doctor", "x"]);
}

/// With two open intents and none chosen the doctor opens the discovered workspace itself
/// (`Project::discover_workspace`), where the project of an intent cannot be opened: the gate takes the
/// whole check on that workspace, and the broken log is named. `BF_TEST_NO_CURRENT` leaves the session
/// with no intent.
#[test]
fn bf_doctor_with_no_intent_chosen_takes_the_whole_check_of_the_discovered_workspace() {
    let run = |changed: bool| {
        let two = TwoIntents::new();
        let p = two.project("default", "alpha");
        let items = (0..5)
            .map(|i| {
                (
                    "space.created".to_string(),
                    json!({"space": format!("s{i}"), "hashes": {"rules/a.md": format!("h{i}")}, "sizes": {"rules/a.md": i}}),
                )
            })
            .collect();
        bf::context::record::append_many_at(&p, Place::Workspace, items).unwrap();
        assert!(bf::state::workspace::replay_workspace(&p).unwrap().chain_ok);
        if changed {
            let path = p.workspace_log_path();
            let text = fs::read_to_string(&path).unwrap();
            fs::write(&path, text.replacen("\"h0\"", "\"h9\"", 1)).unwrap();
            assert!(!events::load_whole(&p, Place::Workspace).unwrap().chain_ok);
        }
        two.bf_env(&["doctor"], &[("BF_TEST_NO_CURRENT", "1")])
    };
    let broken = run(true);
    assert_ne!(broken.code, 0, "{}", broken.all());
    assert!(broken.all().contains(BROKEN), "{}", broken.all());
    let clean = run(false);
    assert!(!clean.all().contains(BROKEN), "{}", clean.all());
}

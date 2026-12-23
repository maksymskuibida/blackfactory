//! With no intent chosen no path of an intent is built, and the state folder is not found by `HOME`.

use crate::common;
use common::*;
use std::fs;
use std::path::PathBuf;

use bf::store::layout::self;

fn src_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

#[test]
fn layout_paths_a_workspace_with_no_flat_intent_and_none_chosen_builds_no_intent_path() {
    let w = TwoIntents::new();
    assert!(bf::store::Project::discover(&w.root).is_err());
    let l = layout::Layout::new(w.root.clone());
    assert!(!l.has_intent());
    let chosen = bf::store::Project::discover_in(&w.root, "default", "alpha").unwrap();
    assert!(chosen.layout.has_intent());
    // Nothing in the folder of intents is taken for an intent unless its name follows the rule.
    fs::create_dir_all(w.root.join("factory/spaces/default/intents/records")).unwrap();
    fs::create_dir_all(w.root.join("factory/spaces/default/intents/Bad Name")).unwrap();
    let names: Vec<String> = layout::intents_of(&w.root)
        .into_iter()
        .map(|(_, i)| i)
        .collect();
    assert!(!names.contains(&"Bad Name".to_string()));
}

#[test]
fn layout_paths_state_base_never_reads_home() {
    let w = TwoIntents::new();
    let p = w.project("default", "alpha");
    // `state_base` is the test's own override; the resolver itself reads only the two variables and
    // the account's home, which the source test of U-7 holds.
    assert!(p.state_dir().starts_with(&w.state_base));
    let text = fs::read_to_string(src_dir().join("store/layout.rs")).unwrap();
    assert!(!text.contains("\"HOME\""));
}

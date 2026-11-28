//! The glance review samples (C-33, R-34): the signals of C-27 run on each workspace find exactly
//! five problems, one of each kind, and in different records in A and B. No timing test lives here.

use bf::signals::{self, Signal};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

fn load(ws: &str) -> Vec<Value> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../views/samples")
        .join(ws)
        .join("factory/records");
    let mut out: Vec<Value> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| {
            let p = e.unwrap().path();
            let t: toml::Table = fs::read_to_string(&p).unwrap().parse().unwrap();
            serde_json::to_value(t).unwrap()
        })
        .collect();
    out.sort_by_key(|r| r["id"].as_str().unwrap().to_string());
    out
}

fn of_kind(recs: &[Value], k: &str) -> Vec<Value> {
    recs.iter()
        .filter(|r| r["kind"].as_str() == Some(k))
        .cloned()
        .collect()
}

fn layers(recs: &[Value]) -> Vec<String> {
    bf::layers::list_of(&of_kind(recs, "decision")).unwrap()
}

fn run(ws: &str) -> Vec<Signal> {
    let recs = load(ws);
    signals::compute(
        &of_kind(&recs, "requirement"),
        &of_kind(&recs, "component"),
        &of_kind(&recs, "unit"),
        &layers(&recs),
    )
}

const KINDS: [&str; 5] = [
    signals::REQUIREMENT_UNSERVED,
    signals::COMPONENT_UNSERVED,
    signals::FILE_OUTSIDE,
    signals::LAYER_BROKEN,
    signals::CYCLE,
];

#[test]
fn the_engine_signals_exactly_five_problems_one_of_each_kind_in_each_workspace() {
    for ws in ["glance-a", "glance-b"] {
        let found = run(ws);
        assert_eq!(found.len(), 5, "{ws}: {found:?}");
        let kinds: BTreeSet<&str> = found.iter().map(|s| s.kind.as_str()).collect();
        assert_eq!(kinds, KINDS.iter().copied().collect(), "{ws}: {found:?}");
    }
}

#[test]
fn the_signalled_problems_sit_in_different_records_in_a_and_b() {
    let (a, b) = (run("glance-a"), run("glance-b"));
    for k in KINDS {
        let ids = |v: &[Signal]| -> BTreeSet<String> {
            v.iter()
                .filter(|s| s.kind == k)
                .flat_map(|s| s.ids.clone())
                .collect()
        };
        let (x, y) = (ids(&a), ids(&b));
        assert!(!x.is_empty() && !y.is_empty(), "{k}");
        assert!(x.is_disjoint(&y), "{k}: {x:?} and {y:?} share a record");
    }
}

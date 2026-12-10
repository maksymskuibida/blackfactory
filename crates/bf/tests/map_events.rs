//! `stale` turns true only on an event that changes what the unit map shows: the list of counted kinds
//! (`events::MAP_EVENTS`) is held to the rendered map data of a run, step by step.

mod common;
use common::*;
use serde_json::Value;

fn map(fx: &Fx) -> Value {
    let mut v = fx.must(&["view", "map", "--json"]).json();
    v["built_at"] = Value::Null;
    v
}

fn kinds(fx: &Fx) -> Vec<String> {
    fx.must(&["log", "--json"])
        .items()
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap_or("").to_string())
        .collect()
}

#[test]
fn the_map_changes_exactly_when_an_event_of_a_counted_kind_comes() {
    let fx = Fx::tiny_project();
    let mut before = map(&fx);
    let mut seen = kinds(&fx).len();
    let words = "yes, make this a test run with simulated approvals";
    type Step<'a> = (&'a str, Box<dyn Fn() + 'a>);
    let mut steps: Vec<Step> = Vec::new();
    steps.push(("human", Box::new(|| drop(fx.human(words)))));
    steps.push(("grant", Box::new(|| drop(fx.must(&["test-mode", "grant", "--quote", words])))));
    steps.push(("run", Box::new(|| drop(fx.must(&["run", "start"])))));
    steps.push(("wave", Box::new(|| drop(fx.must(&["checks", "wave", "propose", "none"])))));
    steps.push((
        "wave set",
        Box::new(|| {
            fx.human("No wave checks for this run.");
            fx.must(&["checks", "wave", "set", "--quote", "No wave checks"]);
        }),
    ));
    steps.push(("unit checks", Box::new(|| drop(fx.must(&["checks", "unit", "propose", "none"])))));
    steps.push((
        "unit checks set",
        Box::new(|| {
            fx.human("No checks for every unit in this run.");
            fx.must(&["checks", "unit", "set", "--quote", "No checks for every unit"]);
        }),
    ));
    steps.push((
        "gate",
        Box::new(|| {
            fx.must(&["gate", "open", "plan"]);
            fx.must(&["gate", "approve", "plan", "--simulated"]);
        }),
    ));
    steps.push(("unit start", Box::new(|| drop(fx.must(&["unit", "start", "U-1"])))));
    steps.push(("pause", Box::new(|| drop(fx.must(&["unit", "pause", "U-1"])))));
    steps.push(("resume", Box::new(|| drop(fx.must(&["unit", "resume", "U-1"])))));
    steps.push(("page", Box::new(|| drop(fx.must(&["page", "set", "map", "https://pages.example/map"])))));
    steps.push(("run stop", Box::new(|| drop(fx.must(&["run", "stop"])))));
    for (label, run) in &steps {
        run();
        let after = map(&fx);
        let all = kinds(&fx);
        let new = &all[seen..];
        let counted = new.iter().any(|k| bf::events::changes_map(k));
        // The plan gate is answered for apart (`first` of `bf map stale`), so its events are not kinds.
        let gate = new.iter().any(|k| k.starts_with("gate."));
        assert!(
            (after != before) == (counted || gate),
            "{label}: the map changed {}, kinds {new:?}",
            after != before
        );
        before = after;
        seen = all.len();
    }
}

#[test]
fn the_kinds_that_move_no_part_of_the_map_are_not_counted() {
    // Each of these was counted once and shown no change in the map above or in the map's own code:
    // a run starting or stopping, a wave or unit-check setting, a role's cost, a pause mark, a base
    // commit moved by a sync, a checkpoint hold and the human's acceptance of a hold's marks.
    for k in [
        "run.start",
        "run.stop",
        "wave.set",
        "unitchecks.set",
        "unit.role-report",
        "unit.pause",
        "unit.resume",
        "unit.sync",
        "checkpoint.hold",
        "checkpoint.check.accept",
    ] {
        assert!(!bf::events::changes_map(k), "{k}");
    }
    // Every kind that is counted moves a unit, a checkpoint or the plan.
    for k in bf::events::MAP_EVENTS {
        assert!(
            k.starts_with("unit.") || k.starts_with("checkpoint.") || k.starts_with("amend."),
            "{k}"
        );
    }
}

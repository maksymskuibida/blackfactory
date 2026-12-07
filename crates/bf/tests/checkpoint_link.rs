//! U-9: a unit's `depends_on` may name the checkpoint just before its own (D-62). Any other checkpoint is
//! refused naming `depends_on`, a plan that names no checkpoint there is judged as before, and a unit that
//! lists the checkpoint keeps its wave and waits until that checkpoint is closed.

mod common;
use bf::events::State;
use bf::plan::{map, Plan};
use common::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn add_checks(fx: &Fx) {
    for (n, f) in [(4, "u3"), (5, "u4")] {
        let o = fx.put("check", &format!("id=\"X-{n}\"\nkind=\"check\"\ntitle=\"Check {n}\"\nhow=\"command\"\ncommand=\"test -f src/{f}.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"));
        assert_eq!(o.code, 0, "{}", o.all());
    }
}

/// The tiny project (K-1 holds U-1 and U-2) with K-2 holding U-3 and K-3 holding U-4; `deps3` and `deps4`
/// are the `depends_on` lists of U-3 and U-4. Put the checks first so the checkpoints can name them, then the checkpoints.
fn plan(deps3: &str, deps4: &str) -> Fx {
    let fx = Fx::tiny_project();
    add_checks(&fx);
    let unit = |n: u32, k: u32, deps: &str| {
        format!("id=\"U-{n}\"\nkind=\"unit\"\ntitle=\"Unit {n}\"\ndelivers=[\"R-1\"]\nfiles=[\"src/u{n}.txt\"]\ndepends_on=[{deps}]\ncheckpoint=\"K-{k}\"\nestimate=1\n")
    };
    for (n, k, deps) in [(3, 2, deps3), (4, 3, deps4)] {
        let o = fx.put("unit", &unit(n, k, deps));
        assert_eq!(o.code, 0, "{}", o.all());
    }
    for (k, n, u) in [(2, 4, "U-3"), (3, 5, "U-4")] {
        let o = fx.put("checkpoint", &format!("id=\"K-{k}\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"Checkpoint {k}\"\nafter=[\"{u}\"]\nproves=[\"R-1\"]\nchecks=[\"X-{n}\"]\n"));
        assert_eq!(o.code, 0, "{}", o.all());
    }
    fx
}

#[test]
fn the_checkpoint_just_before_is_accepted() {
    let fx = plan("\"K-1\"", "\"K-2\"");
    let o = fx.bf(&["plan", "check"]);
    assert!(!o.all().contains("depends_on"), "{}", o.all());
    assert!(!o.all().contains("not a unit"), "{}", o.all());
}

#[test]
fn a_plan_that_names_no_checkpoint_is_judged_as_before() {
    let fx = plan("", "");
    let o = fx.bf(&["plan", "check"]);
    // The output the engine gave before checkpoint links existed: only the two units without a check.
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(
        o.all(),
        "\nrefused: accept the delivery plan (space: default  intent: first)\nbecause: the plan has 2 problem(s)\ndo this:\n  1. Fix: U-3 has no check (a check with `unit = \"U-3\"`), so it could not land.\n  2. Fix: U-4 has no check (a check with `unit = \"U-4\"`), so it could not land.\n  3. Run `bf plan check` again.\nit worked when: `bf plan check` prints `plan ok` and exits 0.\n"
    );
}

#[test]
fn the_own_checkpoint_is_refused_naming_depends_on() {
    let fx = plan("\"K-2\"", "");
    let o = fx.bf(&["plan", "check"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(
        o.all().contains("`depends_on`") && o.all().contains("U-3"),
        "{}",
        o.all()
    );
}

#[test]
fn a_later_checkpoint_is_refused() {
    let fx = plan("\"K-3\"", "");
    let o = fx.bf(&["plan", "check"]);
    assert_ne!(o.code, 0);
    assert!(o.all().contains("`depends_on`"), "{}", o.all());
}

#[test]
fn a_checkpoint_further_back_is_refused() {
    let fx = plan("", "\"K-1\"");
    let o = fx.bf(&["plan", "check"]);
    assert_ne!(o.code, 0);
    assert!(
        o.all().contains("`depends_on`") && o.all().contains("U-4"),
        "{}",
        o.all()
    );
}

fn unit(id: &str, k: &str, deps: &[&str]) -> Value {
    json!({"id": id, "kind": "unit", "checkpoint": k, "depends_on": deps})
}

fn model_plan(units: Vec<Value>) -> Plan {
    Plan {
        units,
        handoffs: vec![],
        checkpoints: vec![
            json!({"id": "K-1", "kind": "checkpoint"}),
            json!({"id": "K-2", "kind": "checkpoint"}),
        ],
        checks: vec![],
        settings: None,
        approved_before_tests_rule: false,
        new_units: HashSet::new(),
        new_checks: HashSet::new(),
        designed: vec![],
        wave: HashMap::new(),
        problems: vec![],
        notes: vec![],
        bad: vec![],
    }
}

#[test]
fn a_checkpoint_in_depends_on_raises_no_wave_and_a_missing_link_is_named() {
    let with = model_plan(vec![unit("U-1", "K-1", &[]), unit("U-2", "K-2", &["K-1"])]);
    let without = model_plan(vec![unit("U-1", "K-1", &[]), unit("U-2", "K-2", &[])]);
    let st = State::default();
    let a = map::model(&with, &st);
    let b = map::model(&without, &st);
    assert_eq!(a.unit("U-2").unwrap().wave, 1);
    assert_eq!(a.unit("U-2").unwrap().wave, b.unit("U-2").unwrap().wave);
    assert_eq!(a.unit("U-2").unwrap().missing_link, None);
    assert_eq!(b.unit("U-2").unwrap().missing_link.as_deref(), Some("K-1"));
    assert_eq!(a.unit("U-1").unwrap().missing_link, None);
}

#[test]
fn a_unit_of_an_earlier_checkpoint_or_a_checkpoint_raises_no_wave() {
    let pl = model_plan(vec![
        unit("U-1", "K-1", &[]),
        unit("U-2", "K-1", &["U-1"]),
        unit("U-3", "K-2", &["U-2", "K-1"]),
        unit("U-4", "K-2", &["U-3"]),
    ]);
    let m = map::model(&pl, &State::default());
    assert_eq!(m.unit("U-2").unwrap().wave, 2);
    assert_eq!(m.unit("U-3").unwrap().wave, 1);
    assert_eq!(m.unit("U-4").unwrap().wave, 2);
    assert_eq!(m.unit("U-4").unwrap().missing_link.as_deref(), Some("K-1"));
}

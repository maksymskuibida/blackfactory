//! U-10: the other readers of a unit's `depends_on` read a checkpoint ID (D-62) as no unit. The plan check,
//! the impact list, the free-order judgment, the scope walk and the amendment repair give the same results
//! on one plan with a checkpoint ID in `depends_on` and on the same plan without it.

mod common;
use bf::judge::free::{refusals, Facts, Slice};
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;

fn put_ok(fx: &Fx, kind: &str, text: &str) {
    let o = fx.put(kind, text);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The tiny project (K-1 holds U-1 and U-2) with K-2 holding U-3 and U-4; U-3 and U-4 list `deps`
/// in `depends_on`.
fn plan(deps: &str) -> Fx {
    let fx = Fx::tiny_project();
    put_ok(&fx, "check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"Check 4\"\nhow=\"command\"\ncommand=\"test -f src/u3.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n");
    for n in [3, 4] {
        put_ok(&fx, "unit", &format!("id=\"U-{n}\"\nkind=\"unit\"\ntitle=\"Unit {n}\"\ndelivers=[\"R-1\"]\nfiles=[\"src/u{n}.txt\"]\ndepends_on=[{deps}]\ncheckpoint=\"K-2\"\nestimate=1\n"));
    }
    put_ok(&fx, "checkpoint", "id=\"K-2\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"Checkpoint 2\"\nafter=[\"U-3\",\"U-4\"]\nproves=[\"R-1\"]\nchecks=[\"X-4\"]\n");
    fx
}

#[test]
fn the_plan_check_gives_the_same_result_with_and_without_a_checkpoint_id() {
    let with = plan("\"K-1\"").bf(&["plan", "check"]);
    let without = plan("").bf(&["plan", "check"]);
    assert_eq!(with.code, without.code, "{}\n{}", with.all(), without.all());
    assert_eq!(with.all(), without.all());
}

#[test]
fn the_impact_list_gives_the_same_result_with_and_without_a_checkpoint_id() {
    let (a, b) = (plan("\"K-1\""), plan(""));
    for ids in [vec!["U-1"], vec!["K-1"], vec!["R-1"], vec!["U-3"]] {
        let mut args = vec!["ledger", "impact"];
        args.extend(ids.iter().copied());
        let (x, y) = (a.bf(&args), b.bf(&args));
        assert_eq!(x.code, y.code, "{ids:?}: {}\n{}", x.all(), y.all());
        assert_eq!(x.all(), y.all(), "{ids:?}");
    }
    // A checkpoint ID is no unit: naming it impacts no unit, and a unit listing it is not pulled in.
    let k = a.bf(&["ledger", "impact", "K-1", "--json"]);
    assert!(
        !k.all().contains("U-3") && !k.all().contains("U-4"),
        "{}",
        k.all()
    );
}

#[test]
fn the_scope_walk_gives_the_same_result_with_and_without_a_checkpoint_id() {
    let held = |deps: &str| {
        let fx = plan(deps);
        let p = fx.project();
        let st = bf::events::replay(&p).unwrap();
        let pl = bf::plan::load(&p).unwrap();
        (
            bf::scope::holder_beside(&p, &pl, &st, "U-3", "src/u4.txt"),
            bf::scope::holder_beside(&p, &pl, &st, "U-4", "src/u3.txt"),
        )
    };
    let (with, without) = (held("\"K-1\""), held(""));
    assert_eq!(with, without);
    assert_eq!(with.0.as_deref(), Some("U-4"));
}

// ---- the free-order judgment ----

fn unit(id: &str, cp: &str, delivers: &[&str], files: &[&str], deps: &[&str]) -> Value {
    json!({"id": id, "kind": "unit", "title": format!("Unit {id}"), "text": format!("Text of {id}"),
        "delivers": delivers, "depends_on": deps, "files": files, "checkpoint": cp,
        "full_suite": "whole suite"})
}

fn check(id: &str, unit: &str, proves: &[&str], names: &str) -> Value {
    json!({"id": id, "kind": "check", "title": id, "how": "command",
        "command": format!("cargo nextest run --package=bf {names}"),
        "proves": proves, "scope": "unit", "unit": unit})
}

fn cp(id: &str, after: &[&str], proves: &[&str]) -> Value {
    json!({"id": id, "kind": "checkpoint", "title": id, "after": after, "proves": proves,
        "checks": [], "stop_why": "A stop."})
}

struct P {
    units: Vec<Value>,
    handoffs: Vec<Value>,
    cps: Vec<Value>,
    checks: Vec<Value>,
}

fn base(d1: &[&str], d3: &[&str]) -> P {
    P {
        units: vec![
            unit(
                "U-1",
                "K-1",
                &["R-1"],
                &["crates/bf/src/a.rs", "crates/bf/tests/aa.rs"],
                d1,
            ),
            unit(
                "U-3",
                "K-2",
                &["R-3"],
                &["crates/bf/src/c.rs", "crates/bf/tests/cc.rs"],
                d3,
            ),
        ],
        handoffs: vec![],
        cps: vec![cp("K-1", &["U-1"], &["R-1"]), cp("K-2", &["U-3"], &["R-3"])],
        checks: vec![
            check("X-1", "U-1", &["R-1"], "aa::"),
            check("X-3", "U-3", &["R-3"], "cc::"),
        ],
    }
}

fn slice(p: &P) -> Slice<'_> {
    Slice {
        units: &p.units,
        handoffs: &p.handoffs,
        checkpoints: &p.cps,
        checks: &p.checks,
    }
}

fn judged(after: &P) -> Vec<String> {
    let before = base(&[], &[]);
    let design: BTreeSet<String> = ["R-1", "R-3"].iter().map(|x| x.to_string()).collect();
    let none = BTreeSet::new();
    refusals(&Facts {
        before: slice(&before),
        after: slice(after),
        changes: &[],
        ops: 0,
        waive: &[],
        landed: &none,
        closed: &none,
        design: &design,
        new_problems: &[],
    })
}

#[test]
fn the_free_order_judgment_gives_the_same_result_with_and_without_a_checkpoint_id() {
    let plain = judged(&base(&[], &[]));
    // The checkpoint just before, and one that is later than the unit's own: neither is read as a unit
    // of a later checkpoint.
    let before_one = judged(&base(&[], &["K-1"]));
    let later_one = judged(&base(&["K-2"], &[]));
    assert_eq!(before_one, plain, "{before_one:#?}");
    assert_eq!(later_one, plain, "{later_one:#?}");
    assert!(
        !before_one
            .iter()
            .chain(&later_one)
            .any(|l| l.contains("later checkpoint")),
        "{before_one:#?} {later_one:#?}"
    );
}

// ---- the amendment repair ----

fn plan4(fx: &Fx, dep: &str) {
    for n in 1..=4 {
        put_ok(fx, "requirement", &format!("id=\"R-{n}\"\nkind=\"requirement\"\ntitle=\"Part {n}\"\nacceptance=[\"src/{n}.txt exists\"]\n"));
        let file = if n == 2 || n == 3 {
            "src/shared.txt".to_string()
        } else {
            format!("src/{n}.txt")
        };
        let d = if n == 2 { dep } else { "" };
        put_ok(fx, "unit", &format!("id=\"U-{n}\"\nkind=\"unit\"\ntitle=\"Unit {n}\"\ndelivers=[\"R-{n}\"]\nfiles=[\"{file}\"]\n{d}checkpoint=\"K-{n}\"\nestimate=1\n"));
        put_ok(fx, "check", &format!("id=\"X-{n}\"\nkind=\"check\"\ntitle=\"Check {n}\"\nhow=\"command\"\ncommand=\"test -f src/{n}.txt\"\nproves=[\"R-{n}\"]\nscope=\"unit\"\nunit=\"U-{n}\"\n"));
        let x = n + 4;
        put_ok(fx, "check", &format!("id=\"X-{x}\"\nkind=\"check\"\ntitle=\"Whole {n}\"\nhow=\"command\"\ncommand=\"test -f src/{n}.txt\"\nproves=[\"R-{n}\"]\nscope=\"checkpoint\"\n"));
        let stop = if n == 4 { "pull_request=true\n" } else { "" };
        put_ok(fx, "checkpoint", &format!("id=\"K-{n}\"\nkind=\"checkpoint\"\ntitle=\"Step {n}\"\nafter=[\"U-{n}\"]\nproves=[\"R-{n}\"]\nchecks=[\"X-{x}\"]\nstop_why=\"Why {n}.\"\n{stop}"));
    }
    fx.commit_all("records");
}

fn rec(fx: &Fx, id: &str) -> Value {
    fx.must(&["record", "get", id, "--json"]).json()
}

fn list(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

/// Merge K-3 into K-2 with U-2 listing `dep`; returns the `depends_on` of U-2 and U-3 afterwards.
fn merged(dep: &str) -> (Vec<String>, Vec<String>) {
    let fx = Fx::new();
    plan4(&fx, dep);
    let opened = {
        let o = fx.must(&["amend", "open", "--repair", "K-2", "--json"]);
        o.json()
    };
    fx.must(&["amend", "checkpoint", "merge", "K-2", "K-3"]);
    let f = fx.root.join("narrow.json");
    fs::write(
        &f,
        json!({"amend": "A-1", "keep": list(&opened, "impact_ids"), "waive": []}).to_string(),
    )
    .unwrap();
    fx.must(&["amend", "narrow", "--file", f.to_str().unwrap()]);
    fx.human("Yes, approve the merge of the checkpoints.");
    fx.must(&["amend", "approve", "A-1", "--quote", "approve the merge"]);
    fx.must(&["plan", "check"]);
    (
        list(&rec(&fx, "U-2"), "depends_on"),
        list(&rec(&fx, "U-3"), "depends_on"),
    )
}

#[test]
fn the_amendment_repair_gives_the_same_result_with_and_without_a_checkpoint_id() {
    let (two_with, three_with) = merged("depends_on=[\"K-1\"]\n");
    let (two_without, three_without) = merged("");
    // The repair puts U-3 after U-2 in both, and leaves the checkpoint ID of U-2 in place.
    assert_eq!(three_with, three_without);
    assert!(three_with.contains(&"U-2".to_string()), "{three_with:?}");
    assert_eq!(two_with, ["K-1"]);
    assert!(two_without.is_empty(), "{two_without:?}");
}

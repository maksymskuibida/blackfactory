//! J5: what an open amendment holds can be changed: its checkpoint operations are cleared or replaced,
//! a checkpoint it drew is moved or removed, and the narrowing is needed again after each change.

mod common;
use common::Fx;
use serde_json::{json, Value};
use std::fs;

fn put_ok(fx: &Fx, kind: &str, text: &str) {
    let o = fx.put(kind, text);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// Four parts, four units, three checkpoints: K-1 holds U-1, K-2 holds U-2 and U-3, K-3 holds U-4.
/// With `shared`, U-2 and U-3 name the same file and sit in different waves, and K-2 holds a fifth
/// unit (U-5, check X-8) as well.
fn plan4(fx: &Fx, shared: bool) {
    let top = if shared { 5 } else { 4 };
    for n in 1..=top {
        put_ok(
            fx,
            "requirement",
            &format!("id=\"R-{n}\"\nkind=\"requirement\"\ntitle=\"Part {n}\"\nacceptance=[\"src/{n}.txt exists\"]\n"),
        );
    }
    let mut units = vec![(1, 1), (2, 2), (3, 2), (4, 3)];
    if shared {
        units.push((5, 2));
    }
    for (n, k) in units {
        let x = if n == 5 { 8 } else { n };
        let file = if shared && (n == 2 || n == 3) {
            "src/shared.txt".to_string()
        } else {
            format!("src/{n}.txt")
        };
        let dep = if shared && n == 3 {
            "depends_on=[\"U-1\"]\n"
        } else {
            ""
        };
        put_ok(
            fx,
            "unit",
            &format!("id=\"U-{n}\"\nkind=\"unit\"\ntitle=\"Unit {n}\"\ndelivers=[\"R-{n}\"]\nfiles=[\"{file}\"]\n{dep}checkpoint=\"K-{k}\"\nestimate=1\n"),
        );
        put_ok(
            fx,
            "check",
            &format!("id=\"X-{x}\"\nkind=\"check\"\ntitle=\"Check {n}\"\nhow=\"command\"\ncommand=\"test -f src/{n}.txt\"\nproves=[\"R-{n}\"]\nscope=\"unit\"\nunit=\"U-{n}\"\n"),
        );
    }
    let (after, proves) = if shared {
        (r#"["U-2","U-3","U-5"]"#, r#"["R-2","R-3","R-5"]"#)
    } else {
        (r#"["U-2","U-3"]"#, r#"["R-2","R-3"]"#)
    };
    put_ok(fx, "check", "id=\"X-5\"\nkind=\"check\"\ntitle=\"First\"\nhow=\"command\"\ncommand=\"test -f src/1.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n");
    put_ok(fx, "check", &format!("id=\"X-6\"\nkind=\"check\"\ntitle=\"Middle\"\nhow=\"command\"\ncommand=\"ls src/2.txt src/3.txt\"\nproves={proves}\nscope=\"checkpoint\"\n"));
    put_ok(fx, "check", "id=\"X-7\"\nkind=\"check\"\ntitle=\"Last\"\nhow=\"command\"\ncommand=\"test -f src/4.txt\"\nproves=[\"R-4\"]\nscope=\"checkpoint\"\n");
    put_ok(fx, "checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\ntitle=\"Start\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-5\"]\nstop_why=\"No stop.\"\n");
    put_ok(fx, "checkpoint", &format!("id=\"K-2\"\nkind=\"checkpoint\"\ntitle=\"Middle\"\nafter={after}\nproves={proves}\nchecks=[\"X-6\"]\nstop=true\nstop_why=\"Look at the middle.\"\n"));
    put_ok(fx, "checkpoint", "id=\"K-3\"\nkind=\"checkpoint\"\ntitle=\"End\"\nafter=[\"U-4\"]\nproves=[\"R-4\"]\nchecks=[\"X-7\"]\nstop_why=\"No stop.\"\n");
    fx.commit_all("records");
}

fn rec(fx: &Fx, id: &str) -> Value {
    fx.must(&["record", "get", id, "--json"]).json()
}

fn list(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .unwrap_or_else(|| panic!("no {key} in {v}"))
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

/// Narrow the open amendment with its whole impact set and have it approved.
fn approve(fx: &Fx, opened: &Value) {
    let keep: Vec<String> = opened["impact_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    let f = fx.root.join("narrow.json");
    fs::write(
        &f,
        json!({"amend": "A-1", "keep": keep, "waive": []}).to_string(),
    )
    .unwrap();
    fx.must(&["amend", "narrow", "--file", f.to_str().unwrap()]);
    fx.human("Yes, approve the change to the checkpoints.");
    fx.must(&["amend", "approve", "A-1", "--quote", "approve the change"]);
}

fn open(fx: &Fx, id: &str) -> Value {
    fx.must(&["amend", "open", "--repair", id, "--json"]).json()
}

/// Open a repair that names `ids` (new ones too).
fn open_ids(fx: &Fx, ids: &[&str]) -> Value {
    let mut all: Vec<String> = ids.iter().map(|x| x.to_string()).collect();
    for id in ids.iter().filter(|x| x.starts_with("U-")) {
        let n: u32 = id[2..].parse().unwrap();
        all.push(format!("X-{}", n + 10));
        all.push(format!("X-{}", n + 20));
    }
    let mut a = vec!["amend", "open", "--repair"];
    a.extend(all.iter().map(|x| x.as_str()));
    a.push("--json");
    fx.must(&a).json()
}

/// A unit U-n on the checkpoint K-k, with its own check X-(n+10) and the drawn checkpoint K-k.
fn draw(fx: &Fx, k: u32, unit: u32, units: bool) {
    if units {
        put_ok(
            fx,
            "unit",
            &format!("id=\"U-{unit}\"\nkind=\"unit\"\ntitle=\"Unit {unit}\"\ndelivers=[\"R-1\"]\nfiles=[\"src/n{unit}.txt\"]\ncheckpoint=\"K-{k}\"\nestimate=1\n"),
        );
        let x = unit + 10;
        put_ok(
            fx,
            "check",
            &format!("id=\"X-{x}\"\nkind=\"check\"\ntitle=\"Check {unit}\"\nhow=\"command\"\ncommand=\"test -f src/n{unit}.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-{unit}\"\n"),
        );
        let y = unit + 20;
        put_ok(
            fx,
            "check",
            &format!("id=\"X-{y}\"\nkind=\"check\"\ntitle=\"Whole {k}\"\nhow=\"command\"\ncommand=\"test -f src/n{unit}.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        );
        put_ok(
            fx,
            "checkpoint",
            &format!("id=\"K-{k}\"\nkind=\"checkpoint\"\ntitle=\"Drawn {k}\"\nafter=[\"U-{unit}\"]\nproves=[\"R-1\"]\nchecks=[\"X-{y}\"]\nstop=true\nstop_why=\"Drawn.\"\n"),
        );
    } else {
        put_ok(
            fx,
            "checkpoint",
            &format!("id=\"K-{k}\"\nkind=\"checkpoint\"\ntitle=\"Drawn {k}\"\nafter=[]\nproves=[]\nchecks=[]\nstop_why=\"Drawn.\"\n"),
        );
    }
}

fn held(fx: &Fx) -> usize {
    let st = bf::events::replay(&fx.project()).unwrap();
    st.amends[0].ops.len()
}

fn status_of(fx: &Fx) -> String {
    let st = bf::events::replay(&fx.project()).unwrap();
    st.amends[0].status.clone()
}

fn narrow_all(fx: &Fx, opened: &Value) {
    let keep: Vec<String> = list(opened, "impact_ids");
    let f = fx.root.join("narrow.json");
    fs::write(&f, json!({"amend": "A-1", "keep": keep, "waive": []}).to_string()).unwrap();
    fx.must(&["amend", "narrow", "--file", f.to_str().unwrap()]);
}

#[test]
fn clear_drops_every_held_operation_lists_them_and_voids_the_narrowing() {
    let fx = Fx::new();
    plan4(&fx, false);
    let opened = open(&fx, "K-2");
    fx.must(&["amend", "checkpoint", "after", "K-1", "U-3"]);
    assert_eq!(held(&fx), 1);
    narrow_all(&fx, &opened);
    assert_eq!(status_of(&fx), "narrowed");
    let o = fx.must(&["amend", "checkpoint", "clear", "--json"]).json();
    assert_eq!(o["cleared"], true, "{o}");
    assert_eq!(o["dropped"], json!(["after K-1 U-3"]));
    assert_eq!(held(&fx), 0);
    assert_eq!(status_of(&fx), "open");
    // The human reads it again before it can be approved.
    fx.human("Yes, approve it.");
    let r = fx.refused(&["amend", "approve", "A-1", "--quote", "approve it"]);
    assert!(r.stderr.contains("narrow"), "{}", r.stderr);
    // The plan on disk was never touched.
    assert_eq!(list(&rec(&fx, "K-2"), "after"), ["U-2", "U-3"]);
    assert_eq!(rec(&fx, "U-4")["checkpoint"], "K-3");
}

#[test]
fn clear_with_nothing_held_says_so_and_writes_no_event() {
    let fx = Fx::new();
    plan4(&fx, false);
    open(&fx, "K-2");
    let count = |fx: &Fx| {
        bf::events::load_log(&fx.project()).unwrap().events.len()
    };
    let before = count(&fx);
    let o = fx.must(&["amend", "checkpoint", "clear", "--json"]).json();
    assert_eq!(o["cleared"], false, "{o}");
    assert_eq!(count(&fx), before);
    // `clear` takes no other word.
    fx.refused(&["amend", "checkpoint", "clear", "U-1"]);
}

#[test]
fn replace_holds_only_the_new_operation_and_a_refused_replace_changes_nothing() {
    let fx = Fx::new();
    plan4(&fx, false);
    let opened = open(&fx, "K-2");
    fx.must(&["amend", "checkpoint", "before", "K-2", "U-3"]);
    assert_eq!(held(&fx), 1);
    // A refused replace leaves the held operation.
    fx.refused(&["amend", "checkpoint", "before", "K-2", "U-9", "--replace"]);
    assert_eq!(held(&fx), 1);
    let o = fx
        .must(&["amend", "checkpoint", "after", "K-1", "U-3", "--replace", "--json"])
        .json();
    assert_eq!(o["dropped"], json!(["before K-2 U-3"]), "{o}");
    assert_eq!(held(&fx), 1);
    assert_eq!(
        o["renamed"],
        json!([{"from": "K-2", "to": "K-3"}, {"from": "K-3", "to": "K-4"}])
    );
    approve(&fx, &opened);
    assert_eq!(list(&rec(&fx, "K-2"), "after"), ["U-3"]);
    assert_eq!(rec(&fx, "U-4")["checkpoint"], "K-4");
}

#[test]
fn a_log_with_clear_and_replace_replays_to_the_same_state() {
    let fx = Fx::new();
    plan4(&fx, false);
    open(&fx, "K-2");
    fx.must(&["amend", "checkpoint", "after", "K-1", "U-3"]);
    fx.must(&["amend", "checkpoint", "before", "K-2", "U-3", "--replace"]);
    assert_eq!(held(&fx), 1);
    fx.must(&["amend", "checkpoint", "clear"]);
    fx.must(&["amend", "checkpoint", "after", "K-1", "U-3"]);
    assert_eq!(held(&fx), 1);
    let v = fx.must(&["log", "--verify"]);
    assert!(v.all().contains("chain ok"), "{}", v.all());
}

#[test]
fn a_drawn_checkpoint_moves_before_another_with_its_units() {
    let fx = Fx::new();
    plan4(&fx, false);
    let opened = open_ids(&fx, &["K-4", "U-5"]);
    draw(&fx, 4, 5, true);
    let o = fx
        .must(&["amend", "checkpoint", "before", "K-2", "K-4", "--json"])
        .json();
    assert_eq!(
        o["renamed"],
        json!([{"from": "K-2", "to": "K-3"}, {"from": "K-3", "to": "K-4"}]),
        "{o}"
    );
    assert_eq!(o["created"], json!(["K-2"]), "{o}");
    // Nothing is written before the approval.
    assert_eq!(rec(&fx, "K-4")["title"], "Drawn 4");
    assert_eq!(rec(&fx, "U-5")["checkpoint"], "K-4");
    narrow_all(&fx, &opened);
    fx.human("Yes, approve it.");
    fx.must(&["amend", "approve", "A-1", "--quote", "approve it"]);
    let k2 = rec(&fx, "K-2");
    assert_eq!(k2["title"], "Drawn 4");
    assert_eq!(list(&k2, "after"), ["U-5"]);
    assert_eq!(k2["stop"], true);
    assert_eq!(rec(&fx, "U-5")["checkpoint"], "K-2");
    assert_eq!(rec(&fx, "K-3")["title"], "Middle");
    assert_eq!(rec(&fx, "K-4")["title"], "End");
    assert_eq!(rec(&fx, "U-4")["checkpoint"], "K-4");
    let c = fx.must(&["plan", "check"]);
    assert!(c.all().contains("plan ok"), "{}", c.all());
}

#[test]
fn a_drawn_checkpoint_moves_later_and_the_ones_between_take_a_lower_number() {
    let fx = Fx::new();
    plan4(&fx, false);
    open_ids(&fx, &["K-4", "U-5", "K-5", "U-6"]);
    draw(&fx, 4, 5, true);
    draw(&fx, 5, 6, true);
    let o = fx
        .must(&["amend", "checkpoint", "after", "K-5", "K-4", "--json"])
        .json();
    assert_eq!(o["renamed"], json!([{"from": "K-5", "to": "K-4"}]), "{o}");
    assert_eq!(o["created"], json!(["K-5"]), "{o}");
    // A checkpoint cannot be put before itself.
    let r = fx.refused(&["amend", "checkpoint", "before", "K-5", "K-5"]);
    assert!(r.stderr.contains("K-5"), "{}", r.stderr);
}

#[test]
fn a_move_is_refused_for_an_approved_checkpoint_the_same_place_and_a_started_one() {
    let fx = Fx::new();
    plan4(&fx, false);
    fx.start_test_run();
    open_ids(&fx, &["K-4", "U-5"]);
    draw(&fx, 4, 5, true);
    let r = fx.refused(&["amend", "checkpoint", "before", "K-3", "K-2"]);
    assert!(r.stderr.contains("approved plan"), "{}", r.stderr);
    let r = fx.refused(&["amend", "checkpoint", "before", "K-4", "K-4"]);
    assert!(r.stderr.contains("K-4"), "{}", r.stderr);
    let r = fx.refused(&["amend", "checkpoint", "after", "K-3", "K-4"]);
    assert!(r.stderr.contains("already"), "{}", r.stderr);
    fx.must(&["unit", "start", "U-1"]);
    let r = fx.refused(&["amend", "checkpoint", "before", "K-1", "K-4"]);
    assert!(r.stderr.contains("U-1") && r.stderr.contains("started"), "{}", r.stderr);
    assert_eq!(held(&fx), 0);
}

#[test]
fn a_withdrawn_amendment_that_held_a_move_leaves_every_record_as_it_was() {
    let fx = Fx::new();
    plan4(&fx, false);
    open_ids(&fx, &["K-4", "U-5"]);
    draw(&fx, 4, 5, true);
    fx.must(&["amend", "checkpoint", "before", "K-2", "K-4"]);
    fx.must(&["amend", "withdraw", "A-1", "--reason", "changed my mind"]);
    assert_eq!(rec(&fx, "K-2")["title"], "Middle");
    assert_eq!(rec(&fx, "K-3")["title"], "End");
}

#[test]
fn a_drawn_checkpoint_is_removed_and_the_amendment_stops_naming_it() {
    let fx = Fx::new();
    plan4(&fx, false);
    let opened = open_ids(&fx, &["K-2", "K-4"]);
    draw(&fx, 4, 0, false);
    narrow_all(&fx, &opened);
    assert_eq!(status_of(&fx), "narrowed");
    let o = fx.must(&["record", "remove", "K-4", "--json"]).json();
    assert_eq!(o["removed"], "K-4", "{o}");
    assert!(!fx.root.join("factory/records/K-4.toml").exists());
    let st = bf::events::replay(&fx.project()).unwrap();
    assert_eq!(st.amends[0].ids, ["K-2"]);
    assert_eq!(st.amends[0].status, "open");
}

#[test]
fn a_removal_is_refused_when_a_record_or_an_operation_names_the_checkpoint_or_it_is_approved() {
    let fx = Fx::new();
    plan4(&fx, false);
    fx.start_test_run();
    let r = fx.refused(&["record", "remove", "K-4"]);
    assert!(r.stderr.contains("no record"), "{}", r.stderr);
    open_ids(&fx, &["K-2", "K-4", "U-5"]);
    draw(&fx, 4, 5, true);
    let r = fx.refused(&["record", "remove", "K-4"]);
    assert!(r.stderr.contains("still name K-4") && r.stderr.contains("U-5"), "{}", r.stderr);
    let r = fx.refused(&["record", "remove", "K-2"]);
    assert!(r.stderr.contains("approved plan"), "{}", r.stderr);
}

#[test]
fn a_removal_is_refused_while_an_operation_is_held() {
    let fx = Fx::new();
    plan4(&fx, false);
    open_ids(&fx, &["K-2", "K-4"]);
    draw(&fx, 4, 0, false);
    fx.must(&["amend", "checkpoint", "before", "K-2", "K-4"]);
    let r = fx.refused(&["record", "remove", "K-4"]);
    assert!(r.stderr.contains("holds checkpoint operations"), "{}", r.stderr);
    fx.must(&["amend", "checkpoint", "clear"]);
    fx.must(&["record", "remove", "K-4"]);
}

#[test]
fn a_checkpoint_made_by_an_earlier_operation_moves_and_replace_voids_a_narrowing() {
    let fx = Fx::new();
    plan4(&fx, false);
    let opened = open(&fx, "K-2");
    fx.must(&["amend", "checkpoint", "before", "K-2", "U-3"]);
    // K-2 is the new checkpoint; move it after the last one.
    let o = fx
        .must(&["amend", "checkpoint", "after", "K-4", "K-2", "--json"])
        .json();
    assert_eq!(o["plan_problems"], json!([]), "{o}");
    assert_eq!(held(&fx), 2);
    narrow_all(&fx, &opened);
    assert_eq!(status_of(&fx), "narrowed");
    fx.must(&["amend", "checkpoint", "before", "K-2", "U-3", "--replace"]);
    assert_eq!(status_of(&fx), "open");
    assert_eq!(held(&fx), 1);
}

#[test]
fn a_dropped_operation_keeps_its_title_and_a_move_takes_none() {
    let fx = Fx::new();
    plan4(&fx, false);
    open_ids(&fx, &["K-4"]);
    draw(&fx, 4, 0, false);
    fx.must(&["amend", "checkpoint", "after", "K-1", "U-3", "--title", "Export"]);
    let o = fx.must(&["amend", "checkpoint", "clear", "--json"]).json();
    assert_eq!(o["dropped"], json!(["after K-1 U-3 --title \"Export\""]), "{o}");
    let r = fx.refused(&["amend", "checkpoint", "before", "K-2", "K-4", "--title", "X"]);
    assert!(r.stderr.contains("--title"), "{}", r.stderr);
}

#[test]
fn the_last_name_of_an_amendment_cannot_be_removed() {
    let fx = Fx::new();
    plan4(&fx, false);
    open_ids(&fx, &["K-4"]);
    draw(&fx, 4, 0, false);
    let r = fx.refused(&["record", "remove", "K-4"]);
    assert!(r.stderr.contains("withdraw"), "{}", r.stderr);
}

//! FU-144: while an amendment holds checkpoint operations, the map and the amendment page show the plan
//! as it will read after the approval, with what the operations make or move marked. Nothing is written
//! before the approval, and the marks are gone once it is approved or withdrawn.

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

fn map(fx: &Fx) -> Value {
    fx.must(&["view", "map", "--json"]).json()
}

fn unit<'a>(m: &'a Value, id: &str) -> &'a Value {
    m["units"].as_array().unwrap().iter().find(|u| u["id"] == id).unwrap_or_else(|| panic!("no {id}"))
}

fn ck<'a>(m: &'a Value, id: &str) -> &'a Value {
    m["checkpoints"].as_array().unwrap().iter().find(|k| k["id"] == id).unwrap_or_else(|| panic!("no {id}"))
}

/// Four units on K-1..K-3, then an insertion after K-1 that takes U-3 onto a new K-2.
fn held() -> (Fx, Value) {
    let fx = Fx::new();
    plan4(&fx, false);
    let opened = open(&fx, "K-2");
    fx.must(&["amend", "checkpoint", "after", "K-1", "U-3", "--json"]);
    (fx, opened)
}

#[test]
fn the_map_draws_the_plan_the_held_insertion_would_leave_and_marks_what_it_makes_and_moves() {
    let (fx, _) = held();
    let m = map(&fx);
    assert_eq!(m["held"]["amendment"], "A-1", "{m}");
    assert_eq!(m["held"]["applies"], true);
    assert_eq!(m["held"]["ops"], 1);
    // The new checkpoint holds the moved unit alone, the old K-2 reads as K-3 and keeps U-2.
    assert_eq!(ck(&m, "K-2")["units"], json!(["U-3"]), "{m}");
    assert_eq!(ck(&m, "K-2")["held"], json!({"how": "new"}));
    assert_eq!(ck(&m, "K-3")["units"], json!(["U-2"]));
    assert_eq!(ck(&m, "K-3")["held"], json!({"how": "renumbered", "was": "K-2", "out": ["U-3"]}));
    assert_eq!(ck(&m, "K-4")["units"], json!(["U-4"]));
    assert_eq!(ck(&m, "K-4")["held"], json!({"how": "renumbered", "was": "K-3"}));
    assert!(ck(&m, "K-1").get("held").is_none());
    // The unit that moved says where it came from; the others carry no mark.
    assert_eq!(unit(&m, "U-3")["checkpoint"], "K-2");
    assert_eq!(unit(&m, "U-3")["held"], json!({"how": "moved", "from": "K-2", "from_now": "K-3"}), "{m}");
    assert!(unit(&m, "U-2").get("held").is_none());
    // Each unit is drawn once, and nothing is written before the approval.
    assert_eq!(m["units"].as_array().unwrap().len(), 4);
    assert_eq!(rec(&fx, "U-3")["checkpoint"], "K-2");
    assert_eq!(list(&rec(&fx, "K-2"), "after"), ["U-2", "U-3"]);
}

#[test]
fn the_marks_are_gone_once_the_amendment_is_approved_and_the_plan_stays_as_drawn() {
    let (fx, opened) = held();
    let before = map(&fx);
    approve(&fx, &opened);
    let after = map(&fx);
    assert!(after.get("held").is_none(), "{after}");
    assert!(after["units"].as_array().unwrap().iter().all(|u| u.get("held").is_none()));
    assert!(after["checkpoints"].as_array().unwrap().iter().all(|k| k.get("held").is_none()));
    for id in ["K-1", "K-2", "K-3", "K-4"] {
        assert_eq!(ck(&before, id)["units"], ck(&after, id)["units"], "{id}");
    }
}

#[test]
fn a_withdrawn_amendment_leaves_the_map_as_the_records_say() {
    let (fx, _) = held();
    fx.must(&["amend", "withdraw", "A-1", "--reason", "Not needed."]);
    let m = map(&fx);
    assert!(m.get("held").is_none(), "{m}");
    assert_eq!(ck(&m, "K-2")["units"], json!(["U-2", "U-3"]));
}

#[test]
fn an_amendment_without_checkpoint_operations_changes_nothing_on_the_map() {
    let fx = Fx::new();
    plan4(&fx, false);
    open(&fx, "K-2");
    let m = map(&fx);
    assert!(m.get("held").is_none(), "{m}");
}

#[test]
fn operations_that_no_longer_fit_leave_the_plan_in_force_drawn_and_say_why() {
    let (fx, _) = held();
    // A unit the held operation names disappears from the records after the operation was held.
    let rec_dir = fx.root.join("factory/records");
    let names: Vec<_> = fs::read_dir(&rec_dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(rec_dir.join("U-3.toml").exists(), "{names:?}");
    fs::remove_file(rec_dir.join("U-3.toml")).unwrap();
    let m = map(&fx);
    assert_eq!(m["held"]["applies"], false, "{m}");
    assert!(!m["held"]["problem"].as_str().unwrap().is_empty());
    assert!(ck(&m, "K-2").get("held").is_none());
}

#[test]
fn the_amendment_page_lists_what_the_held_operations_leave_each_with_its_mark() {
    let (fx, _) = held();
    let v = fx.must(&["view", "amendment", "A-1", "--json"]).json();
    let changed = v["amendment"]["changed"].as_array().unwrap();
    let by = |id: &str| changed.iter().find(|c| c["id"] == id).unwrap_or_else(|| panic!("no {id} in {v}"));
    assert_eq!(by("new-K-2")["how"], "new");
    assert_eq!(by("new-K-2")["mark"]["how"], "new");
    assert_eq!(by("new-K-2")["mark"]["kind"], "checkpoint");
    // The copy of the unit's check is a new check, not a new checkpoint.
    let check = changed.iter().find(|c| c["mark"]["kind"] == "check").unwrap_or_else(|| panic!("no new check in {v}"));
    assert_eq!(check["mark"]["how"], "new");
    assert_eq!(by("K-2")["mark"], json!({"how": "renumbered", "was": "K-2", "now": "K-3", "out": ["U-3"], "kind": "checkpoint"}));
    assert_eq!(by("U-3")["mark"]["how"], "moved");
    assert_eq!(by("U-3")["mark"]["from"], "K-2");
    assert_eq!(v["amendment"]["held"]["applies"], true);
    // A record listed as changed is not also listed as unchanged.
    let un = v["amendment"]["unchanged"].as_array().unwrap();
    assert!(!un.iter().any(|u| u["id"] == "U-3" || u["id"] == "K-2"), "{v}");
}

#[test]
fn an_insertion_makes_the_map_stale() {
    assert!(bf::events::changes_map("amend.checkpoint"));
}

#[test]
fn a_held_merge_marks_the_units_it_moves_and_the_checkpoint_it_takes_away_by_their_numbers_today() {
    let fx = Fx::new();
    plan4(&fx, false);
    open(&fx, "K-1");
    fx.must(&["amend", "checkpoint", "merge", "K-1", "K-2"]);
    let m = map(&fx);
    // K-1 now holds U-1, U-2 and U-3; the old K-3 reads as K-2.
    assert_eq!(ck(&m, "K-1")["units"], json!(["U-1", "U-2", "U-3"]), "{m}");
    assert_eq!(ck(&m, "K-2")["units"], json!(["U-4"]));
    assert_eq!(ck(&m, "K-2")["held"], json!({"how": "renumbered", "was": "K-3"}), "{m}");
    assert_eq!(m["checkpoints"].as_array().unwrap().len(), 2, "{m}");
    // The units came from the checkpoint that is merged away, which no checkpoint of the new plan stands for.
    assert_eq!(unit(&m, "U-2")["held"], json!({"how": "moved", "from": "K-2"}), "{m}");
    assert_eq!(m["held"]["gone"], json!(["K-2"]));
    // On the amendment page the merged-away checkpoint and the renumbered one do not share an ID.
    let v = fx.must(&["view", "amendment", "A-1", "--json"]).json();
    let ids: Vec<&str> = v["amendment"]["changed"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len(), "{ids:?}");
    assert!(ids.contains(&"gone-K-2"), "{ids:?}");
}

//! U-19, C-23: the map page data shows each checkpoint's wave lines, units, edges, missing-link marks,
//! state, landed count, summary counts and `current`, and no path or link (TH-13).

mod common;
use common::*;

use bf::events::{Closed, State, UnitSt};
use bf::plan::Plan;
use bf::view::map::fields;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn unit(id: &str, k: &str, deps: &[&str]) -> Value {
    json!({"id": id, "kind": "unit", "title": format!("Title {id}"), "checkpoint": k,
        "depends_on": deps, "files": [format!("src/{id}.rs")]})
}

fn plan(units: Vec<Value>, cks: &[&str]) -> Plan {
    Plan {
        units,
        handoffs: vec![],
        checkpoints: cks
            .iter()
            .map(|k| json!({"id": k, "kind": "checkpoint", "title": format!("Check {k}"), "checks": []}))
            .collect(),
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

fn st_with(units: &[(&str, &str)], closed: &[&str]) -> State {
    let mut st = State::default();
    for (u, s) in units {
        st.units.insert(
            u.to_string(),
            UnitSt {
                state: s.to_string(),
                ..Default::default()
            },
        );
    }
    for k in closed {
        st.closed.insert(k.to_string(), Closed::default());
    }
    st
}

fn states(st: &State) -> HashMap<String, String> {
    st.units
        .iter()
        .map(|(k, v)| (k.clone(), v.state.clone()))
        .collect()
}

fn two() -> Plan {
    plan(
        vec![
            unit("U-1", "K-1", &[]),
            unit("U-2", "K-1", &["U-1"]),
            unit("U-3", "K-2", &["K-1"]),
            unit("U-4", "K-2", &["U-1"]),
            unit("U-5", "K-2", &["U-3"]),
        ],
        &["K-1", "K-2"],
    )
}

fn ck<'a>(v: &'a Value, k: &str) -> &'a Value {
    v["checkpoints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == k)
        .unwrap()
}

fn card<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["units"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap()
}

fn has_edge(v: &Value, from: &str, to: &str, kind: &str) -> bool {
    v["edges"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["from"] == from && e["to"] == to && e["kind"] == kind)
}

#[test]
fn wave_lines_units_edges_and_counts() {
    let st = st_with(&[("U-1", "landed")], &[]);
    let v = fields(&two(), &st, &states(&st));
    let k1 = ck(&v, "K-1");
    assert_eq!(k1["waves"], json!([{"n": 1, "units": ["U-1"]}, {"n": 2, "units": ["U-2"]}]));
    assert_eq!(k1["wave_count"], 2);
    assert_eq!(k1["unit_count"], 2);
    assert_eq!(k1["landed"], 1);
    assert_eq!(k1["edges_in"], json!(["U-2"]));
    assert_eq!(k1["next"], "K-2");
    assert_eq!(k1["last"], false);
    let k2 = ck(&v, "K-2");
    assert_eq!(k2["waves"], json!([{"n": 1, "units": ["U-3", "U-4"]}, {"n": 2, "units": ["U-5"]}]));
    assert_eq!(k2["edges_in"], json!(["U-4", "U-5"]));
    assert_eq!(k2["last"], true);
    assert!(k2["next"].is_null());
    assert!(has_edge(&v, "U-2", "K-1", "to_checkpoint"));
    assert!(!has_edge(&v, "U-1", "K-1", "to_checkpoint"));
    assert!(has_edge(&v, "U-1", "U-2", "need"));
    assert!(has_edge(&v, "K-1", "U-3", "from_checkpoint"));
    let past = v["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "past")
        .unwrap();
    assert_eq!((past["from"].as_str(), past["to"].as_str()), (Some("U-1"), Some("U-4")));
    assert_eq!(past["crosses"], json!(["K-1"]));
    assert_eq!(card(&v, "U-4")["wave"], 1);
    assert_eq!(card(&v, "U-1")["state"], "landed");
    assert_eq!(card(&v, "U-2")["state"], "planned");
    assert_eq!(card(&v, "U-1")["file_count"], 1);
    assert_eq!(card(&v, "U-1")["waits"], json!(["U-2", "U-4"]));
}

#[test]
fn the_missing_link_mark_names_the_checkpoint_before() {
    let st = State::default();
    let v = fields(&two(), &st, &states(&st));
    assert!(card(&v, "U-3").get("missing_link").is_none());
    assert_eq!(card(&v, "U-4")["missing_link"], "K-1");
    // U-5 reaches K-1 only through U-3 and does not list it.
    assert_eq!(card(&v, "U-5")["missing_link"], "K-1");
    assert!(!has_edge(&v, "K-1", "U-4", "from_checkpoint"));
    assert!(card(&v, "U-1").get("missing_link").is_none());
}

#[test]
fn current_in_flight_planned_landed_and_empty() {
    let pl = plan(
        vec![
            unit("U-1", "K-1", &[]),
            unit("U-2", "K-2", &[]),
            unit("U-3", "K-3", &[]),
        ],
        &["K-1", "K-2", "K-3"],
    );
    let cur = |st: &State| fields(&pl, st, &states(st))["current"].clone();
    let st = st_with(&[("U-1", "landed"), ("U-2", "running")], &["K-1"]);
    assert_eq!(cur(&st), "K-2");
    let st = st_with(&[("U-2", "running"), ("U-3", "running")], &[]);
    assert_eq!(cur(&st), "K-2");
    let st = st_with(&[("U-1", "landed")], &["K-1"]);
    assert_eq!(cur(&st), "K-2");
    let st = st_with(&[], &["K-1", "K-2", "K-3"]);
    assert_eq!(cur(&st), "K-3");
    assert_eq!(ck(&fields(&pl, &st, &states(&st)), "K-3")["state"], "landed");

    let empty = plan(vec![], &[]);
    let v = fields(&empty, &State::default(), &HashMap::new());
    assert!(v.get("current").is_none());
    assert_eq!(v["checkpoints"], json!([]));
    assert_eq!(v["units"], json!([]));
    assert_eq!(v["edges"], json!([]));
}

#[test]
fn a_parked_unit_gives_its_why_and_no_path_is_given() {
    let mut st = st_with(&[("U-1", "parked")], &[]);
    st.units.get_mut("U-1").unwrap().parked_reason = "round limit".into();
    let v = fields(&two(), &st, &states(&st));
    assert_eq!(card(&v, "U-1")["why"], "round limit");
    let text = v.to_string();
    assert!(!text.contains("/Users/") && !text.contains("http"), "{text}");
}

#[test]
fn the_map_page_builds_for_a_project() {
    let fx = Fx::tiny_project();
    let v = fx.must(&["view", "map", "--json"]).json();
    assert_eq!(v["kind"], "map");
    assert_eq!(v["current"], "K-1");
    assert_eq!(ck(&v, "K-1")["unit_count"], 2);
    assert_eq!(ck(&v, "K-1")["state"], "planned");
}

#[test]
fn a_checkpoint_with_only_stop_true_gives_the_stops_tag() {
    let mut pl = two();
    pl.checkpoints[0]["stop"] = json!(true);
    let st = State::default();
    let v = fields(&pl, &st, &states(&st));
    assert_eq!(ck(&v, "K-1")["stops"], true);
    assert_eq!(ck(&v, "K-2")["stops"], false);
}

#[test]
fn units_past_u_10_come_in_number_order() {
    let pl = plan(
        vec![
            unit("U-10", "K-1", &[]),
            unit("U-2", "K-1", &[]),
            unit("U-11", "K-1", &["U-1"]),
            unit("U-1", "K-1", &[]),
            unit("U-12", "K-1", &["U-1"]),
            unit("U-3", "K-1", &["U-1"]),
        ],
        &["K-1"],
    );
    let st = State::default();
    let v = fields(&pl, &st, &states(&st));
    let ids: Vec<&str> = v["units"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["U-1", "U-2", "U-3", "U-10", "U-11", "U-12"]);
    assert_eq!(card(&v, "U-1")["waits"], json!(["U-3", "U-11", "U-12"]));
    assert_eq!(
        ck(&v, "K-1")["waves"][0]["units"],
        json!(["U-1", "U-2", "U-10"])
    );
    assert_eq!(
        ck(&v, "K-1")["edges_in"],
        json!(["U-2", "U-3", "U-10", "U-11", "U-12"])
    );
}

#[test]
fn a_blocked_card_shows_only_the_note_of_the_blocking_report() {
    let mut st = st_with(&[("U-1", "blocked"), ("U-2", "blocked")], &[]);
    let u = st.units.get_mut("U-1").unwrap();
    u.notes = vec!["old reviewer note".into()];
    u.blocked_note = String::new();
    let u2 = st.units.get_mut("U-2").unwrap();
    u2.notes = vec!["old".into(), "needs a decision".into()];
    u2.blocked_note = "needs a decision".into();
    let v = fields(&two(), &st, &states(&st));
    assert!(card(&v, "U-1").get("why").is_none());
    assert_eq!(card(&v, "U-2")["why"], "needs a decision");
}

//! The ui gate page of the view split (U-1): the gate module calls the stage file and the page data
//! stays as before.

mod common;
use common::*;

#[test]
fn the_ui_gate_page_builds_and_keeps_the_contract() {
    let fx = Fx::tiny_project();
    let v = fx.must(&["view", "gate", "ui", "--json"]).json();
    assert_contract("gate", &v);
    assert_eq!(v["kind"], "gate");
    assert_eq!(v["id"], "ui-draft");
}

use bf::mockup;
use serde_json::{json, Value};
use std::fs;

const LINK: &str = "https://claude.ai/design/example";
const CHECK: &str = "X-60";

fn snap(boards: &[&str]) -> Vec<u8> {
    let b: serde_json::Map<String, Value> = boards
        .iter()
        .map(|k| (k.to_string(), json!({"x": 0, "y": 0, "w": 1, "h": 1})))
        .collect();
    serde_json::to_vec(&json!({ "boards": b })).unwrap()
}

fn screen(fx: &Fx, id: &str, states: &[(&str, Option<&str>)]) {
    let mut t = format!("id=\"{id}\"\nkind=\"screen\"\ntitle=\"Screen {id}\"\n");
    for (n, a) in states {
        t.push_str(&format!("[[states]]\nname=\"{n}\"\nsteps=[\"open it\"]\n"));
        if let Some(a) = a {
            t.push_str(&format!("artboard='{a}'\n"));
        }
    }
    let f = fx.root.join("screen-put.toml");
    fs::write(&f, &t).unwrap();
    let o = fx.bf(&["record", "put", "screen", "--file", f.to_str().unwrap(), "--replace"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn check_record(fx: &Fx) {
    let t = format!(
        "id=\"{CHECK}\"\nkind=\"check\"\ntitle=\"mockup\"\nhow=\"command\"\ncommand=\"bf mockup check\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"mockup-check\"\n"
    );
    assert_eq!(fx.put("check", &t).code, 0);
}

fn attach(fx: &Fx, boards: &[&str]) -> String {
    mockup::attach(&fx.project(), &snap(boards), LINK).unwrap().hash
}

fn run_check(fx: &Fx) {
    fx.bf(&["evidence", "run", CHECK, "--", "bf", "mockup", "check"]);
}

fn page(fx: &Fx) -> Value {
    let v = fx.must(&["view", "gate", "ui", "--json"]).json();
    assert_contract("gate", &v);
    v
}

fn row<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["rows"].as_array().unwrap().iter())
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

fn find_state<'a>(v: &'a Value, sid: &str, name: &str) -> &'a Value {
    v["ui"]["screens"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == sid)
        .unwrap()["states"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == name)
        .unwrap()
}

#[test]
fn a_hostile_artboard_path_cannot_leave_the_fragment() {
    let hostile = "../a b#c?d\"e<f>/x.html";
    let enc = bf::view::gate::ui::encode_path(hostile);
    assert_eq!(enc, "../a%20b%23c%3Fd%22e%3Cf%3E/x.html");
    let link = bf::view::gate::ui::artboard_link(LINK, hostile);
    assert_eq!(link, format!("{LINK}#artboard-{enc}"));
    assert_eq!(link.matches('#').count(), 1);
    assert!(!link.contains('?') && !link.contains('"'));

    let fx = Fx::with_checks();
    screen(&fx, "S-1", &[("odd", Some(hostile))]);
    attach(&fx, &[hostile]);
    let v = page(&fx);
    assert_eq!(find_state(&v, "S-1", "odd")["link"], link);
}

#[test]
fn each_state_links_to_its_artboard_and_a_state_with_none_shows_a_gap() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("one", Some("m/a.html")), ("two", None), ("three", Some("m/gone.html"))]);
    attach(&fx, &["m/a.html"]);
    run_check(&fx);
    let v = page(&fx);
    assert_eq!(find_state(&v, "S-1", "one")["link"], format!("{LINK}#artboard-m/a.html"));
    assert_eq!(find_state(&v, "S-1", "two")["link"], Value::Null);
    assert_eq!(find_state(&v, "S-1", "two")["gap"]["kind"], "no_artboard");
    assert_eq!(find_state(&v, "S-1", "three")["gap"]["kind"], "not_in_snapshot");
    assert_eq!(v["ui"]["check"]["state"], "gaps");
    assert_eq!(v["ui"]["check"]["gap_count"], 2);
    let problems = row(&v, "S-1")["problems"].as_array().unwrap();
    assert_eq!(problems.iter().filter(|p| p["kind"] == "gap").count(), 2);
}

#[test]
fn a_clean_snapshot_shows_zero_gaps_and_its_hash() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("one", Some("a.html"))]);
    let h = attach(&fx, &["a.html"]);
    run_check(&fx);
    let v = page(&fx);
    assert_eq!(v["ui"]["check"]["state"], "clean");
    assert_eq!(v["ui"]["check"]["gap_count"], 0);
    assert_eq!(v["ui"]["canvas"]["hash"], h);
    assert_eq!(v["ui"]["canvas"]["link"], LINK);
    assert!(v["ui"]["canvas"]["at"].is_string());
    assert!(row(&v, "S-1")["problems"].is_null());
}

#[test]
fn a_stale_result_names_both_hashes_and_shows_no_gap() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("one", Some("a.html")), ("two", None)]);
    let a = attach(&fx, &["a.html"]);
    run_check(&fx);
    let b = attach(&fx, &["a.html", "b.html"]);
    let v = page(&fx);
    let c = &v["ui"]["check"];
    assert_eq!(c["state"], "stale");
    assert_eq!(c["checked_hash"], a);
    assert_eq!(c["new_hash"], b);
    assert_eq!(c["gap_count"], Value::Null);
    assert_eq!(c["gaps"], json!([]));
    assert!(row(&v, "S-1")["problems"].is_null());
    assert_eq!(find_state(&v, "S-1", "one")["link"], format!("{LINK}#artboard-a.html"));
}

#[test]
fn no_snapshot_is_canvas_not_read_never_zero_gaps() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("one", Some("a.html"))]);
    let v = page(&fx);
    let c = &v["ui"]["check"];
    assert_eq!(c["state"], "not_read");
    assert_eq!(c["canvas_not_read"], true);
    assert_eq!(c["gap_count"], Value::Null);
    assert_eq!(c["settled_by"], Value::Null);
    assert_eq!(v["ui"]["screens"][0]["states"].as_array().unwrap().len(), 1);
}

#[test]
fn the_humans_words_that_settled_the_canvas_show_beside_it() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("one", Some("a.html"))]);
    let o = fx.bf(&["gate", "open", "ui"]);
    assert_ne!(o.code, 0, "{}", o.all());
    fx.human("The canvas is unreadable, go on without it.");
    let p = fx.project();
    mockup::settle_unreadable(&p, "The canvas is unreadable").unwrap();
    let v = page(&fx);
    assert_eq!(v["ui"]["check"]["state"], "not_read");
    assert_eq!(v["ui"]["check"]["settled_by"], "The canvas is unreadable");
    let at = v["ui"]["check"]["settled_at"].as_str().unwrap();
    assert!(!at.is_empty(), "the time of the words shows");
}

fn finding(fx: &Fx, id: &str, pin: &str) {
    let t = format!(
        "id=\"{id}\"\nkind=\"finding\"\ntitle=\"A finding\"\ngate=\"ui\"\nseverity=\"high\"\noutcome=\"open\"\n[pin]\n{pin}\n"
    );
    let o = fx.put("finding", &t);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn pins_show_beside_their_state_and_their_screen_row() {
    let fx = Fx::with_checks();
    screen(&fx, "S-1", &[("one", Some("m/a.html"))]);
    attach(&fx, &["m/a.html"]);
    finding(&fx, "F-901", "screen=\"S-1\"\nstate=\"one\"\nelement=\"the button\"");
    finding(&fx, "F-902", "screen=\"S-1\"\nstate=\"nope\"\nelement=\"x\"");
    finding(&fx, "F-903", "record=\"S-1\"\nfield=\"title\"\nphrase=\"Screen S-1\"");
    finding(&fx, "F-904", "record=\"S-1\"\nfield=\"title\"\nphrase=\"absent words\"");
    let v = page(&fx);
    let pins = find_state(&v, "S-1", "one")["pins"].as_array().unwrap();
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0]["finding"], "F-901");
    assert_eq!(pins[0]["element"], "the button");
    assert_eq!(pins[0]["link"], format!("{LINK}#artboard-m/a.html"));
    let all = v["ui"]["pins"].as_array().unwrap();
    let get = |id: &str| all.iter().find(|p| p["finding"] == id).unwrap();
    assert_eq!(get("F-901")["found"], true);
    assert_eq!(get("F-902")["found"], false);
    assert_eq!(get("F-903")["found"], true);
    assert_eq!(get("F-904")["found"], false);
    let probs = row(&v, "S-1")["problems"].as_array().unwrap();
    assert_eq!(probs.iter().filter(|p| p["kind"] == "finding").count(), 4);
}

#[test]
fn a_fixed_pin_is_closed_and_an_open_pin_stays() {
    let fx = Fx::with_checks();
    screen(&fx, "S-1", &[("one", Some("m/a.html"))]);
    attach(&fx, &["m/a.html"]);
    let pinned = |id: &str, outcome: &str| {
        let t = format!(
            "id=\"{id}\"\nkind=\"finding\"\ntitle=\"A finding\"\ngate=\"ui\"\nseverity=\"high\"\noutcome=\"{outcome}\"\n[pin]\nscreen=\"S-1\"\nstate=\"one\"\nelement=\"b\"\n"
        );
        let o = fx.put("finding", &t);
        assert_eq!(o.code, 0, "{}", o.all());
    };
    pinned("F-911", "fixed");
    pinned("F-913", "open");
    let v = page(&fx);
    let ids: Vec<&str> = v["ui"]["pins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["finding"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["F-913"]);
}

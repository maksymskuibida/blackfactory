//! `bf record put --dir <folder>` and several `--file`: many records in one call, all or none, each
//! checked as a single put checks it, with the other records of the batch counted among the project's.

mod common;
use common::Fx;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

fn folder(fx: &Fx, name: &str, files: &[(&str, Value)]) -> PathBuf {
    let d = fx.root.join(name);
    fs::create_dir_all(&d).unwrap();
    for (n, v) in files {
        fs::write(d.join(n), v.to_string()).unwrap();
    }
    d
}

fn comp(id: Option<&str>, title: &str, extra: Value) -> Value {
    let mut v = json!({"kind": "component", "title": title});
    if let Some(id) = id {
        v["id"] = json!(id);
    }
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn on_file(fx: &Fx, id: &str) -> bool {
    fx.root.join(format!("factory/records/{id}.toml")).exists()
}

#[test]
fn records_that_link_to_each_other_go_in_whatever_the_order() {
    let fx = Fx::new();
    // `a-` sorts first and links to a record that `z-` puts later; the layer `core` exists only in the batch.
    let d = folder(
        &fx,
        "batch1",
        &[
            ("a-comp.json", comp(Some("C-2"), "Second", json!({"depends_on": ["C-1"], "layer": "core"}))),
            ("m-comp.json", comp(Some("C-1"), "First", json!({"layer": "edge"}))),
            ("z-dec.json", json!({"id": "D-1", "kind": "decision", "title": "Layers", "layers": ["core", "edge"]})),
        ],
    );
    let o = fx.must(&["record", "put", "--dir", d.to_str().unwrap()]);
    assert!(o.stdout.contains("put C-2") && o.stdout.contains("put D-1"), "{}", o.all());
    assert!(o.stdout.contains("put 3 records"), "{}", o.all());
    for id in ["C-1", "C-2", "D-1"] {
        assert!(on_file(&fx, id), "{id}");
    }
}

#[test]
fn one_bad_record_refuses_the_whole_batch_and_names_it() {
    let fx = Fx::new();
    let d = folder(
        &fx,
        "batch2",
        &[
            ("a.json", comp(Some("C-1"), "Fine", json!({}))),
            ("b.json", comp(Some("C-2"), "Wrong layer", json!({"layer": "nowhere"}))),
            ("c.json", comp(Some("C-3"), "Fine too", json!({}))),
        ],
    );
    let o = fx.refused(&["record", "put", "--dir", d.to_str().unwrap()]);
    assert!(o.stderr.contains("b.json (C-2)"), "{}", o.stderr);
    assert!(!o.stderr.contains("a.json"), "{}", o.stderr);
    for id in ["C-1", "C-2", "C-3"] {
        assert!(!on_file(&fx, id), "{id} was written");
    }
}

#[test]
fn two_bad_records_are_both_named() {
    let fx = Fx::new();
    let d = folder(
        &fx,
        "batch3",
        &[
            ("a.json", comp(Some("C-1"), "Fine", json!({}))),
            ("b.json", comp(Some("C-2"), "Wrong layer", json!({"layer": "nowhere"}))),
            ("c.json", json!({"id": "C-3", "kind": "component"})),
        ],
    );
    let o = fx.refused(&["record", "put", "--dir", d.to_str().unwrap()]);
    assert!(o.stderr.contains("b.json (C-2)"), "{}", o.stderr);
    assert!(o.stderr.contains("c.json (C-3)"), "{}", o.stderr);
    assert!(o.stderr.contains("2 of them are refused"), "{}", o.stderr);
    assert!(!on_file(&fx, "C-1"));
}

#[test]
fn the_same_id_twice_and_a_clash_with_a_record_on_file_are_refused() {
    let fx = Fx::new();
    assert_eq!(fx.put("component", "id=\"C-9\"\nkind=\"component\"\ntitle=\"On file\"\n").code, 0);
    let d = folder(
        &fx,
        "batch4",
        &[
            ("a.json", comp(Some("C-1"), "One", json!({}))),
            ("b.json", comp(Some("C-1"), "Again", json!({}))),
            ("c.json", comp(Some("C-9"), "Different", json!({}))),
        ],
    );
    let o = fx.refused(&["record", "put", "--dir", d.to_str().unwrap()]);
    assert!(o.stderr.contains("a.json (C-1)") && o.stderr.contains("b.json (C-1)"), "{}", o.stderr);
    assert!(o.stderr.contains("c.json (C-9)"), "{}", o.stderr);
    assert!(!on_file(&fx, "C-1"));
}

#[test]
fn records_without_an_id_are_numbered_and_the_output_says_so() {
    let fx = Fx::new();
    let d = folder(
        &fx,
        "batch5",
        &[
            ("a.json", comp(None, "Numbered", json!({}))),
            ("b.json", comp(Some("C-1"), "Named", json!({}))),
            ("c.json", comp(None, "Numbered too", json!({}))),
        ],
    );
    let o = fx.must(&["record", "put", "--dir", d.to_str().unwrap(), "--json"]);
    let v = o.json();
    assert_eq!(v["count"], 3);
    let ids: Vec<(&str, bool)> = v["put"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["put"].as_str().unwrap(), r["assigned"].as_bool().unwrap()))
        .collect();
    // C-1 is named by the batch, so the numbered ones skip it.
    assert_eq!(ids, [("C-2", true), ("C-1", false), ("C-3", true)]);
    for id in ["C-1", "C-2", "C-3"] {
        assert!(on_file(&fx, id), "{id}");
    }
}

#[test]
fn several_files_and_the_single_form_work_as_before() {
    let fx = Fx::new();
    let one = fx.root.join("one.json");
    let two = fx.root.join("two.json");
    fs::write(&one, comp(Some("C-1"), "One", json!({})).to_string()).unwrap();
    fs::write(&two, comp(Some("C-2"), "Two", json!({})).to_string()).unwrap();
    let o = fx.must(&["record", "put", "--file", one.to_str().unwrap(), "--file", two.to_str().unwrap()]);
    assert!(o.stdout.contains("put 2 records"), "{}", o.all());
    // One file and a kind is the single form: one line, no count.
    let three = fx.root.join("three.toml");
    fs::write(&three, "kind=\"component\"\ntitle=\"Three\"\n").unwrap();
    let o = fx.must(&["record", "put", "component", "--file", three.to_str().unwrap(), "--json"]);
    let v = o.json();
    assert_eq!(v["put"], "C-3");
    assert_eq!(v["assigned"], true);
    // The same single put with a file that clashes is refused as before.
    let clash = fx.root.join("clash.toml");
    fs::write(&clash, "id=\"C-1\"\nkind=\"component\"\ntitle=\"Other\"\n").unwrap();
    let o = fx.refused(&["record", "put", "component", "--file", clash.to_str().unwrap()]);
    assert!(o.stderr.contains("would overwrite"), "{}", o.stderr);
}

#[test]
fn an_empty_folder_is_refused() {
    let fx = Fx::new();
    let d = folder(&fx, "batch6", &[]);
    let o = fx.refused(&["record", "put", "--dir", d.to_str().unwrap()]);
    assert!(o.stderr.contains("no `.json` file"), "{}", o.stderr);
}

#[test]
fn the_token_rule_holds_for_every_record_of_a_batch() {
    let fx = Fx::new();
    fx.set_policy("tokens = false", "tokens = true");
    let d = folder(
        &fx,
        "batch7",
        &[
            ("a.json", comp(Some("C-1"), "One", json!({}))),
            ("b.json", comp(Some("C-2"), "Two", json!({}))),
        ],
    );
    let dir = d.to_str().unwrap();
    // No token: both records are named, nothing is written.
    let o = fx.refused(&["record", "put", "--dir", dir]);
    assert!(o.stderr.contains("a.json (C-1)") && o.stderr.contains("b.json (C-2)"), "{}", o.stderr);
    assert!(!on_file(&fx, "C-1"));
    // A token of another role does not do either.
    let other = fx.must(&["roles", "token", "design", "lawyer", "--json"]).json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    fx.refused(&["record", "put", "--dir", dir, "--token", &other, "--model", "m-1"]);
    assert!(!on_file(&fx, "C-1"));
    // The designer's token puts them all.
    let t = fx.must(&["roles", "token", "design", "designer", "--json"]).json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    fx.must(&["record", "put", "--dir", dir, "--token", &t, "--model", "m-1"]);
    assert!(on_file(&fx, "C-1") && on_file(&fx, "C-2"));
}

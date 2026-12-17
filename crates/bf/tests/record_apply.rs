//! `bf record apply --changes <file>`: many changes to records in one file and one command, all or none,
//! each resulting record judged as a batch put judges it, with one write to the log for the batch.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;

fn changes(fx: &Fx, name: &str, list: Value) -> String {
    let f = fx.root.join(name);
    fs::write(&f, list.to_string()).unwrap();
    f.to_string_lossy().to_string()
}

fn seed(fx: &Fx) {
    for (id, title, text) in [
        ("C-1", "First", "The cat sat on the mat."),
        ("C-2", "Second", "One two three."),
        ("C-3", "Third", "alpha beta alpha."),
    ] {
        let o = fx.put(
            "component",
            &format!("id=\"{id}\"\nkind=\"component\"\ntitle=\"{title}\"\ntext=\"{text}\"\n"),
        );
        assert_eq!(o.code, 0, "{}", o.all());
    }
}

fn get(fx: &Fx, id: &str) -> Value {
    fx.must(&["record", "get", id, "--json"]).json()
}

fn made_events(fx: &Fx) -> Vec<Value> {
    fs::read_to_string(fx.root.join("factory/log/events.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["kind"] == "design.made")
        .collect()
}

#[test]
fn set_replace_new_record_and_a_mix_in_one_file() {
    let fx = Fx::new();
    seed(&fx);
    let f = changes(
        &fx,
        "c1.json",
        json!([
            {"id": "C-1", "set": {"title": "First, changed", "layer": "domain"}},
            {"id": "C-2", "replace": [{"field": "text", "old": "two", "new": "2"}]},
            {"record": {"kind": "component", "id": "C-9", "title": "Brand new"}},
            {"record": {"kind": "component", "title": "Numbered"}}
        ]),
    );
    let o = fx.must(&["record", "apply", "--changes", &f]);
    for line in ["C-1 written", "C-2 written", "C-9 written", "applied: 4 written, 0 unchanged"] {
        assert!(o.stdout.contains(line), "{line}: {}", o.all());
    }
    assert_eq!(get(&fx, "C-1")["title"], "First, changed");
    assert_eq!(get(&fx, "C-1")["layer"], "domain");
    assert_eq!(get(&fx, "C-1")["text"], "The cat sat on the mat.");
    assert_eq!(get(&fx, "C-2")["text"], "One 2 three.");
    assert_eq!(get(&fx, "C-9")["title"], "Brand new");
    fx.must(&["log", "--verify"]);
}

#[test]
fn replace_in_a_list_of_texts_addresses_the_one_text_that_holds_old() {
    let fx = Fx::new();
    let o = fx.put(
        "requirement",
        "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"Req\"\nacceptance=[\"Says hello\", \"Says goodbye\"]\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let f = changes(
        &fx,
        "c.json",
        json!([{"id": "R-1", "replace": [{"field": "acceptance", "old": "goodbye", "new": "farewell"}]}]),
    );
    fx.must(&["record", "apply", "--changes", &f]);
    assert_eq!(get(&fx, "R-1")["acceptance"], json!(["Says hello", "Says farewell"]));
    // Text that is in two items is several places; a list of tables cannot be addressed.
    let f = changes(
        &fx,
        "c2.json",
        json!([{"id": "R-1", "replace": [{"field": "acceptance", "old": "Says", "new": "Tells"}]}]),
    );
    let o = fx.refused(&["record", "apply", "--changes", &f]);
    assert!(o.stderr.contains("found 2 times in acceptance"), "{}", o.stderr);
}

#[test]
fn old_missing_or_found_twice_is_refused_and_says_which() {
    let fx = Fx::new();
    seed(&fx);
    let f = changes(
        &fx,
        "c.json",
        json!([
            {"id": "C-1", "replace": [{"field": "text", "old": "dog", "new": "x"}]},
            {"id": "C-3", "replace": [{"field": "text", "old": "alpha", "new": "x"}]},
            {"id": "C-2", "replace": [{"field": "nothing", "old": "a", "new": "b"}]}
        ]),
    );
    let o = fx.refused(&["record", "apply", "--changes", &f]);
    assert!(o.stderr.contains("change 1 (C-1)") && o.stderr.contains("was not found"), "{}", o.stderr);
    assert!(o.stderr.contains("change 2 (C-3)") && o.stderr.contains("found 2 times"), "{}", o.stderr);
    assert!(o.stderr.contains("change 3 (C-2)") && o.stderr.contains("no field nothing"), "{}", o.stderr);
    assert_eq!(get(&fx, "C-1")["text"], "The cat sat on the mat.");
}

#[test]
fn an_unknown_id_and_the_same_id_twice_are_refused() {
    let fx = Fx::new();
    seed(&fx);
    let f = changes(
        &fx,
        "c.json",
        json!([
            {"id": "C-7", "set": {"title": "Nobody"}},
            {"id": "C-1", "set": {"title": "A"}},
            {"id": "C-1", "set": {"text": "B"}}
        ]),
    );
    let o = fx.refused(&["record", "apply", "--changes", &f]);
    assert!(o.stderr.contains("change 1 (C-7)") && o.stderr.contains("no record C-7"), "{}", o.stderr);
    assert!(o.stderr.contains("change 2 (C-1)") && o.stderr.contains("change 3 (C-1)"), "{}", o.stderr);
    assert!(o.stderr.contains("3 of them are refused"), "{}", o.stderr);
    assert_eq!(get(&fx, "C-1")["title"], "First");
}

#[test]
fn one_bad_change_leaves_nothing_written_and_all_bad_ones_are_named() {
    let fx = Fx::new();
    seed(&fx);
    let before = made_events(&fx).len();
    let f = changes(
        &fx,
        "c.json",
        json!([
            {"id": "C-1", "set": {"title": "Fine"}},
            {"id": "C-2", "set": {"layer": "nowhere"}},
            {"id": "C-3", "set": {"colour": "red"}},
            {"id": "C-3", "set": {"id": "C-4"}}
        ]),
    );
    let o = fx.refused(&["record", "apply", "--changes", &f]);
    assert!(o.stderr.contains("change 2 (C-2)"), "{}", o.stderr);
    assert!(o.stderr.contains("change 3 (C-3)") && o.stderr.contains("change 4 (C-3)"), "{}", o.stderr);
    assert!(!o.stderr.contains("change 1 "), "{}", o.stderr);
    assert_eq!(get(&fx, "C-1")["title"], "First");
    assert_eq!(made_events(&fx).len(), before);
    // A file that is no list of changes, and a change of no known shape, are refused too.
    let f = changes(&fx, "c2.json", json!({"id": "C-1"}));
    fx.refused(&["record", "apply", "--changes", &f]);
    let f = changes(&fx, "c3.json", json!([{"id": "C-1", "set": {}, "replace": []}]));
    let o = fx.refused(&["record", "apply", "--changes", &f]);
    assert!(o.stderr.contains("change 1 (C-1)"), "{}", o.stderr);
}

#[test]
fn a_change_that_leaves_the_record_as_it_is_is_skipped_and_reported() {
    let fx = Fx::new();
    seed(&fx);
    let f = changes(
        &fx,
        "c.json",
        json!([
            {"id": "C-1", "set": {"title": "First"}},
            {"id": "C-2", "replace": [{"field": "text", "old": "two", "new": "two"}]},
            {"id": "C-3", "set": {"title": "Third, changed"}}
        ]),
    );
    let o = fx.must(&["record", "apply", "--changes", &f]);
    assert!(o.stdout.contains("C-1 unchanged") && o.stdout.contains("C-2 unchanged"), "{}", o.all());
    assert!(o.stdout.contains("C-3 written") && o.stdout.contains("applied: 1 written, 2 unchanged"), "{}", o.all());
    let v = fx.must(&["record", "apply", "--changes", &f, "--json"]).json();
    assert_eq!(v["written"], 0);
    assert_eq!(v["unchanged"], 3);
}

#[test]
fn records_of_one_file_may_link_to_each_other_in_any_order() {
    let fx = Fx::new();
    seed(&fx);
    let f = changes(
        &fx,
        "c.json",
        json!([
            {"record": {"kind": "component", "id": "C-5", "title": "Late", "depends_on": ["C-6"], "layer": "core"}},
            {"id": "C-1", "set": {"depends_on": ["C-5"]}},
            {"record": {"kind": "component", "id": "C-6", "title": "Early", "layer": "edge"}},
            {"record": {"kind": "decision", "id": "D-1", "title": "Layers", "layers": ["core", "edge"]}}
        ]),
    );
    fx.must(&["record", "apply", "--changes", &f]);
    assert_eq!(get(&fx, "C-1")["depends_on"], json!(["C-5"]));
    // A layer the decision does not list is refused as a put refuses it.
    let f = changes(&fx, "c2.json", json!([{"id": "C-2", "set": {"layer": "nowhere"}}]));
    fx.refused(&["record", "apply", "--changes", &f]);
}

#[test]
fn a_whole_record_replacing_another_needs_replace_as_a_put_does() {
    let fx = Fx::new();
    seed(&fx);
    let f = changes(&fx, "c.json", json!([{"record": {"kind": "component", "id": "C-1", "title": "Other"}}]));
    let o = fx.refused(&["record", "apply", "--changes", &f]);
    assert!(o.stderr.contains("would overwrite"), "{}", o.stderr);
    fx.must(&["record", "apply", "--changes", &f, "--replace"]);
    assert_eq!(get(&fx, "C-1")["title"], "Other");
}

#[test]
fn the_batch_is_one_event_per_record_and_the_log_verifies() {
    let fx = Fx::new();
    fx.set_policy("tokens = false", "tokens = true");
    let t = fx.must(&["roles", "token", "design", "designer", "--json"]).json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let put = |id: &str| {
        let f = fx.root.join(format!("{id}.json"));
        fs::write(&f, json!({"kind": "component", "id": id, "title": "T", "text": "old words"}).to_string()).unwrap();
        fx.must(&["record", "put", "component", "--file", f.to_str().unwrap(), "--token", &t, "--model", "m-1"]);
    };
    put("C-1");
    put("C-2");
    let before = made_events(&fx);
    let seq0 = before.last().unwrap()["seq"].as_u64().unwrap();
    let f = changes(
        &fx,
        "c.json",
        json!([
            {"id": "C-1", "replace": [{"field": "text", "old": "old", "new": "new"}]},
            {"id": "C-2", "set": {"title": "T2"}},
            {"record": {"kind": "component", "id": "C-3", "title": "T3"}}
        ]),
    );
    fx.must(&["record", "apply", "--changes", &f, "--token", &t, "--model", "m-1"]);
    let all = made_events(&fx);
    assert_eq!(all.len(), before.len() + 3);
    let new: Vec<&Value> = all[before.len()..].iter().collect();
    let ids: Vec<&str> = new.iter().map(|e| e["record"].as_str().unwrap()).collect();
    assert_eq!(ids, ["C-1", "C-2", "C-3"]);
    for (n, e) in new.iter().enumerate() {
        assert_eq!(e["seq"].as_u64().unwrap(), seq0 + 1 + n as u64, "one event after another");
        assert_eq!(e["model"], "m-1");
    }
    fx.must(&["log", "--verify"]);
    // Without the token the whole file is refused, as a put is.
    let f = changes(&fx, "c2.json", json!([{"id": "C-1", "set": {"title": "X"}}]));
    fx.refused(&["record", "apply", "--changes", &f]);
    assert_eq!(get(&fx, "C-1")["title"], "T");
}

#[test]
fn a_put_batch_also_writes_one_event_per_record_in_order() {
    let fx = Fx::new();
    fx.set_policy("tokens = false", "tokens = true");
    let t = fx.must(&["roles", "token", "design", "designer", "--json"]).json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let d = fx.root.join("batch");
    fs::create_dir_all(&d).unwrap();
    for id in ["C-1", "C-2", "C-3"] {
        fs::write(d.join(format!("{id}.json")), json!({"kind": "component", "id": id, "title": id}).to_string()).unwrap();
    }
    fx.must(&["record", "put", "--dir", d.to_str().unwrap(), "--token", &t, "--model", "m-1"]);
    let ids: Vec<String> = made_events(&fx).iter().map(|e| e["record"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, ["C-1", "C-2", "C-3"]);
    fx.must(&["log", "--verify"]);
}

#[test]
fn a_unit_working_copy_is_refused_as_a_put_is() {
    let fx = Fx::tiny_run();
    let o = fx.must(&["unit", "start", "U-1", "--json"]);
    let wc = std::path::PathBuf::from(o.json()["working_copy"].as_str().unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("c.json");
    fs::write(&f, json!([{"id": "X-1", "set": {"title": "Sneaky"}}]).to_string()).unwrap();
    let o = fx.bf_in(&wc, &["record", "apply", "--changes", f.to_str().unwrap()]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert_ne!(get(&fx, "X-1")["title"], "Sneaky");
}

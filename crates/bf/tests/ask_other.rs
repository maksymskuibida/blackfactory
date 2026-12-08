//! U-7, D-55: `bf ask` refuses a question that holds `other` set to false, naming the field.

mod common;
use common::*;
use serde_json::json;
use std::fs;

#[test]
fn other_false_is_refused_naming_the_field_and_nothing_is_written() {
    let fx = Fx::new();
    let f = fx.root.join("q.json");
    fs::write(
        &f,
        json!([
            {"title": "Fine", "kind": "single", "stage": "architecture", "options": [{"key": "A", "text": "Yes"}]},
            {"title": "Closed", "kind": "single", "other": false, "stage": "architecture", "options": [{"key": "A", "text": "Yes"}]}
        ])
        .to_string(),
    )
    .unwrap();
    let o = fx.refused(&["ask", "--file", f.to_str().unwrap()]);
    assert!(o.stderr.contains("`other`") && o.stderr.contains("Closed"), "{}", o.stderr);
    let qs = fx.must(&["questions", "--json"]).json();
    assert!(qs["items"].as_array().unwrap().is_empty(), "{qs}");
}

#[test]
fn other_true_or_absent_is_taken() {
    let fx = Fx::new();
    let f = fx.root.join("q.json");
    fs::write(
        &f,
        json!([{"title": "Open", "kind": "single", "other": true, "stage": "architecture", "options": [{"key": "A", "text": "Yes"}]}])
            .to_string(),
    )
    .unwrap();
    fx.must(&["ask", "--file", f.to_str().unwrap()]);
}

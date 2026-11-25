//! U-8: every single and multi question takes an Other answer, whatever its record holds (D-29, D-55).

mod common;
use common::Fx;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

fn file(fx: &Fx, name: &str, body: serde_json::Value) -> PathBuf {
    let f = fx.root.join(".bf").join(name);
    fs::create_dir_all(fx.root.join(".bf")).unwrap();
    fs::write(&f, body.to_string()).unwrap();
    f
}

#[test]
fn every_choice_question_takes_other_and_a_text_question_takes_none() {
    let fx = Fx::new();
    let q = file(
        &fx,
        "q.json",
        json!([
            {"title": "One", "kind": "single", "stage": "architecture", "options": [{"key": "A", "text": "Yes"}]},
            {"title": "Many", "kind": "multi", "stage": "architecture", "options": [{"key": "A", "text": "Yes"}]},
            {"title": "Closed", "kind": "single", "other": false, "stage": "architecture", "options": [{"key": "A", "text": "Yes"}]},
            {"title": "Closed many", "kind": "multi", "other": false, "stage": "architecture", "options": [{"key": "A", "text": "Yes"}]},
            {"title": "Say it", "kind": "text", "stage": "architecture"}
        ]),
    );
    fx.must(&["ask", "--file", q.to_str().unwrap()]);
    let v = fx.must(&["view", "questions", "architecture"]).json();
    let qs = v["questions"].as_array().unwrap();
    for (i, q) in qs.iter().take(4).enumerate() {
        assert_eq!(q["other"], true, "question {i}: {q}");
    }
    assert!(qs[4].get("other").is_none(), "{}", qs[4]);
    fx.human("I filled in the form.");
    // Other on a question asked with `other = false`, and on a new one.
    let a = file(&fx, "a1.json", json!({"choice": "other", "other": "my own"}));
    let r = fx
        .must(&["answer", "Q-3", "--file", a.to_str().unwrap(), "--json"])
        .json();
    assert_eq!(r["answer"]["other"], "my own");
    let a = file(
        &fx,
        "a2.json",
        json!({"choices": ["A", "other"], "other": "and more"}),
    );
    fx.must(&["answer", "Q-4", "--file", a.to_str().unwrap()]);
    let a = file(&fx, "a3.json", json!({"choice": "other", "other": "new"}));
    fx.must(&["answer", "Q-1", "--file", a.to_str().unwrap()]);
    // A text question takes none.
    let a = file(&fx, "a4.json", json!({"choice": "other", "other": "x"}));
    let o = fx.refused(&["answer", "Q-5", "--file", a.to_str().unwrap()]);
    assert!(o.stderr.contains("does not take an Other"), "{}", o.stderr);
}

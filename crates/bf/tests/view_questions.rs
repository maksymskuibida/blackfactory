//! The questions page data (U-17): one stage or one unit, with options, recorded answers and `other`.

mod common;
use common::*;
use serde_json::json;
use std::fs;

fn ask(fx: &Fx, body: serde_json::Value) {
    let f = fx.root.join(".bf").join("q.json");
    fs::create_dir_all(fx.root.join(".bf")).unwrap();
    fs::write(&f, body.to_string()).unwrap();
    fx.must(&["ask", "--file", f.to_str().unwrap()]);
}

/// Stores a choice question the way an old engine wrote it, with `other = false`; `bf ask` refuses that now.
fn put_old_closed(fx: &Fx, id: &str, stage: &str) {
    let o = fx.put(
        "question",
        &format!(
            "id = \"{id}\"\nkind = \"question\"\ntitle = \"Closed\"\nanswer_kind = \"single\"\nstage = \"{stage}\"\nother = false\n\n[[options]]\nkey = \"A\"\ntext = \"Yes\"\n\n[[options]]\nkey = \"B\"\ntext = \"No\"\n"
        ),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn opts() -> serde_json::Value {
    json!([{"key": "A", "text": "Yes"}, {"key": "B", "text": "No"}])
}

#[test]
fn a_stage_page_holds_its_stage_questions_only_and_keeps_the_contract() {
    let fx = Fx::tiny_project();
    ask(
        &fx,
        json!([
            {"title": "One", "kind": "single", "stage": "architecture", "options": opts()},
            {"title": "Two", "kind": "multi", "stage": "ui", "options": opts()},
            {"title": "Three", "kind": "text", "stage": "architecture"}
        ]),
    );
    let v = fx
        .must(&["view", "questions", "architecture", "--json"])
        .json();
    assert_contract("questions", &v);
    assert_eq!(v["id"], "questions-architecture");
    let qs = v["questions"].as_array().unwrap();
    assert_eq!(qs.len(), 2, "{v}");
    assert_eq!(qs[0]["title"], "One");
    assert_eq!(qs[0]["other"], true);
    assert_eq!(qs[0]["options"].as_array().unwrap().len(), 2);
    assert!(qs[1].get("other").is_none());
}

#[test]
fn a_unit_page_holds_its_unit_questions_only() {
    let fx = Fx::tiny_project();
    fx.must(&["ask", "--unit", "U-1", "--title", "Mine"]);
    fx.must(&["ask", "--unit", "U-2", "--title", "Other unit"]);
    fx.must(&["ask", "--stage", "ui", "--title", "Stage"]);
    let v = fx.must(&["view", "questions", "U-1", "--json"]).json();
    assert_contract("questions", &v);
    assert_eq!(v["id"], "questions-U-1");
    assert_eq!(v["unit"], "U-1");
    let qs = v["questions"].as_array().unwrap();
    assert_eq!(qs.len(), 1, "{v}");
    assert_eq!(qs[0]["title"], "Mine");
}

#[test]
fn neither_stage_nor_unit_is_refused_naming_the_missing_choice() {
    let fx = Fx::tiny_project();
    let o = fx.refused(&["view", "questions"]);
    assert!(
        o.stderr.contains(&bf::strings::t(
            "view.questions.missing_choice.because",
            &[]
        )),
        "{}",
        o.stderr
    );
    assert!(
        o.stderr.contains("stage") && o.stderr.contains("unit"),
        "{}",
        o.stderr
    );
}

#[test]
fn other_is_true_on_an_old_record_with_other_false_and_the_answer_has_time_note_and_other() {
    let fx = Fx::tiny_project();
    ask(
        &fx,
        json!([
            {"title": "Open", "kind": "single", "stage": "architecture", "options": opts()}
        ]),
    );
    // An old record: `bf ask` refuses `other = false` now, so the record is put straight into the store.
    put_old_closed(&fx, "Q-2", "architecture");
    fx.human("I filled in the form.");
    let a = fx.root.join(".bf").join("a.json");
    fs::write(
        &a,
        json!({"choice": "other", "other": "my own words", "note": "n"}).to_string(),
    )
    .unwrap();
    fx.must(&["answer", "Q-2", "--file", a.to_str().unwrap()]);
    let v = fx
        .must(&["view", "questions", "architecture", "--json"])
        .json();
    assert_contract("questions", &v);
    let qs = v["questions"].as_array().unwrap();
    assert_eq!(qs[0]["other"], true, "{v}");
    assert_eq!(qs[1]["other"], true, "{v}");
    assert!(qs[0]["answer"].is_null());
    assert_eq!(qs[1]["answer"]["other"], "my own words");
    assert_eq!(qs[1]["answer"]["note"], "n");
    assert!(qs[1]["answered_at"].as_str().is_some(), "{v}");
}

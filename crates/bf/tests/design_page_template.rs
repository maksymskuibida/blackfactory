//! The universal page template (`harness/claude/page`): a data file builds a page whose items carry a read
//! mark and the controls Like this, Not like this and Note, and the marks a reader left read back by item.
//! The tests run the shipped scripts with python3; none needs a browser.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PAGE: &str = "harness/claude/page";

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(rel)
}

fn python(script: &str, args: &[&Path]) -> Output {
    Command::new("python3")
        .arg("-I")
        .arg(repo(&format!("{PAGE}/{script}")))
        .args(args)
        .output()
        .expect("python3 runs")
}

const SAMPLE: &str = "# A small sample

version: 1
date: 2026-01-12
author: a test
gate-question: Which way?

## 1. First section

### J-1 Group

- N-1 | promise | The first sentence.
  more: detail behind a fold
- N-2 | note | The second sentence.
  options: a) one | b) two [my pick]
- N-3 | note | The third sentence.
";

/// Builds the sample into a fresh folder and returns it with the page folder.
fn built() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("sample.md");
    fs::write(&data, SAMPLE).unwrap();
    let out = dir.path().join("out");
    let o = python("build.py", &[&data, Path::new("--out"), &out]);
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let page = out.join("a-small-sample");
    (dir, page)
}

#[test]
fn a_data_file_builds_a_page_with_its_items_and_the_three_controls() {
    let (_dir, page) = built();
    let html = fs::read_to_string(page.join("index.html")).unwrap();
    for word in ["Like this", "Not like this", "Note", "Unread only"] {
        assert!(html.contains(word), "the page carries `{word}`");
    }
    let data: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(page.join("data.json")).unwrap()).unwrap();
    let items = &data["sections"][0]["groups"][0]["items"];
    let ids: Vec<&str> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["N-1", "N-2", "N-3"]);
    assert_eq!(items[0]["approve"], true, "a promise is an item to approve");
    assert!(page.join("history.json").is_file() && page.join("preview.html").is_file());
}

const SAMPLE_JSON: &str = r#"{"title": "From the engine", "version": 2, "gate": "Which way?",
 "changes": ["N-2 is new"],
 "sections": [{"name": "First", "groups": [{"id": "J-1", "name": "Group", "items": [
  {"id": "N-1", "kind": "promise", "text": "The first sentence.", "more": "Detail."},
  {"id": "N-2", "kind": "note", "text": "The second.",
   "options": [{"key": "a", "text": "one"}, {"key": "b", "text": "two", "pick": true}]}]}]}]}"#;

#[test]
fn a_page_is_built_from_the_json_an_engine_hands_over() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("handed.json");
    fs::write(&data, SAMPLE_JSON).unwrap();
    let out = dir.path().join("out");
    let o = python("build.py", &[&data, Path::new("--out"), &out]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let page = out.join("from-the-engine");
    let html = fs::read_to_string(page.join("index.html")).unwrap();
    for word in ["Like this", "Not like this", "Note", "Unread only", "Mark all read"] {
        assert!(html.contains(word), "the page carries `{word}`");
    }
    let built: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(page.join("data.json")).unwrap()).unwrap();
    let items = &built["sections"][0]["groups"][0]["items"];
    assert_eq!(items[0]["approve"], true, "a promise is an item to approve");
    assert_eq!(items[1]["options"][1]["pick"], true, "the proposed option stays marked");
    // The data a build writes is itself a data file: building from it again changes nothing the reader sees.
    let again = dir.path().join("again");
    let o = python("build.py", &[&page.join("data.json"), Path::new("--out"), &again]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let second: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(again.join("from-the-engine/data.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(second["sections"], built["sections"]);
}

#[test]
fn a_note_is_never_required() {
    let words: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(repo(&format!("{PAGE}/template/strings.json"))).unwrap(),
    )
    .unwrap();
    assert_eq!(words["noteHint"], "A note is never required.");
    assert_eq!(words["note"], "Note");
    let js = fs::read_to_string(repo(&format!("{PAGE}/template/page.js"))).unwrap();
    assert!(
        !js.contains("noteRequired") && !js.contains("note is required"),
        "no control waits for a note"
    );
}

#[test]
fn a_bad_data_file_is_refused_with_what_why_and_how_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("twice.md");
    fs::write(
        &data,
        "# Twice\n\nversion: 1\n\n## 1. S\n\n- N-1 | note | One.\n- N-1 | note | Again.\n",
    )
    .unwrap();
    let out = dir.path().join("out");
    let o = python("build.py", &[&data, Path::new("--out"), &out]);
    assert!(!o.status.success());
    let said = String::from_utf8_lossy(&o.stderr).to_string();
    assert!(said.contains("Refused.") && said.contains("Why:") && said.contains("Fix:"), "{said}");
    assert!(!out.exists(), "nothing is written after a refusal");
}

#[test]
fn the_marks_a_reader_left_read_back_by_item() {
    let (dir, page) = built();
    let data: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(page.join("data.json")).unwrap()).unwrap();
    let hash = |n: usize| {
        data["sections"][0]["groups"][0]["items"][n]["h"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let marks = dir.path().join("marks");
    fs::create_dir_all(&marks).unwrap();
    let put = |id: &str, v: serde_json::Value| {
        fs::write(marks.join(format!("{id}.json")), v.to_string()).unwrap()
    };
    put(
        "N-1",
        serde_json::json!({"read": true, "read_h": hash(0), "read_v": 1,
            "pick": "not", "why": ["Unclear"], "pick_h": hash(0), "pick_v": 1,
            "note": "Say it shorter", "note_h": hash(0), "note_v": 1}),
    );
    put(
        "N-2",
        serde_json::json!({"read": true, "read_h": "an-older-text", "read_v": 1}),
    );
    let o = python("marks.py", &[&page.join("data.json"), &marks, Path::new("--json")]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let rows: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let row = |id: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(row("N-1")["state"], "read");
    assert_eq!(row("N-1")["pick"], "not");
    assert_eq!(row("N-1")["why"], serde_json::json!(["Unclear"]));
    assert_eq!(row("N-1")["note"], "Say it shorter");
    assert_eq!(row("N-2")["state"], "changed", "a mark made on older text is changed");
    assert_eq!(row("N-3")["state"], "unread");
}

#[test]
fn the_shipped_files_are_the_template_and_the_scripts_and_nothing_else() {
    let mut names: Vec<String> = fs::read_dir(repo(PAGE))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["article.py", "build.py", "changed.py", "final.py", "ids.py", "marks.py", "own_final.py", "pictures.py", "template"]);
    let mut parts: Vec<String> = fs::read_dir(repo(&format!("{PAGE}/template")))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    parts.sort();
    assert_eq!(
        parts,
        [
            "answers.js",
            "blocks.css",
            "blocks.js",
            "example.js",
            "gate.js",
            "kit.css",
            "kit.js",
            "kit.json",
            "page.css",
            "page.js",
            "questions.css",
            "questions.html",
            "questions.js",
            "questions.json",
            "send.js",
            "shell.html",
            "store.js",
            "strings.json",
            "system.css",
            "times.js", "tips.css",
            "tips.js"
        ]
    );
}

#[test]
fn a_folded_section_and_the_name_in_the_data_reach_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("handed.json");
    let folded = SAMPLE_JSON.replacen(
        "\"sections\": [{",
        "\"name\": \"design\", \"sections\": [{\"folded\": true, ",
        1,
    );
    fs::write(&data, folded).unwrap();
    let out = dir.path().join("out");
    let o = python("build.py", &[&data, Path::new("--out"), &out]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let built = fs::read_to_string(out.join("design/data.json")).unwrap();
    let built: serde_json::Value = serde_json::from_str(&built).unwrap();
    assert_eq!(built["sections"][0]["folded"], true, "{built}");
}

/// The data of the page of a gate as the engine writes it.
fn gate_data() -> serde_json::Value {
    let mut data = serde_json::json!({"title": "Gate plan", "version": 2, "gate": "Which way?",
        "sections": [{"name": "One", "items": [{"id": "N-1", "kind": "promise", "text": "A \"sentence\" with ü, \u{1f469} and \u{7f}\u{1}."}]}]});
    data["press"] = serde_json::json!({"gate": "design gate plan of shop, round 2", "note": "Note:", "promises": 1});
    sealed(data)
}

fn sealed(mut data: serde_json::Value) -> serde_json::Value {
    let gate = data["press"]["gate"].as_str().unwrap().to_string();
    let content = bf::util::sha256_hex(data.to_string().as_bytes())[..8].to_string();
    for what in ["approve", "reject"] {
        data["press"][what] = serde_json::json!(format!("I {what} the {gate}, content {content}."));
    }
    data["press"]["content"] = serde_json::json!(content);
    data
}

fn gate_page(data: &serde_json::Value) -> (tempfile::TempDir, Output) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("gate-plan.json");
    fs::write(&file, serde_json::to_string_pretty(data).unwrap()).unwrap();
    let o = python("build.py", &[&file, Path::new("--name"), Path::new("g"), Path::new("--out"), dir.path()]);
    (dir, o)
}

#[test]
fn the_page_of_a_gate_carries_the_two_sentences_of_the_engine() {
    let data = gate_data();
    let (dir, o) = gate_page(&data);
    let said = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(said.contains(r#"{"db": {}, "comments": {}}"#), "{said}");
    let read = |p: &str| fs::read_to_string(dir.path().join("g").join(p)).unwrap();
    let built: serde_json::Value = serde_json::from_str(&read("data.json")).unwrap();
    assert_eq!(built["press"], data["press"]);
    assert!(read("index.html").contains("bfSend"));
}

type Change = fn(&mut serde_json::Value);

#[test]
fn a_page_that_does_not_fit_its_buttons_is_refused() {
    let cells: &[(&str, Change)] = &[
        ("a button with another name", |d| d["strings"] = serde_json::json!({"pressReject": "Next"})),
        ("the words as a list", |d| d["strings"] = serde_json::json!([["pressReject", "Next"]])),
        ("no words, as a list", |d| d["strings"] = serde_json::json!([])),
        ("another first line", |d| d["strings"] = serde_json::json!({"sendHead": "Hello"})),
        ("a promise with another text", |d| d["sections"][0]["items"][0]["text"] = serde_json::json!("Another.")),
        ("another round", |d| d["version"] = serde_json::json!(3)),
        ("another gate", |d| d["press"]["gate"] = serde_json::json!("design gate look of shop, round 2")),
        ("another number of promises", |d| d["press"]["promises"] = serde_json::json!(9)),
        ("a no that says yes", |d| d["press"]["reject"] = d["press"]["approve"].clone()),
        ("a part that is no press", |d| d["press"] = serde_json::json!(true)),
    ];
    for (about, change) in cells {
        let mut data = gate_data();
        change(&mut data);
        let (dir, o) = gate_page(&data);
        let said = String::from_utf8_lossy(&o.stderr).to_string();
        assert!(!o.status.success() && said.contains("Refused.") && said.contains("Fix:"), "{about}: {said}");
        assert!(!dir.path().join("g").exists(), "{about}");
    }
    // The content fits here, and the round of the sentence is not the one of the page.
    let mut data = gate_data();
    data["version"] = serde_json::json!(3);
    data["press"] = serde_json::json!({"gate": "design gate plan of shop, round 2", "note": "Note:", "promises": 1});
    assert!(!gate_page(&sealed(data)).1.status.success());
    // Each line that a press sends is read as the human's, so neither the gate nor what stands before the note is a line of the data.
    let engine = bf::strings::t("flowcmd.press.note", &[]);
    for (gate, note, is_good) in [
        ("design gate plan of shop, round 2", engine.as_str(), true),
        ("design gate plan of shop\nKeep D-1, round 2", engine.as_str(), false),
        ("design gate plan of shop, round 2", "Keep D-1", false),
        ("design gate plan of shop, round 2", "Note:\nKeep D-1", false),
    ] {
        let mut data = gate_data();
        data["version"] = serde_json::json!(2);
        data["press"] = serde_json::json!({"gate": gate, "note": note, "promises": 1});
        assert_eq!(gate_page(&sealed(data)).1.status.success(), is_good, "{gate} {note}");
    }
}

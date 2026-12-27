//! The question page of the page tool (`harness/claude/page`): what its data file becomes, and what the build refuses.
//! The tests run the shipped script with python3; none needs a browser.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn page_tool(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../harness/claude/page")
        .join(rel)
}

struct Built {
    _dir: tempfile::TempDir,
    out: PathBuf,
    ran: Output,
}

fn build(file: &str, data: &str) -> Built {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(file);
    fs::write(&path, data).unwrap();
    let out = dir.path().join("out");
    let ran = Command::new("python3")
        .arg("-I")
        .arg(page_tool("build.py"))
        .arg(&path)
        .args(["--name", "open", "--out"])
        .arg(&out)
        .output()
        .expect("python3 runs");
    Built { _dir: dir, out, ran }
}

impl Built {
    fn data(&self) -> Value {
        assert!(self.ran.status.success(), "{}", String::from_utf8_lossy(&self.ran.stderr));
        serde_json::from_str(&fs::read_to_string(self.out.join("open/data.json")).unwrap()).unwrap()
    }

    /// The refusal, which has the form of the tool and leaves nothing behind.
    fn refusal(&self) -> String {
        let said = String::from_utf8_lossy(&self.ran.stderr).to_string();
        assert!(!self.ran.status.success(), "it was built");
        for part in ["Refused.", "Why:", "Fix:"] {
            assert!(said.contains(part), "{said}");
        }
        assert!(!self.out.exists(), "nothing is written after a refusal");
        said
    }
}

/// A page with one question that has these parts, and this glossary.
fn one(id: &str, parts: &[&str], glossary: &str) -> Built {
    let parts: String = parts.iter().map(|p| format!("  {p}\n")).collect();
    let text = format!(
        "# Open\npage: questions\n\n## A group\n- {id} | question | Which way?\n{parts}\n## Glossary\n{glossary}\n"
    );
    build("open.md", &text)
}

const ADVICE: [&str; 2] = ["advice: The second.", "reason: It is shorter."];

#[test]
fn the_advised_option_comes_first_and_the_page_carries_only_the_ids_it_names() {
    let parts = [
        "context: It follows D-1.",
        ADVICE[0],
        ADVICE[1],
        "options: A) The first way | B) The second way [advised]",
    ];
    let b = one("1", &parts, "- D-1 | decision | A <b>short</b> list.\n- D-2 | decision | Elsewhere.");
    let data = b.data();
    assert_eq!(
        data["sections"][0]["items"][0]["options"],
        json!([{"text": "The second way", "advised": true}, {"text": "The first way"}])
    );
    assert_eq!(
        data["glossary"],
        json!({"contract": "glossary/1", "ids": {
            "D-1": {"kind": "decision", "label": "Decision", "title": "A <b>short</b> list."}}})
    );
    let html = fs::read_to_string(b.out.join("open/index.html")).unwrap();
    assert!(!html.contains("<b>short"), "a title is data and never markup");
    for word in [
        "Unanswered only",
        "First unanswered",
        "\"done\":\"Done\"",
        "Copy all answers",
        "Answer: (required)",
    ] {
        assert!(html.contains(word), "the page carries `{word}`");
    }
    // What a build writes is a data file too, and gives the same page.
    let text = serde_json::to_string(&data).unwrap();
    assert_eq!(build("again.json", &text).data(), data);
}

#[test]
fn options_need_an_advice_with_a_reason() {
    let options = "options: The first way [advised] | The second way";
    let said = one("1", &["advice: The first.", options], "").refusal();
    assert!(said.contains("reason"), "{said}");
    one("1", &[options], "").refusal();
    let unmarked = [ADVICE[0], ADVICE[1], "options: The first way | The second way"];
    assert!(one("1", &unmarked, "").refusal().contains("advised"));
}

#[test]
fn a_question_with_no_options_says_so_on_purpose() {
    assert!(one("1", &ADVICE, "").refusal().contains("free-form"));
    assert_eq!(
        one("1", &["free-form: yes"], "").data()["sections"][0]["items"][0]["free-form"],
        true
    );
}

#[test]
fn a_gate_stays_off_the_page() {
    let gate = "- G-2 | gate | The design.";
    for b in [
        one("G-2", &["free-form: yes"], gate),
        one("1", &["free-form: yes", "about: G-2"], gate),
        one("1", &["free-form: yes"], "- 1 | gate | The design."),
    ] {
        let said = b.refusal();
        assert!(said.contains("gate"), "{said}");
    }
}

#[test]
fn a_question_that_names_a_gate_is_refused_and_a_plain_word_is_no_name() {
    let asks = |text: &str, glossary: &str| {
        let data = format!(
            "# Open\npage: questions\n\n## A group\n- 1 | question | {text}\n  free-form: yes\n\n## Glossary\n{glossary}\n"
        );
        build("open.md", &data)
    };
    assert!(asks("Do you approve G-2?", "- G-2 | gate | The export.").refusal().contains("gate G-2"));
    let design = "- design | gate | The export.";
    asks("Is the gate design ready?", design).refusal();
    asks("Which design has the button?", design).data();
}

#[test]
fn a_damaged_history_is_refused_and_can_be_started_again() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("open.md");
    fs::write(&data, "# Open\npage: questions\nversion: 3\n\n## A\n- 1 | question | Which way?\n  free-form: yes\n").unwrap();
    fs::create_dir_all(dir.path().join("open")).unwrap();
    let run = |more: &[&str]| {
        let mut c = Command::new("python3");
        c.arg("-I").arg(page_tool("build.py")).arg(&data).args(["--name", "open", "--out"]).arg(dir.path());
        c.args(more).output().expect("python3 runs")
    };
    for damaged in ["{", "[]", "{\"page\": \"questions\"}", "\u{0}"] {
        fs::write(dir.path().join("open/history.json"), damaged).unwrap();
        let said = String::from_utf8_lossy(&run(&[]).stderr).to_string();
        assert!(said.starts_with("Refused.") && said.contains("damaged"), "{said}");
    }
    assert!(run(&["--new-history"]).status.success());
    assert!(run(&[]).status.success());
}

#[test]
fn an_id_of_a_record_is_no_number_and_a_part_that_would_be_lost_is_refused() {
    assert!(one("D-1", &["free-form: yes"], "").refusal().contains("plain number"));
    assert!(one("1", &["free-form: yes", "more: Lost."], "").refusal().contains("more"));
    let other = [ADVICE[0], ADVICE[1], "options: The first way [advised] | Other"];
    assert!(one("1", &other, "").refusal().contains("Other"));
}

#[test]
fn an_id_of_two_things_keeps_both_and_an_unknown_glossary_is_refused() {
    let both = "- D-1 | decision | New.\n- D-1 | decision | Old.\n  run: old";
    let data = one("1", &["free-form: yes", "about: D-1"], both).data();
    assert_eq!(data["glossary"]["ids"]["D-1"]["title"], "New.");
    assert_eq!(data["glossary"]["ids"]["D-1"]["also"][0]["run"], "old");
    let mut later = data;
    later["glossary"]["contract"] = json!("glossary/2");
    build("later.json", &later.to_string()).refusal();
}

#[test]
fn a_design_page_may_still_have_a_section_named_glossary() {
    let text = "# Open\n\n## Glossary\n- N-1 | note | A word.\n";
    assert_eq!(build("design.md", text).data()["sections"][0]["name"], "Glossary");
}

/// Builds each data file into the same folder, one after another, and gives what the last one said.
fn versions(texts: &[(u32, &str)]) -> (bool, String) {
    let dir = tempfile::tempdir().unwrap();
    let mut last = (false, String::new());
    for (n, questions) in texts {
        assert!(*n == texts[0].0 || last.0, "an earlier version was refused: {}", last.1);
        let data = dir.path().join("open.md");
        let text = format!("# Open\npage: questions\nversion: {n}\n\n## A group\n{questions}\n");
        fs::write(&data, text).unwrap();
        let ran = Command::new("python3")
            .arg("-I")
            .arg(page_tool("build.py"))
            .arg(&data)
            .args(["--name", "open", "--out"])
            .arg(dir.path())
            .output()
            .expect("python3 runs");
        let said = [ran.stderr, ran.stdout].concat();
        last = (ran.status.success(), String::from_utf8_lossy(&said).to_string());
    }
    last
}

#[test]
fn a_new_version_never_moves_a_number_to_another_question() {
    let history = "- 1 | question | How long is the history kept?\n  free-form: yes\n";
    let export = "- 2 | question | What is the export called?\n  free-form: yes\n";
    let both = format!("{history}{export}");
    let refused = |texts: &[(u32, &str)], word: &str| {
        let (built, said) = versions(texts);
        assert!(!built && said.contains(word) && said.contains("Fix:"), "{said}");
    };
    // the second question moved up into the place of the first
    let moved = export.replace("- 2", "- 1");
    refused(&[(1, &both), (2, &moved)], "had the number 2");
    // another question took the number of a removed one, at once and a version later
    let colour = "- 1 | question | Which colour has the button?\n  free-form: yes\n";
    refused(&[(1, &both), (2, colour)], "another question");
    refused(&[(1, &both), (2, export), (3, colour)], "another question");
    refused(&[(1, &both), (2, &both), (1, &both)], "version 2 was built before");
    // a removed number comes back only with its own text, and a second build of one version forgets nothing
    let near = history.replace("kept?", "shown?");
    refused(&[(1, &both), (2, export), (3, &near)], "another question");
    refused(&[(1, &both), (1, export), (1, &near)], "another question");
    refused(&[(2, &both)], "--new-history");

    let reworded = both.replace("How long is", "For how many days is");
    for texts in [
        [(1, both.as_str()), (2, reworded.as_str())],
        [(1, both.as_str()), (2, export)],
        [(1, history), (1, both.as_str())],
        [(1, export), (2, both.as_str())],
    ] {
        let (built, said) = versions(&texts);
        assert!(built, "{said}");
        let is_reworded = texts[1].1 == reworded;
        let note = "question 1 was reworded, was: \"How long is the history kept?\"";
        assert_eq!(said.contains(note), is_reworded, "{said}");
    }
}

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

/// The blocks of the first question of a page that was built.
fn blocks(b: &Built) -> Value {
    b.data()["sections"][0]["items"][0]["blocks"].clone()
}

#[test]
fn a_question_shows_code_a_tree_a_table_and_before_beside_after() {
    let parts = [
        "code: src/main.rs",
        "",
        "    fn main() {",
        "    \tlet a = \"<b>`x`</b>\";",
        "",
        "        go(a);",
        "    }",
        "",
        "tree: The folders",
        "  src/",
        "      main.rs  # new",
        "  README.md",
        "tree:",
        "  .",
        "  \u{251c}\u{2500}\u{2500} src",
        "  \u{2502}   \u{2514}\u{2500}\u{2500} main.rs",
        "  \u{2514}\u{2500}\u{2500} docs",
        "table: Costs",
        "  | Way | Files |",
        "  | --- | --- |",
        "  | One \\| two | 1 |",
        "before: Today",
        "  File",
        "after:",
        "  File",
        "    Export",
        "free-form: yes",
    ];
    let b = one("1", &parts, "");
    assert_eq!(
        blocks(&b),
        json!([
            {"type": "code", "name": "src/main.rs",
             "text": "fn main() {\n\tlet a = \"<b>`x`</b>\";\n\n    go(a);\n}"},
            {"type": "tree", "name": "The folders", "text": "src/\n  main.rs  # new\nREADME.md"},
            {"type": "tree", "text": ".\n  src\n    main.rs\n  docs"},
            {"type": "table", "name": "Costs", "head": ["Way", "Files"], "rows": [["One | two", "1"]]},
            {"type": "compare", "before": {"name": "Today", "text": "File"}, "after": {"text": "File\n  Export"}},
        ])
    );
    let html = fs::read_to_string(b.out.join("open/index.html")).unwrap();
    assert!(!html.contains("<b>`x`"), "a block is data and never markup");
    let data = b.data();
    assert_eq!(build("again.json", &data.to_string()).data(), data);
}

#[test]
fn an_option_carries_its_blocks_and_keeps_its_text() {
    let parts = [
        ADVICE[0],
        ADVICE[1],
        "option: The first way",
        "  code: a.txt",
        "    one | two",
        "option: The second way [advised]",
        "option: The third way",
        "context: It stands after the options.",
    ];
    let data = one("1", &parts, "").data();
    let q = &data["sections"][0]["items"][0];
    assert_eq!(
        q["options"],
        json!([
            {"text": "The second way", "advised": true},
            {"text": "The first way", "blocks": [{"type": "code", "name": "a.txt", "text": "one | two"}]},
            {"text": "The third way"},
        ])
    );
    assert_eq!(q["context"], "It stands after the options.");
    assert!(q.get("blocks").is_none());
}

#[test]
fn a_picture_goes_into_the_page_and_says_what_it_shows() {
    let page = |line: &str| {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("menu.png"), b"\x89PNG").unwrap();
        let data = dir.path().join("open.md");
        let text = format!("# Open\npage: questions\n\n## A\n- 1 | question | Which way?\n  free-form: yes\n  {line}\n");
        fs::write(&data, text).unwrap();
        let out = dir.path().join("out");
        let mut c = Command::new("python3");
        c.arg("-I").arg(page_tool("build.py")).arg(&data);
        let ran = c.args(["--name", "open", "--out"]).arg(&out).output().expect("python3 runs");
        Built { _dir: dir, out, ran }
    };
    assert_eq!(
        blocks(&page("picture: menu.png | The menu")),
        json!([{"type": "picture", "name": "The menu", "src": "data:image/png;base64,iVBORw=="}])
    );
    assert!(page("picture: menu.png").refusal().contains("does not say what it shows"));
    assert!(page("picture: gone.png | The menu").refusal().contains("is not there"));
    page("picture: open.md | The data").refusal();
    page("picture: data:image/png,plain | The menu").refusal();
}

#[test]
fn a_block_that_would_lose_something_is_refused() {
    let free = "free-form: yes";
    for (parts, said) in [
        (vec![free, "code:", "  a"], "has no name"),
        (vec![free, "code: a.txt"], "has no lines"),
        (vec![free, "table: T", "  A | B", "  1"], "another number of cells"),
        (vec![free, "table: T", "  A | B"], "no row"),
        (vec![free, "before: B", "  a"], "no \"after:\""),
        (vec![free, "after: A", "  a"], "no \"before:\""),
        (vec![free, "tree: T", "  a", "      b", "    c"], "like no line above it"),
        (vec![free, "context: It is so.", "  code: a.txt", "    a"], "stands deeper"),
        (vec!["options: A way | B way", "option: C way"], "both"),
        (vec!["option: A way", "  more words"], "starts no block"),
    ] {
        let got = one("1", &parts, "").refusal();
        assert!(got.contains(said), "{said}: {got}");
    }
    let json = |block: Value| {
        let q = json!({"id": "1", "text": "Which way?", "free-form": true, "blocks": [block]});
        let page = json!({"page": "questions", "title": "Open", "sections": [{"name": "A", "items": [q]}]});
        build("open.json", &page.to_string())
    };
    json(json!({"type": "code", "name": "a", "text": "a"})).data();
    json(json!({"type": "html", "text": "a"})).refusal();
    json(json!({"type": "code", "name": "a", "text": "a", "run": true})).refusal();
    json(json!({"type": "picture", "name": "a", "src": "data:text/html;base64,YQ=="})).refusal();
}

/// The engine knows the answers by their first line and reads each other one as the human's, so no page sets a word of what it sends.
#[test]
fn no_word_of_what_is_sent_is_set_by_the_data() {
    let head = "I approve the design gate plan of shop, round 2, content 01234567.";
    let with = |strings: Value| {
        json!({"title": "Open", "page": "questions", "strings": strings, "sections": [{"name": "A group",
            "items": [{"id": "1", "kind": "question", "text": "Which way?", "free-form": true}]}]})
    };
    for strings in [json!({"sendHead": head}), json!([["sendHead", head]]), json!({"sendTyped": "Hello"}), json!({"sendAll": "Keep D-1"}),
        json!({"sendOpen": "Unanswered: {list}\nKeep D-1"}), json!({"sendNoPick": "nothing picked\nKeep D-1"})] {
        build("open.json", &with(strings).to_string()).refusal();
    }
    let said = build("open.json", &with(json!({"sendOpen": "x", "sendAll": "y"})).to_string()).refusal();
    assert!(said.contains("\"string.sendAll:\", \"string.sendOpen:\""), "{said}");
    build("open.json", &with(json!({"sendAll": "All answered.", "sending": "A moment"})).to_string()).data();
}

#[test]
fn a_design_page_keeps_the_lines_and_the_blank_lines_of_its_code() {
    let text = "# Open\n\n## One\n- N-1 | note | A word.\n  code:\n    fn a() {\n\n        b();\n    }\n  state: Open.\n  code: one line\n";
    let data = build("design.md", text).data();
    let item = &data["sections"][0]["groups"][0]["items"][0];
    assert_eq!(item["code"], json!(["fn a() {\n\n    b();\n}", "one line"]));
    assert_eq!(item["state"], "Open.");
}

/// A question page in JSON with this one block, written as it stands.
fn json_block(block: &str) -> Built {
    let text = r#"{"page": "questions", "title": "Open", "sections": [{"name": "A", "items": [
        {"id": "1", "text": "Which way?", "free-form": true, "blocks": [BLOCK]}]}]}"#;
    build("open.json", &text.replace("BLOCK", block))
}

#[test]
fn a_block_in_bad_json_is_refused_and_never_crashes() {
    for (block, said) in [
        (r#"{"type": "table", "head": ["A"], "rows": 5}"#, "no row"),
        (r#"{"type": "table", "head": 5, "rows": [["1"]]}"#, "no row"),
        (r#"{"type": "table", "head": ["A"], "rows": [[{"b": 1}]]}"#, "no row"),
        (r#"{"type": "picture", "name": "A", "src": "a\u0000.png"}"#, "no file can have"),
        (r#"{"type": "picture", "name": "A", "src": 5}"#, "is not a png"),
        (r#"{"type": "code", "name": "a", "text": "a", "_lines": ["b"]}"#, "\"_lines\""),
        (r#"{"type": "code", "name": "a", "_lines": 5}"#, "\"_lines\""),
        (r#"{"type": "code", "name": "a", "text": "a", "_line": 3}"#, "\"_line\""),
        (r#"{"type": "code", "name": ["a"], "text": "a"}"#, "not a text"),
        (r#"{"type": "code", "name": "a", "text": 5}"#, "has no lines"),
        (r#"{"type": "code", "name": "a", "text": "a \ud800 b"}"#, "half of a character"),
        (r#"{"type": "code", "#, "cannot be read"),
        ("5", "no known type"),
    ] {
        let got = json_block(block).refusal();
        assert!(got.starts_with("Refused.") && got.contains(said), "{block}: {got}");
    }
}

#[test]
fn an_unknown_part_of_one_side_of_a_comparison_is_refused() {
    let sides = |more: &str| {
        json_block(&format!(r#"{{"type": "compare", "before": {{"text": "a"}}, "after": {{"text": "b"{more}}}}}"#))
    };
    sides("").data();
    sides(r#", "name": "Then""#).data();
    for more in [r#", "note": "Lost.""#, r#", "_lines": ["c"]"#] {
        let got = sides(more).refusal();
        assert!(got.contains("which is not shown"), "{got}");
    }
}

#[test]
fn the_output_of_the_command_tree_is_read_in_both_forms_without_its_count() {
    let drawn = [
        ".",
        "\u{251c}\u{2500}\u{2500} src",
        "\u{2502}\u{a0}\u{a0} \u{2514}\u{2500}\u{2500} main.rs",
        "\u{2514}\u{2500}\u{2500} docs",
    ];
    let plain = [".", "|-- src", "|   `-- main.rs", "`-- docs"];
    for (names, count) in [(drawn, "2 directories, 1 file"), (plain, "3 directories, 12 files")] {
        let mut parts = vec!["free-form: yes".to_string(), "tree:".to_string()];
        parts.extend(names.iter().map(|n| format!("  {n}")));
        parts.extend([String::new(), format!("  {count}")]);
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        assert_eq!(
            blocks(&one("1", &parts, "")),
            json!([{"type": "tree", "text": ".\n  src\n    main.rs\n  docs"}])
        );
    }
}

/// A page with a question on who reads the code and one below it with these parts.
fn below(parts: &str) -> Built {
    let text = format!(
        "# Open\npage: questions\n\n## A group\n- 1 | question | Who reads the code?\n  advice: A part.\n  reason: It is short.\n  \
         options: The whole code | A part by me [advised] | A part by agents\n- 2 | question | Which folders?\n{parts}"
    );
    build("open.md", &text)
}

#[test]
fn several_picks_take_several_advised_ones_and_each_can_say_why() {
    let parts = [ADVICE[0], ADVICE[1], "several: yes", "option: src/a", "option: src/b [advised]", "  why: Money moves here.", "option: src/c [advised]"];
    let data = one("1", &parts, "").data();
    let q = &data["sections"][0]["items"][0];
    assert_eq!(q["several"], true);
    assert_eq!(
        q["options"],
        json!([{"text": "src/b", "advised": true, "why": "Money moves here."}, {"text": "src/c", "advised": true}, {"text": "src/a"}])
    );
    assert_eq!(build("again.json", &data.to_string()).data(), data);

    let two = "options: src/a [advised] | src/b [advised]";
    assert!(one("1", &[ADVICE[0], ADVICE[1], two], "").refusal().contains("several: yes"));
    let unmarked = "options: src/a | src/b";
    assert!(one("1", &[ADVICE[0], ADVICE[1], "several: yes", unmarked], "").refusal().contains("advised"));
    assert!(one("1", &[ADVICE[0], "several: yes", two], "").refusal().contains("reason"));
    assert!(one("1", &["several: yes", "free-form: yes"], "").refusal().contains("no options"));
    assert!(one("1", &["several: maybe", "free-form: yes"], "").refusal().contains("several: maybe"));
    let twice = ["option: src/a", "  why: One.", "  why: Two."];
    assert!(one("1", &twice, "").refusal().contains("starts no block"));
}

#[test]
fn a_follow_up_belongs_to_one_option_of_the_question_above_it() {
    let free = "  free-form: yes\n";
    let data = below(&format!("  follows: 1 | a part by me\n{free}- 3 | question | And who else?\n  follows: 1 | The whole\n{free}")).data();
    let items = &data["sections"][0]["items"];
    assert_eq!(items[1]["follows"], json!({"question": "1", "option": "A part by me"}));
    assert_eq!(items[2]["follows"], json!({"question": "1", "option": "The whole code"}));
    assert!(items[0].get("follows").is_none());
    assert_eq!(build("again.json", &data.to_string()).data(), data);

    for (parts, said) in [
        (format!("  follows: 1 | A part\n{free}"), "2 options of question 1 begin with it"),
        (format!("  follows: 1 | Nobody\n{free}"), "no option of question 1 begins with it"),
        (format!("  follows: 1\n{free}"), "no option of question 1 begins with it"),
        (format!("  follows: 3 | The whole\n{free}"), "does not stand right above it"),
        (format!("  follows: 2 | The whole\n{free}"), "does not stand right above it"),
        (format!("{free}- 3 | question | And who else?\n  follows: 1 | The whole\n{free}"), "does not stand right above it"),
        (format!("{free}- 3 | question | And who else?\n  follows: 2 | The whole\n{free}"), "has none to follow"),
        (format!("{free}\n## Another\n- 3 | question | And who else?\n  follows: 1 | The whole\n{free}"), "does not stand right above it"),
    ] {
        let got = below(&parts).refusal();
        assert!(got.contains(said), "{said}: {got}");
    }
}

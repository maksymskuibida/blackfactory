//! The script of the page tool that gives the ids on a page of a session's own a tooltip (`harness/claude/page/ids.py`),
//! and its check. The tests run the shipped script with python3; none needs a browser.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const GLOSSARY: &str = r#"{"contract": "glossary/1", "ids": {
  "D-6": {"kind": "decision", "label": "Decision", "title": "Six."},
  "D-64": {"kind": "decision", "label": "Decision", "title": "Bookings </script> are kept."},
  "S-abcdef": {"kind": "security_finding", "label": "Security finding", "title": "A hole."},
  "N-1": {"kind": "promise", "label": "Promise", "title": "One."},
  "chg-total": {"kind": "change", "label": "Change", "title": "The total."},
  "plan": {"kind": "gate", "label": "Gate", "title": "The design gate."}}}"#;

struct Page {
    dir: tempfile::TempDir,
}

impl Page {
    fn new(html: &str) -> Page {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("p.html"), html).unwrap();
        let page = Page { dir };
        page.glossary(GLOSSARY);
        page
    }

    fn glossary(&self, text: &str) {
        fs::write(self.at("g.json"), text).unwrap();
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn html(&self) -> String {
        fs::read_to_string(self.at("p.html")).unwrap()
    }

    /// Whether the script took the page, and what it said.
    fn run(&self, flags: &[&str]) -> (bool, String) {
        let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/ids.py");
        let o = Command::new("python3")
            .arg(tool)
            .args(flags)
            .args([self.at("p.html"), self.at("g.json")])
            .output()
            .expect("python3 runs");
        let said = [o.stdout, o.stderr].concat();
        (o.status.success(), String::from_utf8_lossy(&said).to_string())
    }
}

#[test]
fn a_known_id_with_no_tooltip_is_refused_until_the_script_ran() {
    let page = Page::new("<html><body><p>About D-64.</p></body></html>");
    let before = page.html();
    let (ok, said) = page.run(&["--check"]);
    assert!(!ok && said.contains("Refused.") && said.contains("D-64"), "{said}");
    assert!(!said.contains("D-6,"), "D-64 is not D-6: {said}");
    assert_eq!(page.html(), before, "a check writes nothing");
    let (ok, said) = page.run(&[]);
    assert!(ok, "{said}");
    let html = page.html();
    assert!(html.contains("bfTips") && html.ends_with("</body></html>"), "{html}");
    assert!(!html.contains("Bookings </script>"), "a title ends no script");
    assert!(page.run(&["--check"]).0);
    page.run(&[]);
    assert_eq!(page.html(), html, "a second run changes nothing");
}

#[test]
fn an_entry_that_changed_and_an_id_added_later_are_refused() {
    let page = Page::new("<p>About D-6.</p>");
    assert!(page.run(&[]).0);
    page.glossary(&GLOSSARY.replace("Six.", "Seven."));
    assert!(!page.run(&["--check"]).0, "the title is out of date");
    assert!(page.run(&[]).0 && page.run(&["--check"]).0);
    fs::write(page.at("p.html"), page.html() + "<p>And D-64.</p>").unwrap();
    let (ok, said) = page.run(&["--check"]);
    assert!(!ok && said.contains("D-64"), "{said}");
}

#[test]
fn what_the_engine_cannot_be_sure_of_is_a_note() {
    let page = Page::new("<p>P-256 and D-61. We plan it.</p><svg><text>D-6</text></svg><script>'D-64'</script>");
    let (ok, said) = page.run(&["--check"]);
    assert!(ok, "{said}");
    for id in ["P-256", "D-61", "beside each: D-6\n"] {
        assert!(said.contains(id), "{id}: {said}");
    }
    // An id made of a hash is no plain word, whatever its letters.
    let page = Page::new("<p>Still open (S-abcdef).</p>");
    assert!(!page.run(&["--check"]).0);
    // A plain word is an id only behind its label.
    let page = Page::new("<p>It waits at the gate plan.</p>");
    assert!(!page.run(&["--check"]).0);
}

#[test]
fn an_empty_glossary_passes_no_page() {
    let page = Page::new("<p>About D-64.</p>");
    page.glossary("{}");
    let (ok, said) = page.run(&["--check"]);
    assert!(!ok && said.contains("The glossary is empty"), "{said}");
}

#[test]
fn a_page_of_the_page_tool_takes_the_glossary_when_it_is_built() {
    let page = Page::new("");
    let data = "# Design\n\n## One\n\n- N-1 | promise | It follows D-64 and N-2.\n- N-2 | promise | Two.\n";
    fs::write(page.at("d.md"), data).unwrap();
    let build = |more: &[&str]| {
        let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/build.py");
        let mut c = Command::new("python3");
        c.arg("-B").arg(tool).arg(page.at("d.md")).args(["--name", "d", "--out"]).arg(page.at("out"));
        let o = c.args(more).current_dir(page.dir.path()).output().expect("python3 runs");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        fs::copy(page.at("out/d/index.html"), page.at("p.html")).unwrap();
    };
    build(&[]);
    let (ok, said) = page.run(&["--check"]);
    assert!(!ok && said.contains("D-64") && said.contains("--glossary"), "{said}");
    build(&["--glossary", "g.json"]);
    let (ok, said) = page.run(&["--check"]);
    assert!(ok, "{said}");
    // It carries what it names and no more.
    let built = fs::read_to_string(page.at("out/d/data.json")).unwrap();
    assert!(built.contains("Bookings") && !built.contains("The design gate."), "{built}");
}

/// Whether the check takes a page with this in it, before the script ran.
fn passes(html: &str) -> (bool, String) {
    Page::new(html).run(&["--check"])
}

#[test]
fn a_page_with_no_end_of_its_head_is_read_all_the_same() {
    for html in [
        "<html><head><title>T</title><body><p>About D-64.</p></body></html>",
        "<head><meta charset=utf-8><style>p{}</style><p>About D-64.</p>",
        "<head><title>T</title>About D-64.",
    ] {
        assert!(!passes(html).0, "{html}");
    }
    assert!(passes("<head><title>D-64</title><script>'D-64'</script></head><p>None.</p>").0);
}

#[test]
fn a_part_of_a_path_a_file_an_address_or_a_longer_word_is_no_id() {
    for text in ["wip/D-64", "D-64-old", "D-64.md", "https://example.com/a?b=D-64", "D-64/notes.md", "xD-64", "D-645"] {
        let (ok, said) = passes(&format!("<p>See {text} here.</p>"));
        assert!(ok, "{text}: {said}");
    }
    for text in ["D-64.", "(D-64)", "D-6/D-64", "D-64, then", "chg-total", "D-64\u{2019}s"] {
        assert!(!passes(&format!("<p>See {text} here.</p>")).0, "{text}");
    }
}

#[test]
fn the_block_goes_before_the_real_end_of_the_body() {
    let script = "<script>const end = '</body>'; draw(end)</script>";
    let part = Page::new(&format!("<p>About D-64.</p>\n{script}\n"));
    assert!(part.run(&[]).0);
    assert!(part.html().contains(script), "{}", part.html());
    let whole = Page::new(&format!("<body>\n<p>About D-64.</p></body>\n<!-- </body> -->{script}"));
    assert!(whole.run(&[]).0 && whole.html().contains(script));
    assert!(whole.html().contains("<!-- /bf-ids -->\n</body>\n<!--"), "{}", whole.html());
}

#[test]
fn an_id_written_with_a_character_reference_gets_its_tooltip() {
    let page = Page::new("<p>About N&#45;1.</p>");
    assert!(!page.run(&["--check"]).0);
    let (ok, said) = page.run(&[]);
    assert!(ok && page.run(&["--check"]).0, "{said}");
}

#[test]
fn an_id_in_an_attribute_is_noted_and_another_encoding_is_refused() {
    let (ok, said) = passes("<img alt=\"The plan of D-64\"><input placeholder='N-1'>");
    assert!(ok && said.contains("beside each: D-64, N-1"), "{said}");
    let page = Page::new("");
    fs::write(page.at("p.html"), b"<p>caf\xe9 D-64</p>").unwrap();
    for flags in [&["--check"][..], &[]] {
        let (ok, said) = page.run(flags);
        assert!(!ok && said.contains("Refused.") && said.contains("UTF-8"), "{said}");
        assert!(!said.contains("Traceback"), "{said}");
    }
}

#[test]
fn the_four_places_agree_on_which_ids_are_plain_words() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude");
    let rule = r"(?!(?:[A-Z]{1,3}-[0-9a-f]{6,}|(?:chg|fix)-.+|[a-z]+\..+|since-promises|lines-skipped)";
    for file in ["page/ids.py", "page/build.py", "page/template/tips.js", "panel/src/names.ts"] {
        let text = fs::read_to_string(root.join(file)).unwrap();
        assert!(text.contains(rule), "{file}");
    }
}

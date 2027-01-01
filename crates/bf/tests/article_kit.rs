//! The tool that puts the kit into an article, a page that a session writes itself (`harness/claude/page/article.py`).
//! The tests run the shipped script with python3. What the kit does in a browser is tried by `tools/light-verify/record/article.sh`.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn tool(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page").join(rel)
}

/// The data file of a gate as the engine writes it, with this text of the promise P-1.
fn gate(promise: &str) -> Value {
    sealed(json!({"title": "Gate plan", "version": 1, "sections": [{"name": "One", "items": [
        {"id": "P-1", "kind": "promise", "approve": true, "text": promise},
        {"id": "Q-1", "kind": "question", "text": "How long?", "options": "a) a day | b) a week"},
        {"id": "D-1", "kind": "decision", "text": "Kept </script><script>alert(1)</script>."}]}],
        "glossary": {"contract": "glossary/1", "ids": {"P-1": {"kind": "promise", "label": "Promise", "title": "One slot."}}},
        "press": {"gate": "design gate plan of shop, round 1", "note": "Note:", "promises": 1}}))
}

/// The data with the two sentences and the content that the engine writes for it.
fn sealed(mut d: Value) -> Value {
    d["press"] = json!({"gate": d["press"]["gate"], "note": "Note:", "promises": 1});
    let name = d["press"]["gate"].as_str().unwrap().to_string();
    let content = bf::util::sha256_hex(d.to_string().as_bytes())[..8].to_string();
    for what in ["approve", "reject"] {
        d["press"][what] = json!(format!("I {what} the {name}, content {content}."));
    }
    d["press"]["content"] = json!(content);
    d
}

struct Built {
    dir: tempfile::TempDir,
    ok: bool,
    said: String,
}

impl Built {
    fn html(&self) -> String {
        assert!(self.ok, "{}", self.said);
        fs::read_to_string(self.dir.path().join("out/page/index.html")).unwrap()
    }

    /// What the kit gets of the page and of the data file.
    fn kit(&self) -> Value {
        let html = self.html();
        let from = html.split_once("id=\"kit-data\">").unwrap().1;
        serde_json::from_str(from.split_once("</script>").unwrap().0).unwrap()
    }
}

/// What shows the rest of the data file, so that a page of one line leaves nothing out.
const REST: &str = "<div data-point=\"rest\"><p data-question=\"Q-1\">How long?</p><p data-promise=\"P-1\">Yours.</p></div><div data-kit=\"everything\"></div>";

fn build(body: &str, data: Option<&Value>) -> Built {
    let rest = if data.is_some() { REST } else { "" };
    let b = run(&format!("{body}\n{rest}"), data, &[]);
    assert!(!b.said.contains("leaves something out"), "{}", b.said);
    b
}

fn run(body: &str, data: Option<&Value>, flags: &[&str]) -> Built {
    run_beside(&[], body, data, flags)
}

/// The same with these files beside the article.
fn run_beside(files: &[(&str, &str)], body: &str, data: Option<&Value>, flags: &[&str]) -> Built {
    let dir = tempfile::tempdir().unwrap();
    let at = |n: &str| dir.path().join(n);
    for (name, text) in files {
        fs::write(at(name), text).unwrap();
    }
    fs::write(at("article.html"), format!("<title>Slots</title>\n{body}\n")).unwrap();
    let mut run = Command::new("python3");
    run.arg("-I").arg(tool("article.py")).arg(at("article.html"));
    if let Some(d) = data {
        fs::write(at("gate.json"), d.to_string()).unwrap();
        run.arg(at("gate.json"));
    }
    let o = run.args(flags).args(["--name", "page", "--out"]).arg(at("out")).output().expect("python3 runs");
    let said = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).to_string();
    Built { ok: o.status.success(), said, dir }
}

fn hash(body: &str, data: &Value) -> String {
    build(body, Some(data)).kit()["points"]["slots"].as_str().unwrap().to_string()
}

#[test]
fn an_article_keeps_its_own_words_and_gets_the_kit_with_the_words_of_the_data_file() {
    let body = "<style>button { color: teal }</style>\n<p data-point=\"slots\" data-promise=\"P-1\">One slot, P-1.</p>";
    let b = build(body, Some(&gate("One slot.")));
    let html = b.html();
    assert!(html.contains("<p data-point=\"slots\" data-promise=\"P-1\">One slot, P-1.</p>"));
    assert!(html.find("@layer bf-kit").unwrap() < html.find("color: teal").unwrap(), "the page's own rules come last");
    assert!(html.contains("id=\"bf-ids\""), "the ids have their tooltips");
    let kit = b.kit();
    assert_eq!(kit["sections"][0]["groups"][0]["items"][0]["text"], "One slot.");
    assert!(!html.contains("<script>alert(1)"), "no text of a record ends the data and runs");
    assert!(kit["sections"].to_string().contains("<script>alert(1)"), "and none is lost");
}

#[test]
fn beside_the_buttons_stands_what_a_yes_starts_or_the_line_of_the_gates_data() {
    let usual = "Starts the build: Claude builds what this page says";
    let own = "Nothing is built after your yes or your no: <b>the answer</b> ends it.";
    let body = "<p data-point=\"slot\" data-promise=\"P-1\">A time is given once.</p><div data-kit=\"everything\"></div><div data-kit=\"gate\"></div>";
    let line_of = |data: &Value| {
        let kit = build(body, Some(data)).kit();
        let article = kit["press"]["starts"].as_str().unwrap().to_string();
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("gate.json"), data.to_string()).unwrap();
        let o = Command::new("python3")
            .arg(tool("build.py"))
            .args(["gate.json", "--name", "g", "--out", "."])
            .current_dir(dir.path())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let page = fs::read_to_string(dir.path().join("g/data.json")).unwrap();
        let page: Value = serde_json::from_str(&page).unwrap();
        assert_eq!(page["yesStarts"], json!(article), "the page of the gate");
        article
    };
    // The buttons stand only where no question is open.
    let mut data = answered(gate("A slot is given once."));
    assert!(line_of(&data).starts_with(usual));
    data["strings"] = json!({"yesStartsDesign": own, "yesStartsFinal": "Another."});
    assert_eq!(line_of(&sealed(data.clone())), own);
    data["strings"] = json!({"yesStartsLook": own});
    assert!(line_of(&sealed(data)).starts_with(usual), "a line for another kind of gate");
}

#[test]
fn a_page_that_uses_nothing_of_the_kit_and_one_without_a_gate_are_built() {
    assert!(build("<p>Hello.</p>", None).ok);
    let b = build("<!doctype html><html><head></head><body><p data-point=\"a\">One<p data-point=\"b\">Two</body></html>", None);
    let html = b.html();
    assert_eq!(b.kit()["points"].as_object().unwrap().len(), 2, "a paragraph may leave its end out");
    assert!(html.trim_end().ends_with("</body></html>"), "the kit stands inside the page");
}

#[test]
fn nothing_of_the_kit_answers_a_gate_or_sends_where_no_question_is_answered() {
    let b = build("<p data-point=\"slots\">One.</p><div data-kit=\"everything\"></div>", Some(&gate("One slot.")));
    let html = b.html();
    let data = gate("One slot.");
    for word in ["approve", "reject", "content"] {
        assert!(!html.contains(data["press"][word].as_str().unwrap()), "{word}");
    }
    for word in ["bfSend", "const bfAnswers", "askDone\"", "sendToClaude", "use('comments')", "data-press"] {
        assert!(!html.contains(word), "{word}");
    }
    assert!(b.kit().get("press").is_none());
}

#[test]
fn an_article_that_looks_like_the_answer_to_a_gate_is_refused() {
    let data = gate("One slot.");
    let content = data["press"]["content"].as_str().unwrap();
    let cells = [
        ("the sentence in a script", "<script>const s = 'I approve the design gate plan of shop';</script>".to_string()),
        ("the sentence in character references", "<p>I &#97;pprove the\n design gate plan</p>".to_string()),
        ("the content alone", format!("<p data-x=\"{content}\">x</p>")),
        ("a button", "<button>\n <b>Approve</b> the plan</button>".to_string()),
        ("a button about the gate", "<button>Reject this plan</button>".to_string()),
        ("the full name of the gate", "<button>Approve the design gate plan of shop</button>".to_string()),
        ("its name and round", "<button>Approve plan, round 1</button>".to_string()),
        ("a round", "<button>Reject round 1</button>".to_string()),
        ("its intent", "<button>Approve shop</button>".to_string()),
        ("the plan of something", "<button>Approve the plan of the shop</button>".to_string()),
        ("a yes before it", "<button>Yes, approve the final gate now</button>".to_string()),
        ("a button that is switched off", "<button disabled>Approve</button>".to_string()),
        ("a link drawn as a button", "<a class=\"btn\" href=\"#x\">Approve</a><p id=\"x\">x</p>".to_string()),
        ("a button by its role", "<div role=\"button\">Reject</div>".to_string()),
        ("a button by its label", "<button aria-label=\"Approve\">\u{2713}</button>".to_string()),
        ("an input", "<input type=\"submit\" value=\"Send the approval\">".to_string()),
        ("a word of the kit", "<script type=\"application/json\" id=\"kit-words\">{\"read\": \"Approve\"}</script>".to_string()),
    ];
    for (about, body) in cells {
        let b = build(&body, Some(&data));
        assert!(!b.ok && b.said.contains("Refused.") && b.said.contains("Why:") && b.said.contains("Fix:"), "{about}: {}", b.said);
        assert!(!b.dir.path().join("out").exists(), "{about}: nothing is written after a refusal");
    }
    let fine = [
        "<p>You approve or reject the plan on <a href=\"https://example.com/gate\">the page of the gate</a>.</p>",
        "<label><input type=\"radio\" name=\"q\"> Reject the second booking</label>",
        "<label>Reject</label>",
        "<details><summary>Reject a booking twice: what happens</summary><p>x</p></details>",
        "<button disabled>Approve leave</button><button>Approve leave</button>",
        "<button>Approve shopping lists</button><button>Reject planned visits</button>",
    ];
    for body in fine {
        let b = build(body, Some(&data));
        assert!(b.ok, "{body}: {}", b.said);
    }
}

#[test]
fn a_mark_that_could_not_work_is_refused() {
    let data = gate("One slot.");
    let cells = [
        ("an id that no mark can have", "<p data-point=\"a b\">x</p>"),
        ("an empty id", "<p data-point>x</p>"),
        ("an id used twice", "<p data-point=\"a\">x</p><p data-point=\"a\">y</p>"),
        ("a point in a point", "<div data-point=\"a\"><p data-point=\"b\">x</p></div>"),
        ("a drawing as a point", "<svg data-point=\"a\"><text>x</text></svg>"),
        ("a part of a drawing as a point", "<svg><g data-point=\"a\"><text>x</text></g></svg>"),
        ("a point that is not closed", "<section><div data-point=\"a\">x</section>"),
        ("a promise that is not there", "<p data-promise=\"P-9\">x</p>"),
        ("an entry that is not there", "<p data-item=\"D-9\"></p>"),
        ("a question that is not there", "<p data-question=\"Q-9\">x</p>"),
        ("a place of no known name", "<p data-kit=\"menu\"></p>"),
        ("an unknown word", "<script type=\"application/json\" id=\"kit-words\">{\"nope\": \"x\"}</script>"),
        ("the built page again", "<script type=\"application/json\" id=\"kit-data\">{}</script>"),
    ];
    for (about, body) in cells {
        let b = build(body, Some(&data));
        assert!(!b.ok && b.said.contains("Refused.") && b.said.contains("Fix:"), "{about}: {}", b.said);
    }
    for body in ["<p data-promise=\"P-1\">x</p>", "<div data-kit=\"everything\"></div>"] {
        assert!(!build(body, None).ok, "with no data file: {body}");
    }
    let mut other = data.clone();
    other["sections"][0]["items"][0]["text"] = json!("Two slots.");
    assert!(!build("<p>x</p>", Some(&other)).ok, "a data file that was edited is not that of the gate");
}

#[test]
fn the_page_of_a_gate_is_not_overwritten_and_a_question_may_come_before_the_data() {
    let data = gate("One slot.");
    let dir = tempfile::tempdir().unwrap();
    let at = |n: &str| dir.path().join(n);
    fs::write(at("gate.json"), data.to_string()).unwrap();
    fs::write(at("article.html"), "<title>Slots</title><p>x</p>").unwrap();
    let run = |script: &str, args: &[&str]| {
        let o = Command::new("python3").arg("-I").arg(tool(script)).args(args).args(["--name", "plan", "--out", "out"]).current_dir(dir.path()).output().unwrap();
        (o.status.success(), String::from_utf8_lossy(&o.stderr).to_string())
    };
    assert!(run("build.py", &["gate.json"]).0);
    let page = fs::read(at("out/plan/index.html")).unwrap();
    let (ok, said) = run("article.py", &["article.html"]);
    assert!(!ok && said.contains("Refused.") && said.contains("--name"), "{said}");
    assert_eq!(fs::read(at("out/plan/index.html")).unwrap(), page);
    assert!(build("<p data-question=\"Q-9\">x</p>", None).ok);
}

#[test]
fn the_look_goes_before_the_first_style_that_the_page_uses() {
    let html = build("<template><style>i { color: red }</style></template><style>b { color: teal }</style>", None).html();
    let layer = html.find("@layer bf-kit").unwrap();
    assert!(html.find("</template>").unwrap() < layer && layer < html.find("teal").unwrap());
}

#[test]
fn a_point_comes_back_when_what_it_says_or_rests_on_changes_and_only_then() {
    let data = gate("One slot.");
    let body = "<p data-point=\"slots\" data-promise=\"P-1\">One slot <img src=\"data:image/png;base64,AA\" alt=\"A\"></p>";
    let first = hash(body, &data);
    let same = [
        ("another place and look", "<h2>New</h2><section><p class=\"x\" data-point=\"slots\" style=\"color:red\" data-promise=\"P-1\">One  <b>slot</b>\n<img alt=\"A\" src=\"data:image/png;base64,AA\"></p></section>"),
        ("words that are struck out", "<p data-point=\"slots\" data-promise=\"P-1\"><del>Two</del> <ins>One</ins> slot <img src=\"data:image/png;base64,AA\" alt=\"A\"></p>"),
    ];
    for (about, body) in same {
        assert_eq!(hash(body, &data), first, "{about}");
    }
    let other = [
        ("a word", body.replace("One", "Two")),
        ("a picture", body.replace("AA", "BB")),
        ("a promise it no longer rests on", body.replace(" data-promise=\"P-1\"", "")),
        ("one more entry", body.replace("One slot", "One slot <span data-item=\"D-1\"></span>")),
    ];
    for (about, body) in other {
        assert_ne!(hash(&body, &data), first, "{about}");
    }
    assert_ne!(hash(body, &gate("One slot for each.")), first, "the words of the promise under an unchanged sentence");
}

#[test]
fn a_page_that_leaves_out_what_a_yes_covers_or_closes_is_refused() {
    let list = json!({"name": bf::strings::t("flowcmd.page.open.title", &[]), "items": [{"id": "D-7", "kind": "decision", "text": "Kept short."}]});
    let mut data = gate("One slot.");
    data["sections"].as_array_mut().unwrap().insert(0, list);
    let data = sealed(data);
    let promise = "<p data-point=\"a\" data-promise=\"P-1\">One.</p>";
    let question = "<p data-point=\"b\" data-question=\"Q-1\">How long?</p>";
    let entry = "<p data-item=\"D-7\"></p>";
    let refused = |body: &str, id: &str| {
        let b = run(body, Some(&data), &[]);
        assert!(!b.ok && b.said.contains(&format!("({id})")), "{id}: {}", b.said);
        assert!(!b.dir.path().join("out").exists());
    };
    let all = "<div data-kit=\"everything\"></div>";
    assert!(run(&[promise, question, entry, all].concat(), Some(&data), &[]).ok);
    let b = run(&[promise, question, entry].concat(), Some(&data), &[]);
    assert!(!b.ok && b.said.contains("(data-kit=\"everything\")") && !b.said.contains("D-1"), "D-1 is no entry of the open list: {}", b.said);
    assert!(run(&[promise, question, "<div data-kit=\"everything\"></div>"].concat(), Some(&data), &[]).ok);
    refused(&[promise, question].concat(), "D-7");
    refused(&[question, entry].concat(), "P-1");
    refused(&[promise, entry].concat(), "Q-1");
    let loose = "<p data-promise=\"P-1\">One.</p><div data-kit=\"everything\"></div>";
    refused(&[question, loose].concat(), "P-1");

    let draft = run(promise, Some(&data), &["--draft"]);
    assert!(draft.ok && draft.said.contains("D-7") && draft.said.contains("Q-1"), "{}", draft.said);
    let out = draft.dir.path().join("out/page");
    assert!(out.join("preview.html").is_file() && !out.join("index.html").exists() && !out.join("manifest.json").exists());
}

#[test]
fn the_manifest_names_the_page_the_data_and_what_each_point_rests_on() {
    let data = gate("One slot.");
    let b = build("<h2>Slots</h2><p data-point=\"slots\" data-promise=\"P-1\">One <del>or two</del> for each.</p>", Some(&data));
    let html = b.html();
    let read = |n: &str| fs::read(b.dir.path().join(n)).unwrap();
    let m: Value = serde_json::from_slice(&read("out/page/manifest.json")).unwrap();
    assert_eq!(m["page_hash"], json!(bf::util::sha256_hex(html.as_bytes())));
    assert_eq!(m["page_data_hash"], json!(bf::util::sha256_hex(&read("gate.json"))));
    assert_eq!(m["gate"], data["press"]["gate"]);
    let p = &m["points"][0];
    assert_eq!((&p["id"], &p["text"], &p["promises"]), (&json!("slots"), &json!("One for each."), &json!(["P-1"])));
    assert_eq!(p["h"], b.kit()["points"]["slots"], "the read marks and the manifest use one hash");
    let without = build("<p data-point=\"slots\">One.</p>", None);
    assert!(without.ok && !without.dir.path().join("out/page/manifest.json").exists(), "checked against nothing");
}

#[test]
fn a_dead_link_a_load_from_outside_and_a_typed_promise_are_refused() {
    let data = gate("No two people can ever book the same slot.");
    let cells = [
        ("a dead link", "<a href=\"#nowhere\">x</a>"),
        ("a script", "<script src=\"https://example.com/a.js\"></script>"),
        ("a file beside it", "<img src=\"logo.png\" alt=\"x\">"),
        ("one of several sizes", "<img src=\"data:image/png;base64,AA\" srcset=\"data:image/png;base64,AA 1x, //example.com/b.png 2x\" alt=\"x\">"),
        ("a style sheet", "<link rel=stylesheet href=\"https://example.com/a.css\">"),
        ("a font in a style", "<style>@font-face { src: url( 'https://example.com/a.woff2') }</style>"),
        ("an import", "<style>@import \"https://example.com/a.css\";</style>"),
        ("a style of one element", "<p style=\"background:url(//example.com/a.png)\">x</p>"),
        ("a frame", "<iframe src=\"https://example.com\"></iframe>"),
        ("a load inside a frame", "<iframe srcdoc=\"&lt;img src='https://example.com/a.png'>\"></iframe>"),
        ("a button inside a frame", "<iframe srcdoc=\"&lt;button>Approve&lt;/button>\"></iframe>"),
        ("a base", "<base href=\"/\">"),
        ("pictures of image-set", "<style>p { background: image-set(\"https://example.com/a.png\" 1x) }</style>"),
        ("an escaped address", r"<style>p { background: \75rl(https://example.com/a.png) }</style>"),
        ("a fill in a drawing", "<svg><rect fill=\"url(https://example.com/a.svg#x)\"/></svg>"),
        ("a drawing that uses another", "<svg><pattern href=\"https://example.com/a.svg#x\"/></svg>"),
        ("the pictures of a link", "<link rel=\"preload\" as=\"image\" imagesrcset=\"https://example.com/a.png 1x\">"),
        ("the ground of a table", "<table background=\"https://example.com/a.png\"><tr><td>x</td></tr></table>"),
        ("a set with no blank", "<img srcset=\"data:image/png;base64,AA 1x,https://example.com/b.png 2x\" alt=\"x\">"),
        ("a typed promise", "<p data-promise=\"P-1\">So: no two people can ever <b>book</b> the same slot!</p>"),
        ("a typed promise far from its mark", "<div><span>No two people can ever book</span> the same slot.</div>"),
        ("old words in a quotation in it", "<p data-promise=\"P-1\">We say <q>two people may book</q> now.</p>"),
        ("a quotation that is the mark", "<blockquote data-promise=\"P-1\">Two people may book.</blockquote>"),
        ("words in the place of an entry", "<div data-item=\"P-1\">Two may book.</div>"),
    ];
    for (about, body) in cells {
        let b = build(body, Some(&data));
        assert!(!b.ok && b.said.contains("Refused.") && b.said.contains("Fix:"), "{about}: {}", b.said);
    }
    let fine = "<a href=\"#rest\">a point</a><a href=\"#h\">x</a><h2 id=\"h\">x</h2><a href=\"https://example.com\">out</a><svg><defs><path id=\"p\"/></defs><use href=\"#p\"/></svg>\
        <style>p { background: url(data:image/png;base64,AA); mask: url(#p); content: \"\\2022\" } @namespace svg url(http://www.w3.org/2000/svg);</style><p data-promise=\"P-1\">Nobody shares a slot.</p>";
    let b = build(fine, Some(&data));
    assert!(b.ok, "{}", b.said);
}

#[test]
fn a_near_copy_of_a_promise_is_named_and_not_refused() {
    let data = gate("No two people can ever book the same slot.");
    let near = "<p data-promise=\"P-1\">Slots are safe.</p><blockquote>No three people can ever book the same slot.</blockquote>";
    let b = build(near, Some(&data));
    assert!(b.ok && b.said.contains("nearly says P-1") && b.said.contains("No three people"), "{}", b.said);
    for (what, place, read) in [
        ("data-title", "<p data-point=\"a\" data-title=\"@\">x</p>", true),
        ("data-part", "<section data-part=\"@\">x</section>", true),
        ("the title of the page", "<title>@</title>", true),
        ("title", "<p title=\"@\">x</p>", true),
        ("alt", "<img src=\"data:image/png;base64,AA\" alt=\"@\">", true),
        ("aria-label", "<p aria-label=\"@\">x</p>", true),
        ("placeholder", "<input placeholder=\"@\">", true),
        ("value", "<input value=\"@\">", true),
        ("the name of a drawing", "<svg><title>@</title></svg>", true),
        ("an attribute that nobody reads", "<p data-x=\"@\">x</p>", false),
    ] {
        let b = build(&place.replace('@', "No two people can ever book the same slot."), Some(&data));
        assert_eq!(!b.ok && b.said.contains("exact words of P-1"), read, "{what}: {}", b.said);
        let b = build(&place.replace('@', "No three people can ever book the same slot."), Some(&data));
        assert!(b.ok && b.said.contains("nearly says P-1") == read, "{what}: {}", b.said);
        assert!(build(&place.replace('@', "Whoever comes first gets it."), Some(&data)).ok, "{what}");
    }
    let own = build("<p>Whoever comes first gets it.</p>", Some(&data));
    assert!(own.ok && !own.said.contains("nearly"), "{}", own.said);
}

#[test]
fn what_the_reader_does_not_get_is_not_counted() {
    let data = gate("One slot.");
    let point = "<div data-point=\"a\"><p data-promise=\"P-1\">One.</p><p data-question=\"Q-1\">How long?</p></div>";
    let all = "<div data-kit=\"everything\"></div>";
    assert!(run(&[point, all].concat(), Some(&data), &[]).ok);
    let cells = [
        ("in a template", format!("<template>{point}{all}</template>"), "P-1"),
        ("for a browser without scripts", format!("<noscript>{point}{all}</noscript>"), "P-1"),
        ("struck out", format!("{}{all}", point.replace("<p data-promise=\"P-1\">One.</p>", "<p>x <del data-promise=\"P-1\">One.</del></p>")), "P-1"),
        ("a promise on nothing", format!("{}{all}", point.replace("One.", " ")), "P-1"),
        ("a question on nothing", format!("{}{all}", point.replace("How long?", "")), "Q-1"),
        ("the fold in a template", format!("{point}<template>{all}</template>"), "D-1"),
    ];
    for (about, body, id) in cells {
        let b = run(&body, Some(&data), &[]);
        assert!(!b.ok && b.said.contains("leaves something out") && b.said.contains(id), "{about}: {}", b.said);
        let blank = about.contains("nothing") || about == "struck out";
        assert_eq!(b.said.contains("no words in it"), blank, "{about}: {}", b.said);
        assert!(!blank || !b.said.contains("no point is tied to") && !b.said.contains("stand in no point"), "{about}: {}", b.said);
    }
    let filled = format!("{}{all}", point.replace("<p data-question=\"Q-1\">How long?</p>", "<p data-question=\"Q-1\" data-item=\"Q-1\"></p>"));
    assert!(run(&filled, Some(&data), &[]).ok, "an entry is filled from the data");
}

#[test]
fn a_question_without_options_is_asked_too() {
    let mut data = gate("One slot.");
    data["sections"][0]["items"][1] = json!({"id": "Q-1", "kind": "question", "text": "What is it called?"});
    let body = "<p data-point=\"a\" data-promise=\"P-1\">One.</p><div data-kit=\"everything\"></div>";
    let b = run(body, Some(&sealed(data)), &[]);
    assert!(!b.ok && b.said.contains("(Q-1)"), "{}", b.said);
}

#[test]
fn whatever_it_is_given_the_tool_answers_and_never_breaks_off() {
    let refused = |b: &Built, about: &str| {
        assert!(!b.ok && b.said.contains("Refused.") && b.said.contains("Fix:"), "{about}: {}", b.said);
        assert!(!b.said.contains("Traceback") && !b.said.contains("fault of the tool"), "{about}: {}", b.said);
    };
    refused(&run(&"<div>".repeat(3000), None, &[]), "a page nested very deep");
    let deep: Value = json!({"sections": 7});
    for (about, d) in [
        ("a number for the sections", deep),
        ("a list", json!([1, 2])),
        ("a text for an item", json!({"title": "x", "sections": [{"name": "a", "items": ["x"]}]})),
        ("groups of another kind", json!({"title": "x", "sections": [{"name": "a", "groups": [3]}]})),
        ("no text for the title", json!({"title": 5, "sections": []})),
        ("a glossary of another kind", {
            let mut d = gate("One slot.");
            d["glossary"]["ids"]["P-1"]["also"] = json!(4);
            sealed(d)
        }),
    ] {
        refused(&run("<p>x</p>", Some(&d), &[]), about);
    }
    let dir = tempfile::tempdir().unwrap();
    let at = |n: &str| dir.path().join(n);
    fs::write(at("article.html"), "<title>x</title><p>x</p>").unwrap();
    fs::write(at("deep.json"), "[".repeat(200_000)).unwrap();
    fs::write(at("file"), "x").unwrap();
    for (about, args) in [
        ("a file for the folder", vec!["article.html", "--out", "file"]),
        ("data nested very deep", vec!["article.html", "deep.json", "--out", "out"]),
        ("a glossary nested very deep", vec!["article.html", "--glossary", "deep.json", "--out", "out"]),
        ("a folder for the article", vec![".", "--out", "out"]),
    ] {
        let o = Command::new("python3").arg("-I").arg(tool("article.py")).args(args).args(["--name", "page"]).current_dir(dir.path()).output().unwrap();
        let said = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).to_string();
        assert!(!o.status.success() && said.contains("Refused.") && !said.contains("Traceback") && !said.contains("fault of the tool"), "{about}: {said}");
    }
}

#[test]
fn the_points_with_the_most_promises_are_named() {
    let mut data = gate("One slot.");
    let items = data["sections"][0]["items"].as_array_mut().unwrap();
    items.extend((2..6).map(|n| json!({"id": format!("P-{n}"), "kind": "promise", "approve": true, "text": "x"})));
    let b = build("<p data-point=\"many\" data-promise=\"P-1 P-2 P-3 P-4 P-5\">x</p>", Some(&sealed(data)));
    assert!(b.ok && b.said.contains("many 5"), "{}", b.said);
}

#[test]
fn the_two_lists_of_what_parts_words_are_one() {
    let read = |f: &str, from: &str, to: &str| -> Vec<String> {
        let text = fs::read_to_string(tool(f)).unwrap();
        let list = text.split_once(from).unwrap().1.split_once(to).unwrap().0;
        let mut tags: Vec<String> = list.split([' ', ',', '\'', '\n']).filter(|x| !x.is_empty()).map(String::from).collect();
        tags.sort();
        tags
    };
    assert_eq!(read("article.py", "BLOCK_TAGS = {", "}"), read("template/kit.js", "BLOCKS = new Set('", "'"));
}

/// A page that answers the question of the data file, with this beside it.
fn asking(more: &str) -> String {
    format!(
        "<div data-point=\"a\"><p data-promise=\"P-1\">One.</p><div data-question=\"Q-1\"><p>We keep it for a while.</p><div data-kit=\"answer\"></div></div></div>\
         <div data-kit=\"done\"></div><div data-kit=\"everything\"></div>{more}"
    )
}

#[test]
fn a_question_is_answered_with_the_words_of_the_data_file_and_of_the_question_page() {
    let data = gate("One slot.");
    let b = run(&asking(""), Some(&data), &[]);
    let html = b.html();
    assert!(b.said.contains("\"comments\": {}") && b.said.contains("Q-1"), "{}", b.said);
    for part in ["template/send.js", "template/answers.js"] {
        assert!(html.contains(&fs::read_to_string(tool(part)).unwrap()), "{part} is the file of the question page");
    }
    let words: Value = serde_json::from_str(&fs::read_to_string(tool("template/questions.json")).unwrap()).unwrap();
    let kit = b.kit();
    for word in ["sendHead", "sendPart", "sendTyped", "sendMore", "sendNoPick", "sendOpen", "sendAll"] {
        assert_eq!(kit["send"][word], words[word], "{word}");
    }
    assert_eq!(kit["words"]["askDone"], words["done"]);
    assert!(kit.get("press").is_none() && !html.contains("data-press"));
    for word in ["approve", "reject", "content"] {
        assert!(!html.contains(data["press"][word].as_str().unwrap()), "{word}");
    }
    let m: Value = serde_json::from_slice(&fs::read(b.dir.path().join("out/page/manifest.json")).unwrap()).unwrap();
    assert_eq!(m["answered"], json!(["Q-1"]));

    assert!(b.said.contains("no option is marked as your pick in Q-1") && b.said.contains("second call"), "{}", b.said);
    // The second is how the engine hands over options that stand one on each line.
    for options in ["a) a day | b) a week (recommended) [my pick]", " | a) a day | b) a week (recommended) [my pick]"] {
        let mut other = gate("One slot.");
        other["sections"][0]["items"][1]["options"] = json!(options);
        let b = run(&asking(""), Some(&sealed(other)), &[]);
        assert!(b.ok && !b.said.contains("no option is marked"), "{}", b.said);
        let items = b.kit()["sections"][0]["groups"][0]["items"][1]["options"].clone();
        assert_eq!(items, json!([{"key": "a", "text": "a day"}, {"key": "b", "text": "a week (recommended)", "pick": true}]), "{options}");
    }

    let alone = "<div data-point=\"a\"><p data-promise=\"P-1\">One.</p><div data-question=\"Q-1\" data-kit=\"answer\"></div></div><div data-kit=\"bar\"></div><div data-kit=\"everything\"></div>";
    let b = run(alone, Some(&data), &[]);
    assert!(b.ok, "the bar has Done, and the question needs no words of the page: {}", b.said);
    let other = asking("<script type=\"application/json\" id=\"kit-words\">{\"askDone\": \"Fertig\"}</script>");
    assert_eq!(run(&other, Some(&data), &[]).kit()["words"]["askDone"], "Fertig");
}

fn refused(body: &str, data: Option<&Value>, about: &str) -> String {
    let b = run(body, data, &[]);
    assert!(!b.ok && b.said.contains("Refused.") && b.said.contains("Why:") && b.said.contains("Fix:"), "{about}: {}", b.said);
    assert!(!b.said.contains("fault of the tool") && !b.dir.path().join("out").exists(), "{about}: {}", b.said);
    b.said
}

#[test]
fn a_place_for_an_answer_that_could_not_work_is_refused() {
    let data = gate("One slot.");
    let page = asking("");
    let answer = "<div data-kit=\"answer\"></div>";
    let cells = [
        ("no question", page.replace(" data-question=\"Q-1\"", ""), "no question"),
        ("two questions", page.replace("data-question=\"Q-1\"", "data-question=\"Q-1 D-1\""), "2 questions"),
        ("a promise", page.replace("data-question=\"Q-1\"", "data-question=\"P-1\""), "asks nothing"),
        ("a decision", page.replace("data-question=\"Q-1\"", "data-question=\"D-1\""), "asks nothing"),
        ("one question twice", page.replace(answer, &answer.repeat(2)), "two places"),
        ("words in it", page.replace(answer, "<div data-kit=\"answer\">Pick</div>"), "holds something already"),
        ("words in Done", page.replace("\"done\">", "\"done\"><b>Approve</b>"), "holds something already"),
        ("on a button", page.replace(answer, "<button data-kit=\"answer\"></button>"), "<button>"),
        ("in a link", page.replace(answer, &format!("<a href=\"#a\">{answer}</a>")), "<a>"),
        ("no Done", page.replace("<div data-kit=\"done\"></div>", ""), "no Done"),
        ("a Done alone", page.replace(answer, ""), "nothing to send"),
        ("a word that Done sends", asking("<script type=\"application/json\" id=\"kit-words\">{\"sendHead\": \"x\"}</script>"), "sendHead"),
        ("the same under the name of a word", asking("<script type=\"application/json\" id=\"kit-words\">{\"askSendHead\": \"x\"}</script>"), "askSendHead"),
        ("a Done that says Approve", asking("<script type=\"application/json\" id=\"kit-words\">{\"askDone\": \"Approve\"}</script>"), "Approve"),
    ];
    for (about, body, word) in cells {
        let said = refused(&body, Some(&data), about);
        assert!(said.contains(word), "{about}: {said}");
    }
    refused("<div data-question=\"Q-1\"><div data-kit=\"answer\"></div></div><div data-kit=\"done\"></div>", None, "with no data file");
}

#[test]
fn a_question_about_the_gate_is_not_answered_on_an_article() {
    let with = |change: &dyn Fn(&mut Value)| {
        let mut d = gate("One slot.");
        change(&mut d);
        sealed(d)
    };
    let question = |d: &mut Value, k: &str, v: Value| d["sections"][0]["items"][1][k] = v;
    let named = |d: &mut Value| d["glossary"]["ids"]["plan"] = json!({"kind": "gate", "label": "Gate", "title": "The plan."});
    for (about, data) in [
        ("an option that approves", with(&|d| question(d, "options", json!("a) Approve the plan | b) a week")))),
        ("an option with the name of the gate", with(&|d| question(d, "options", json!("a) reject shop | b) a week")))),
        ("a question that names the gate", with(&|d| { named(d); question(d, "text", json!("Is gate plan ready?")) })),
        ("a gate", with(&|d| question(d, "kind", json!("gate")))),
        ("options with one letter", with(&|d| question(d, "options", json!([{"key": "a", "text": "x"}, {"key": "A", "text": "y"}])))),
        ("a pick in a form that is not read", with(&|d| question(d, "options", json!("a) a day (my pick) | b) a week")))),
        ("a pick that is preferred", with(&|d| question(d, "options", json!("a) a day | b) a week [preferred]")))),
        ("options parted by commas", with(&|d| question(d, "options", json!("a) a day, b) a week")))),
        ("letters with a point", with(&|d| question(d, "options", json!("a. a day | b. a week")))),
        ("a pick by another word", with(&|d| question(d, "options", json!("a) a day | b) a week [recommended]")))),
        ("a bar before the first option", with(&|d| question(d, "options", json!("| a) a day | b) a week")))),
        ("a bar behind the last option", with(&|d| question(d, "options", json!("a) a day | b) a week |")))),
        ("a letter with a line in it", with(&|d| question(d, "options", json!([{"key": "a\nb", "text": "x"}])))),
    ] {
        refused(&asking(""), Some(&data), about);
    }
    assert!(run(&asking(""), Some(&with(&|d| question(d, "options", json!("a) Approve leave by hand | b) a week")))), &[]).ok);
}

/// The kit takes its data from the script that the tool wrote. An element that a browser sees and this tool reads as text cannot stand for it.
#[test]
fn nothing_of_the_page_stands_for_the_data_of_the_kit() {
    let data = gate("One slot.");
    for hidden in [
        "<svg><style><div id=\"kit-data\" hidden>{}</div></style></svg>",
        "<svg><title><div id=kit-data hidden>{}</div></title></svg>",
        "<noscript><p title=\"</noscript><div id='kit-data' hidden>{}</div>\"></p></noscript>",
        "<!--><div id=\"kit&#45;data\" hidden>{}</div>-->",
    ] {
        assert!(refused(&asking(hidden), Some(&data), hidden).contains("holds the kit already"));
    }
    for (stops, word) in [
        ("<img name=\"currentScript\" src=\"data:image/png;base64,AA\" alt=\"x\">", "currentScript"), ("<img name=querySelectorAll alt=x>", "querySelectorAll"),
        ("<object id=\"body\"></object>", "body"), ("<!-- the end", "left open"), ("<style>p {}", "left open"), ("<textarea>", "left open"), ("<svg><g>", "<svg>"),
        ("<template><p>x</p>", "<template>"), 
    ] {
        let said = refused(&format!("{REST}{stops}"), Some(&data), stops);
        assert!(said.contains(word), "{stops}: {said}");
    }
    let b = run(&format!("{REST}<p title=\"x>"), Some(&data), &[]);
    assert!(b.said.contains("a quotation with no end"), "{}", b.said);
    for honest in [
        "<svg/>", "<svg viewBox=\"0 0 1 1\"/>", "<!-- the <style> and the <svg> go here -->", "<p title=\"<!--\">x</p>", "<script>let a = '<!--';</script>",
        "<script>document.title = '<svg' + '>';</script>", "<p>x<p>y<ul><li>z",
    ] {
        let b = run(&format!("{REST}{honest}"), Some(&data), &[]);
        assert!(b.ok && !b.said.contains("no end"), "{honest}: {}", b.said);
    }
    assert!(build("<p id=\"body\">x</p><img name=\"desk\" alt=\"x\"><!-- a note --><svg><title>x</title></svg><p>1 < 2, a < b</p>", Some(&data)).ok);
    let js = fs::read_to_string(tool("template/kit.js")).unwrap();
    assert!(js.contains("me.previousElementSibling") && !js.contains("getElementById('kit-data')"));
}

/// What Done sends counts as the words of the human, so nothing of the page may run beside it.
#[test]
fn a_page_that_answers_questions_runs_nothing_of_its_own() {
    let data = gate("One slot.");
    for (about, more) in [
        ("a script", "<script>x()</script>"),
        ("a module", "<SCRIPT type=module>x()</SCRIPT>"),
        ("a script of a drawing", "<svg><script>x()</script></svg>"),
        ("a script with a prefix", "<svg><svg:script>x()</svg:script></svg>"),
        ("a handler", "<img src=\"data:image/png;base64,AA\" alt=\"x\" onerror=\"x()\">"),
        ("a handler with no blank before it", "<img alt=\"x\"onerror=x()>"),
        ("a handler behind a slash", "<svg/onload=x()></svg>"),
        ("a handler behind a sign in a text", "<img title=\">\" onerror=x()>"),
        ("a handler that a comment hides from this tool", "<!--><img title='>' onerror=x()>-->"),
        ("a handler in the style of a drawing", "<svg><style><img title='>' onerror=x()></style></svg>"),
        ("a handler behind a noscript in a text", "<noscript><p title=\"</noscript><img title='>' onerror=x()>\"></p></noscript>"),
        ("an address that runs", "<a href=\" java&#115;cript:x()\">x</a>"),
        ("an address that a drawing sets", "<svg><a><animate attributeName=\"href\" values=\"#a;javascript:x()\"/><text>x</text></a></svg>"),
        ("a page in the page", "<iframe srcdoc=\"<p>x</p>\"></iframe>"),
        ("a page as data", "<iframe src=\"data:text/html,x\"></iframe>"),
        ("an object", "<object data=\"data:text/html,x\"></object>"),
        ("a form", "<form><button>Next</button></form>"),
        ("a button that submits elsewhere", "<button formaction=\"https://example.com\">Next</button>"),
        ("a link that tells", "<a href=\"#a\" ping=\"https://example.com\">x</a>"),
        ("a radio button of the same name", "<input type=\"radio\" name=\"bf-q-Q-1\">"),
        ("a second Done", "<button>Done.</button>"),
    ] {
        refused(&asking(more), Some(&data), about);
    }
    let free = "<style>.bf-opt { border-radius: 0 } p::before { content: \"\\2022\" }</style><p>onclick = x, <code>&lt;script></code>, 1 < 2</p><button data-promise=\"P-1\">The words</button>";
    let b = run(&asking(free), Some(&data), &[]);
    assert!(b.ok, "{}", b.said);
    let script = "<script>document.title = 'x'</script>";
    assert!(build(script, Some(&data)).ok, "a page that sends nothing may have a script");
    for sends in ["<script>c.sendToClaude({})</script>", "<svg><style><script>c.sendToClaude({})</script></style></svg>", "<p onclick=\"c.sendToClaude({})\">x</p>",
        "<script><!--<script></script> c.sendToClaude({}) --></script>", "<script><!--<script></script></script> c.sendToClaude({}) --></script>",
        "<script src=\"data:text/javascript,x()\"></script>", "<script type=module src=' DA&#9;TA:text/javascript;base64,eCgp'></script>",
        "<svg><script href=\"data:text/javascript,x()\"/></svg>", "<svg><script xlink:href=\"data:text/javascript,x()\"></script></svg>",
        "<a href=\"java&#9;script:c.sendTo&#10;Claude({})\">x</a>", "<a href=\"javascript:c.send%54oClaude({})\">x</a>", "<iframe srcdoc=\"<script>parent.c.sendToClaude({})</script>\"></iframe>"] {
        refused(&format!("{REST}{sends}"), Some(&data), sends);
    }
    assert!(run(&asking("<p>The page calls <code>sendToClaude</code> once.</p>"), Some(&data), &[]).ok, "a word in a sentence is no script");
}

#[test]
fn a_style_that_writes_the_answer_to_a_gate_is_refused() {
    let data = gate("One slot.");
    for (about, body) in [
        ("on a control of the kit", "<style>.bf-btn::after { content: \"Approve\" }</style>"),
        ("in pieces", "<style>.bf-btn::after { content: 'Appr' \"ove\" }</style>"),
        ("with an escape", r"<style>p::after { content: '\41pprove the plan' }</style>"),
        ("the sentence", r"<style>p::after { content: '\49  approve the design gate plan' }</style>"),
    ] {
        let b = build(body, Some(&data));
        assert!(!b.ok && b.said.contains("A style of the article"), "{about}: {}", b.said);
    }
    assert!(build("<style>p::after { content: 'Approve leave' }</style>", Some(&data)).ok);
}

/// The data with an answer to its question.
fn answered(mut d: Value) -> Value {
    d["sections"][0]["items"][1]["facts"] = json!([{"k": "answer", "value": "a day"}]);
    sealed(d)
}

const GATE: &str = "<div data-kit=\"gate\"></div>";

#[test]
fn an_article_with_the_buttons_of_a_gate_holds_no_open_question() {
    let with = |items: &[Value]| {
        let mut d = answered(gate("One slot."));
        d["sections"][0]["items"].as_array_mut().unwrap().extend(items.iter().cloned());
        sealed(d)
    };
    let page = |ids: &str| format!("{REST}{GATE}<p data-point=\"more\" data-question=\"{ids}\">And this.</p>");
    let plain = format!("{REST}{GATE}");
    let b = run(&plain, Some(&answered(gate("One slot."))), &[]);
    assert_eq!(b.kit()["stands"]["Q-1"], json!({"asks": true, "answer": "a day"}));
    let open = [
        json!({"id": "Q-2", "kind": "Question", "text": "What is it called?"}),
        json!({"id": "C-1", "kind": "choice", "text": "One file.", "options": "a) one | b) many [my pick]"}),
        json!({"id": "W-1", "kind": "contradiction", "text": "D-1 and D-2 differ."}),
    ];
    let said = refused(&page("Q-2 C-1"), Some(&with(&open)), "three open ones");
    for word in ["3 of its questions", "Q-2 \"What is it called?", "C-1", "W-1 \"D-1 and D-2", "Ask first", "open the gate again"] {
        assert!(said.contains(word), "{word}: {said}");
    }
    // Without the buttons the same page is an explanation, and it may ask.
    let b = run(&page("Q-2 C-1").replace(GATE, ""), Some(&with(&open)), &[]);
    assert!(b.ok, "{}", b.said);
    let draft = run(&page("Q-2 C-1"), Some(&with(&open)), &["--draft"]);
    assert!(draft.ok && draft.said.contains("open: Q-2"), "{}", draft.said);
    let settled = [
        json!({"id": "Q-2", "kind": "question", "text": "What is it called?", "facts": [{"k": "answer", "value": "Slots"}]}),
        json!({"id": "W-1", "kind": "contradiction", "text": "D-1 and D-2 differ.", "facts": [{"k": "picked", "value": "D-1"}]}),
    ];
    let b = run(&page("Q-2"), Some(&with(&settled)), &[]);
    assert!(b.ok, "{}", b.said);
    // What the engine folds away is settled, and its own list is no question.
    let mut d = answered(gate("One slot."));
    let list = d["sections"].as_array_mut().unwrap();
    list.insert(0, json!({"name": bf::strings::t("flowcmd.page.open.title", &[]), "items": [{"id": "RP-1", "kind": "rule", "text": "Every list ends.", "options": "a) keep | b) drop"}]}));
    // So is a contradiction on the page data of a moved run: an engine up to v0.1.5 put it before the list, with the
    // proposal that a yes takes.
    list.insert(0, json!({"name": "Contradictions", "items": [{"id": "W-2", "kind": "contradiction", "text": "D-1 and D-2 differ. Proposed: D-2."}]}));
    list.push(json!({"name": "The later text holds (1)", "folded": true, "items": [open[2]]}));
    let b = run(&plain, Some(&sealed(d)), &[]);
    assert_eq!(b.kit()["stands"]["W-2"], json!({"taken": true}));
    let place = asking(GATE);
    for data in [gate("One slot."), answered(gate("One slot."))] {
        assert!(refused(&place, Some(&data), "a place for an answer").contains("data-kit=\"answer\""));
    }
}

#[test]
fn an_article_can_turn_only_unread_off_and_not_on() {
    let bar = |more: &str| format!("<p data-point=\"a\">x</p><div data-kit=\"bar\" {more}></div>");
    for more in ["", "data-unread-only", "data-unread-only=\"off\""] {
        assert!(run(&bar(more), None, &[]).ok, "{more}");
    }
    assert!(refused(&bar("data-unread-only=\"on\""), None, "on").contains("can only turn that off"));
}

const TRY: &str = "<div data-point=\"try\"><div data-kit=\"example\" data-file=\"try.html\" title=\"Two take one slot\"></div></div>";

/// An example runs in a frame that the kit makes, so the page that takes answers still holds no script of the article.
#[test]
fn an_example_to_try_stands_beside_answers_in_a_frame_of_its_own() {
    let data = gate("One slot.");
    let example = "<!doctype html><title>x</title><button onclick=\"n++\">Take</button><a href=\"#end\">End</a><p id=\"end\"></p><script>let n = 0;</script>";
    let make = |text: &str| run_beside(&[("try.html", text)], &asking(TRY), Some(&data), &[]);
    let b = make(example);
    let kit = b.kit();
    let held = kit["examples"]["try.html"].as_str().unwrap();
    let head = held.strip_suffix(example).expect("the file goes in as it is");
    assert!(head.contains("default-src 'none'") && !head.contains("<base"), "{head}");
    assert!(!b.html().contains("let n = 0;</script>"), "it is data and no script of the page");
    assert!(b.said.contains("1 example to try"), "{}", b.said);
    let js = fs::read_to_string(tool("template/kit.js")).unwrap();
    let sandbox: Vec<&str> = js.split("'sandbox', ").skip(1).map(|x| x.split(')').next().unwrap()).collect();
    assert_eq!(sandbox, ["'allow-scripts'"]);
    let with_buttons = format!("{REST}{TRY}<div data-kit=\"gate\"></div>");
    let b_gate = run_beside(&[("try.html", example)], &with_buttons, Some(&answered(data.clone())), &[]);
    assert!(b_gate.ok, "the buttons of the gate stand beside it too: {}", b_gate.said);
    // A change of the example brings its point back, and no other.
    let other = make(&example.replace("Take", "Keep")).kit();
    assert_ne!(kit["points"]["try"], other["points"]["try"]);
    assert_eq!(kit["points"]["a"], other["points"]["a"]);
    let b = make("<script>localStorage.x = 1</script>");
    assert!(b.ok && b.said.contains("no storage"), "{}", b.said);
    let b = run_beside(&[("try.html", "<button>Done</button>")], &format!("{REST}{TRY}"), Some(&data), &[]);
    assert!(b.ok, "without answers nobody takes it for the kit's: {}", b.said);
}

#[test]
fn an_example_that_could_be_taken_for_the_page_or_does_nothing_is_refused() {
    let data = gate("Two people cannot book the same slot.");
    let no = |text: &str, body: &str, word: &str| {
        let b = run_beside(&[("try.html", text)], &asking(body), Some(&data), &[]);
        assert!(!b.ok && b.said.contains("Why:") && !b.said.contains("fault of the tool"), "{text} {body}: {}", b.said);
        assert!(b.said.contains(word), "{text} {body}: {}", b.said);
    };
    let button = format!("<button>{}</button>", data["press"]["approve"].as_str().unwrap());
    for (text, word) in [
        ("<script>c.sendToClaude({})</script>", "sends to Claude"),
        ("<script>parent.postMessage(1, '*')</script>", "postMessage"),
        ("<p onclick=\"top.postMessage(1, '*')\">x</p>", "postMessage"),
        ("<script src=\"https://example.com/x.js\"></script>", "does not carry"),
        ("<img src=\"x.png\" alt=\"x\">", "does not carry"),
        ("<style>p { background: url(https://example.com/x.png) }</style>", "does not carry"),
        ("<a href=\"https://example.com\">x</a>", "leads out"),
        ("<form><button>Next</button></form>", "<form>"),
        ("<iframe srcdoc=\"x\"></iframe>", "<iframe>"),
        ("<button>Approve</button>", "Approve"),
        (button.as_str(), "answers a gate"),
        ("<button>Done.</button>", "words of the kit"),
        ("<p>Two people cannot book the same slot.</p>", "exact words of P-1"),
    ] {
        no(text, TRY, word);
        no(text, TRY, "In the example try.html");
    }
    for (body, word) in [
        (TRY.replace("try.html", "none.html"), "not there"),
        (TRY.replace("try.html", "../try.html"), "not there"),
        (TRY.replace(" data-file=\"try.html\"", ""), "not there"),
        (TRY.replace(" title=\"Two take one slot\"", ""), "no title"),
        (TRY.replace("\"></div></div>", "\">x</div></div>"), "holds something already"),
        (format!("<button>{TRY}</button>"), "<button>"),
        (TRY.replace("data-kit", "data-point=\"b\" data-kit").replace("<div data-point=\"try\">", "<div>"), "data-point"),
        (TRY.replace("data-kit", "data-promise=\"P-1\" data-kit"), "data-promise"),
        (TRY.replace("data-kit", "data-item=\"D-1\" data-kit"), "data-item"),
        (TRY.replace("data-kit", "data-question=\"Q-1\" data-kit"), "data-question"),
    ] {
        no("<p>x</p>", &body, word);
    }
}

/// The data of a later round, whose last yes was given on `first`, and the page built from it.
fn after_yes(first: &Built, body: &str, mut data: Value) -> Built {
    let manifest = fs::read_to_string(first.dir.path().join("out/page/manifest.json")).unwrap();
    let hash = bf::util::sha256_hex(manifest.as_bytes());
    data["approved_page"] = json!({"file": "approved.json", "sha256": hash});
    run_beside(&[("approved.json", &manifest)], body, Some(&sealed(data)), &[])
}

#[test]
fn an_edit_that_the_judge_called_a_fix_changes_no_point() {
    let body = format!("<p data-point=\"slots\" data-promise=\"P-1\">A time is given once.</p>{REST}");
    let with = |text: &str, print: &str| {
        let mut d = gate(text);
        d["fingerprints"] = json!({"P-1": print});
        d
    };
    let first = run(&body, Some(&sealed(with("One slot.", "012345"))), &[]);
    let mut data = with("One slot for each.", "6789ab");
    let row = |id: &str, kind: &str| json!({"id": id, "kind": kind, "text": "P-1 was edited."});
    let items = data["sections"][0]["items"].as_array_mut().unwrap();
    items.push(row("fix-P-1-0123456789ab", "fix"));
    let b = after_yes(&first, &body, data.clone());
    let since = b.kit()["yes"].clone();
    assert_eq!((&since["fixes"], &since["points"]), (&json!(["P-1"]), &json!({})));
    assert_eq!(since["corrected"], json!(["slots", "rest"]));
    assert_eq!(since["entries"], json!({"P-1": "One slot."}), "its changed words are at hand");
    assert!(b.said.contains("called a fix, in one line of the page: P-1") && b.said.contains("no point changed"), "{}", b.said);
    // An older fix stays in the data. It leads to another text than the one now, or from another than the one of the yes, so it says nothing of this change.
    // Nor can anybody tell for the article of a yes that an earlier version built, which kept no fingerprints.
    let unknown = run(&body, Some(&gate("One slot.")), &[]);
    for (yes, from, to) in [(&first, "012345", "aaaaaa"), (&first, "aaaaaa", "6789ab"), (&unknown, "012345", "6789ab")] {
        let mut later = data.clone();
        *later["sections"][0]["items"].as_array_mut().unwrap().last_mut().unwrap() = row(&format!("fix-P-1-{from}{to}"), "fix");
        let since = after_yes(yes, &body, later).kit()["yes"].clone();
        assert_eq!((&since["fixes"], &since["corrected"]), (&json!([]), &json!([])));
        assert_eq!(since["points"]["slots"], json!({"moved": ["P-1"]}));
    }
    // The same promise with a change that waits for a yes is a change, and so is a sentence that is another one.
    data["sections"][0]["items"].as_array_mut().unwrap().push(row("chg-P-1", "change"));
    let since = after_yes(&first, &body, data.clone()).kit()["yes"].clone();
    assert_eq!((&since["fixes"], &since["corrected"]), (&json!([]), &json!([])));
    assert_eq!(since["points"]["slots"], json!({"moved": ["P-1"]}));
    assert_eq!(since["had"]["slots"], first.kit()["points"]["slots"], "the state can say whether the reader read a change before");
    data["sections"][0]["items"].as_array_mut().unwrap().pop();
    let since = after_yes(&first, &body.replace("once", "twice"), data).kit()["yes"].clone();
    assert_eq!((&since["points"]["slots"]["text"], &since["corrected"]), (&json!("A time is given once."), &json!(["rest"])));
}

#[test]
fn a_page_that_lost_most_of_the_approved_points_is_named_and_built() {
    let points = |n: usize| (0..n).map(|i| format!("<p data-point=\"p{i}\">Thought {i}.</p>")).collect::<String>() + REST;
    let data = || gate("One slot.");
    let first = run(&points(5), Some(&data()), &[]);
    let note = "This looks like a page of changes. The reader wants the whole design with the changes marked on it.";
    // Of six points three are left, and then two.
    let half = after_yes(&first, &points(2), data());
    assert!(half.ok && half.said.contains("3 gone") && !half.said.contains(note), "{}", half.said);
    let lost = after_yes(&first, &points(1), data());
    assert!(lost.ok && lost.said.contains(&format!("note: 4 of the 6 points that stood on the approved article are gone. {note}")), "{}", lost.said);
    // Only the page of a design has to be whole.
    let mut look = data();
    look["press"]["gate"] = json!("look gate plan of shop, round 1");
    let look = after_yes(&first, &points(1), look);
    assert!(look.ok && !look.said.contains(note), "{}", look.said);
}

#[test]
fn a_change_has_one_kind_of_mark_and_its_words_stand_in_the_files_of_the_page() {
    let read = |name: &str| fs::read_to_string(tool("template").join(name)).unwrap();
    let (css, js, words): (_, _, Value) = (read("kit.css"), read("kit.js"), serde_json::from_str(&read("kit.json")).unwrap());
    let rule = |of: &str| css.lines().find(|l| l.trim_start().starts_with(of)).unwrap_or_else(|| panic!("no rule for {of}")).to_string();
    let (new, gone) = (rule("ins, .bf-word-new, .bf-ver {"), rule("del, .bf-word-gone {"));
    assert!(new.contains("underline") && new.contains("background") && gone.contains("line-through"), "{new}{gone}");
    for frame in ["outline", "border:", "content"] {
        assert!(!new.contains(frame) && !gone.contains(frame), "{frame}: {new}{gone}");
    }
    assert!(!css.contains("ins::before") && !css.contains("del::before"), "no sign stands before a changed word");
    assert_eq!((&words["key"], &words["keyNew"], &words["keyGone"]), (&json!("{new}, {gone}."), &json!("New words"), &json!("words that are gone")));
    // Who cannot see the look hears the word, here and on the page that the engine writes.
    assert_eq!((&words["markNew"], &words["markGone"]), (&json!("new"), &json!("gone")));
    let page: Value = serde_json::from_str(&read("strings.json")).unwrap();
    assert_eq!((&page["markNew"], &page["markGone"]), (&words["markNew"], &words["markGone"]));
    assert!(read("page.js").contains("spoken('markGone')") && js.contains("spoken('markNew')"));
    assert!(!words.to_string().contains("since your last yes: {ids}"), "no line under a point lists ids");
}

#[test]
fn an_entry_that_a_sentence_tells_goes_behind_the_exact_words() {
    let note = "stand in the open beside a sentence of yours: D-1 at choice.";
    let page = |own: &str| format!("<div data-point=\"choice\"><p>{own}</p><div data-item=\"D-1\"></div></div>{REST}");
    let b = run(&page("My choice: a tool is kept for two days."), Some(&gate("One slot.")), &[]);
    assert!(b.ok && b.said.contains(note), "{}", b.said);
    // Without a sentence of its own the point shows the entry, and nothing stands there twice.
    let b = run(&page("My choice:"), Some(&gate("One slot.")), &[]);
    assert!(b.ok && !b.said.contains("stand in the open"), "{}", b.said);
    // Named like a promise it opens with the exact words, its point still rests on it, and the page shows it.
    let quiet = format!("<p data-point=\"choice\" data-promise=\"P-1 D-1\">My choice: a tool is kept for two days.</p>{REST}");
    let b = run(&quiet, Some(&gate("One slot.")), &[]);
    assert!(b.ok && !b.said.contains("stand in the open"), "{}", b.said);
    let manifest: Value = serde_json::from_str(&fs::read_to_string(b.dir.path().join("out/page/manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["points"][0]["ids"], json!(["D-1", "P-1"]));
}

/// Each of these articles as one version after the other, with the data of the round after them. `yes` is the version that was approved.
fn after_versions(bodies: &[&str], yes: usize, body: &str, lose: Option<usize>) -> Built {
    let (mut rows, mut files) = (vec![], vec![]);
    let mut data = gate("One slot.");
    for (n, b) in (1..).zip(bodies) {
        let built = run(&format!("{b}{REST}"), Some(&gate("One slot.")), &[]);
        assert!(built.ok, "{}", built.said);
        let manifest = fs::read_to_string(built.dir.path().join("out/page/manifest.json")).unwrap();
        let (name, hash) = (format!("shown-{n}.json"), bf::util::sha256_hex(manifest.as_bytes()));
        let mut row = json!({"version": n, "round": n, "at": format!("2026-12-0{n}T12:00:00Z"), "file": name, "sha256": hash, "points": {}});
        if n == yes {
            row["yes"] = json!("this");
            data["approved_page"] = json!({"file": name, "sha256": hash});
        }
        rows.push(row);
        files.push((name, if lose == Some(n) { String::from("{}") } else { manifest }));
    }
    data["versions_before"] = json!(rows);
    let files: Vec<_> = files.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
    run_beside(&files, &format!("{body}{REST}"), Some(&sealed(data)), &[])
}

#[test]
fn each_change_goes_to_the_version_with_which_it_came() {
    let point = |words: &str| format!("<p data-point=\"slots\">{words}</p>");
    let (one, two) = (point("For an hour."), point("For a day."));
    let gone = format!("{two}<p data-point=\"list\">A list.</p>");
    let b = after_versions(&[&one, &gone], 1, &point("For a week."), None);
    let (kit, said) = (b.kit(), &b.said);
    let steps = &kit["versions"]["steps"];
    assert_eq!((&steps[0]["v"], &steps[0]["points"], &steps[0]["new"]), (&json!(2), &json!({"slots": {"text": "For an hour."}}), &json!(["list"])));
    assert_eq!((&steps[1]["v"], &steps[1]["points"], &steps[1]["gone"]), (&json!(3), &json!({"slots": {"text": "For a day."}}), &json!([["list", "A list."]])));
    let days = kit["versions"]["days"].as_array().unwrap();
    let approved: Vec<_> = days.iter().map(|d| d[2].as_bool().unwrap()).collect();
    assert_eq!(approved, [true, false, false]);
    assert!(said.contains("this is version 3 of the page.") && said.contains("version 2: 1 changed, 1 new; version 3: 1 changed, 1 gone"), "{said}");
    assert!(kit["since"].is_null(), "what the yes was given on is what the page is held against");
    // Without a yes that is the first version, and nothing stands as approved.
    let b = after_versions(&[&one, &two], 0, &two, None);
    assert_eq!((&b.kit()["since"]["points"], &b.kit()["yes"]), (&json!({"slots": {"text": "For an hour."}}), &Value::Null));
    // What a version changed whose text is another one than the data names counts for the next, and the tool says so.
    let b = after_versions(&[&one, &two], 1, &two, Some(2));
    assert_eq!((&b.kit()["versions"]["steps"][0]["v"], b.kit()["versions"]["steps"].as_array().unwrap().len()), (&json!(3), 1));
    assert!(b.said.contains("note: what stood on version 2 is not there"), "{}", b.said);
    // The first version has none before it.
    assert!(build(&one, Some(&gate("One slot."))).kit()["versions"].is_null());
}

#[test]
fn only_a_decision_that_stood_on_the_approved_article_as_it_is_counts_as_approved() {
    let list = |words: &str, v: u8| format!("<p data-point=\"slots\">For an hour.</p><ul data-point=\"list\"><li data-version=\"{v}\" data-promise=\"P-1\">{words}</li></ul>");
    let one = "<p data-point=\"slots\">For an hour.</p>";
    // The second version can hold a decision only with the data of a round after the first.
    let two = after_versions(&[one], 0, &list("A day.", 2), None);
    let manifest = fs::read_to_string(two.dir.path().join("out/page/manifest.json")).unwrap();
    let settled = |body: &str, promise: &str| {
        let hash = bf::util::sha256_hex(manifest.as_bytes());
        let mut data = gate(promise);
        data["versions_before"] = json!([
            {"version": 1, "round": 1, "at": "2026-12-01T12:00:00Z", "none": "not_kept"},
            {"version": 2, "round": 2, "at": "2026-12-02T12:00:00Z", "file": "two.json", "sha256": hash, "points": {}, "yes": "this"}]);
        data["approved_page"] = json!({"file": "two.json", "sha256": hash});
        run_beside(&[("two.json", &manifest)], &format!("{body}{REST}"), Some(&sealed(data)), &[]).kit()["versions"]["settled"].clone()
    };
    assert_eq!(settled(&list("A day.", 2), "One slot."), json!(["A day."]));
    assert_eq!(settled(&list("A week.", 2), "One slot."), json!([]), "other words");
    assert_eq!(settled(&list("A day.", 3), "One slot."), json!([]), "another version");
    assert_eq!(settled(&list("A day.", 2), "Two slots."), json!([]), "what it rests on");
}

#[test]
fn a_decision_names_only_a_version_that_changed_something() {
    let one = "<p data-point=\"slots\">For an hour.</p>";
    let list = |v: &str| format!("{one}<ul data-point=\"list\"><li data-version=\"{v}\">A day.</li></ul>");
    assert!(after_versions(&[one], 1, &list("2"), None).ok);
    for v in ["1", "3", "two", ""] {
        let b = after_versions(&[one], 1, &list(v), None);
        assert!(!b.ok && b.said.contains("names no version that changed something. This page is version 2."), "{v}: {}", b.said);
    }
    let b = run(&format!("{}{REST}", list("2")), Some(&gate("One slot.")), &[]);
    assert!(!b.ok && b.said.contains("Take the mark out."), "{}", b.said);
    let none = format!("{one}<h2><span data-kit=\"decisions\"></span></h2>");
    let b = after_versions(&[one], 1, &none, None);
    assert!(!b.ok && b.said.contains("counts decisions, and none has a version"), "{}", b.said);
}

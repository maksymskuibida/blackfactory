//! An article as the page of a final gate: what the engine writes for it into the data of the gate, what the kit shows from that, what
//! the page tool refuses to leave out, and that a press on it counts as one on the gate's own page.
//!
//! The work is made up: a library that lends tools, with 33 promises, 20 edits from five decisions and no security pass.

use crate::checked_article::framed;
use crate::common;
use crate::verify_final::{approve, who};
use bf::flow::decide::JudgeMode;
use bf::flowcmd::word::{self, WordIn};
use bf::context::caller::Caller;
use bf::flowcmd::{gate, mode, verdict};
use bf::statecache::Cx;
use bf::verify::record::{record, Handed};
use bf::verify::start::start;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const URL: &str = "https://example.com/pages/result";
const CAUTIONS: &str = "<div data-kit=\"cautions\"></div>";
const EDITS: &str = "<div data-kit=\"edits\" data-design=\"https://example.com/pages/design\"></div>";
const CHECKS: &str = "<div data-kit=\"checks\"></div>";

fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/final_article").join(name)
}

fn text(name: &str) -> String {
    fs::read_to_string(sample(name)).unwrap()
}

/// The ids of the promises of a record, with their sentences.
fn promises(record: &str) -> Vec<(String, String)> {
    let items = record.lines().filter_map(|l| l.strip_prefix("- "));
    let items = items.map(|l| l.splitn(3, " | ").collect::<Vec<_>>());
    items.map(|x| (x[0].to_string(), x[2].to_string())).collect()
}

/// A final gate that is open over these records: `before` was approved as the design, and each difference to `now` by its id.
pub fn opened(before: &str, now: &str, results: &str) -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    let records = |text: &str| {
        fs::create_dir_all(p.records_dir()).unwrap();
        fs::write(p.records_dir().join("design.md"), text).unwrap();
    };
    records(before);
    approve(&fx, &p, "plan", "design");
    if before != now {
        records(now);
        // The strict judge takes each edit for a change, so no agent has to judge here.
        mode::set(&mut Cx::new(&p), JudgeMode::Strict).unwrap();
        fx.shows(&["next"]);
        let (old, new) = (before.split("- P-").collect::<Vec<_>>(), now.split("- P-").collect::<Vec<_>>());
        let lines = |of: &[&str], but: &[&str]| -> Vec<String> {
            let differ = of.iter().skip(1).filter(|x| !but.iter().any(|y| y.trim_end() == x.trim_end()));
            differ.map(|x| ["P-", x.split(' ').next().unwrap()].concat()).collect()
        };
        let mut ids = [lines(&old, &new), lines(&new, &old)].concat();
        ids.sort();
        ids.dedup();
        let quote = "I approve all of these changes.";
        assert_eq!(fx.human(quote).code, 0);
        let w = WordIn { quote: quote.into(), changes: ids, ..Default::default() };
        word::record(&mut Cx::new(&p), &w).unwrap();
    }
    finish(&fx, results);
    fx
}

/// The records and a passing verification as they are now, and the final gate open over them, with one open entry.
fn finish(fx: &Fx, results: &str) {
    let p = fx.project();
    fx.must(&["decision", "add", "--important", "--what", "The search shows the hours of the desk as 9 to 17.", "--why", "Nobody said others.",
        "--undo", "Type the right ones.", "--redo-cost", "A minute."]);
    fx.in_harness("", &["check", "add", "search", "--why", "The search answers within a second with 4,000 tools.", "--", "true"]);
    fx.in_harness("", &["check", "add", "print", "--why", "The page of the desk can be printed.", "--", "true"]);
    let s = start(&mut Cx::new(&p), &who("asker"), &[]).unwrap();
    fx.shows(&["verify", "run", "--token", &s.token, "search"]);
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, results).unwrap();
    let dirs = [fx.root.display().to_string()];
    let handed = Handed { token: &s.token, file: &file, dirs: &dirs };
    let done = record(&mut Cx::new(&p), &who("verifier"), &handed).unwrap();
    assert!(done.passing, "{done:?}");
    gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
}

/// The text of P-1 beside a promise that stays.
fn loan(of: &str) -> String {
    format!("# Library\n\n- P-1 | promise | {of}\n- P-2 | promise | A tool has a number.\n")
}

/// The page data after P-1 was edited in these steps. The judge calls each a `fix` or a `change`, and the human approves a change.
fn edited(steps: &[(&str, &str)]) -> (Fx, Value) {
    let fx = Fx::light_intent();
    let p = fx.project();
    let records = p.records_dir().join("design.md");
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(&records, loan(FIRST)).unwrap();
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents/judge.md"), agents.join("judge.md")).unwrap();
    fx.commit_all("the judge");
    approve(&fx, &p, "plan", "design");
    let by = |agent: &str, role: &str| Caller { session: "main".into(), agent: agent.into(), agent_type: role.into() };
    for (n, (text, verdict)) in steps.iter().enumerate() {
        fs::write(&records, loan(text)).unwrap();
        // A pair of texts that the judge knows needs no other verdict.
        if let Ok(asked) = verdict::ask(&mut Cx::new(&p), &Ok(by("", ""))) {
            let said = format!("- P-1 | {verdict} | Because.");
            verdict::give(&mut Cx::new(&p), &Ok(by("judge-1", "judge")), &asked.token, &said).unwrap();
        }
        if *verdict == "change" {
            fx.shows(&["next"]);
            let quote = format!("I approve change {n} of P-1.");
            assert_eq!(fx.human(&quote).code, 0);
            word::record(&mut Cx::new(&p), &WordIn { quote, changes: vec!["P-1".into()], ..Default::default() }).unwrap();
        }
    }
    finish(&fx, "- P-1 | pass | So it is.\n  steps: Lent one.\n- P-2 | pass | Each has one.\n  steps: Read them.\n");
    let edits = facts(&fx)["edits"].clone();
    (fx, edits)
}

const FIRST: &str = "A loan lasts three weeks.";

/// The whole sample, open.
pub fn library() -> Fx {
    opened(&text("design.md"), &text("now.md"), &text("results.md"))
}

/// A small one: two promises, of which one was edited.
fn small() -> Fx {
    const NOW: &str = "# Library\n\n- P-1 | promise | A loan lasts two weeks.\n- P-2 | promise | A tool has a number.\n";
    let results = "- P-1 | pass | The last day is right.\n  steps: Lent one.\n- P-2 | pass | Each has one.\n  steps: Read them.\n";
    opened(&NOW.replace("two weeks", "three weeks"), NOW, results)
}

const SMALL: &str = "<title>Done</title><h1>It is done</h1><div data-kit=\"cautions\"></div><div data-point=\"weeks\"><p>Two weeks now.</p>\
    <div data-kit=\"edits\" data-design=\"https://example.com/pages/design\"></div></div><div data-point=\"open\"><div data-item=\"D-1\"></div></div>\
    <div data-point=\"proof\"><div data-kit=\"promises\"></div><div data-kit=\"checks\"></div></div><div data-kit=\"gate\"></div>";

pub fn data(fx: &Fx) -> PathBuf {
    fx.project().records_dir().parent().unwrap().join("data/gate-done.json")
}

/// The data of a gate without the facts for an article: what the engine's own page is built from.
pub fn own_page(file: &Path) -> String {
    let mut whole: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    whole.as_object_mut().unwrap().remove("final");
    whole.to_string()
}

fn facts(fx: &Fx) -> Value {
    let whole: Value = serde_json::from_str(&fs::read_to_string(data(fx)).unwrap()).unwrap();
    whole["final"].clone()
}

/// Where the articles are written and built: beside the project, whose files stay the ones that were verified.
fn desk(fx: &Fx) -> PathBuf {
    fx.root.parent().unwrap().join("article")
}

/// Build an article in a folder of its own. `beside`: the files next to it.
fn build(fx: &Fx, html: &str, beside: &[(&str, &[u8])], flags: &[&str]) -> (bool, String) {
    let folder = desk(fx).join("pages");
    fs::create_dir_all(&folder).unwrap();
    for (name, bytes) in beside {
        fs::write(folder.join(name), bytes).unwrap();
    }
    let page = folder.join("article.html");
    fs::write(&page, html).unwrap();
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/article.py");
    let mut run = Command::new("python3");
    run.arg("-I").arg(tool).args([&page, &data(fx)]).args(["--name", "result", "--out"]).arg(desk(fx).join("out")).args(flags);
    let o = run.output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).to_string())
}

fn built(fx: &Fx, html: &str) -> Value {
    let (ok, said) = build(fx, html, &[], &[]);
    assert!(ok, "{said}");
    kit(fx)
}

fn kit(fx: &Fx) -> Value {
    let html = fs::read_to_string(desk(fx).join("out/result/index.html")).unwrap();
    let from = html.split_once("id=\"kit-data\">").unwrap().1;
    serde_json::from_str(from.split_once("</script>").unwrap().0).unwrap()
}

fn refused(fx: &Fx, html: &str, about: &str) {
    let (ok, said) = build(fx, html, &[], &[]);
    assert!(!ok && said.contains(about) && said.contains("Why: ") && said.contains("Fix: "), "{about}: {said}");
}

fn set(fx: &Fx) -> Out {
    let dir = desk(fx).join("out/result").display().to_string();
    fx.bf(&["page", "set", "gate-done", URL, "--built", &dir])
}

#[test]
fn the_engine_says_as_facts_what_an_article_has_to_show() {
    let fx = library();
    let f = facts(&fx);
    let lines = f["lines"].as_array().unwrap();
    assert!(lines.iter().any(|l| l.as_str().unwrap().contains("Nobody has looked at this content for security faults yet.")), "{lines:?}");
    let all = promises(&text("now.md"));
    let shown = f["promises"].as_array().unwrap();
    assert_eq!((all.len(), shown.len()), (33, 33));
    assert_eq!(shown[7], json!({"id": "P-8", "result": "pass", "steps": shown[7]["steps"],
        "seen": "Two browsers confirmed in the same second, 200 times. One got the tool each time, and the other read who has it."}));
    let edits = f["edits"].as_array().unwrap();
    let of = |what: &str| edits.iter().filter(|e| e["what"] == what).count();
    assert_eq!((edits.len(), of("edited"), of("added"), of("removed")), (20, 18, 1, 1));
    assert!(edits.iter().all(|e| e["was_known"] == true));
    let checks: Vec<(&str, &str)> = f["checks"].as_array().unwrap().iter().map(|c| (c["proves"].as_str().unwrap(), c["result"].as_str().unwrap())).collect();
    assert_eq!(checks, [("The search answers within a second with 4,000 tools.", "passed"), ("The page of the desk can be printed.", "none")]);
}

#[test]
fn the_whole_sample_is_built_with_the_changed_words_alone_and_a_press_on_it_counts() {
    let fx = library();
    let picture = fs::read(sample("desk.png")).unwrap();
    let (ok, said) = build(&fx, &text("article.html"), &[("desk.png", &picture)], &[]);
    assert!(ok && said.contains("1 picture from files went into the page"), "{said}");
    let k = kit(&fx);
    // One detail stands alike in two of the edited promises. It is told once.
    assert_eq!(k["final"]["edits"]["design"], "https://example.com/pages/design");
    let all = k["final"]["edits"]["all"].as_array().unwrap();
    let told = json!(all).to_string().matches("the day on which").count();
    assert_eq!(told, 1, "{all:?}");
    // Every edit stands in the one fold, in the order of the data, and the tool names each.
    let ids: Vec<&str> = all.iter().map(|e| e["id"].as_str().unwrap()).collect();
    let edits = facts(&fx)["edits"].clone();
    assert_eq!(json!(ids), edits.as_array().unwrap().iter().map(|e| e["id"].clone()).collect::<Value>());
    assert!(said.contains(&format!("the changed words of 20 promises stand in one fold: {}.", ids.join(", "))), "{said}");
    let of = |id: &str| all.iter().find(|e| e["id"] == id).unwrap();
    assert_eq!(of("P-4")["also"], json!(["P-3"]));
    assert_eq!(of("P-4")["rows"], json!([[["same", "A loan can be made longer once, by"], ["gone", "another three weeks,"], ["new", "one more week,"], ["same", "while nobody waits for the tool."]]]));
    assert_eq!((&of("P-33")["what"], &of("P-34")["what"]), (&json!("removed"), &json!("added")));
    assert_eq!(of("P-33")["rows"], json!([[["gone", "The desk prints a slip on paper for each loan."]]]));
    // The page carries what it shows and not the rest of the data.
    let html = fs::read_to_string(desk(&fx).join("out/result/index.html")).unwrap();
    assert!(!html.contains("rc-0000") && !html.contains("Approved text") && html.contains("data:image/png;base64,"));
    let o = set(&fx);
    assert!(o.code == 0 && !o.all().contains("no buttons"), "{}", o.all());
    let yes = k["press"]["approve"].as_str().unwrap();
    assert!(k["press"].get("approve_later").is_none() && yes.contains("final gate done"), "{yes}");
    assert_eq!(fx.human(&framed(yes)).code, 0);
    let answer = fx.must(&["word", "--quote", yes, "--gate", "done", "--json"]).json();
    assert!(answer.get("outdated").is_none(), "{answer}");
    let v = fx.must(&["status", "--json"]).json();
    assert_eq!(v["final_approved"], true, "{v}");
    let shown = fx.must(&["gate", "show", "done"]).stdout;
    assert!(shown.contains("the page of this gate was the article with page"), "{shown}");
}

#[test]
fn a_press_on_the_article_does_not_count_once_the_files_are_others() {
    let fx = small();
    let k = built(&fx, SMALL);
    assert_eq!(set(&fx).code, 0);
    fs::write(fx.root.join("late.txt"), "nobody verified this\n").unwrap();
    fx.commit_all("late");
    let yes = k["press"]["approve"].as_str().unwrap();
    assert_eq!(fx.human(&framed(yes)).code, 0);
    let answer = fx.must(&["word", "--quote", yes, "--gate", "done", "--json"]).json();
    assert!(answer["outdated"].as_str().unwrap().contains("the files are not the ones"), "{answer}");
}

#[test]
fn what_an_article_of_a_final_gate_leaves_out_is_refused_by_name() {
    let fx = small();
    built(&fx, SMALL);
    refused(&fx, &SMALL.replace(EDITS, ""), "1 edits of promises whose changed words stand nowhere (P-1)");
    refused(&fx, &SMALL.replace("<div data-item=\"D-1\"></div>", "Hours."), "1 entries that a yes closes and the page does not show (D-1)");
    refused(&fx, &SMALL.replace("<div data-kit=\"promises\"></div>", "All held."), "2 promises that no point is tied to (P-1, P-2)");
    refused(&fx, &SMALL.replace(CAUTIONS, ""), "place for what the reader has to know first");
    // The check of the printed page was registered and never ran.
    refused(&fx, &SMALL.replace(CHECKS, ""), "1 checks that did not hold, did not run or were not made (print)");
    // A point of its own for each promise does as well as the fold.
    built(&fx, &SMALL.replace("<div data-kit=\"promises\"></div>", "<p data-promise=\"P-1 P-2\">All held.</p>"));
    // A draft says the same and is built.
    let (ok, said) = build(&fx, &SMALL.replace(CAUTIONS, ""), &[], &["--draft"]);
    assert!(ok && said.contains("missing: 1 place for what the reader has to know first"), "{said}");
}

#[test]
fn what_the_reader_has_to_know_first_stands_in_the_open() {
    let fx = small();
    for (html, about) in [
        (format!("<details><summary>More</summary>{CAUTIONS}</details>"), "stands in <details>"),
        (format!("<div hidden>{CAUTIONS}</div>"), "<div> with hidden"),
        (format!("<section style=\"display: none\">{CAUTIONS}</section>"), "with a style that hides it"),
        (format!("<dialog>{CAUTIONS}</dialog>"), "stands in <dialog>"),
        (format!("<template>{CAUTIONS}</template>"), "place for what the reader has to know first"),
        (format!("<button>{CAUTIONS}</button>"), "on or in <button>"),
        ("<div data-kit=\"cautions\">All is well.</div>".into(), "holds something already"),
        (format!("{CAUTIONS}{CAUTIONS}"), "stands at two places"),
    ] {
        refused(&fx, &SMALL.replace(CAUTIONS, &html), about);
    }
    // The other places may stand in a fold, and are not hidden in another way.
    let fold = "<div data-kit=\"promises\"></div>";
    built(&fx, &SMALL.replace(fold, &format!("<details><summary>All</summary>{fold}</details>")));
    refused(&fx, &SMALL.replace(fold, &format!("<details hidden><summary>All</summary>{fold}</details>")), "stands in <details> with hidden");
}

#[test]
fn the_changed_words_stand_in_one_fold_beside_the_link_to_the_design() {
    let fx = small();
    let with = |place: &str| SMALL.replace(EDITS, place);
    refused(&fx, &with("").replace(CAUTIONS, &format!("{CAUTIONS}{EDITS}")), "stand in no point");
    refused(&fx, &with(&format!("{EDITS}{EDITS}")), "data-kit=\"edits\" stands at two places");
    refused(&fx, &with("<div data-kit=\"edits\"></div>"), "does not say where the article of the design is");
    for no_link in ["javascript:alert(1)", "#design", "the design"] {
        refused(&fx, &with(&format!("<div data-kit=\"edits\" data-design=\"{no_link}\"></div>")), "data-design names no link");
    }
    refused(&fx, &with(&EDITS.replace("data-kit=\"edits\" ", "")), "without data-kit=\"edits\"");
    // An article for an older tool named the edits of each decision.
    refused(&fx, &with("<div data-kit=\"edits\" data-edit=\"P-1\"></div>"), "the kit does not know it any more");
    // A design with no article to link: no link stands there, and the tool says what the sentences have to hold.
    let (ok, said) = build(&fx, &with("<div data-kit=\"edits\" data-design=\"none\"></div>"), &[], &[]);
    assert!(ok && said.contains("has to say what was approved and what is so now"), "{said}");
    let edits = kit(&fx)["final"]["edits"].clone();
    assert_eq!((&edits["design"], &edits["all"][0]["id"]), (&json!(""), &json!("P-1")));
}

/// The data as another verification would have left it, with the sentences of its buttons.
fn changed_facts(fx: &Fx, change: impl Fn(&mut Value)) {
    let file = data(fx);
    let mut d: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    change(&mut d["final"]);
    let press = d["press"].clone();
    d["press"] = json!({"gate": press["gate"], "note": press["note"], "promises": press["promises"]});
    let content = bf::util::sha256_hex(d.to_string().as_bytes())[..8].to_string();
    for what in ["approve", "reject"] {
        d["press"][what] = json!(format!("I {what} the {}, content {content}.", press["gate"].as_str().unwrap()));
    }
    d["press"]["content"] = json!(content);
    fs::write(file, serde_json::to_string_pretty(&d).unwrap()).unwrap();
}

#[test]
fn a_promise_that_did_not_pass_and_a_check_that_was_not_made_cannot_be_left_out() {
    let fx = small();
    changed_facts(&fx, |f| {
        f["lines"] = json!([]);
        f["promises"][1]["result"] = json!("fail");
        f["checks"][0]["result"] = json!("asked");
    });
    refused(&fx, &SMALL.replace(CAUTIONS, ""), "each promise that did not pass (P-2)");
    // One was asked for and not made, and one never ran.
    refused(&fx, &SMALL.replace(CHECKS, ""), "2 checks that did not hold, did not run or were not made");
    let k = built(&fx, SMALL);
    assert_eq!(k["final"]["cautions"]["promises"][0]["id"], "P-2");
}

#[test]
fn an_article_that_was_not_checked_as_a_final_page_is_not_recorded() {
    let fx = small();
    changed_facts(&fx, |f| *f = Value::Null);
    refused(&fx, SMALL, "does not say what an article of it has to show");
    let fx = small();
    built(&fx, SMALL);
    let of = desk(&fx).join("out/result/manifest.json");
    let mut manifest: Value = serde_json::from_str(&fs::read_to_string(&of).unwrap()).unwrap();
    assert_eq!(manifest["checked"], "final/1");
    manifest.as_object_mut().unwrap().remove("checked");
    fs::write(&of, manifest.to_string()).unwrap();
    let o = set(&fx);
    assert_four_parts(&o.stderr);
    assert!(o.code == 2 && o.all().contains("was not checked as the page of a final gate"), "{}", o.all());
}

#[test]
fn a_design_has_none_of_these_places() {
    let fx = small();
    let p = fx.project();
    gate::open(&mut Cx::new(&p), "more", "look", None).unwrap();
    let whole: Value = serde_json::from_str(&fs::read_to_string(data(&fx).with_file_name("gate-more.json")).unwrap()).unwrap();
    assert!(whole.get("final").is_none());
    fs::copy(data(&fx).with_file_name("gate-more.json"), data(&fx)).unwrap();
    refused(&fx, "<title>A look</title><p data-design=\"dark\">x</p>", "Take it out or rename it.");
    for place in ["cautions", "promises", "checks", "edits"] {
        refused(&fx, &format!("<title>A look</title><div data-kit=\"{place}\"></div>"), "the data is not that of a final gate");
    }
}

/// The next round marks what differs from the article that the last yes was about. One of a design with the same name is none.
#[test]
fn the_article_of_the_last_round_is_compared_with_and_no_design_is() {
    let fx = small();
    built(&fx, SMALL);
    assert!(kit(&fx).get("yes").is_none() && kit(&fx).get("noCompare").is_none());
    assert_eq!(set(&fx).code, 0);
    assert_eq!(fx.human("Yes, it is done.").code, 0);
    fx.must(&["gate", "approve", "done", "--quote", "it is done"]);
    let p = fx.project();
    gate::open(&mut Cx::new(&p), "done", "final", None).unwrap();
    // The entry that the first yes closed is on the open list no more.
    let next = SMALL.replace("Two weeks now.", "It is two weeks.").replace("<div data-item=\"D-1\"></div>", "Nothing.");
    built(&fx, &next);
    assert_eq!(kit(&fx)["yes"]["points"]["weeks"]["text"], "Two weeks now.");
    gate::open(&mut Cx::new(&p), "plan", "final", None).unwrap();
    let whole: Value = serde_json::from_str(&fs::read_to_string(data(&fx).with_file_name("gate-plan.json")).unwrap()).unwrap();
    assert!(whole.get("approved_page").is_none(), "{}", whole["approved_page"]);
}

fn picture_refused(html: &str, beside: &[(&str, &[u8])], about: &str) {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path().join("pages");
    fs::create_dir(&folder).unwrap();
    fs::write(d.path().join("other.png"), PNG).unwrap();
    for (name, bytes) in beside {
        fs::write(folder.join(name), bytes).unwrap();
    }
    let page = folder.join("article.html");
    fs::write(&page, format!("<title>One</title><p>{html}</p>")).unwrap();
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/article.py");
    let o = Command::new("python3").arg("-I").arg(tool).arg(&page).args(["--name", "one", "--out"]).arg(d.path().join("out")).output().unwrap();
    let said = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).to_string();
    assert!(!o.status.success() && said.contains(about) && said.contains("Why: "), "{about}: {said}");
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

#[test]
fn a_picture_that_cannot_go_into_the_page_is_refused_in_plain_words() {
    let large = [PNG, &vec![0; 2 * 1024 * 1024][..]].concat();
    let shot = "<img src=\"shot.png\" alt=\"A shot\">";
    picture_refused(shot, &[("shot.png", &large)], "has 2.0 MB, and one may have 2.0 MB");
    picture_refused(shot, &[], "A picture is not there: shot.png");
    picture_refused(shot, &[("shot.png", b"no picture")], "is no png file");
    picture_refused("<img src=\"../other.png\">", &[], "outside the folder of the article");
    picture_refused("<img src=\"notes.txt\">", &[("notes.txt", b"x")], "not a png, jpg, gif, webp or svg");
    picture_refused("<img src=\"https://example.com/a.png\">", &[], "loads something that it does not carry");
    let half = [PNG, &vec![0; 1900 * 1024][..]].concat();
    picture_refused(&shot.repeat(5), &[("shot.png", &half)], "have 9.3 MB together, and they may have 8.0 MB");
}

#[test]
fn the_changed_words_of_two_texts_and_nothing_else() {
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page");
    let rows = |was: &[&str], now: &[&str]| -> Value {
        let run = "import sys,json; sys.dont_write_bytecode=True; sys.path.insert(0, sys.argv[1]); from changed import rows; print(json.dumps(rows(*json.loads(sys.argv[2]))))";
        let o = Command::new("python3").args(["-I", "-c", run]).arg(&page).arg(json!([was, now]).to_string()).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    };
    assert_eq!(rows(&["One.", "more: a detail"], &["One.", "more: a detail"]), json!([]));
    // A long equal stretch is cut, beside the change and at the end of the line.
    let long = (1..=30).map(|n| format!("w{n}")).collect::<Vec<_>>().join(" ");
    let cut = rows(&[&format!("a {long} b {long}")], &[&format!("x {long} y {long}")]);
    let start = (1..=9).map(|n| format!("w{n}")).collect::<Vec<_>>().join(" ");
    let end = (22..=30).map(|n| format!("w{n}")).collect::<Vec<_>>().join(" ");
    assert_eq!(cut, json!([[["gone", "a"], ["new", "x"], ["same", format!("{start} \u{2026} {end}")], ["gone", "b"], ["new", "y"], ["same", format!("{start} \u{2026}")]]]));
    // Lines that say nothing alike stand whole, and a pointer into an older record is no change.
    assert_eq!(rows(&["The desk is open."], &["Nobody pays for it."]), json!([[["gone", "The desk is open."], ["new", "Nobody pays for it."]]]));
    assert_eq!(rows(&["One. [R-12 3-4]", "pins: [R-12 all]"], &["One. [R-13 1]", "pins: [R-13 all]"]), json!([]));
    // A line that came is not held against another one.
    assert_eq!(rows(&["One.", "more: the last day counts"], &["One.", "undo: by hand", "more: the last day does not count"]),
        json!([[["new", "undo: by hand"]], [["same", "the last day"], ["gone", "counts"], ["new", "does not count"]]]));
}

/// What `bf gate open` prints leads to the article: its tool comes first, with the flag that records it, and the engine's own page after.
#[test]
fn the_step_after_a_gate_opens_leads_to_the_article() {
    let fx = small();
    for (gate, kind) in [("done", "final"), ("more", "look"), ("plan", "design")] {
        let said = fx.must(&["gate", "open", gate, "--kind", kind]).stdout;
        let next = said.lines().find(|l| l.starts_with("Next: ")).unwrap_or_else(|| panic!("{said}"));
        let at = |words: &str| next.find(words).unwrap_or_else(|| panic!("{words}: {next}"));
        assert!(at("`design-page`") < at("`final-page`"));
        assert!(at("page/article.py ARTICLE.html ") < at("page/build.py "), "{next}");
        assert!(at("--built .bf/pages/") < at("Only where no article can be written"), "{next}");
    }
}

#[test]
fn a_promise_has_one_edit_from_the_text_approved_first_to_the_one_now() {
    let weeks = |n: &str| format!("A loan lasts {n} weeks.");
    let (two, one, long) = (weeks("two"), weeks("one"), "A loan lasts for three weeks.");
    for (steps, now) in [
        (&[(long, "fix")][..], long),
        (&[(two.as_str(), "change"), ("A loan lasts for two weeks.", "fix")], "A loan lasts for two weeks."),
        (&[(two.as_str(), "change"), (one.as_str(), "change")], one.as_str()),
    ] {
        let (fx, edits) = edited(steps);
        assert_eq!(edits, json!([{"id": "P-1", "what": "edited", "was_known": true, "was": [FIRST], "now": [now]}]), "{steps:?}");
        refused(&fx, &SMALL.replace(EDITS, ""), "1 edits of promises whose changed words stand nowhere (P-1)");
        let k = built(&fx, SMALL);
        let shown = k["final"]["edits"]["all"].as_array().unwrap();
        // No word of a step in between stands there as what is so now.
        assert_eq!(shown.len(), 1, "{shown:?}");
        let new: Vec<&str> = shown[0]["rows"][0].as_array().unwrap().iter().filter(|x| x[0] != "gone").map(|x| x[1].as_str().unwrap()).collect();
        assert_eq!(new.join(" "), now);
    }
}

#[test]
fn a_promise_that_was_changed_and_put_back_has_no_edit() {
    let (fx, edits) = edited(&[("A loan lasts two weeks.", "change"), (FIRST, "change")]);
    assert_eq!(edits, json!([]));
    refused(&fx, SMALL, "the data file holds no edit");
    built(&fx, &SMALL.replace(EDITS, ""));
}

#[test]
fn an_open_entry_in_something_hidden_is_not_shown() {
    let fx = small();
    let entry = "<div data-item=\"D-1\"></div>";
    for around in ["<div hidden>", "<dialog>", "<div style=\"display:none\">"] {
        let end = if around == "<dialog>" { "</dialog>" } else { "</div>" };
        refused(&fx, &SMALL.replace(entry, &format!("{around}{entry}{end}")), "the page does not show (D-1)");
        refused(&fx, &SMALL.replace(entry, &format!("{around}<div data-kit=\"everything\"></div>{end}")), "the page does not show (D-1)");
        refused(&fx, &SMALL.replace("<div data-kit=\"promises\"></div>", &format!("{around}<p data-promise=\"P-1 P-2\">Held.</p>{end}")), "(P-1, P-2)");
    }
    built(&fx, &SMALL.replace(entry, &format!("<details><summary>Hours</summary>{entry}</details>")));
}

/// The items of the engine's own page of the gate, as the page tool shaped them, and the names of its closed sections.
fn own_items(fx: &Fx) -> (Vec<Value>, Vec<String>) {
    let out = desk(fx).join("own");
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/build.py");
    let mut run = Command::new("python3");
    run.arg("-I").arg("-B").arg(tool).arg(data(fx)).args(["--name", "own", "--out"]).arg(&out);
    let o = run.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let page: Value = serde_json::from_str(&fs::read_to_string(out.join("own/data.json")).unwrap()).unwrap();
    let sections = page["sections"].as_array().unwrap();
    let closed = sections.iter().filter(|s| s["folded"] == true).map(|s| s["name"].as_str().unwrap().to_string()).collect();
    let groups = sections.iter().flat_map(|s| s["groups"].as_array().unwrap());
    (groups.flat_map(|g| g["items"].as_array().unwrap().clone()).collect(), closed)
}

fn open_facts(item: &Value) -> Vec<&str> {
    item["facts"].as_array().into_iter().flatten().map(|f| f["k"].as_str().unwrap()).collect()
}

#[test]
fn the_engines_own_page_shows_the_changed_words_of_an_edit_after_its_reason_and_no_names_in_the_open() {
    let (fx, _) = edited(&[("A loan lasts two weeks.", "fix")]);
    let (items, closed) = own_items(&fx);
    let row = items.iter().find(|i| i["kind"] == "fix").unwrap();
    assert_eq!(row["label"], "P-1", "{row}");
    assert_eq!(row["why"][0]["value"], "Because.");
    let words = row["changed"]["rows"].to_string();
    assert!(words.contains("[\"gone\",\"three\"]") && words.contains("[\"new\",\"two\"]"), "{words}");
    assert_eq!(row["full"], json!({"was": [FIRST], "now": ["A loan lasts two weeks."]}));
    for item in &items {
        let open = open_facts(item);
        assert!(!["was", "now", "who", "pins"].iter().any(|k| open.contains(k)), "{item}");
    }
    let verification = items.iter().find(|i| i["id"] == "V-1").unwrap();
    assert!(!verification["text"].as_str().unwrap().contains("session"), "{verification}");
    assert!(verification["sources"][0].as_str().unwrap().contains("Recorded") || verification["sources"].to_string().contains("asked for by"), "{verification}");
    assert!(closed.contains(&"Your list, with your answers".to_string()), "{closed:?}");
}

#[test]
fn pins_and_pointers_of_a_move_stand_in_a_fold_of_the_engines_own_page() {
    let record = [&loan(FIRST), "\n## Background\n\n- B-1 | idea | A shelf for every tool. [I-1 all]\n  from: I-1\n  pins: I-1 abababab\n"].concat();
    let results = "- P-1 | pass | So it is.\n  steps: Lent one.\n- P-2 | pass | Each has one.\n  steps: Read them.\n";
    let fx = opened(&record, &record, results);
    let (items, _) = own_items(&fx);
    let item = items.iter().find(|i| i["id"] == "B-1").unwrap();
    assert_eq!(item["text"], "A shelf for every tool.", "{item}");
    assert!(open_facts(item).is_empty(), "{item}");
    let kept = item["sources"].to_string();
    assert!(kept.contains("abababab") && kept.contains("[I-1 all]"), "{kept}");
}

#[test]
fn a_promise_changed_and_put_back_shows_each_step_on_the_engines_own_page_and_no_edit_on_an_article() {
    let (fx, edits) = edited(&[("A loan lasts two weeks.", "change"), (FIRST, "fix")]);
    assert_eq!(edits, json!([]));
    let (items, _) = own_items(&fx);
    let rows: Vec<&Value> = items.iter().filter(|i| i["kind"] == "fix" || i["kind"] == "change").collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    for (row, was, now) in [(rows[0], FIRST, "A loan lasts two weeks."), (rows[1], "A loan lasts two weeks.", FIRST)] {
        assert!(row["changed"].get("again").is_none() && row["label"] == "P-1", "{row}");
        assert!(!row["changed"]["rows"].as_array().unwrap().is_empty(), "{row}");
        assert_eq!(row["full"], json!({"was": [was], "now": [now]}), "{row}");
    }
    // The article compares with the text approved first alone, so it has no edit to show, and takes none that is named.
    refused(&fx, SMALL, "the data file holds no edit");
    let k = built(&fx, &SMALL.replace(EDITS, ""));
    assert!(k["final"].get("edits").is_none() && k.to_string().contains(FIRST), "{k}");
    assert!(!k.to_string().contains("two weeks"), "{k}");
}

#[test]
fn a_step_whose_text_was_not_kept_is_not_shown_as_a_promise_taken_out() {
    let (fx, _) = edited(&[("A loan lasts two weeks.", "fix"), (FIRST, "fix")]);
    let (items, _) = own_items(&fx);
    let row = items.iter().find(|i| i["kind"] == "fix").unwrap();
    assert_eq!(row["changed"]["rows"], json!([]), "{row}");
    assert!(row["changed"]["title"].as_str().unwrap().starts_with("The words of this step were not kept."), "{row}");
}

#[test]
fn who_an_author_wrote_in_a_record_stays_in_the_open_of_the_engines_own_page() {
    let record = loan("A loan lasts three weeks.\n  who: Only the desk.");
    let results = "- P-1 | pass | So it is.\n  steps: Lent one.\n- P-2 | pass | Each has one.\n  steps: Read them.\n";
    let fx = opened(&record, &record, results);
    let (items, _) = own_items(&fx);
    let item = items.iter().find(|i| i["id"] == "P-1").unwrap();
    assert!(open_facts(item).contains(&"who") && item.get("sources").is_none(), "{item}");
}

//! The page of a final gate that is opened again says what changed since the page that the human approved last.

use crate::common::*;
use crate::verify_final::{approve, build_page, items, records, verified};
use bf::flowcmd::gate;
use bf::statecache::Cx;
use bf::store::Project;
use serde_json::Value;
use std::fs;

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n";
const PASS: &str = "- N-1 | pass | It loads.\n  steps: Opened it.\n";
const APPROVED: &str = "What changed since the page you approved";
const OPEN: &str = "What changed since the last page";

struct Work {
    fx: Fx,
    p: Project,
}

/// An approved design and a committed label.
fn work() -> Work {
    let fx = Fx::light_intent();
    let p = fx.project();
    let w = Work { fx, p };
    records(&w.p, DESIGN);
    w.commits(&[("label.txt", "Buy")]);
    approve(&w.fx, &w.p, "plan", "design");
    w
}

impl Work {
    fn commits(&self, files: &[(&str, &str)]) {
        for (name, text) in files {
            fs::write(self.fx.root.join(name), text).unwrap();
        }
        self.fx.commit_all("work");
    }
    /// The final page `name`, opened on what stands there now with a verification of its own.
    fn opens(&self, name: &str, results: &str) -> Value {
        verified(&self.fx, &self.p, results);
        let o = gate::open(&mut Cx::new(&self.p), name, "final", None).unwrap();
        build_page(&o.data_json).unwrap();
        build_page(&o.data_md).unwrap();
        serde_json::from_str(&fs::read_to_string(&o.data_json).unwrap()).unwrap()
    }
    fn links(&self, name: &str) {
        let page = format!("gate-{name}");
        bf::run::page_set(&self.p, &page, &format!("https://example.com/pages/{name}")).unwrap();
    }
    fn says_yes(&self, name: &str) -> Value {
        let quote = format!("I approve {name}");
        self.fx.human(&format!("{quote}."));
        self.fx.must(&["gate", "approve", name, "--quote", &quote, "--json"]).json()
    }
    /// A round that is opened, linked and approved.
    fn round(&self, name: &str) {
        self.opens(name, PASS);
        self.links(name);
        assert!(self.says_yes(name)["outdated"].is_null());
    }
}

/// The title, the note and the sentences of the section, or nothing.
fn told(data: &Value) -> Option<(String, String, Vec<String>)> {
    let all = data["sections"].as_array().unwrap();
    let s = all.iter().find(|s| s["name"].as_str().unwrap().starts_with("What changed"))?;
    let name = s["name"].as_str().unwrap();
    let rows = items(data, name);
    let rows = rows.iter().map(|i| i["text"].as_str().unwrap().to_string());
    Some((name.into(), s["note"].as_str().unwrap_or("").into(), rows.collect()))
}

fn rows_of(told: Option<(String, String, Vec<String>)>, title: &str, with: &str) -> Vec<String> {
    let (name, note, rows) = told.expect("the section is there");
    assert_eq!(name, title);
    assert!(note.contains(with), "{note}");
    rows
}

fn ends(rows: &[String], ends: &[&str]) {
    assert_eq!(rows.len(), ends.len(), "{rows:?}");
    for (row, end) in rows.iter().zip(ends) {
        assert!(row.ends_with(end), "{row}: {end}");
    }
}

#[test]
fn a_first_final_page_says_nothing_of_an_earlier_one() {
    let w = work();
    assert_eq!(told(&w.opens("done", PASS)), None);
    // One that never got its link was shown to nobody.
    w.commits(&[("label.txt", "Order")]);
    assert_eq!(told(&w.opens("done", PASS)), None);
}

#[test]
fn one_changed_label_shows_on_the_page_after_an_approved_round() {
    let w = work();
    w.round("done");
    w.commits(&[("label.txt", "Order")]);
    let data = w.opens("done", PASS);
    let rows = rows_of(told(&data), APPROVED, "round 1 of the gate done");
    ends(&rows, &[": 1 file changed: label.txt"]);
    assert_eq!(items(&data, APPROVED)[0]["more"], "edited: label.txt");
    // It stands before what the engine says of the verification.
    let names: Vec<&str> = data["sections"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    let at = |name: &str| names.iter().position(|n| *n == name).unwrap();
    assert!(at(APPROVED) < at("Verification"), "{names:?}");
}

#[test]
fn a_round_that_was_published_and_not_approved_is_not_called_approved() {
    let w = work();
    w.opens("done", PASS);
    w.links("done");
    w.commits(&[("label.txt", "Order")]);
    let rows = rows_of(told(&w.opens("done", PASS)), OPEN, "No approval of a final page counts yet");
    ends(&rows, &[": 1 file changed: label.txt"]);
}

#[test]
fn a_yes_that_did_not_count_leaves_the_page_that_was_approved_as_the_one_to_compare_with() {
    // No round was approved, and the yes to this one came after a change.
    let w = work();
    w.opens("done", PASS);
    w.links("done");
    w.commits(&[("label.txt", "Order")]);
    assert!(w.says_yes("done")["outdated"].is_string());
    let rows = rows_of(told(&w.opens("done", PASS)), OPEN, "round 1 of the gate done");
    ends(&rows, &[": 1 file changed: label.txt"]);
    // The first round was approved, and the yes to the second did not count.
    let w = work();
    w.round("done");
    w.commits(&[("one.txt", "1")]);
    w.opens("done", PASS);
    w.links("done");
    w.commits(&[("two.txt", "2")]);
    assert!(w.says_yes("done")["outdated"].is_string());
    let rows = rows_of(told(&w.opens("done", PASS)), APPROVED, "round 1 of the gate done");
    ends(&rows, &[": 2 files changed: one.txt, two.txt"]);
}

#[test]
fn a_page_with_nothing_new_and_one_under_another_name_say_so() {
    let w = work();
    w.round("done");
    // Files of the factory alone are no change of the work.
    w.commits(&[("factory/note.md", "A note.")]);
    let rows = rows_of(told(&w.opens("done", PASS)), APPROVED, "No file of the code and no promise changed since then.");
    ends(&rows, &[]);
    fs::remove_file(w.fx.root.join("label.txt")).unwrap();
    w.commits(&[]);
    let data = w.opens("finish", PASS);
    let rows = rows_of(told(&data), APPROVED, "round 1 of the gate done");
    ends(&rows, &[": 1 file changed: label.txt"]);
    assert_eq!(items(&data, APPROVED)[0]["more"], "taken out: label.txt");
}

#[test]
fn many_files_are_counted_and_stand_behind_a_fold() {
    let w = work();
    w.round("done");
    let names: Vec<String> = (1..8).map(|n| format!("f{n}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "x")).collect();
    w.commits(&files);
    let data = w.opens("done", PASS);
    let rows = rows_of(told(&data), APPROVED, "round 1");
    ends(&rows, &[": 7 files changed: f1.txt, f2.txt, f3.txt, f4.txt, f5.txt and 2 more"]);
    let more = items(&data, APPROVED)[0]["more"].as_str().unwrap().to_string();
    assert_eq!(more.lines().count(), 7, "{more}");
    assert!(more.ends_with("added: f7.txt"), "{more}");
}

#[test]
fn a_promise_that_came_since_is_named_beside_the_files() {
    let w = work();
    w.round("done");
    records(&w.p, &format!("{DESIGN}- N-2 | promise | It is blue.\n"));
    approve(&w.fx, &w.p, "more", "look");
    w.commits(&[("label.txt", "Order")]);
    let results = format!("{PASS}- N-2 | pass | It is.\n  steps: Looked.\n");
    let data = w.opens("done", &results);
    let rows = rows_of(told(&data), APPROVED, "round 1");
    ends(&rows, &[": 1 file changed: label.txt", "1 promise changed: N-2"]);
    assert_eq!(items(&data, APPROVED)[1]["more"], "added: N-2");
}

#[test]
fn files_that_git_cannot_compare_are_said_to_differ_and_not_listed() {
    let w = work();
    w.round("done");
    // The commit of the approved page is written anew and thrown away.
    fs::write(w.fx.root.join("label.txt"), "Order").unwrap();
    git(&w.fx.root, &["add", "-A"]);
    git(&w.fx.root, &["commit", "-q", "--amend", "-m", "again"]);
    git(&w.fx.root, &["reflog", "expire", "--expire=now", "--all"]);
    git(&w.fx.root, &["gc", "-q", "--prune=now"]);
    let rows = rows_of(told(&w.opens("done", PASS)), APPROVED, "round 1");
    ends(&rows, &[": the files are others, and this machine cannot list which."]);
}

#[test]
fn of_two_approved_pages_the_one_approved_last_is_compared_with() {
    let w = work();
    w.opens("done", PASS);
    w.links("done");
    gate::open(&mut Cx::new(&w.p), "finish", "final", None).unwrap();
    w.links("finish");
    assert!(w.says_yes("finish")["outdated"].is_null());
    assert!(w.says_yes("done")["outdated"].is_null());
    w.commits(&[("label.txt", "Order")]);
    let rows = rows_of(told(&w.opens("finish", PASS)), APPROVED, "round 1 of the gate done");
    ends(&rows, &[": 1 file changed: label.txt"]);
}

/// The log as an engine wrote it that did not record the commit of the final page opened at `nth`.
fn forget_commit(w: &Work, nth: usize) {
    let key = w.p.read_key().unwrap();
    let mut lines = w.fx.intent_log_lines();
    let finals = lines.iter_mut().filter(|l| l["content"].is_object());
    let opening = finals.filter(|l| l["kind"] == "gate.opened").nth(nth).unwrap();
    opening.as_object_mut().unwrap().remove("content");
    let (mut text, mut last) = (String::new(), String::new());
    for line in &mut lines {
        let line = line.as_object_mut().unwrap();
        line.remove("h");
        line.insert("prev".into(), last.clone().into());
        last = bf::events::event_hash(&key, &last, line);
        line.insert("h".into(), last.clone().into());
        text.push_str(&format!("{}\n", serde_json::to_string(line).unwrap()));
    }
    fs::write(w.p.log_path(), text).unwrap();
    let mut head = bf::events::read_head(&w.p).unwrap();
    head.last_hash = last;
    bf::events::write_head(&w.p, &head).unwrap();
}

#[test]
fn an_approved_page_whose_commit_was_not_recorded_is_not_passed_over_for_another() {
    let w = work();
    w.round("done");
    w.commits(&[("label.txt", "Order")]);
    w.round("done");
    w.commits(&[("label.txt", "Pay")]);
    // With both recorded, the second is the one.
    let rows = rows_of(told(&w.opens("done", PASS)), APPROVED, "round 2");
    ends(&rows, &[": 1 file changed: label.txt"]);
    forget_commit(&w, 1);
    assert_eq!(told(&w.opens("done", PASS)), None);
}

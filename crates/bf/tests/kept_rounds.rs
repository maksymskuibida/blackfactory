//! What stood on the article of each round of a gate: kept beside the page data and named there with the round and its time.

use crate::checked_article::{built, data, design, open_again, own_page, recorded, takes, yes, ARTICLE, DESIGN};
use crate::common::*;
use bf::util::sha256_hex;
use serde_json::{json, Value};
use std::fs;

/// The article with another sentence on the paper.
fn saying(words: &str) -> String {
    ARTICLE.replace("One sheet is enough", words)
}

fn before(d: &Value) -> Vec<Value> {
    d["versions_before"].as_array().cloned().unwrap_or_default()
}

/// The text that a row names, when it is the one of its hash.
fn text(fx: &Fx, row: &Value) -> Option<String> {
    let text = fs::read_to_string(data(fx, row["file"].as_str()?)).unwrap();
    assert_eq!(json!(sha256_hex(text.as_bytes())), row["sha256"], "{row}");
    let whole: Value = serde_json::from_str(&text).unwrap();
    for point in whole["points"].as_array().unwrap() {
        assert!(point["h"].is_string());
        assert_eq!(row["points"][point["id"].as_str().unwrap()], point["h"], "{row}");
    }
    Some(text)
}

fn fields(rows: &[Value], field: &str) -> Vec<Value> {
    rows.iter().map(|r| r[field].clone()).collect()
}

/// The files with the texts of the rounds.
fn files(fx: &Fx) -> Vec<String> {
    let all = fs::read_dir(data(fx, "")).unwrap().flatten();
    let names = all.map(|e| e.file_name().to_string_lossy().into_owned());
    let mut names: Vec<String> = names.filter(|n| n.starts_with("shown-")).collect();
    names.sort();
    names
}

#[test]
fn three_rounds_are_named_with_their_texts_and_the_one_that_was_approved() {
    let fx = design();
    let one = recorded(&fx, &saying("One sheet"));
    let (d, _) = open_again(&fx, DESIGN);
    assert_eq!(before(&d).len(), 1);
    // Several builds within a round are one version, the last that was linked. What is built and never linked is none.
    recorded(&fx, &saying("Two sheets"));
    let two = recorded(&fx, &saying("Three sheets"));
    built(&fx, &saying("Nobody saw this"), &[]);
    yes(&fx);
    open_again(&fx, DESIGN);
    let three = recorded(&fx, &saying("Four sheets"));
    let (d, _) = open_again(&fx, DESIGN);
    let rows = before(&d);
    let texts: Vec<_> = rows.iter().map(|r| text(&fx, r)).collect();
    assert_eq!(texts, [Some(one), Some(two.clone()), Some(three)]);
    // The hashes of the points alone tell what changed from one version to the next.
    let of = |row: &Value, id: &str| row["points"][id].clone();
    assert_eq!(of(&rows[0], "speed"), of(&rows[1], "speed"));
    assert_ne!(of(&rows[0], "paper"), of(&rows[1], "paper"));
    assert_eq!(fields(&rows, "version"), [1, 2, 3]);
    assert_eq!(fields(&rows, "round"), [1, 2, 3]);
    assert_eq!(fields(&rows, "yes"), [Value::Null, json!("this"), Value::Null]);
    let log = fx.project().layout.intent_git().join("log/events.jsonl");
    let log = fs::read_to_string(log).unwrap();
    assert!(fields(&rows, "at").iter().all(|at| log.contains(at.as_str().unwrap())), "{rows:?}");
    assert_eq!(files(&fx).len(), 3, "one file for a round");
    // What a yes is compared with is the same as before.
    assert_eq!(d["approved_page"], json!({"file": "approved-gate-plan.json", "sha256": sha256_hex(two.as_bytes())}));
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
}

#[test]
fn a_round_that_was_not_shown_is_no_version_and_one_without_an_article_has_no_text() {
    let fx = design();
    let (d, _) = open_again(&fx, DESIGN);
    assert!(d.get("versions_before").is_none(), "{d}");
    own_page(&fx);
    yes(&fx);
    open_again(&fx, DESIGN);
    let (d, _) = open_again(&fx, DESIGN);
    let rows = before(&d);
    assert_eq!((rows.len(), &rows[0]["version"], &rows[0]["round"]), (1, &json!(1), &json!(2)));
    assert_eq!((&rows[0]["none"], &rows[0]["yes"]), (&json!("no_article"), &json!("this")));
    assert!(rows[0].get("file").is_none() && files(&fx).is_empty());
}

/// The yes was about the article before, so the one that was linked last is not called approved.
#[test]
fn a_yes_to_an_article_that_was_linked_over_in_its_round_is_told_apart() {
    let fx = design();
    recorded(&fx, ARTICLE);
    assert_eq!(fx.human("Yes, build it.").code, 0);
    let last = recorded(&fx, &saying("Two sheets"));
    takes(&fx, "Yes, build it.");
    let (d, _) = open_again(&fx, DESIGN);
    let rows = before(&d);
    assert_eq!((rows.len(), &rows[0]["yes"]), (1, &json!("other")));
    assert_eq!(text(&fx, &rows[0]), Some(last));
    assert_ne!(rows[0]["sha256"], d["approved_page"]["sha256"]);
}

/// An engine from before kept the article of the last yes and the one that was linked last, and nothing of the rounds.
#[test]
fn of_a_factory_from_before_only_what_it_still_has_is_kept() {
    for has_any in [true, false] {
        let fx = design();
        recorded(&fx, &saying("One sheet"));
        open_again(&fx, DESIGN);
        let two = recorded(&fx, &saying("Two sheets"));
        yes(&fx);
        open_again(&fx, DESIGN);
        let three = recorded(&fx, &saying("Three sheets"));
        for name in files(&fx) {
            fs::remove_file(data(&fx, &name)).unwrap();
        }
        if !has_any {
            fs::remove_file(data(&fx, "approved-gate-plan.json")).unwrap();
            fs::remove_file(data(&fx, "linked-gate-plan.json")).unwrap();
        }
        open_again(&fx, DESIGN);
        let four = recorded(&fx, &saying("Four sheets"));
        let (d, said) = open_again(&fx, DESIGN);
        let rows = before(&d);
        let texts: Vec<_> = rows.iter().map(|r| text(&fx, r)).collect();
        let old = |text: String| has_any.then_some(text);
        assert_eq!(texts, [None, old(two), old(three), Some(four)]);
        // The first version with a text says from where on it is known what changed.
        let none = rows.iter().take_while(|r| r["none"] == "not_kept").count();
        assert_eq!(none, if has_any { 1 } else { 3 });
        assert_eq!(fields(&rows, "version"), [1, 2, 3, 4]);
        assert!(!said.contains("is kept of version"), "{said}");
    }
}

#[test]
fn a_text_that_is_not_the_one_of_the_log_is_not_used_and_that_is_said() {
    let fx = design();
    recorded(&fx, ARTICLE);
    open_again(&fx, DESIGN);
    recorded(&fx, &saying("Two sheets"));
    let file = data(&fx, &files(&fx)[0]);
    let good = fs::read_to_string(&file).unwrap();
    fs::write(&file, good.replace("One sheet", "Ten sheets")).unwrap();
    let (d, said) = open_again(&fx, DESIGN);
    let rows = before(&d);
    assert_eq!(fields(&rows, "none"), [json!("not_kept"), Value::Null]);
    assert!(rows[0].get("file").is_none() && said.contains("What is kept of version 1"), "{said}");
    fs::write(&file, &good).unwrap();
    let (d, said) = open_again(&fx, DESIGN);
    assert_eq!(text(&fx, &before(&d)[0]), Some(good));
    assert!(!said.contains("is kept of version"), "{said}");
}

/// The text of the last round stands in the file of the linked article alone until the next round opens.
#[test]
fn a_linked_file_that_changed_since_its_link_is_said_in_one_line() {
    let fx = design();
    recorded(&fx, ARTICLE);
    open_again(&fx, DESIGN);
    recorded(&fx, &saying("Two sheets"));
    let file = data(&fx, "linked-gate-plan.json");
    let good = fs::read_to_string(&file).unwrap();
    let edited = good.replace("Two sheets", "Ten sheets");
    assert_ne!(edited, good);
    for bad in [edited.as_str(), "", "{\"manifests\": []}"] {
        fs::write(&file, bad).unwrap();
        let (d, said) = open_again(&fx, DESIGN);
        assert_eq!(fields(&before(&d), "none"), [Value::Null, json!("not_kept")], "{bad}");
        let about: Vec<&str> = said.lines().filter(|l| l.contains("linked-gate-plan.json")).collect();
        assert!(about.len() == 1 && about[0].contains("was changed since its link"), "{said}");
        assert!(about[0].contains("version 2 "), "{said}");
    }
    // The text of a link of before is no change: the lines of the log can come before the files.
    let first = fs::read_to_string(data(&fx, &files(&fx)[0])).unwrap();
    fs::write(&file, json!({"manifests": [first]}).to_string()).unwrap();
    let (d, said) = open_again(&fx, DESIGN);
    assert_eq!(before(&d)[1]["none"], "not_kept");
    assert!(!said.contains("since its link"), "{said}");
    // Put back, the text is used, and from then on it has a file of its own.
    fs::write(&file, &good).unwrap();
    let (d, said) = open_again(&fx, DESIGN);
    assert!(before(&d)[1]["file"].is_string() && !said.contains("since its link"), "{said}");
    fs::write(&file, &edited).unwrap();
    let (d, said) = open_again(&fx, DESIGN);
    assert!(before(&d)[1]["file"].is_string() && !said.contains("since its link"), "{said}");
}

/// The list stays short, its numbers go on, and no text is deleted.
#[test]
fn the_page_data_lists_the_last_five_versions_and_every_text_stays() {
    let fx = design();
    let mut all = Vec::new();
    for n in 1..=7 {
        all.push(Some(recorded(&fx, &saying(&format!("{n} sheets")))));
        open_again(&fx, DESIGN);
    }
    let (d, _) = open_again(&fx, DESIGN);
    let rows = before(&d);
    assert_eq!(fields(&rows, "version"), [3, 4, 5, 6, 7]);
    let texts: Vec<_> = rows.iter().map(|r| text(&fx, r)).collect();
    assert_eq!(texts, all[2..]);
    assert_eq!(files(&fx).len(), 7);
}

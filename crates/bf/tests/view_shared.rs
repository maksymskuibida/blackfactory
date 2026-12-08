//! The shared module and the dispatch of the view split (U-1): a record holding an HTML comment opener
//! gives page data with no literal opener that parses as JSON (TH-2), the dispatch names every kind, and
//! the catalogue names every page.

mod common;
use common::*;
use serde_json::json;
use std::path::Path;

fn real_template() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views/templates/page.html")
}

#[test]
fn a_record_with_a_comment_opener_gives_data_that_parses_and_holds_no_opener() {
    let text = "before <!-- middle </script> <script>alert(1)</script> after \u{2028} end";
    let data = json!({
        "contract": 1, "kind": "gate", "id": "g", "project": "p",
        "page": {"title": "T", "crumbs": [], "status": {"text": "x", "tone": "ok"}, "lede": "", "facts": []},
        "sections": [],
        "records": [{"title": "R-1.toml", "format": "toml", "text": text}],
    });
    let html = bf::view::render(&data, &real_template()).unwrap();
    let open = html.find("id=\"bf-data\">").unwrap() + "id=\"bf-data\">".len();
    let raw = &html[open..open + html[open..].find("</script>").unwrap()];
    assert!(!raw.contains("<!--"), "a literal comment opener is left");
    let parsed: serde_json::Value = serde_json::from_str(raw).expect("the data is not JSON");
    assert_eq!(parsed["records"][0]["text"], text);
}

#[test]
fn a_title_marker_in_record_text_is_not_filled_and_the_data_stays_json() {
    let title = "He said \"hi\" \\ back";
    let data = json!({
        "contract": 1, "kind": "amendment", "id": "A-1", "project": "p",
        "page": {"title": title, "crumbs": [], "status": {"text": "x", "tone": "ok"}, "lede": "", "facts": []},
        "sections": [],
        "records": [{"title": "A-1.toml", "format": "toml", "text": "before /*BF_TITLE*/ after"}],
    });
    let html = bf::view::render(&data, &real_template()).unwrap();
    let open = html.find("id=\"bf-data\">").unwrap() + "id=\"bf-data\">".len();
    let raw = &html[open..open + html[open..].find("</script>").unwrap()];
    let parsed: serde_json::Value = serde_json::from_str(raw).expect("the data is not JSON");
    assert_eq!(parsed, data);
    assert!(html.contains("<title>He said \"hi\" \\ back \u{b7} Black Factory</title>"));
}

#[test]
fn the_dispatch_names_every_kind_and_refuses_an_unknown_one() {
    for k in [
        "index",
        "gate",
        "questions",
        "ledger",
        "plan",
        "run",
        "checkpoint",
        "coverage",
        "amendment",
        "map",
    ] {
        assert!(bf::view::KINDS.contains(&k), "{k}");
    }
    let fx = Fx::tiny_project();
    let out = fx.bf(&["view", "nosuchkind", "--json"]);
    assert_ne!(out.code, 0, "an unknown kind was built");
    let all = out.all();
    assert!(all.contains("not a page kind"), "{all}");
    assert!(all.contains("amendment") && all.contains("map"), "{all}");
}

#[test]
fn the_index_lists_the_catalogue_pages_it_builds() {
    // An intent with a run lists the pages of its state; an empty intent lists none (S-2).
    let fx = Fx::tiny_run();
    let v = fx.must(&["view", "index", "--json"]).json();
    let ids: Vec<&str> = v["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["rows"].as_array().unwrap())
        .filter_map(|r| r["id"].as_str())
        .collect();
    for n in ["plan", "run", "ledger", "coverage"] {
        assert!(ids.contains(&n), "{n}");
    }
}

#[test]
fn the_catalogue_names_every_page_the_index_lists() {
    let names: Vec<&str> = bf::view::shared::CATALOGUE.iter().map(|p| p.name).collect();
    for n in [
        "questions-<stage>",
        "questions-<unit>",
        "amendment-<A-n>",
        "map",
        "plan",
        "run",
        "ledger",
        "coverage",
        "index",
    ] {
        assert!(names.contains(&n), "{n}");
    }
}

fn words(t: &str) -> Vec<String> {
    bf::view::shared::plain_words(t)
}

fn snap(rec: serde_json::Value) -> serde_json::Value {
    json!({"R-1": {"rec": rec}})
}

fn changes(revs: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let r: Vec<(u32, &serde_json::Value)> = revs
        .iter()
        .enumerate()
        .map(|(i, s)| (i as u32 + 1, s))
        .collect();
    bf::view::shared::revision_changes(&r)["R-1"].clone()
}

fn pairs(c: &[serde_json::Value]) -> Vec<(String, u64, String)> {
    c.iter()
        .map(|x| {
            (
                x["kind"].as_str().unwrap().to_string(),
                x["revision"].as_u64().unwrap(),
                x["word"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

#[test]
fn plain_words_hold_no_markdown_marker() {
    let md = "# Head\n- item **bold** one\n1. second `code`\n| a | b |\n|---|---|\n| cell x | [link text](http://x.y/z) |\n```\nfn\n```";
    let w = words(md);
    assert_eq!(
        w,
        [
            "Head", "item", "bold", "one", "second", "code", "a", "b", "cell", "x", "link", "text",
            "fn"
        ]
    );
    for x in &w {
        assert!(!x.contains(['|', '[', ']', '*', '`', '(']), "{x}");
    }
}

#[test]
fn three_changed_words_are_listed_exactly_inside_a_list_a_table_and_a_link() {
    let a = "- first item here\n\n| h1 | h2 |\n|---|---|\n| one | two |\n\nsee [the old link](http://e.x)";
    let b = "- first thing here\n\n| h1 | h2 |\n|---|---|\n| one | three |\n\nsee [the new link](http://e.x)";
    let c = changes(&[
        snap(json!({"id": "R-1", "text": a})),
        snap(json!({"id": "R-1", "text": b})),
    ]);
    let got = pairs(&c);
    assert_eq!(c.len(), 6);
    for (k, w) in [
        ("added", "thing"),
        ("added", "three"),
        ("added", "new"),
        ("removed", "item"),
        ("removed", "two"),
        ("removed", "old"),
    ] {
        assert!(
            got.contains(&(k.to_string(), 2, w.to_string())),
            "{k} {w}: {got:?}"
        );
    }
    let ws = words(b);
    for x in c.iter().filter(|x| x["kind"] == "added") {
        assert_eq!(
            ws[x["index"].as_u64().unwrap() as usize],
            x["word"].as_str().unwrap()
        );
        assert_eq!(x["field"], "text");
    }
}

#[test]
fn a_removed_word_is_listed_and_a_changed_link_list_is_marked() {
    let c = changes(&[
        snap(json!({"id": "R-1", "text": "keep the old word", "links": ["A-1"]})),
        snap(json!({"id": "R-1", "text": "keep the word", "links": ["A-1", "A-2"]})),
    ]);
    assert!(c.contains(
        &json!({"field": "text", "kind": "removed", "revision": 2, "index": 2, "word": "old"})
    ));
    assert!(c.contains(&json!({"field": "links", "kind": "changed", "revision": 2})));
    assert_eq!(c.len(), 2);
}

#[test]
fn an_earlier_revision_keeps_its_number_when_a_later_one_leaves_it() {
    let r1 = snap(json!({"id": "R-1", "text": "alpha beta gamma"}));
    let r2 = snap(json!({"id": "R-1", "text": "alpha BETA gamma"}));
    let r3 = snap(json!({"id": "R-1", "text": "start alpha BETA gamma delta"}));
    let r4 = snap(json!({"id": "R-1", "text": "start alpha BETA gamma delta"}));
    let c = changes(&[r1.clone(), r2.clone()]);
    assert_eq!(
        pairs(&c),
        [
            ("removed".into(), 2, "beta".into()),
            ("added".into(), 2, "BETA".into())
        ]
    );
    let c = changes(&[r1, r2, r3, r4]);
    let added: Vec<_> = c
        .iter()
        .filter(|x| x["kind"] == "added")
        .map(|x| {
            (
                x["revision"].as_u64().unwrap(),
                x["index"].as_u64().unwrap(),
                x["word"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(added, [(3, 0, "start"), (2, 2, "BETA"), (3, 4, "delta")]);
    let rem = c.iter().find(|x| x["kind"] == "removed").unwrap();
    assert_eq!(
        (rem["revision"].as_u64(), rem["index"].as_u64()),
        (Some(2), Some(2))
    );
}

#[test]
fn a_record_changed_by_an_earlier_revision_only_keeps_its_list_and_an_untouched_one_has_none() {
    let a = json!({"R-1": {"rec": {"id": "R-1", "text": "one two"}}, "R-2": {"rec": {"id": "R-2", "text": "same"}}});
    let b = json!({"R-1": {"rec": {"id": "R-1", "text": "one three"}}, "R-2": {"rec": {"id": "R-2", "text": "same"}}});
    let m = bf::view::shared::revision_changes(&[(1, &a), (2, &b), (3, &b)]);
    assert_eq!(m["R-1"].len(), 2);
    assert!(m["R-1"].iter().all(|x| x["revision"] == 2));
    assert!(m["R-2"].is_empty());
    let mut rows = vec![json!({"id": "R-1"}), json!({"id": "R-2"})];
    bf::view::shared::attach_changes(&mut rows, &m);
    assert_eq!(rows[0]["changes"].as_array().unwrap().len(), 2);
    assert_eq!(rows[1]["changes"], json!([]));
}

#[test]
fn inline_code_and_unopened_marks_keep_their_letters() {
    assert_eq!(words("the `a | b` span"), ["the", "a", "|", "b", "span"]);
    assert_eq!(
        words("path `~/.claude/*.rs` here"),
        ["path", "~/.claude/*.rs", "here"]
    );
    assert_eq!(words("`x * y ~ z`"), ["x", "*", "y", "~", "z"]);
    assert_eq!(
        words("2*3 and [note] and \\*star"),
        ["2*3", "and", "[note]", "and", "*star"]
    );
    assert_eq!(
        words("**bold** and *it* and ~~gone~~"),
        ["bold", "and", "it", "and", "gone"]
    );
    assert_eq!(words("snake_case_name stays"), ["snake_case_name", "stays"]);
}

#[test]
fn a_built_gate_page_row_carries_its_change_list() {
    let fx = Fx::new();
    fx.tiny();
    for open in [false, true] {
        if open {
            fx.must(&["gate", "open", "plan"]);
        }
        let v = fx.must(&["view", "gate", "plan"]).json();
        let mut seen = 0;
        for sec in v["sections"].as_array().unwrap() {
            for row in sec["rows"].as_array().into_iter().flatten() {
                let id = row["id"].as_str().unwrap_or("");
                let record = id.split_once('-').is_some_and(|(a, b)| {
                    a.chars().all(|c| c.is_ascii_uppercase())
                        && !b.is_empty()
                        && b.chars().all(|c| c.is_ascii_digit())
                });
                if !record || row["round"] == "removed" {
                    continue;
                }
                assert!(row["changes"].is_array(), "{} has no changes", row["id"]);
                seen += 1;
            }
        }
        assert!(seen > 0);
    }
}

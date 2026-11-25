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
    let fx = Fx::tiny_project();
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

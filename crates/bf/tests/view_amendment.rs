//! The amendment page data (C-22, R-32, TH-13): the reason, the changed records field by field with old and
//! new values, then the unchanged records, the refusal of an ID that is no amendment and no private path or
//! link.

mod common;
use common::*;
use std::fs;

const X4: &str = "id=\"X-4\"\nkind=\"check\"\ntitle=\"Folder\"\nhow=\"command\"\ncommand=\"test -d src\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n";

fn put_check(fx: &Fx, text: &str) {
    let f = fx.root.join("x.toml");
    fs::write(&f, text).unwrap();
    let o = fx.bf(&[
        "record",
        "put",
        "check",
        "--file",
        f.to_str().unwrap(),
        "--replace",
    ]);
    let _ = fs::remove_file(&f);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// A started run whose plan gate approved its records, then one check changed (its command) and the
/// repair amendment of U-1 narrowed over its whole impact: X-4 is a changed record with an old version,
/// the rest of the set is unchanged.
fn narrowed() -> Fx {
    let fx = Fx::tiny_project();
    put_check(&fx, X4);
    fx.commit_all("x4");
    fx.start_test_run();
    // A started unit puts a working copy path and a branch name in the log.
    fx.must(&["unit", "start", "U-1", "--json"]);
    fx.must(&["amend", "open", "--repair", "U-1", "--json"]);
    fx.must(&["amend", "revise", "U-1", "X-4"]);
    put_check(&fx, &X4.replace("test -d src", "test -d src/lib"));
    let revised = fx.must(&["amend", "revise", "U-1", "--json"]).json();
    let keep: Vec<String> = revised["impact_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    let f = fx.root.join("narrow.json");
    fs::write(
        &f,
        serde_json::json!({"amend": "A-1", "keep": keep, "waive": [],
            "reasons": {"X-4": "The folder check must look deeper."}})
        .to_string(),
    )
    .unwrap();
    fx.must(&["amend", "narrow", "--file", f.to_str().unwrap()]);
    fx
}

fn page(fx: &Fx) -> serde_json::Value {
    fx.must(&["view", "amendment", "A-1", "--json"]).json()
}

#[test]
fn the_page_and_the_index_name_the_amendment_in_words_not_in_ids() {
    let fx = narrowed();
    let v = page(&fx);
    assert_eq!(v["page"]["title"], "The folder check must look deeper", "{}", v["page"]);
    assert_eq!(v["amendment"]["title"], "The folder check must look deeper");
    assert_eq!(v["amendment"]["id"], "A-1");
    let idx = fx.must(&["view", "index", "--json"]).json().to_string();
    assert!(idx.contains("The folder check must look deeper"), "{idx}");
}

#[test]
fn the_page_carries_the_findings_of_the_amendments_review() {
    let fx = narrowed();
    let none = page(&fx);
    assert!(
        none["review"]["findings"]["holding"].as_array().unwrap().is_empty()
            && none["review"]["findings"]["low"].as_array().unwrap().is_empty(),
        "no findings yet: {}",
        none["review"]
    );
    for (id, sev) in [("F-1", "medium"), ("F-2", "low")] {
        let text = format!(
            "id=\"{id}\"\nkind=\"finding\"\ntitle=\"Title of {id}\"\namendment=\"A-1\"\nseverity=\"{sev}\"\naction=\"Change it\"\n"
        );
        let o = fx.put("finding", &text);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let v = page(&fx);
    let holding = v["review"]["findings"]["holding"].as_array().unwrap();
    let low = v["review"]["findings"]["low"].as_array().unwrap();
    assert_eq!(holding.len(), 1, "{}", v["review"]);
    assert_eq!(low.len(), 1, "{}", v["review"]);
    assert_eq!(holding[0]["id"], "F-1");
    assert_eq!(holding[0]["outcome"], "open");
    assert_eq!(holding[0]["action"], "Change it");
    assert_eq!(low[0]["id"], "F-2");
}

#[test]
fn the_page_names_the_amendment_and_gives_its_reason() {
    let fx = narrowed();
    let v = page(&fx);
    assert_eq!(v["kind"], "amendment");
    let title = v["page"]["title"].as_str().unwrap();
    assert_eq!(title, "The folder check must look deeper");
    assert_eq!(v["amendment"]["id"], "A-1");
    assert_eq!(v["amendment"]["reason"], "The folder check must look deeper.");
}

#[test]
fn changed_records_come_first_and_then_the_unchanged_ones() {
    let fx = narrowed();
    let v = page(&fx);
    let ids: Vec<&str> = v["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["changed", "unchanged"]);
    let a = &v["amendment"];
    let changed = a["changed"].as_array().unwrap();
    let unchanged = a["unchanged"].as_array().unwrap();
    assert!(!unchanged.is_empty(), "{a}");
    let x4 = changed
        .iter()
        .find(|c| c["id"] == "X-4")
        .unwrap_or_else(|| panic!("X-4 not changed: {a}"));
    assert_eq!(x4["how"], "changed");
    let cmd = x4["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["field"] == "command")
        .unwrap();
    assert_eq!(cmd["old"], "test -d src");
    assert_eq!(cmd["new"], "test -d src/lib");
    assert_eq!(cmd["changed"], true);
    assert!(!cmd["changes"].as_array().unwrap().is_empty(), "{cmd}");
    for c in changed {
        for f in c["fields"].as_array().unwrap() {
            assert!(f.get("old").is_some() && f.get("new").is_some(), "{f}");
            assert!(f["changes"].is_array(), "{f}");
        }
        assert!(!unchanged.iter().any(|u| u["id"] == c["id"]));
    }
    for u in unchanged {
        assert!(u["fields"].as_array().is_some_and(|f| !f.is_empty()), "{u}");
    }
    assert_eq!(v["page"]["facts"][0]["value"], changed.len().to_string());
    assert_eq!(v["page"]["facts"][1]["value"], unchanged.len().to_string());
    // The rows follow the same order and the tag words come from the strings.
    let rows = |i: usize| v["sections"][i]["rows"].as_array().unwrap().len();
    assert_eq!((rows(0), rows(1)), (changed.len(), unchanged.len()));
    let row = v["sections"][0]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "X-4")
        .unwrap();
    assert_eq!(
        row["handled"]["text"],
        bf::strings::t("view.amendment.how.changed", &[])
    );
}

#[test]
fn an_id_that_is_not_an_amendment_is_refused_by_name() {
    let fx = narrowed();
    for arg in ["R-2", "A-9"] {
        let o = fx.refused(&["view", "amendment", arg]);
        assert!(o.stderr.contains(arg), "{}", o.stderr);
        assert!(
            o.stderr.contains(&bf::strings::t(
                "view.amendment.not_amendment.worked_when",
                &[]
            )),
            "{}",
            o.stderr
        );
    }
    let o = fx.refused(&["view", "amendment"]);
    assert!(o.stderr.contains("not an amendment"), "{}", o.stderr);
}

#[test]
fn no_path_branch_or_link_reaches_the_page_data() {
    let fx = narrowed();
    let out = fx.must(&["view", "amendment", "A-1", "--json"]).stdout;
    let log = fs::read_to_string(fx.root.join("factory/log/events.jsonl")).unwrap();
    // Everything the log holds under a path, branch, work or link key, found in every event.
    let mut private: Vec<String> = Vec::new();
    fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(m) => {
                for (k, x) in m {
                    let k = k.to_lowercase();
                    let named = ["path", "branch", "work", "link", "url", "artifact", "dir"]
                        .iter()
                        .any(|w| k.contains(w));
                    if let (true, Some(s)) = (named, x.as_str()) {
                        if s.len() > 3 {
                            out.push(s.to_string());
                        }
                    }
                    walk(x, out);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            serde_json::Value::String(s)
                if (s.starts_with('/') && s.contains(".bf") || s.contains("claude.ai")) => {
                    out.push(s.clone());
                }
            _ => {}
        }
    }
    for l in log.lines() {
        if let Ok(e) = serde_json::from_str::<serde_json::Value>(l) {
            walk(&e, &mut private);
        }
    }
    // The run's own working copy and branch are in the log, so the scan below has something to find.
    assert!(!private.is_empty(), "the log holds no path, branch or link");
    for bad in &private {
        assert!(!out.contains(bad.as_str()), "{bad} in the page data");
    }
    for bad in [
        fx.root.to_string_lossy().to_string(),
        fx.state_dir().to_string_lossy().to_string(),
        "/.bf/".to_string(),
        "claude.ai".to_string(),
        "\"branch\"".to_string(),
        "\"work\"".to_string(),
    ] {
        assert!(!out.contains(&bad), "{bad} in the page data");
    }
}

#[test]
fn the_index_lists_the_amendment_page() {
    let fx = narrowed();
    let o = fx.must(&["view", "index", "--json"]).stdout;
    assert!(o.contains("amendment-A-1.html"), "{o}");
}

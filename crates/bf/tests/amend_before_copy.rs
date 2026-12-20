//! An open amendment shows each record's "before" as the record stood, approved, when the amendment
//! opened: taken once, never rewritten by a later put, and read from the same copy by the amendment
//! page data and the amendment reviewer's brief.

mod common;
use common::*;
use std::fs;

fn check(id: &str, cmd: &str) -> String {
    format!(
        "id=\"{id}\"\nkind=\"check\"\ntitle=\"Folder {id}\"\nhow=\"command\"\ncommand=\"{cmd}\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"
    )
}

fn put(fx: &Fx, text: &str, replace: bool) {
    let f = fx.root.join("x.toml");
    fs::write(&f, text).unwrap();
    let mut args = vec!["record", "put", "check", "--file", f.to_str().unwrap()];
    if replace {
        args.push("--replace");
    }
    let o = fx.bf(&args);
    let _ = fs::remove_file(&f);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// An approved plan with X-4 and X-5, an amendment opened over both, each put twice (with a commit
/// between, as a conductor does), and a third record X-6 that is new in the amendment.
fn live_sequence() -> Fx {
    live_sequence_as(true)
}

fn live_sequence_as(repair: bool) -> Fx {
    let fx = Fx::tiny_project();
    put(&fx, &check("X-4", "test -d src"), false);
    put(&fx, &check("X-5", "test -d src"), false);
    fx.commit_all("approved");
    fx.start_test_run();
    fx.must(&["unit", "start", "U-1", "--json"]);
    if repair {
        fx.must(&["amend", "open", "--repair", "U-1", "--json"]);
    } else {
        fx.must(&["amend", "open", "X-4", "X-5", "--json"]);
    }
    let who = if repair { "U-1" } else { "X-4" };
    fx.must(&["amend", "revise", who, "X-4", "X-5"]);
    put(&fx, &check("X-4", "test -d src/a"), true);
    put(&fx, &check("X-5", "test -d src/a"), true);
    fx.commit_all("first drafts");
    put(&fx, &check("X-4", "test -d src/b"), true);
    put(&fx, &check("X-5", "test -d src/b"), true);
    fx.must(&["amend", "revise", who, "X-4", "X-5", "X-6"]);
    put(&fx, &check("X-6", "test -d src/c"), false);
    fx
}

fn narrow(fx: &Fx) {
    let revised = fx.must(&["amend", "revise", "U-1", "--json"]).json();
    let keep: Vec<String> = revised["impact_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    let f = fx.root.join("narrow.json");
    let reasons = serde_json::json!({"X-4": "a", "X-5": "b", "X-6": "c"});
    fs::write(
        &f,
        serde_json::json!({"amend": "A-1", "keep": keep, "waive": [], "reasons": reasons}).to_string(),
    )
    .unwrap();
    fx.must(&["amend", "narrow", "--file", f.to_str().unwrap()]);
}

fn old_of(page: &serde_json::Value, id: &str) -> Option<String> {
    let c = page["amendment"]["changed"]
        .as_array()?
        .iter()
        .find(|c| c["id"] == id)?;
    let f = c["fields"].as_array()?.iter().find(|f| f["field"] == "command")?;
    f["old"].as_str().map(|s| s.to_string())
}

#[test]
fn the_page_shows_the_approved_command_as_before() {
    let fx = live_sequence();
    narrow(&fx);
    let v = fx.must(&["view", "amendment", "A-1", "--json"]).json();
    assert_eq!(old_of(&v, "X-4").as_deref(), Some("test -d src"), "{v}");
    assert_eq!(old_of(&v, "X-5").as_deref(), Some("test -d src"), "{v}");
    let x6 = v["amendment"]["changed"].as_array().unwrap().iter().find(|c| c["id"] == "X-6").unwrap();
    assert_eq!(x6["how"], "new", "{x6}");
}

#[test]
fn the_reviewers_brief_shows_the_approved_text_as_before() {
    let fx = live_sequence_as(false);
    let o = fx.must(&["review", "brief", "amendment", "--subject", "A-1"]);
    let path = o.stdout.lines().find(|l| l.ends_with(".md")).map(|l| l.trim().to_string());
    let md = match path {
        Some(p) => fs::read_to_string(p).unwrap(),
        None => o.stdout.clone(),
    };
    assert!(md.contains("src/b"), "the after is the record now: {md}");
    assert!(md.contains("test -d src\""), "the before is the approved record: {md}");
    assert!(!md.contains("src/a"), "an earlier draft is never the before: {md}");
}

#[test]
fn a_batch_put_of_the_records_leaves_the_before_alone() {
    let fx = Fx::tiny_project();
    put(&fx, &check("X-4", "test -d src"), false);
    put(&fx, &check("X-5", "test -d src"), false);
    fx.commit_all("approved");
    fx.start_test_run();
    fx.must(&["unit", "start", "U-1", "--json"]);
    fx.must(&["amend", "open", "--repair", "U-1", "--json"]);
    fx.must(&["amend", "revise", "U-1", "X-4", "X-5"]);
    for round in ["a", "b"] {
        let mut files = vec![];
        for id in ["X-4", "X-5"] {
            let f = fx.root.join(format!("{id}.toml"));
            fs::write(&f, check(id, &format!("test -d src/{round}"))).unwrap();
            files.push(f);
        }
        let mut args = vec!["record", "put", "check", "--replace"];
        for f in &files {
            args.push("--file");
            args.push(f.to_str().unwrap());
        }
        let o = fx.bf(&args);
        assert_eq!(o.code, 0, "{}", o.all());
        for f in files {
            fs::remove_file(f).unwrap();
        }
        fx.commit_all(round);
    }
    narrow(&fx);
    let v = fx.must(&["view", "amendment", "A-1", "--json"]).json();
    assert_eq!(old_of(&v, "X-4").as_deref(), Some("test -d src"), "{v}");
    assert_eq!(old_of(&v, "X-5").as_deref(), Some("test -d src"), "{v}");
}

#[test]
fn the_page_and_the_brief_read_the_same_before() {
    let fx = live_sequence_as(false);
    let o = fx.must(&["review", "brief", "amendment", "--subject", "A-1"]);
    assert!(o.stdout.contains("A-1"), "{}", o.stdout);
    narrow(&fx);
    let v = fx.must(&["view", "amendment", "A-1", "--json"]).json();
    assert_eq!(old_of(&v, "X-4").as_deref(), Some("test -d src"), "{v}");
}

/// A narrowed amendment with the "before" copies the old engine stored: a draft for X-4.
fn with_old_copies() -> Fx {
    let fx = live_sequence();
    narrow(&fx);
    let p = fx.project();
    let st = bf::events::replay(&p).unwrap();
    let a = st.amends.iter().find(|a| a.id == "A-1").unwrap();
    let mut changes = a.changes.clone();
    for c in changes.iter_mut().filter(|c| c["id"] == "X-4") {
        c["was"]["command"] = serde_json::json!("test -d src/a");
    }
    bf::events::append(
        &p,
        "amend.narrow",
        serde_json::json!({"amend": "A-1", "keep": a.keep, "waive": a.waive, "reasons": a.reasons,
            "set_hash": a.fingerprint, "changes": changes}),
    )
    .unwrap();
    fx
}

#[test]
fn doctor_names_a_wrong_stored_copy_and_the_command_that_rebuilds_it() {
    let fx = with_old_copies();
    let v = fx.must(&["view", "amendment", "A-1", "--json"]).json();
    assert_eq!(old_of(&v, "X-4").as_deref(), Some("test -d src/a"), "built with the old behaviour: {v}");
    let d = fx.bf(&["doctor"]);
    let all = d.all();
    assert!(all.contains("X-4") && all.contains("bf amend narrow --again A-1"), "{all}");
    let r = fx.must(&["amend", "narrow", "--again", "A-1", "--json"]).json();
    assert_eq!(r["rebuilt_before"], true, "{r}");
    let v = fx.must(&["view", "amendment", "A-1", "--json"]).json();
    assert_eq!(old_of(&v, "X-4").as_deref(), Some("test -d src"), "{v}");
    assert_eq!(old_of(&v, "X-5").as_deref(), Some("test -d src"), "{v}");
    let d = fx.bf(&["doctor"]);
    assert!(!d.all().contains("bf amend narrow --again"), "{}", d.all());
}

#[test]
fn rebuilding_needs_a_narrowed_amendment() {
    let fx = live_sequence();
    let o = fx.refused(&["amend", "narrow", "--again", "A-1"]);
    assert!(o.stderr.contains("no amendment is narrowed"), "{}", o.stderr);
}

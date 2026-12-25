//! U-18 (C-11, D-63, T-1, TH-9, TH-16): the sealed summary of each intent, written by the read that
//! builds it, checked at the next read by its seal, its names and its head, and rebuilt when any of them fails.

use crate::common;
#[path = "support/wall_time.rs"]
mod wall_time;
use common::*;
use serde_json::json;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use bf::events::{self, Event, Scope};
use bf::store::Project;
use bf::standing::summary;

const SESSION: &str = "sess-sum";

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": SESSION,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let line = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn new_intent(fx: &Fx, name: &str) {
    let words = format!("Start the {name} work.");
    say(fx, &words);
    let o = bfs(fx, &["intent", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn file_of(fx: &Fx, name: &str) -> PathBuf {
    fx.root
        .join(".bf/intents/default")
        .join(name)
        .join("summary.json")
}

fn project(fx: &Fx) -> Project {
    let mut p = Project::discover_in(&fx.root, "default", "alpha").unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    p
}

fn two() -> Fx {
    let fx = Fx::new();
    new_intent(&fx, "alpha");
    new_intent(&fx, "beta");
    fx
}

/// The summary as a reader of another intent gets it.
fn read(p: &Project, space: &str, name: &str) -> bf::refusal::R<summary::Summary> {
    summary::read_stored(p, space, name).map(|(s, _)| s)
}

fn list_json(fx: &Fx) -> serde_json::Value {
    let o = bfs(fx, &["intent", "list", "--all", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()
}

#[test]
fn intent_summaries_the_first_list_writes_a_sealed_summary_for_each_intent() {
    let fx = two();
    assert!(!file_of(&fx, "alpha").exists());
    list_json(&fx);
    for n in ["alpha", "beta"] {
        let v: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(file_of(&fx, n)).unwrap()).unwrap();
        assert_eq!(v["space"], "default");
        assert_eq!(v["intent"], n);
        assert_eq!(v["state"], "design");
        assert!(v["seal"].as_str().unwrap().len() >= 32);
        assert_eq!(v["wait_kinds"], json!([]));
    }
}

#[test]
fn intent_summaries_the_read_after_an_append_gives_and_writes_the_new_head() {
    let fx = two();
    let p = project(&fx);
    list_json(&fx);
    bf::context::record::append_to(
        &p,
        &Scope::Intent {
            space: "default".into(),
            intent: "alpha".into(),
        },
        Event::new("cost.recorded", json!({"n": 1})),
    )
    .unwrap();
    let s = read(&p, "default", "alpha").unwrap();
    let v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(file_of(&fx, "alpha")).unwrap()).unwrap();
    assert_eq!(v["head_count"], events::read_head(&p).unwrap().count);
    let head = events::read_head(&p).unwrap();
    assert_eq!(v["head_hash"], head.last_hash.as_str());
    assert_eq!(s.head_count, head.count);
}

#[test]
fn intent_summaries_a_summary_edited_by_hand_is_replayed_and_rewritten() {
    let fx = two();
    list_json(&fx);
    let f = file_of(&fx, "alpha");
    let mut v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
    v["state"] = json!("complete");
    let edited = v.to_string();
    fs::write(&f, &edited).unwrap();
    let l = list_json(&fx);
    let a = l["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "alpha")
        .unwrap()
        .clone();
    assert_eq!(a["state"], "design");
    assert_ne!(fs::read_to_string(&f).unwrap(), edited);
    let p = project(&fx);
    assert_eq!(
        read(&p, "default", "alpha").unwrap().state,
        "design"
    );
}

#[test]
fn intent_summaries_a_summary_copied_from_another_intent_is_refused_by_its_seal() {
    let fx = two();
    list_json(&fx);
    let a = fs::read_to_string(file_of(&fx, "alpha")).unwrap();
    fs::write(file_of(&fx, "beta"), &a).unwrap();
    let p = project(&fx);
    let s = read(&p, "default", "beta").unwrap();
    assert_eq!(s.intent, "beta");
    let on_disk: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(file_of(&fx, "beta")).unwrap()).unwrap();
    assert_eq!(on_disk["intent"], "beta");
    assert_ne!(on_disk["seal"], serde_json::from_str::<serde_json::Value>(&a).unwrap()["seal"]);
}

#[test]
fn intent_summaries_a_missing_or_stale_summary_is_rebuilt() {
    let fx = two();
    list_json(&fx);
    fs::remove_file(file_of(&fx, "alpha")).unwrap();
    list_json(&fx);
    assert!(file_of(&fx, "alpha").is_file());
    // A summary whose head is not the intent's head: put the old one back after an append.
    let old = fs::read_to_string(file_of(&fx, "alpha")).unwrap();
    let p = project(&fx);
    bf::context::record::append_to(
        &p,
        &Scope::Intent {
            space: "default".into(),
            intent: "alpha".into(),
        },
        Event::new("cost.recorded", json!({"n": 2})),
    )
    .unwrap();
    fs::write(file_of(&fx, "alpha"), &old).unwrap();
    let s = read(&p, "default", "alpha").unwrap();
    assert_eq!(s.head_count, events::read_head(&p).unwrap().count);
    assert_ne!(fs::read_to_string(file_of(&fx, "alpha")).unwrap(), old);
}

#[test]
fn intent_summaries_garbage_in_the_file_is_replaced() {
    let fx = two();
    list_json(&fx);
    fs::write(file_of(&fx, "beta"), "not json").unwrap();
    let l = list_json(&fx);
    assert!(l["intents"].as_array().unwrap().iter().any(|r| r["name"] == "beta"));
    let v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(file_of(&fx, "beta")).unwrap()).unwrap();
    assert_eq!(v["intent"], "beta");
}

/// T-1: the lists with 20 intents. A timing test: the default suite leaves it out.
#[test]
fn timing_lists_twenty_intents() {
    let fx = Fx::new();
    for i in 0..20 {
        new_intent(&fx, &format!("work{i}"));
    }
    let stats = |v: &mut Vec<f64>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        (v[v.len() / 2], v[((v.len() as f64 - 1.0) * 0.99).round() as usize])
    };
    // The slow path: every summary gone, one list rebuilds them all.
    let files: Vec<PathBuf> = (0..20)
        .map(|i| file_of(&fx, &format!("work{i}")))
        .collect();
    for f in &files {
        let _ = fs::remove_file(f);
    }
    let (_, took) = wall_time::measure(|| list_json(&fx));
    let rebuild = wall_time::ms(took);
    println!("rebuild of 20 summaries: {rebuild:.0} ms");
    assert!(files.iter().all(|f| f.is_file()), "every summary is back");
    wall_time::budget("rebuild of 20 summaries", rebuild, 5000.0);
    for args in [&["intent", "list"][..], &["space", "list"][..]] {
        let mut v = Vec::new();
        for _ in 0..200 {
            let (o, took) = wall_time::measure(|| bfs(&fx, args));
            v.push(wall_time::ms(took));
            assert_eq!(o.code, 0, "{}", o.all());
        }
        let (med, p99) = stats(&mut v);
        println!("{args:?}: median {med:.0} ms, p99 {p99:.0} ms");
        wall_time::budget(&format!("{args:?} median"), med, 250.0);
        wall_time::budget(&format!("{args:?} p99"), p99, 1000.0);
    }
}


// ---- the lists and the standing of an intent ----

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n";

fn row(fx: &Fx) -> serde_json::Value {
    let o = fx.must(&["intent", "list", "--json"]).json();
    o["intents"][0].clone()
}

fn write_design(fx: &Fx, text: &str) {
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), text).unwrap();
}

/// An intent whose design gate the human approved.
fn designed() -> Fx {
    let fx = Fx::light_intent();
    write_design(&fx, DESIGN);
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    assert_eq!(row(&fx)["waits"], json!(["gate"]));
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan"]);
    fx
}

/// A line of a machine without the key: it lies in a file of its own and not in the log.
fn from_elsewhere(fx: &Fx, act: &str, data: serde_json::Value) {
    let dir = fx.project().layout.intent_git().join("from");
    fs::create_dir_all(&dir).unwrap();
    let line = json!({"v": 1, "act": act, "at": "2026-01-01T00:00:00Z", "who": "s1", "machine": "m1", "data": data});
    let file = dir.join("s1.m1.jsonl");
    let before = fs::read_to_string(&file).unwrap_or_default();
    fs::write(file, format!("{before}{line}\n")).unwrap();
}

/// What waits by the lists is what waits by `bf waiting`, after every change of a file that no line of the log tells.
#[test]
fn intent_summaries_the_lists_say_what_waits_from_the_records_and_the_lines_without_a_seal() {
    let fx = designed();
    let nothing = fx.must(&["waiting", "--json"]).json()["waiting"].clone();
    assert_eq!(nothing, json!([]));
    assert_eq!((&row(&fx)["state"], &row(&fx)["waits"]), (&json!("building"), &json!([])));
    // A new promise is an open change, and the head of the log has not moved.
    write_design(&fx, &format!("{DESIGN}- N-2 | promise | It works offline.\n"));
    assert_eq!(row(&fx)["waits"], json!(["list"]));
    // Once the human asked to take it back, it waits for Claude.
    fx.must(&["next"]);
    fx.human("Redo N-2.");
    fx.must(&["word", "--quote", "Redo N-2", "--redo", "chg-N-2"]);
    assert_eq!(row(&fx)["waits"], json!([]));
    write_design(&fx, DESIGN);
    assert_eq!(row(&fx)["waits"], json!([]));
    let decision = json!({"important": true, "what": "One table.", "why": "Less code."});
    from_elsewhere(&fx, "decision.added", decision);
    assert_eq!(row(&fx)["waits"], json!(["list"]));
}

/// A record that does not read takes no list away, and the intent is not said to wait for a look at changes that
/// nobody can know.
#[test]
fn intent_summaries_a_record_that_does_not_read_is_named_as_what_the_intent_waits_for() {
    let fx = designed();
    write_design(&fx, &format!("{DESIGN}- N-1 | promise | The same id again.\n"));
    let r = row(&fx);
    assert_eq!((&r["state"], &r["waits"]), (&json!("building"), &json!(["records"])));
    let text = fx.must(&["intent", "list"]).stdout;
    assert!(text.contains("a record that cannot be read"), "{text}");
    write_design(&fx, DESIGN);
    assert_eq!(row(&fx)["waits"], json!([]));
}

/// A folder of records that does not read is an error with its name. The promises in it are not taken for removed.
#[test]
fn intent_summaries_a_records_folder_that_does_not_read_is_named_and_removes_no_promise() {
    use std::os::unix::fs::PermissionsExt;
    let fx = designed();
    let dir = fx.project().records_dir();
    let more = dir.join("more");
    // A link to itself does not read for anybody.
    std::os::unix::fs::symlink(&more, &more).unwrap();
    let check = || {
        let o = fx.bf(&["status"]);
        assert_ne!(o.code, 0, "{}", o.all());
        assert!(o.all().contains(more.to_str().unwrap()), "{}", o.all());
        assert_eq!(row(&fx)["waits"], json!(["records"]));
    };
    check();
    fs::remove_file(&more).unwrap();
    fs::create_dir(&more).unwrap();
    fs::rename(dir.join("design.md"), more.join("design.md")).unwrap();
    fx.must(&["status"]);
    fs::set_permissions(&more, fs::Permissions::from_mode(0o000)).unwrap();
    // The administrator reads every folder, so there is nothing to see then.
    let closed = fs::read_dir(&more).is_err();
    if closed {
        check();
    }
    fs::set_permissions(&more, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(row(&fx)["waits"], json!([]));
}

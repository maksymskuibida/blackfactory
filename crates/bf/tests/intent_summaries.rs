//! U-18 (C-11, D-63, T-1, TH-9, TH-16): the sealed summary of each intent, written with the append,
//! checked at the read by its seal, its names and its head, and rebuilt when any of them fails.

mod common;
#[path = "support/cpu_time.rs"]
mod cpu_time;
use common::*;
use serde_json::json;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use bf::events::{self, Event, Scope};
use bf::store::Project;
use bf::summary;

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

fn list_json(fx: &Fx) -> serde_json::Value {
    let o = bfs(fx, &["intent", "list", "--all", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()
}

#[test]
fn intent_summaries_the_first_list_writes_a_sealed_summary_for_each_intent() {
    let fx = two();
    assert!(file_of(&fx, "alpha").exists());
    list_json(&fx);
    for n in ["alpha", "beta"] {
        let v: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(file_of(&fx, n)).unwrap()).unwrap();
        assert_eq!(v["space"], "default");
        assert_eq!(v["intent"], n);
        assert_eq!(v["state"], "design");
        assert!(v["seal"].as_str().unwrap().len() >= 32);
        assert_eq!(v["waits"], json!([]));
    }
}

#[test]
fn intent_summaries_an_append_writes_the_summary_with_the_new_head() {
    let fx = two();
    let p = project(&fx);
    events::append_to(
        &p,
        &Scope::Intent {
            space: "default".into(),
            intent: "alpha".into(),
        },
        Event::new("cost.recorded", json!({"n": 1})),
    )
    .unwrap();
    let v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(file_of(&fx, "alpha")).unwrap()).unwrap();
    assert_eq!(v["head_count"], events::read_head(&p).unwrap().count);
    let head = events::read_head(&p).unwrap();
    assert_eq!(v["head_hash"], head.last_hash.as_str());
    let s = summary::read(&p, "default", "alpha").unwrap();
    assert_eq!(s.head_count, head.count);
}

#[test]
fn intent_summaries_a_summary_edited_by_hand_is_replayed_and_rewritten() {
    let fx = two();
    list_json(&fx);
    let f = file_of(&fx, "alpha");
    let mut v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
    v["state"] = json!("complete");
    v["merged"] = json!(true);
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
    assert_eq!(a["merged"], false);
    assert_ne!(fs::read_to_string(&f).unwrap(), edited);
    let p = project(&fx);
    assert_eq!(
        summary::read(&p, "default", "alpha").unwrap().state,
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
    let s = summary::read(&p, "default", "beta").unwrap();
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
    events::append_to(
        &p,
        &Scope::Intent {
            space: "default".into(),
            intent: "alpha".into(),
        },
        Event::new("cost.recorded", json!({"n": 2})),
    )
    .unwrap();
    fs::write(file_of(&fx, "alpha"), &old).unwrap();
    let s = summary::read(&p, "default", "alpha").unwrap();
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
        assert!(f.is_file(), "{f:?} was written with the creation");
        fs::remove_file(f).unwrap();
    }
    let (_, took) = cpu_time::measure(|| list_json(&fx));
    let rebuild = cpu_time::ms(took);
    println!("rebuild of 20 summaries: {rebuild:.0} ms");
    assert!(files.iter().all(|f| f.is_file()), "every summary is back");
    cpu_time::budget("rebuild of 20 summaries", rebuild, 5000.0);
    for args in [&["intent", "list"][..], &["space", "list"][..]] {
        let mut v = Vec::new();
        for _ in 0..200 {
            let (o, took) = cpu_time::measure(|| bfs(&fx, args));
            v.push(cpu_time::ms(took));
            assert_eq!(o.code, 0, "{}", o.all());
        }
        let (med, p99) = stats(&mut v);
        println!("{args:?}: median {med:.0} ms, p99 {p99:.0} ms");
        cpu_time::budget(&format!("{args:?} median"), med, 250.0);
        cpu_time::budget(&format!("{args:?} p99"), p99, 1000.0);
    }
}

#[test]
fn intent_summaries_a_summary_stale_only_in_its_base_is_rebuilt() {
    let fx = two();
    list_json(&fx);
    let p = project(&fx);
    let before = summary::read(&p, "default", "alpha").unwrap();
    // The note of a main branch moves with no change of the log's count or hash.
    events::set_commits(&p, &[("main-repo".to_string(), "abc123".to_string())]).unwrap();
    let after = summary::read(&p, "default", "alpha").unwrap();
    assert_eq!(after.head_count, before.head_count);
    assert_eq!(after.head_hash, before.head_hash);
    assert_eq!(after.base.get("main-repo").map(String::as_str), Some("abc123"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(file_of(&fx, "alpha")).unwrap()).unwrap();
    assert_eq!(on_disk["base"]["main-repo"], "abc123");
}

/// T-1 for the state changes: an append writes the summary and stays quick. A timing test.
#[test]
fn timing_append_writes_the_summary_quickly() {
    let fx = two();
    let p = project(&fx);
    let mut v = Vec::new();
    for n in 0..200 {
        let t = cpu_time::thread_cpu();
        events::append_to(
            &p,
            &Scope::Intent {
                space: "default".into(),
                intent: "alpha".into(),
            },
            Event::new("cost.recorded", json!({"n": n})),
        )
        .unwrap();
        v.push(cpu_time::ms(cpu_time::thread_cpu().saturating_sub(t)));
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let (med, p99) = (v[100], v[198]);
    println!("append with summary: median {med:.1} ms, p99 {p99:.1} ms");
    cpu_time::budget("append median", med, 250.0);
    cpu_time::budget("append p99", p99, 1000.0);
}

#[test]
fn intent_summaries_a_record_changed_with_no_append_rebuilds_a_building_intent() {
    let w = TwoIntents::new();
    let p = w.project("default", "alpha");
    let first = summary::read(&p, "default", "alpha").unwrap();
    assert_eq!(first.state, "building");
    assert!(!first.plan_stamp.is_empty());
    let f = w
        .root
        .join("factory/spaces/default/intents/alpha/records/K-1.toml");
    let mut text = fs::read_to_string(&f).unwrap();
    text.push_str("\n# edited by hand, no event\n");
    fs::write(&f, text).unwrap();
    let second = summary::read(&p, "default", "alpha").unwrap();
    assert_eq!(second.head_count, first.head_count);
    assert_ne!(second.plan_stamp, first.plan_stamp);
    let on_disk: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(w.root.join(".bf/intents/default/alpha/summary.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(on_disk["plan_stamp"], second.plan_stamp.as_str());
    // A record that is no checkpoint is not what the state reads: it changes nothing.
    fs::write(
        w.root
            .join("factory/spaces/default/intents/alpha/records/D-900.toml"),
        "id=\"D-900\"\nkind=\"decision\"\n",
    )
    .unwrap();
    assert_eq!(
        summary::read(&p, "default", "alpha").unwrap().plan_stamp,
        second.plan_stamp
    );
}

/// T-1 with building intents on a plan of 1,600 records: the stamp touches the checkpoint files only.
#[test]
fn timing_lists_building_intents_with_many_records() {
    let w = TwoIntents::new();
    for i in ["alpha", "beta"] {
        let dir = w
            .root
            .join("factory/spaces/default/intents")
            .join(i)
            .join("records");
        for n in 1000..1800 {
            fs::write(
                dir.join(format!("D-{n}.toml")),
                format!("id=\"D-{n}\"\nkind=\"decision\"\n"),
            )
            .unwrap();
        }
    }
    let p = w.project("default", "alpha");
    for i in ["alpha", "beta"] {
        assert_eq!(summary::read(&p, "default", i).unwrap().state, "building");
    }
    let mut v = Vec::new();
    for _ in 0..200 {
        let t = cpu_time::thread_cpu();
        for i in ["alpha", "beta"] {
            summary::read(&p, "default", i).unwrap();
        }
        v.push(cpu_time::ms(cpu_time::thread_cpu().saturating_sub(t)));
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let (med, p99) = (v[100], v[198]);
    println!("two building intents, 1,600 records each: median {med:.1} ms, p99 {p99:.1} ms");
    cpu_time::budget("building intents median", med, 50.0);
    cpu_time::budget("building intents p99", p99, 200.0);
}

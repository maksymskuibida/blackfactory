//! U-21 (C-16, C-20, R-28, D-47, D-68, TH-15): a record of one intent links to an approved record of
//! another intent of its space, and the checks follow the link, refuse a target that is missing,
//! not approved or changed by hand, and show when the target changed.

mod common;
use common::*;
use serde_json::json;
use std::fs;
use std::io::Write;

const SESSION: &str = "sess-links";
/// The session `Fx::human` speaks in.
const HUMAN_SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";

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

/// A project whose first intent holds the tiny design, approved at every gate, and a second intent.
fn two(approve: bool) -> Fx {
    let fx = Fx::new();
    fx.tiny();
    if approve {
        fx.human("yes, this is a test run");
        fx.must(&["test-mode", "grant", "--quote", "yes, this is a test run"]);
        for kind in ["idea", "requirements", "ui", "architecture", "plan"] {
            if kind != "idea" {
                fx.must(&["gate", "open", kind]);
            }
            let gid = format!("{kind}-r1");
            let a = fx.bf(&["gate", "approve", &gid, "--simulated", "--json"]);
            if kind == "idea" {
                continue;
            }
            assert_eq!(a.code, 0, "{kind}: {}", a.all());
        }
    }
    let words = "Start the beta work.";
    say(&fx, words);
    let o = bfs(&fx, &["intent", "new", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx
}

fn put_in_beta(fx: &Fx, kind: &str, text: &str) -> Out {
    let f = fx.root.join("beta-rec.toml");
    fs::write(&f, text).unwrap();
    let o = bfs(
        fx,
        &[
            "record",
            "put",
            kind,
            "--intent",
            "beta",
            "--file",
            f.to_str().unwrap(),
        ],
    );
    let _ = fs::remove_file(&f);
    o
}

/// A whole small plan of the second intent in which R-1 holds the given links.
fn put_beta(fx: &Fx, id: &str, links: &str) -> Out {
    let r = format!("id=\"{id}\"\nkind=\"requirement\"\ntitle=\"Leans on the first\"\nacceptance=[\"it holds\"]\nlinks=[{links}]\n");
    let o = put_in_beta(fx, "requirement", &r);
    if o.code != 0 {
        return o;
    }
    let rest: &[(&str, &str)] = &[
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"Own\"\ndelivers=[\"R-1\"]\nfiles=[\"src/own.txt\"]\ncheckpoint=\"K-1\"\nestimate=1\nfull_suite=\"fixture\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"Own file\"\nhow=\"command\"\ncommand=\"test -f src/own.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"Own again\"\nhow=\"command\"\ncommand=\"ls src/own.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"Own\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n"),
    ];
    let changes: Vec<String> = bf::checks::all()
        .iter()
        .map(|c| format!("{}=off:the test does not exercise it", c.name))
        .collect();
    let mut args: Vec<&str> = vec![
        "checks", "propose", "--scope", "default", "--intent", "beta",
    ];
    args.extend(changes.iter().map(|x| x.as_str()));
    let o = bfs(fx, &args);
    assert_eq!(o.code, 0, "{}", o.all());
    say(fx, "Yes, switch those checks off for this test.");
    let o = bfs(
        fx,
        &[
            "checks",
            "set",
            "--quote",
            "switch those checks off for this test",
            "--intent",
            "beta",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    for (k, text) in rest {
        let o = put_in_beta(fx, k, text);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    o
}

fn plan_check_beta(fx: &Fx) -> Out {
    bfs(fx, &["plan", "check", "--intent", "beta"])
}

fn ledger_beta(fx: &Fx) -> Out {
    bfs(fx, &["ledger", "check", "--plan", "--intent", "beta"])
}

#[test]
fn intent_links_a_link_to_an_unapproved_record_is_refused_by_the_plan_check() {
    let fx = two(false);
    let o = put_beta(&fx, "R-1", "\"first:R-1\"");
    assert_eq!(o.code, 0, "{}", o.all());
    let c = plan_check_beta(&fx);
    assert_ne!(c.code, 0, "{}", c.all());
    assert!(c.all().contains("first:R-1"), "{}", c.all());
    assert!(c.all().contains("not approved"), "{}", c.all());
}

#[test]
fn intent_links_a_link_to_a_missing_intent_or_record_is_refused() {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"nowhere:R-1\", \"first:R-9\"");
    let c = plan_check_beta(&fx);
    assert_ne!(c.code, 0, "{}", c.all());
    assert!(c.all().contains("no intent named nowhere"), "{}", c.all());
    assert!(c.all().contains("no such record"), "{}", c.all());
}

#[test]
fn intent_links_a_link_to_another_space_is_refused_and_says_links_stay_in_one_space() {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"other/first:R-1\"");
    let c = plan_check_beta(&fx);
    assert_ne!(c.code, 0, "{}", c.all());
    assert!(
        c.all().contains("links stay inside one space"),
        "{}",
        c.all()
    );
}

#[test]
fn intent_links_an_approved_target_passes_and_a_changed_file_is_refused() {
    let fx = two(true);
    let o = put_beta(&fx, "R-1", "\"first:R-1\"");
    assert_eq!(o.code, 0, "{}", o.all());
    // The link passes, though no unit of beta delivers the target: the plan check is clean.
    let c = plan_check_beta(&fx);
    assert_eq!(c.code, 0, "{}", c.all());
    let f = fx.root.join("factory/records/R-1.toml");
    let before = fs::read_to_string(&f).unwrap();
    // A hidden write to the target's file is not the approved record.
    fs::write(&f, before.replace("A greeting exists", "Other words")).unwrap();
    let c = plan_check_beta(&fx);
    assert_ne!(c.code, 0, "{}", c.all());
    assert!(c.all().contains("no longer the content"), "{}", c.all());
    let l = ledger_beta(&fx);
    assert_ne!(l.code, 0, "{}", l.all());
    fs::write(&f, before).unwrap();
}

#[test]
fn intent_links_a_link_writes_nothing_in_the_intent_it_points_to() {
    let fx = two(true);
    let snap = |fx: &Fx| -> Vec<(String, Vec<u8>)> {
        let mut v = Vec::new();
        for e in fs::read_dir(fx.root.join("factory/records"))
            .unwrap()
            .flatten()
        {
            v.push((
                e.file_name().to_string_lossy().to_string(),
                fs::read(e.path()).unwrap(),
            ));
        }
        v.push((
            "log".into(),
            fs::read(fx.root.join("factory/log/events.jsonl")).unwrap(),
        ));
        v.sort();
        v
    };
    let before = snap(&fx);
    put_beta(&fx, "R-1", "\"first:R-1\"");
    plan_check_beta(&fx);
    ledger_beta(&fx);
    assert_eq!(before, snap(&fx));
}

#[test]
fn intent_links_the_ledger_stores_the_hash_and_names_a_changed_target() {
    let fx = two(true);
    let o = put_beta(&fx, "R-1", "\"first:R-1\"");
    assert_eq!(o.code, 0, "{}", o.all());
    let l = ledger_beta(&fx);
    assert_eq!(l.code, 0, "{}", l.all());
    assert!(l.stdout.contains("first:R-1"), "{}", l.all());
    assert!(!l.stdout.contains("changed since"), "{}", l.all());
    let j = bfs(
        &fx,
        &["ledger", "check", "--plan", "--json", "--intent", "beta"],
    )
    .json();
    assert_eq!(j["links"][0]["intent"], "first", "{j}");
    assert_eq!(j["links"][0]["changed"], false, "{j}");
    // The stored hash is the one the log holds: a log that holds another says the target changed.
    let mut p = bf::store::Project::discover_in(&fx.root, "default", "beta").unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    let log = bf::events::load_log(&p).unwrap();
    let kept: Vec<_> = log
        .events
        .iter()
        .filter(|e| e["kind"] == "link.checked")
        .collect();
    assert_eq!(kept.len(), 1, "{:?}", log.events);
    let mut forged = kept[0].clone();
    forged["hash"] = json!("0000");
    let data = forged.clone();
    bf::events::append_to(
        &p,
        &bf::events::Scope::Intent {
            space: "default".into(),
            intent: "beta".into(),
        },
        bf::events::Event::new("link.checked", data),
    )
    .unwrap();
    let l = ledger_beta(&fx);
    assert_eq!(l.code, 0, "{}", l.all());
    assert!(l.stdout.contains("changed since"), "{}", l.all());
}

#[test]
fn intent_links_each_intent_numbers_its_own_records() {
    let fx = two(false);
    let a = bfs(&fx, &["id", "new", "requirement", "--intent", "beta"]);
    assert_eq!(a.code, 0, "{}", a.all());
    assert_eq!(a.stdout.trim(), "R-1", "{}", a.all());
    let b = bfs(&fx, &["id", "new", "requirement", "--intent", "first"]);
    assert_eq!(b.code, 0, "{}", b.all());
    assert_eq!(b.stdout.trim(), "R-3", "{}", b.all());
}

#[test]
fn intent_links_the_impact_of_an_amendment_names_the_linking_records_of_other_intents() {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"first:R-1\"");
    let o = bfs(
        &fx,
        &["ledger", "impact", "R-1", "--intent", "first", "--json"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["linked_by"], json!(["beta:R-1"]), "{}", o.all());
}

fn first(fx: &Fx, args: &[&str]) -> Out {
    let mut a: Vec<&str> = args.to_vec();
    a.extend(["--intent", "first"]);
    bfs(fx, &a)
}

fn first_put(fx: &Fx, kind: &str, text: &str, replace: bool) {
    let f = fx.root.join("first-rec.toml");
    fs::write(&f, text).unwrap();
    let mut a = vec!["record", "put", kind, "--file", f.to_str().unwrap()];
    if replace {
        a.push("--replace");
    }
    let o = first(fx, &a);
    assert_eq!(o.code, 0, "{}", o.all());
    let _ = fs::remove_file(&f);
}

/// An amendment A-1 of the first intent's R-2, narrowed and waiting for the human.
fn amend_target_waiting(fx: &Fx) -> serde_json::Value {
    let opened = first(
        fx,
        &["amend", "open", "R-2", "C-9", "D-91", "D-92", "--json"],
    )
    .json();
    first_put(
        fx,
        "component",
        "id=\"C-9\"\nkind=\"component\"\ntitle=\"Farewell wording\"\nlinks=[\"R-2\"]\n",
        false,
    );
    for (id, stage) in [("D-91", "ui"), ("D-92", "plan")] {
        first_put(
            fx,
            "decision",
            &format!("id=\"{id}\"\nkind=\"decision\"\ntitle=\"The {stage} stage is not affected\"\nmaker=\"agent\"\nstage=\"{stage}\"\n"),
            false,
        );
    }
    first_put(
        fx,
        "requirement",
        "id=\"R-2\"\nkind=\"requirement\"\ntitle=\"A farewell exists, reworded\"\nacceptance=[\"src/bye.txt exists\"]\n",
        true,
    );
    let keep: Vec<String> = opened["impact_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    let f = fx.root.join("narrow.json");
    fs::write(
        &f,
        json!({"amend": "A-1", "keep": keep, "waive": []}).to_string(),
    )
    .unwrap();
    let o = first(fx, &["amend", "narrow", "--file", f.to_str().unwrap()]);
    assert_eq!(o.code, 0, "{}", o.all());
    opened
}

#[test]
fn intent_links_a_waiting_amendment_of_the_target_names_the_linking_record_and_holds_nothing() {
    let fx = two(true);
    let o = put_beta(&fx, "R-1", "\"first:R-2\"");
    assert_eq!(o.code, 0, "{}", o.all());
    let o = ledger_beta(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    amend_target_waiting(&fx);
    // The linking intent is not held by the other intent's unapproved work.
    let c = plan_check_beta(&fx);
    assert_eq!(c.code, 0, "{}", c.all());
    let l = ledger_beta(&fx);
    assert_eq!(l.code, 0, "{}", l.all());
    assert!(!l.stdout.contains("changed since"), "{}", l.all());
    // The amendment's data and page name the linking intent and record before the human approves.
    let v = first(&fx, &["view", "run", "--json"]).json();
    let text = v.to_string();
    assert!(text.contains("beta:R-1"), "{text}");
    let page = first(&fx, &["view", "run"]);
    assert!(page.all().contains("beta:R-1"), "{}", page.all());
    // The impact of the amendment lists it as well.
    let i = first(&fx, &["ledger", "impact", "R-2", "--json"]).json();
    assert_eq!(i["linked_by"], json!(["beta:R-1"]), "{i}");
}

#[test]
fn intent_links_an_approved_amendment_of_the_target_shows_changed_in_ledger_and_status() {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"first:R-2\"");
    let o = ledger_beta(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    amend_target_waiting(&fx);
    fx.human("Yes, approve the change to the second requirement.");
    // The approval runs in the session the human typed it in, which works on the first intent: words
    // of another session never decide (J17).
    let o = fx.bf_env(
        &fx.root,
        &["amend", "approve", "A-1", "--quote", "approve the change", "--intent", "first"],
        "",
        &[("BF_SESSION", HUMAN_SESSION)],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let l = ledger_beta(&fx);
    assert_eq!(l.code, 0, "{}", l.all());
    assert!(l.stdout.contains("changed since"), "{}", l.all());
    assert!(l.stdout.contains("A-1"), "{}", l.all());
    let s = bfs(&fx, &["status", "--intent", "beta"]);
    assert!(s.stdout.contains("changed since"), "{}", s.all());
    let j = bfs(&fx, &["status", "--json", "--intent", "beta"]).json();
    assert_eq!(j["links"][0]["changed"], true, "{j}");
    assert_eq!(j["links"][0]["amendment"], "A-1", "{j}");
    // The note stays until the linking intent's own approved amendment names the linking record.
    let l = ledger_beta(&fx);
    assert!(l.stdout.contains("changed since"), "{}", l.all());
}

#[test]
fn intent_links_a_target_log_put_back_to_an_older_history_is_refused() {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"first:R-1\"");
    let log = fx.root.join("factory/log/events.jsonl");
    let older = fs::read(&log).unwrap();
    first(&fx, &["amend", "open", "R-2", "--json"]);
    fs::write(&log, older).unwrap();
    let c = plan_check_beta(&fx);
    assert_ne!(c.code, 0, "{}", c.all());
    assert!(c.all().contains("does not verify"), "{}", c.all());
}

#[test]
fn intent_links_a_name_in_a_record_text_with_no_link_is_put_and_checked_as_today() {
    let fx = two(true);
    let o = put_in_beta(
        &fx,
        "requirement",
        "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"Names another\"\ntext=\"This follows first:R-1 and nothing else.\"\nacceptance=[\"it holds\"]\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let c = plan_check_beta(&fx);
    assert!(!c.all().contains("first:R-1"), "{}", c.all());
}

#[test]
fn intent_links_get_and_list_read_the_named_intent_and_write_nothing() {
    let fx = two(true);
    let snap = |fx: &Fx| -> Vec<(String, Vec<u8>)> {
        let mut v = Vec::new();
        fn walk(d: &std::path::Path, v: &mut Vec<(String, Vec<u8>)>) {
            for e in fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, v);
                } else if let Ok(b) = fs::read(&p) {
                    v.push((p.to_string_lossy().to_string(), b));
                }
            }
        }
        walk(&fx.root.join("factory"), &mut v);
        v.sort();
        v
    };
    let before = snap(&fx);
    let g = bfs(
        &fx,
        &["record", "get", "R-1", "--intent", "first", "--json"],
    );
    assert_eq!(g.code, 0, "{}", g.all());
    assert_eq!(g.json()["title"], "A greeting exists", "{}", g.all());
    let l = bfs(
        &fx,
        &[
            "record",
            "list",
            "--kind",
            "requirement",
            "--intent",
            "first",
        ],
    );
    assert_eq!(l.code, 0, "{}", l.all());
    assert!(l.stdout.contains("R-2"), "{}", l.all());
    // The second intent has no record of that number.
    let none = bfs(&fx, &["record", "get", "R-1", "--intent", "beta"]);
    assert_ne!(none.code, 0, "{}", none.all());
    assert_eq!(before, snap(&fx));
}

#[test]
fn intent_links_a_link_into_an_archived_intent_passes_and_is_shown_as_archived() {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"first:R-1\"");
    let words = "Archive first, it is finished.";
    say(&fx, words);
    let a = bfs(&fx, &["intent", "archive", "first", "--quote", words]);
    assert_eq!(a.code, 0, "{}", a.all());
    let l = ledger_beta(&fx);
    assert_eq!(l.code, 0, "{}", l.all());
    assert!(l.stdout.contains("archived intent"), "{}", l.all());
    let j = bfs(
        &fx,
        &["ledger", "check", "--plan", "--json", "--intent", "beta"],
    )
    .json();
    assert_eq!(j["links"][0]["archived"], true, "{j}");
}

#[test]
fn intent_links_the_designer_brief_carries_the_linked_records_of_other_intents() {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"first:R-2\"");
    let b = bfs(
        &fx,
        &[
            "brief", "design", "--role", "designer", "--json", "--intent", "beta",
        ],
    );
    assert_eq!(b.code, 0, "{}", b.all());
    let md = fs::read_to_string(b.json()["path"].as_str().unwrap()).unwrap();
    assert!(md.contains("first:R-2"), "{md}");
    assert!(md.contains("A farewell exists"), "{md}");
}

#[test]
fn intent_links_the_gate_view_of_the_linking_stage_lists_the_linked_record() {
    let fx = two(false);
    // The first intent approves its design; the second links to a record of it and opens its gates.
    // U-146: the creation of `beta` made it the current intent, so the first intent is named by its flag.
    fx.human("yes, this is a test run");
    // The grant runs in the session the human typed it in (J17).
    let g = fx.bf_env(
        &fx.root,
        &["test-mode", "grant", "--quote", "yes, this is a test run", "--intent", "first"],
        "",
        &[("BF_SESSION", HUMAN_SESSION)],
    );
    assert_eq!(g.code, 0, "{}", g.all());
    for kind in ["idea", "requirements"] {
        if kind != "idea" {
            let o = first(&fx, &["gate", "open", kind]);
            assert_eq!(o.code, 0, "{}", o.all());
        }
        first(
            &fx,
            &["gate", "approve", &format!("{kind}-r1"), "--simulated"],
        );
    }
    let o = put_in_beta(
        &fx,
        "requirement",
        "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"Leans on the first\"\nacceptance=[\"it holds\"]\nlinks=[\"first:R-2\"]\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let g = bfs(&fx, &["gate", "open", "requirements", "--intent", "beta"]);
    let v = bfs(
        &fx,
        &["view", "gate", "requirements", "--json", "--intent", "beta"],
    );
    assert_eq!(v.code, 0, "{}{}", g.all(), v.all());
    let text = v.stdout.clone();
    assert!(
        text.contains("\"intent\": \"first\"") || text.contains("\"intent\":\"first\""),
        "{text}"
    );
    assert!(text.contains("A farewell exists"), "{text}");
    let page = bfs(&fx, &["view", "gate", "requirements", "--intent", "beta"]);
    assert!(page.all().contains("first:R-2"), "{}", page.all());
}

#[test]
fn intent_links_bf_log_outside_an_intent_names_the_space_and_leaves_out_file_text() {
    let fx = two(false);
    let words = "Make a new space called docs.";
    say(&fx, words);
    assert_eq!(
        bfs(&fx, &["space", "new", "docs", "--quote", words]).code,
        0
    );
    let words = "Go to space docs now.";
    say(&fx, words);
    let u = bfs(&fx, &["space", "use", "docs", "--quote", words]);
    assert_eq!(u.code, 0, "{}", u.all());
    let mut p = bf::store::Project::discover_in(&fx.root, "default", "beta").unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    for (kind, data) in [
        (
            "space.edit.listed",
            json!({"space": "docs", "change": "SECRET TEXT OF A FILE", "paths": ["a.md"]}),
        ),
        (
            "space.edit.accepted",
            json!({"space": "docs", "hashes": {"a.md": "abc"}, "quote": "SECRET QUOTE"}),
        ),
        (
            "space.edit.dropped",
            json!({"space": "docs", "change": "SECRET TEXT OF A FILE"}),
        ),
        (
            "space.edit.put_back",
            json!({"space": "docs", "path": "a.md", "text": "SECRET TEXT OF A FILE"}),
        ),
    ] {
        bf::events::append_to(
            &p,
            &bf::events::Scope::Workspace,
            bf::events::Event::new(kind, data),
        )
        .unwrap();
    }
    let l = bfs(&fx, &["log"]);
    assert_eq!(l.code, 0, "{}", l.all());
    assert!(l.stdout.contains("space.edit.listed"), "{}", l.all());
    assert!(l.stdout.contains("\"space\":\"docs\""), "{}", l.all());
    assert!(!l.stdout.contains("SECRET"), "{}", l.all());
    let j = bfs(&fx, &["log", "--json"]).items();
    assert!(!j.as_array().unwrap().is_empty(), "{j}");
    for e in j.as_array().unwrap() {
        assert!(e.get("space").is_some(), "{e}");
    }
}

fn beta(fx: &Fx, args: &[&str]) -> Out {
    let mut a: Vec<&str> = args.to_vec();
    a.extend(["--intent", "beta"]);
    bfs(fx, &a)
}

fn beta_put(fx: &Fx, kind: &str, text: &str, replace: bool) {
    let f = fx.root.join("beta-put.toml");
    fs::write(&f, text).unwrap();
    let mut a = vec!["record", "put", kind, "--file", f.to_str().unwrap()];
    if replace {
        a.push("--replace");
    }
    let o = beta(fx, &a);
    assert_eq!(o.code, 0, "{}", o.all());
    let _ = fs::remove_file(&f);
}

/// An amendment A-1 of beta's R-1 (which keeps its link), with the new text put and narrowed.
fn amend_beta_waiting(fx: &Fx, title: &str, aid: &str) {
    let opened = beta(
        fx,
        &["amend", "open", "R-1", "C-9", "D-91", "D-92", "--json"],
    )
    .json();
    beta_put(
        fx,
        "component",
        "id=\"C-9\"\nkind=\"component\"\ntitle=\"Wording\"\nlinks=[\"R-1\"]\n",
        false,
    );
    for (id, stage) in [("D-91", "ui"), ("D-92", "plan")] {
        beta_put(
            fx,
            "decision",
            &format!("id=\"{id}\"\nkind=\"decision\"\ntitle=\"The {stage} stage is not affected\"\nmaker=\"agent\"\nstage=\"{stage}\"\n"),
            false,
        );
    }
    beta_put(
        fx,
        "requirement",
        &format!("id=\"R-1\"\nkind=\"requirement\"\ntitle=\"{title}\"\nacceptance=[\"it holds\"]\nlinks=[\"first:R-2\"]\n"),
        true,
    );
    let keep: Vec<String> = opened["impact_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    let f = fx.root.join("narrow-beta.json");
    fs::write(
        &f,
        json!({"amend": aid, "keep": keep, "waive": []}).to_string(),
    )
    .unwrap();
    let o = beta(fx, &["amend", "narrow", "--file", f.to_str().unwrap()]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn approve_beta_requirements(fx: &Fx) {
    say(fx, "yes, this is a beta test run");
    let g = beta(
        fx,
        &[
            "test-mode",
            "grant",
            "--quote",
            "yes, this is a beta test run",
        ],
    );
    assert_eq!(g.code, 0, "{}", g.all());
    for kind in ["idea", "requirements"] {
        if kind != "idea" {
            let o = beta(fx, &["gate", "open", kind]);
            assert_eq!(o.code, 0, "{}", o.all());
        }
        let o = beta(
            fx,
            &["gate", "approve", &format!("{kind}-r1"), "--simulated"],
        );
        if kind != "idea" {
            assert_eq!(o.code, 0, "{}", o.all());
        }
    }
}

#[test]
fn intent_links_the_changed_note_stays_through_a_waiting_or_withdrawn_edit_and_clears_when_approved(
) {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"first:R-2\"");
    approve_beta_requirements(&fx);
    let o = ledger_beta(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    amend_target_waiting(&fx);
    fx.human("Yes, approve the change to the second requirement.");
    // The approval runs in the session the human typed it in, which works on the first intent: words
    // of another session never decide (J17).
    let o = fx.bf_env(
        &fx.root,
        &["amend", "approve", "A-1", "--quote", "approve the change", "--intent", "first"],
        "",
        &[("BF_SESSION", HUMAN_SESSION)],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let l = ledger_beta(&fx);
    assert!(l.stdout.contains("changed since"), "{}", l.all());
    let changed = |fx: &Fx| -> bool {
        bfs(fx, &["status", "--json", "--intent", "beta"]).json()["links"][0]["changed"] == true
    };
    assert!(changed(&fx));
    // A waiting edit of the linking record does not answer the note.
    amend_beta_waiting(&fx, "Leans on the first, reworded", "A-1");
    assert!(changed(&fx));
    // Nor does a withdrawn one.
    let w = beta(&fx, &["amend", "withdraw", "A-1", "--reason", "not now"]);
    assert_eq!(w.code, 0, "{}", w.all());
    assert!(changed(&fx));
    // An approved amendment of its own that names the linking record clears it.
    amend_beta_waiting(&fx, "Leans on the first, reworded again", "A-2");
    assert!(changed(&fx));
    say(
        &fx,
        "Yes, approve the change to the first requirement of beta.",
    );
    let o = beta(
        &fx,
        &["amend", "approve", "A-2", "--quote", "approve the change"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!changed(&fx));
}

fn brief_text(o: &Out) -> String {
    assert_eq!(o.code, 0, "{}", o.all());
    fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap()
}

/// Beta's R-1 links first:R-2, and an amendment A-1 of R-1 is open in beta.
fn beta_amending() -> Fx {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"first:R-2\"");
    approve_beta_requirements(&fx);
    let o = beta(&fx, &["amend", "open", "R-1", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx
}

#[test]
fn intent_links_the_design_reviewer_brief_carries_the_linked_records() {
    let fx = beta_amending();
    let o = beta(
        &fx,
        &["review", "brief", "amendment", "--subject", "A-1", "--json"],
    );
    let md = brief_text(&o);
    assert!(md.contains("first:R-2"), "{md}");
    assert!(md.contains("A farewell exists"), "{md}");
}

#[test]
fn intent_links_the_amendment_stage_brief_carries_the_linked_records() {
    let fx = beta_amending();
    let tok = beta(&fx, &["roles", "token", "A-1", "designer", "--json"]).json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let s = beta(
        &fx,
        &[
            "review",
            "split",
            "A-1",
            "--stage",
            "requirements=R-1",
            "--token",
            &tok,
        ],
    );
    assert_eq!(s.code, 0, "{}", s.all());
    let o = beta(
        &fx,
        &[
            "review",
            "brief",
            "requirements",
            "--subject",
            "A-1",
            "--role",
            "designer",
            "--json",
        ],
    );
    let md = brief_text(&o);
    assert!(md.contains("first:R-2"), "{md}");
    assert!(md.contains("A farewell exists"), "{md}");
}

#[test]
fn intent_links_the_amendment_designer_brief_carries_the_linked_records() {
    let fx = beta_amending();
    let o = beta(&fx, &["brief", "A-1", "--role", "designer", "--json"]);
    let md = brief_text(&o);
    assert!(md.contains("first:R-2"), "{md}");
    assert!(md.contains("A farewell exists"), "{md}");
}

#[test]
fn intent_links_a_waiting_edit_of_the_target_is_never_shown_as_approved() {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"first:R-1\"");
    // The amendment waits and its record file is changed: the brief carries the approved content.
    first(&fx, &["amend", "open", "R-1", "--json"]);
    let f = fx.root.join("factory/records/R-1.toml");
    let text = fs::read_to_string(&f).unwrap();
    fs::write(
        &f,
        text.replace("A greeting exists", "SNEAKY UNAPPROVED WORDS"),
    )
    .unwrap();
    let b = beta(&fx, &["brief", "design", "--role", "designer", "--json"]);
    let md = brief_text(&b);
    assert!(!md.contains("SNEAKY"), "{md}");
    assert!(md.contains("A greeting exists"), "{md}");
    let c = plan_check_beta(&fx);
    assert!(!c.all().contains("SNEAKY"), "{}", c.all());
}

#[test]
fn intent_links_an_unreadable_list_of_intents_fails_closed_and_is_said() {
    let fx = two(true);
    put_beta(&fx, "R-1", "\"first:R-1\"");
    let mut p = bf::store::Project::discover_in(&fx.root, "default", "beta").unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    // Break the workspace log: the list of intents can no longer be read.
    let log = p.workspace_log_path();
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, format!("{text}not a line of the log\n")).unwrap();
    let rec = p.get_record("R-1").unwrap().unwrap();
    let lines = bf::intent_links::problems(&p, &[rec]);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("cannot be read"), "{lines:?}");
    let said = bf::intent_links::linked_by(&p, &["R-1".to_string()]);
    assert!(said[0].contains("cannot be read"), "{said:?}");
    assert!(bf::intent_links::linked_records(&p, &["R-1".to_string()]).is_none());
    let block = bf::intent_links::brief_block(&p, "first:R-1").unwrap();
    assert!(block.contains("cannot be read"), "{block}");
}

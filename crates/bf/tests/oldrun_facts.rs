//! `bf oldrun facts`: each approved text of an id in order, reading by id and by kind, the idea file, what became
//! of a finding, the steps a checkpoint holds for the human, and whether landed work is on a main branch.

use crate::common;
use common::*;
use serde_json::{json, Map, Value};
use std::fs;

const RUN: &str = "default/first";

/// The old log as these events, numbered and dated by their place.
fn old_log(fx: &Fx, events: &[Value]) {
    let mut text = String::new();
    for (i, e) in events.iter().enumerate() {
        let mut e = e.clone();
        e["seq"] = json!(i + 1);
        e["at"] = json!(format!("2026-01-01T00:00:{i:02}Z"));
        text.push_str(&format!("{e}\n"));
    }
    fs::write(fx.project().log_path(), text).unwrap();
}

fn facts(fx: &Fx, more: &[&str]) -> Value {
    let args = [&["oldrun", "facts", RUN, "--json"][..], more].concat();
    let o = fx.bf(&args);
    assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    serde_json::from_str(&o.stdout).unwrap()
}

fn said(fx: &Fx, more: &[&str]) -> String {
    let o = fx.bf(&[&["oldrun", "facts", RUN][..], more].concat());
    assert_eq!(o.code, 0, "{}", o.all());
    o.stdout
}

/// What an approval holds of one id: its text, with a hash that follows from it.
fn text(id: &str, kind: &str, words: &str) -> (String, Value) {
    let rec = json!({"id": id, "kind": kind, "title": format!("{id}: {words}"), "text": words});
    (id.into(), json!({"h": format!("h {words}"), "rec": rec}))
}

fn all(items: &[(String, Value)]) -> Value {
    Value::Object(items.iter().cloned().collect::<Map<_, _>>())
}

fn gate(name: &str, stage: &str, items: &[(String, Value)]) -> [Value; 2] {
    [
        json!({"kind": "gate.open", "gate": name, "gate_kind": stage, "round": 1, "snapshot": all(items)}),
        json!({"kind": "gate.approve", "gate": name, "quote": format!("yes to {name}"), "turn": 1}),
    ]
}

fn amend(name: &str, by: Value, items: &[(String, Value)]) -> Value {
    json!({"kind": "amend.approve", "amend": name, "by": by, "quote": format!("yes to {name}"),
           "turn": 1, "content": all(items)})
}

fn of<'a>(v: &'a Value, list: &str, id: &str) -> &'a Value {
    let mut found = v[list].as_array().unwrap().iter();
    found.find(|a| a["id"] == id).unwrap_or(&Value::Null)
}

#[test]
fn an_approval_that_changes_no_text_does_not_become_the_source() {
    let fx = Fx::new().old_run();
    let r = |words: &str| text("R-1", "requirement", words);
    let mut events = gate("req-r1", "requirements", &[r("at night"), text("R-2", "requirement", "two")]).to_vec();
    events.push(amend("A-1", Value::Null, &[r("never at night")]));
    // An amendment of another record approves the whole set it was read with.
    events.push(amend("A-2", Value::Null, &[r("never at night"), text("R-2", "requirement", "both")]));
    old_log(&fx, &events);
    let f = facts(&fx, &[]);
    let one = of(&f, "approved", "R-1");
    assert_eq!((&one["source"], &one["seq"]), (&json!("amend:A-1"), &json!(3)), "{one}");
    assert_eq!(one["quote"], "yes to A-1");
    assert_eq!(one["confirmed_by"]["source"], "amend:A-2");
    assert_eq!(one["confirmed_by"]["seq"], 4);
    let two = of(&f, "approved", "R-2");
    assert_eq!((&two["source"], &two["confirmed_by"]), (&json!("amend:A-2"), &Value::Null));
}

#[test]
fn each_approved_text_of_an_id_is_listed_in_order_with_who_approved_it() {
    let fx = Fx::new().old_run();
    let r = |words: &str| text("R-1", "requirement", words);
    let mut events = gate("req-r1", "requirements", &[r("one")]).to_vec();
    events.push(amend("A-1", json!("judge"), &[r("two")]));
    events.push(amend("A-2", Value::Null, &[r("two")]));
    events.push(amend("A-3", Value::Null, &[("R-1".into(), json!({"h": "missing"}))]));
    old_log(&fx, &events);
    let f = facts(&fx, &[]);
    let gone = of(&f, "dropped", "R-1");
    let texts: Vec<String> = gone["texts"]
        .as_array()
        .unwrap_or_else(|| panic!("no texts: {gone}"))
        .iter()
        .map(|t| {
            let words = t["record"]["text"].as_str().unwrap_or("none");
            format!("{} {} {} {}", t["by"].as_str().unwrap(), t["source"].as_str().unwrap(), t["removed"], words)
        })
        .collect();
    assert_eq!(
        texts,
        ["human gate:req-r1 false one", "judge amend:A-1 false two", "human amend:A-2 false two", "human amend:A-3 true none"]
    );
    assert_eq!(gone["kind"], "requirement");
}

#[test]
fn the_facts_are_read_by_id_and_by_kind_and_an_id_the_run_does_not_have_is_named() {
    let fx = Fx::new().old_run();
    let items = [text("R-1", "requirement", "one"), text("R-2", "requirement", "two"), text("D-1", "decision", "three")];
    let mut events = gate("g1", "requirements", &items).to_vec();
    events.push(json!({"kind": "question.answered", "question": "Q-1", "turn": 1}));
    events.push(json!({"kind": "unit.start", "unit": "U-1"}));
    old_log(&fx, &events);
    let ids = |v: &Value| -> Vec<String> {
        let list = v["approved"].as_array().unwrap().iter();
        list.map(|a| a["id"].as_str().unwrap().to_string()).collect()
    };
    let one = facts(&fx, &["R-2", "Q-1", "R-9"]);
    assert_eq!(ids(&one), ["R-2"]);
    assert_eq!(one["answers"].as_array().unwrap().len(), 1);
    assert_eq!(one["not_found"], json!(["R-9"]));
    assert_eq!(one["units"]["started_not_landed"], json!([]));
    let kind = facts(&fx, &["--kind", "Requirement"]);
    assert_eq!(ids(&kind), ["R-1", "R-2"]);
    assert_eq!(kind["answers"], json!([]));
    assert_eq!(ids(&facts(&fx, &["D-1", "R-1", "--kind", "decision"])), ["D-1"]);
    let words = said(&fx, &["R-1", "R-9"]);
    assert!(words.contains("text: one") && words.contains("gate:g1"), "{words}");
    assert!(!words.contains("text: two") && words.contains("nothing with the id R-9"), "{words}");
    let none = said(&fx, &["--kind", "screen"]);
    assert!(none.contains("nothing of the kind screen"), "{none}");
    assert_eq!(ids(&facts(&fx, &[])), ["D-1", "R-1", "R-2"], "with neither, everything");
}

#[test]
fn the_idea_file_has_its_id_its_kind_and_the_text_the_human_approved() {
    let fx = Fx::new().old_run();
    let idea = fx.project().log_path().parent().unwrap().parent().unwrap().join("idea.md");
    let approved = "# A small shop\n\nIt sells tea.\n";
    let entry = json!({"h": bf::util::sha256_hex(approved.as_bytes()), "title": "A small shop"});
    for key in ["idea.md", ""] {
        old_log(&fx, &gate("idea-r1", "idea", &[(key.into(), entry.clone())]));
        fs::write(&idea, approved).unwrap();
        let v = facts(&fx, &["--kind", "idea"]);
        let one = of(&v, "approved", "idea.md");
        assert_eq!(one["kind"], "idea", "{v}");
        assert_eq!(one["record"]["text"], approved);
        assert_eq!(one["texts"][0]["record"]["id"], "idea.md");
    }
    // The file was edited after the approval: the approved text is the one git has, never the edited one.
    git(&fx.root, &["add", "-Af", idea.to_str().unwrap()]);
    git(&fx.root, &["commit", "-qm", "idea"]);
    fs::write(&idea, "# A big shop\n").unwrap();
    let one = facts(&fx, &["idea.md"]);
    assert_eq!(of(&one, "approved", "idea.md")["record"]["text"], approved);
    for asked in [&[][..], &["idea.md"][..]] {
        assert!(!said(&fx, asked).contains("approved text of idea.md is not"), "the text is in git");
    }
    // A text that is nowhere is not guessed.
    let lost = json!({"h": "0000", "title": "A small shop"});
    old_log(&fx, &gate("idea-r1", "idea", &[("idea.md".into(), lost)]));
    let one = facts(&fx, &["idea.md"]);
    assert_eq!(of(&one, "approved", "idea.md")["record"], Value::Null);
    for asked in [&[][..], &["idea.md"][..], &["--kind", "idea"][..]] {
        let words = said(&fx, asked);
        assert!(words.contains("approved text of idea.md is not in"), "{asked:?}: {words}");
        assert!(words.contains("sha256 is 0000 in a backup"), "{asked:?}: {words}");
    }
}

/// A run whose human approved this text of the idea file, which git has at `at` and the folder of the run no longer
/// has: the file there says something else.
fn idea_approved_and_edited(fx: &Fx, at: &str, approved: &str) -> String {
    let hash = bf::util::sha256_hex(approved.as_bytes());
    let entry = json!({"h": hash, "title": "A small shop"});
    old_log(fx, &gate("idea-r1", "idea", &[("idea.md".into(), entry)]));
    let first = fx.root.join(at);
    fs::create_dir_all(first.parent().unwrap()).unwrap();
    fs::write(&first, approved).unwrap();
    git(&fx.root, &["add", "-Af", at]);
    git(&fx.root, &["commit", "-qm", "idea"]);
    fs::remove_file(first).unwrap();
    git(&fx.root, &["commit", "-qam", "gone"]);
    let now = fx.project().log_path().parent().unwrap().parent().unwrap().join("idea.md");
    fs::write(now, "# A big shop\n").unwrap();
    hash
}

#[test]
fn the_idea_text_is_found_where_git_had_it_under_an_earlier_path() {
    let fx = Fx::new().old_run();
    let approved = "# A small shop\n\nIt sells tea.\n";
    idea_approved_and_edited(&fx, "notes/before/idea.md", approved);
    assert_eq!(of(&facts(&fx, &["idea.md"]), "approved", "idea.md")["record"]["text"], approved);
}

#[test]
fn a_git_that_cannot_be_read_is_not_said_to_lack_the_idea_text() {
    let fx = Fx::new().old_run();
    let hash = idea_approved_and_edited(&fx, "notes/idea.md", "# A small shop\n");
    let blob = git(&fx.root, &["rev-parse", "HEAD~1:notes/idea.md"]);
    let blob = blob.trim();
    fs::remove_file(fx.root.join(".git/objects").join(&blob[..2]).join(&blob[2..])).unwrap();
    let words = said(&fx, &["idea.md"]);
    assert!(words.contains("Git could not be read") && words.contains(&hash), "{words}");
    assert!(!words.contains("is not in the folder"), "{words}");
    let sums = fx.must(&["oldrun", "outside", RUN]).stdout + &said(&fx, &[]);
    assert!(sums.contains("not known whether the text of these records is there: default/first idea.md"), "{sums}");
    assert!(!sums.contains("gone here and in git"), "{sums}");
}

#[test]
fn the_read_back_and_the_check_say_that_the_idea_text_is_lost() {
    let fx = Fx::new().old_run();
    let entry = json!({"h": "0000", "title": "A small shop"});
    old_log(&fx, &gate("idea-r1", "idea", &[("idea.md".into(), entry)]));
    let records = fx.root.join("factory/spaces/default/intents/next/records");
    fs::create_dir_all(&records).unwrap();
    let design = "# Design\n\n## Promises\n\n- N-1 | promise | Tea is sold.\n  from: idea.md\n";
    fs::write(records.join("design.md"), design).unwrap();
    let dir = records.to_string_lossy().to_string();
    let read = fx.must(&["oldrun", "readback", RUN, "--records", &dir]).stdout;
    let check = fx.bf(&["oldrun", "check", RUN, "--records", &dir]).all();
    for words in [&read, &check] {
        assert!(words.contains("sha256 is 0000 in a backup"), "{words}");
    }
    assert!(read.contains("pass one that only says the text is lost and claims nothing of what it held"), "{read}");
    assert!(!read.contains("as git has it"), "{read}");
    let json = fx.bf(&["oldrun", "check", RUN, "--records", &dir, "--json"]).stdout;
    // The refusal of the open check follows the report.
    let report = serde_json::Deserializer::from_str(&json).into_iter::<Value>().next();
    let json = report.and_then(Result::ok).unwrap_or_else(|| panic!("{json}"));
    assert!(json["idea_lost"].as_str().is_some_and(|x| x.contains("sha256 is 0000")), "{json}");
}

#[test]
fn a_lost_text_of_the_judge_is_not_said_to_be_the_approved_one() {
    let fx = Fx::new().old_run();
    let approved = "# A small shop\n";
    let entry = json!({"h": bf::util::sha256_hex(approved.as_bytes()), "title": "A small shop"});
    let later = json!({"h": "1111", "title": "A big shop"});
    let [open, yes] = gate("idea-r1", "idea", &[("idea.md".into(), entry)]);
    old_log(&fx, &[open, yes, amend("A-1", json!("judge"), &[("idea.md".into(), later)])]);
    fs::write(fx.project().log_path().parent().unwrap().parent().unwrap().join("idea.md"), approved).unwrap();
    let records = fx.root.join("factory/spaces/default/intents/next/records");
    fs::create_dir_all(&records).unwrap();
    let design = "# Design\n\n## Promises\n\n- N-1 | promise | A shop.\n  from: idea.md\n";
    fs::write(records.join("design.md"), design).unwrap();
    let dir = records.to_string_lossy().to_string();
    let read = fx.must(&["oldrun", "readback", RUN, "--records", &dir]).stdout;
    assert!(read.contains("text: # A small shop"), "{read}");
    assert!(read.contains("The judge's text of idea.md was not found"), "{read}");
    assert!(!read.contains("The approved text of idea.md was not found"), "{read}");
}

#[test]
fn a_lost_idea_text_that_was_left_out_later_sends_nobody_to_another_text_in_git() {
    let fx = Fx::new().old_run();
    let entry = |hash: &str| ("idea.md".to_string(), json!({"h": hash, "title": "A small shop"}));
    let [open, yes] = gate("idea-r1", "idea", &[entry("0000")]);
    let judged = amend("A-1", json!("judge"), &[entry("1111")]);
    let gone = amend("A-2", Value::Null, &[gone("idea.md")]);
    old_log(&fx, &[open, yes, judged, gone]);
    let records = fx.root.join("factory/spaces/default/intents/next/records");
    fs::create_dir_all(&records).unwrap();
    let design = "# Design\n\n## Promises\n\n- N-1 | promise | A shop.\n  from: idea.md\n";
    fs::write(records.join("design.md"), design).unwrap();
    let read = fx.must(&["oldrun", "readback", RUN, "--records", &records.to_string_lossy()]).stdout;
    assert!(read.contains("left it out later") && read.contains("left out later by"), "{read}");
    assert!(read.contains("The approved text of idea.md was not found"), "{read}");
    assert!(read.contains("The judge's text of idea.md was not found"), "{read}");
    assert!(!read.contains("as git has it"), "{read}");
}

#[test]
fn a_finding_says_what_the_human_decided_and_whether_it_is_still_work() {
    let fx = Fx::new().old_run();
    let filed = |n: usize| {
        let findings: Vec<Value> = (1..=n)
            .map(|i| json!({"severity": "high", "action": format!("finding {i}")}))
            .collect();
        json!({"kind": "checkpoint.finding.human", "checkpoint": "K-1", "round": 1, "turn": 1, "findings": findings})
    };
    let settle = |index: u64, fate: &str, by: Value| {
        json!({"kind": "checkpoint.finding.settle", "checkpoint": "K-1", "fate": fate, "by": by,
               "reason": format!("because {fate}"), "ids": [{"round": 1, "index": index}]})
    };
    old_log(
        &fx,
        &[
            filed(4),
            settle(1, "accepted", Value::Null),
            settle(2, "declined", Value::Null),
            settle(3, "accepted", json!("judge")),
            json!({"kind": "checkpoint.finding.edit", "checkpoint": "K-1", "round": 1, "index": 4, "severity": "low"}),
        ],
    );
    let v = facts(&fx, &[]);
    let row = |i: usize| {
        let f = &v["findings"][i];
        [&f["state"], &f["fate"], &f["reason"], &f["still_work"]].map(|x| x.to_string().replace('"', ""))
    };
    assert_eq!(row(0), ["settled", "accepted", "because accepted", "false"]);
    assert_eq!(row(1), ["settled", "declined", "because declined", "false"]);
    assert_eq!(row(2), ["settled by judge", "accepted", "because accepted", "true"]);
    assert_eq!(row(3), ["open", "", "", "true"]);
    assert_eq!(v["findings"][3]["severity"], "low", "the human changed it");
}

#[test]
fn a_checkpoint_that_holds_a_step_for_the_human_is_listed_with_the_step() {
    let fx = Fx::new().old_run();
    let ck = |id: &str, more: Value| {
        let mut e = text(id, "checkpoint", "part");
        for (k, v) in more.as_object().unwrap() {
            e.1["rec"][k] = v.clone();
        }
        e
    };
    let plan = [
        ck("K-1", json!({"human_step": "Open the shop on a phone"})),
        ck("K-2", json!({"stop": true, "stop_why": "The price list needs a look"})),
        ck("K-3", json!({"stop": false})),
    ];
    let mut events = gate("plan-r1", "plan", &plan).to_vec();
    events.push(json!({"kind": "gate.open", "gate": "K-1-r1", "gate_kind": "checkpoint-step", "ref": "K-1",
                       "round": 1, "snapshot": all(&plan[..1])}));
    old_log(&fx, &events);
    let steps = facts(&fx, &[])["checkpoints"]["human_steps"].clone();
    assert_eq!(steps[0]["checkpoint"], "K-1", "{steps}");
    assert_eq!(steps[0]["step"], "Open the shop on a phone");
    assert_eq!(steps[0]["approved_by"], "");
    assert_eq!((&steps[1]["checkpoint"], &steps[1]["why"]), (&json!("K-2"), &json!("The price list needs a look")));
    assert_eq!(steps.as_array().unwrap().len(), 2);
    assert!(said(&fx, &[]).contains("K-1 holds a step for the human: Open the shop on a phone"));
    events.push(json!({"kind": "gate.approve", "gate": "K-1-r1", "quote": "looks right", "turn": 1}));
    old_log(&fx, &events);
    let steps = facts(&fx, &["K-1"])["checkpoints"]["human_steps"].clone();
    assert_eq!(steps[0]["approved_by"], "gate:K-1-r1");
    assert_eq!(steps.as_array().unwrap().len(), 1);
    assert!(!said(&fx, &[]).contains("Open the shop on a phone"), "done");
}

#[test]
fn landed_work_says_whether_a_main_branch_holds_it() {
    let fx = Fx::workspace(&["api"]).old_run();
    let repo = fx.repo_dir("api");
    let main = git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]).trim().to_string();
    let commit = |name: &str| {
        fs::write(repo.join(name), name).unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", name]);
        git(&repo, &["rev-parse", "HEAD"]).trim().to_string()
    };
    let on = commit("on");
    git(&repo, &["checkout", "-qb", "bf/K-2"]);
    let off = commit("off");
    git(&repo, &["checkout", "-q", &main]);
    let land = |unit: &str, ck: &str, repo: &str, tip: &str| {
        json!({"kind": "unit.land", "unit": unit, "checkpoint": ck, "repo": repo, "tip": tip,
               "merge": &tip[..7]})
    };
    let nowhere = "1234567890123456789012345678901234567890";
    old_log(
        &fx,
        &[
            land("U-1", "K-1", "api", &on),
            land("U-2", "K-2", "api", &off),
            land("U-3", "K-3", "api", nowhere),
            land("U-4", "K-4", "gone", nowhere),
            json!({"kind": "checkpoint.close", "checkpoint": "K-3", "merged": false}),
            json!({"kind": "checkpoint.close", "checkpoint": "K-4", "merged": true}),
        ],
    );
    let v = facts(&fx, &[]);
    let row = |i: usize| {
        let u = &v["units"]["landed"][i];
        (u["on_main"].as_str().unwrap_or("absent").to_string(), u["on_main_by"].clone())
    };
    assert_eq!(row(0), ("yes".into(), json!(main)), "{v}");
    assert_eq!(row(1), ("no".into(), json!("git")));
    assert_eq!(row(2), ("unknown".into(), json!("")), "git does not know the commit");
    assert_eq!(row(3), ("yes".into(), json!("log")), "the old engine merged it");
    assert_eq!(v["checkpoints"]["merged"], json!(["K-4"]));
    // What only the remote's main branch holds is named with it.
    let far = format!("refs/remotes/origin/{main}");
    git(&repo, &["remote", "add", "origin", "https://example.com/x.git"]);
    git(&repo, &["update-ref", &far, &off]);
    let two = facts(&fx, &["U-2"])["units"]["landed"][0].clone();
    assert_eq!((&two["on_main"], &two["on_main_by"]), (&json!("yes"), &json!(format!("origin/{main}"))));
    git(&repo, &["update-ref", "-d", &far]);
    let words = said(&fx, &[]);
    assert!(words.contains("on no main branch: U-2") && words.contains("not known: U-3"), "{words}");
}

fn gone(id: &str) -> (String, Value) {
    (id.into(), json!({"h": "missing"}))
}

fn trail(entry: &Value) -> Vec<String> {
    let list = entry["texts"].as_array().unwrap_or_else(|| panic!("no texts: {entry}"));
    list.iter()
        .map(|t| format!("{} {}", t["source"].as_str().unwrap(), t["record"]["text"].as_str().unwrap_or("gone")))
        .collect()
}

#[test]
fn the_latest_round_of_a_step_says_whether_the_human_approved_it() {
    let fx = Fx::new().old_run();
    let mut k = text("K-1", "checkpoint", "part");
    k.1["rec"]["human_step"] = json!("Open the shop");
    let round = |n: u64, end: &str| {
        let gate = format!("K-1-r{n}");
        [
            json!({"kind": "gate.open", "gate": gate, "gate_kind": "checkpoint-step", "ref": "K-1", "round": n,
                   "snapshot": all(&[k.clone()])}),
            json!({"kind": end, "gate": gate, "quote": "so", "turn": 1}),
        ]
    };
    let approved_by = |events: &[Value]| {
        old_log(&fx, events);
        facts(&fx, &[])["checkpoints"]["human_steps"][0]["approved_by"].clone()
    };
    let mut events = [gate("plan-r1", "plan", &[k.clone()]), round(1, "gate.approve")].concat();
    assert_eq!(approved_by(&events), "gate:K-1-r1");
    events.extend(round(2, "gate.reject"));
    assert_eq!(approved_by(&events[..5]), "", "a later round waits");
    assert_eq!(approved_by(&events), "", "and was turned down");
    assert!(said(&fx, &[]).contains("Open the shop"));
    events.extend(round(3, "gate.approve"));
    assert_eq!(approved_by(&events), "gate:K-1-r3");
}

#[test]
fn a_round_drops_only_what_its_stage_shows_all_of() {
    let fx = Fx::new().old_run();
    let (d1, d2) = (text("D-1", "decision", "a driver"), text("D-2", "decision", "two"));
    let (s1, s2) = (text("S-1", "screen", "one"), text("S-2", "screen", "late"));
    let events = [
        &gate("arch-r1", "architecture", &[d1.clone(), d2])[..],
        &gate("ui-r1", "ui", &[s1.clone(), d1])[..],
        // Added by an amendment and gone before the next round, which no round had shown.
        &[amend("A-1", Value::Null, &[s2, text("J-1", "journey", "way")])][..],
        &gate("ui-r2", "ui", &[s1])[..],
    ]
    .concat();
    old_log(&fx, &events);
    let v = facts(&fx, &[]);
    let ids = |list: &str| -> Vec<String> {
        let list = v[list].as_array().unwrap().iter();
        list.map(|a| a["id"].as_str().unwrap().into()).collect()
    };
    assert_eq!(ids("dropped"), ["S-2"]);
    // No round showed a journey, so a round without one does not say that it is gone.
    assert_eq!(ids("approved"), ["D-1", "D-2", "J-1", "S-1"]);
}

#[test]
fn a_removal_after_a_text_of_the_judge_is_the_last_word_and_no_id_is_lost() {
    let fx = Fx::new().old_run();
    let d = |id: &str, words: &str| text(id, "decision", words);
    let judge = json!("judge");
    old_log(
        &fx,
        &[
            amend("A-1", Value::Null, &[d("D-1", "x")]),
            amend("A-2", Value::Null, &[gone("D-1")]),
            amend("A-3", judge.clone(), &[d("D-1", "y"), d("D-9", "z")]),
            amend("A-4", Value::Null, &[gone("D-1"), gone("D-9")]),
        ],
    );
    let v = facts(&fx, &["D-1", "D-9"]);
    let one = of(&v, "dropped", "D-1");
    assert_eq!(trail(one), ["amend:A-1 x", "amend:A-2 gone", "amend:A-3 y", "amend:A-4 gone"]);
    assert_eq!(one["left_out_by"], "amend:A-4");
    assert_eq!(v["not_found"], json!([]));
    let nine = of(&v, "dropped", "D-9");
    assert_eq!((&nine["approved_by"], &nine["kind"]), (&json!("amend:A-3"), &json!("decision")));
    assert_eq!(v["changed_by_judge"], json!([]));
}

#[test]
fn a_record_written_again_after_its_removal_is_approved_and_has_the_text_the_log_holds() {
    let fx = Fx::new().old_run();
    let bind = |id: &str, h: &str| json!({"kind": "amend.bind", "id": id, "content_h": h});
    let d = |id: &str, words: &str| text(id, "decision", words);
    old_log(
        &fx,
        &[
            amend("A-1", Value::Null, &[d("D-1", "x"), text("U-1", "unit", "u")]),
            // A round that was turned down shows the text too.
            json!({"kind": "gate.open", "gate": "g", "gate_kind": "architecture", "round": 1,
                   "snapshot": all(&[d("D-1", "y"), d("D-8", "z")])}),
            json!({"kind": "gate.reject", "gate": "g", "quote": "no"}),
            amend("A-2", Value::Null, &[gone("D-1"), gone("U-1")]),
            bind("D-1", "h y"),
            bind("U-1", "h u"),
            amend("A-3", json!("judge"), &[gone("D-8")]),
            bind("D-8", "h z"),
        ],
    );
    let v = facts(&fx, &[]);
    let one = of(&v, "approved", "D-1");
    assert_eq!((&one["source"], &one["record"]["text"]), (&json!("amend:A-2"), &json!("y")), "{v}");
    assert_eq!(one["title"], "D-1: y");
    assert_eq!(trail(one), ["amend:A-1 x", "amend:A-2 gone", "amend:A-2 y"]);
    assert_eq!(of(&v, "dropped", "D-1"), &Value::Null);
    assert_eq!(of(&v, "dropped", "U-1")["left_out_by"], "amend:A-2", "a unit does not come back so");
    let eight = of(&v, "changed_by_judge", "D-8");
    assert_eq!((&eight["amend"], &eight["record"]["text"]), (&json!("A-3"), &json!("z")));
}

#[test]
fn an_id_with_only_a_hash_is_found_by_its_kind_or_named() {
    let fx = Fx::new().old_run();
    let bare = |id: &str| (id.to_string(), json!({"h": format!("h {id}"), "title": id}));
    let mut events = gate("req-r1", "requirements", &[bare("R-1"), bare("ZZ-1")]).to_vec();
    events.push(amend("A-1", json!("judge"), &[bare("TH-2")]));
    events.push(json!({"kind": "legal.accept", "record": "L-1", "quote": "fine", "turn": 1}));
    events.push(json!({"kind": "checkpoint.check.human_skip", "checkpoint": "K-1", "checks": ["X-4"], "quote": "skip", "turn": 1}));
    old_log(&fx, &events);
    let v = facts(&fx, &["--kind", "requirement"]);
    assert_eq!(of(&v, "approved", "R-1")["id"], "R-1", "{v}");
    assert_eq!(v["no_kind"], json!(["ZZ-1"]));
    assert!(said(&fx, &["--kind", "requirement"]).contains("read them by id: ZZ-1"));
    assert_eq!(of(&facts(&fx, &["--kind", "threat"]), "changed_by_judge", "TH-2")["id"], "TH-2");
    let v = facts(&fx, &["L-1", "X-4"]);
    assert_eq!((&v["not_found"], v["decisions"].as_array().unwrap().len()), (&json!([]), 2));
}

#[test]
fn the_idea_file_is_found_in_git_with_every_blank_and_line_end_it_had() {
    let fx = Fx::new().old_run();
    let idea = fx.project().log_path().parent().unwrap().parent().unwrap().join("idea.md");
    let approved = "\n# A shop\r\n\r\nIt sells tea.  \n\n\n\n\n \n";
    git(&fx.root, &["config", "core.autocrlf", "false"]);
    let main = git(&fx.root, &["rev-parse", "--abbrev-ref", "HEAD"]).trim().to_string();
    let commit = |text: &str| {
        fs::write(&idea, text).unwrap();
        git(&fx.root, &["add", "-Af", idea.to_str().unwrap()]);
        git(&fx.root, &["commit", "-qm", "idea"]);
    };
    commit("first");
    // The approved text was only ever on a side that the merge took nothing from.
    git(&fx.root, &["checkout", "-qb", "side"]);
    commit(approved);
    git(&fx.root, &["checkout", "-q", &main]);
    commit("last");
    git(&fx.root, &["merge", "-q", "-s", "ours", "--no-edit", "side"]);
    git(&fx.root, &["branch", "-D", "side"]);
    let entry = json!({"h": bf::util::sha256_hex(approved.as_bytes()), "title": "A shop"});
    old_log(&fx, &gate("idea-r1", "idea", &[("idea.md".into(), entry)]));
    assert_eq!(of(&facts(&fx, &["idea.md"]), "approved", "idea.md")["record"]["text"], approved);
}

#[test]
fn a_text_of_the_judge_stands_under_no_heading_of_the_human() {
    let fx = Fx::new().old_run();
    let d = |words: &str| text("D-1", "decision", words);
    old_log(&fx, &[amend("A-1", Value::Null, &[d("mine")]), amend("A-2", json!("judge"), &[d("theirs")])]);
    let words = said(&fx, &["D-1"]);
    let (human, rest) = words.split_once("Changed by the judge").unwrap();
    assert!(human.contains("Approved by the human") && human.contains("text: mine"), "{words}");
    assert!(!human.contains("theirs") && rest.contains("text: theirs"), "{words}");
    assert!(rest.contains("oldest first") && rest.contains("by: human") && rest.contains("by: judge"), "{words}");
}

#[test]
fn a_step_that_was_changed_after_its_approval_waits_for_the_human_again() {
    let fx = Fx::new().old_run();
    let k = |step: &str, title: &str| {
        let mut k = text("K-1", "checkpoint", title);
        k.1["rec"]["human_step"] = json!(step);
        k
    };
    let mut events = gate("plan-r1", "plan", &[k("Open the shop", "one")]).to_vec();
    let mut step = gate("K-1-r1", "checkpoint-step", &[k("Open the shop", "one")]);
    step[0]["ref"] = json!("K-1");
    events.extend(step);
    // Another field may change: the step is the one the human saw.
    events.push(amend("A-1", Value::Null, &[k("Open the shop", "two")]));
    events.push(amend("A-2", Value::Null, &[k("Open the shop and pay", "three")]));
    let approved_by = |events: &[Value]| {
        old_log(&fx, events);
        facts(&fx, &[])["checkpoints"]["human_steps"][0]["approved_by"].clone()
    };
    assert_eq!(approved_by(&events[..5]), "gate:K-1-r1");
    assert_eq!(approved_by(&events), "");
    assert!(said(&fx, &[]).contains("Open the shop and pay"));
}

#[test]
fn a_renumbered_checkpoint_says_that_both_numbers_are_one() {
    let fx = Fx::new().old_run();
    let mut events = gate("plan-r1", "plan", &[text("K-2", "checkpoint", "part")]).to_vec();
    let mut moved = amend("A-1", Value::Null, &[gone("K-2"), text("K-3", "checkpoint", "part")]);
    moved["renamed"] = json!([["K-2", "K-3"]]);
    events.push(moved);
    old_log(&fx, &events);
    let v = facts(&fx, &["K-2", "K-3"]);
    assert_eq!(of(&v, "approved", "K-3")["renumbered_from"], "K-2");
    assert_eq!(of(&v, "dropped", "K-2")["renumbered_to"], "K-3");
}

#[test]
fn a_round_that_leaves_out_what_the_judge_changed_ends_the_change() {
    let fx = Fx::new().old_run();
    let judge = json!("judge");
    let d = |id: &str, words: &str| text(id, "decision", words);
    let mut events = gate("arch-r1", "architecture", &[d("D-1", "one"), d("D-2", "two")]).to_vec();
    events.push(amend("A-1", judge.clone(), &[d("D-2", "judged"), d("D-3", "new")]));
    events.extend(gate("arch-r2", "architecture", &[d("D-1", "one")]));
    events.push(amend("A-2", judge.clone(), &[gone("D-2")]));
    // One that the judge took away first and the human let go after it: both approved that.
    events.push(amend("A-3", judge, &[gone("D-1")]));
    events.push(amend("A-4", Value::Null, &[gone("D-1")]));
    old_log(&fx, &events);
    let v = facts(&fx, &[]);
    assert_eq!((&v["changed_by_judge"], &v["approved"]), (&json!([]), &json!([])));
    let two = of(&v, "dropped", "D-2");
    assert_eq!(trail(two), ["gate:arch-r1 two", "amend:A-1 judged", "gate:arch-r2 gone"]);
    assert_eq!(of(&v, "dropped", "D-3")["approved_by"], "amend:A-1");
    assert_eq!(trail(of(&v, "dropped", "D-1")), ["gate:arch-r1 one", "amend:A-3 gone", "amend:A-4 gone"]);
}

#[test]
fn an_amendment_is_found_by_every_id_its_approval_covered() {
    let fx = Fx::new().old_run();
    let r = text("R-1", "requirement", "one");
    let mut events = gate("req-r1", "requirements", std::slice::from_ref(&r)).to_vec();
    events.push(json!({"kind": "amend.open", "amend": "A-1", "ids": ["D-1"], "title": "change"}));
    events.push(amend("A-1", Value::Null, &[text("D-1", "decision", "two"), r]));
    events.push(amend("A-2", json!("judge"), &[text("ZZ-1", "decision", "x")]));
    events.push(amend("A-3", json!("judge"), &[gone("ZZ-1")]));
    old_log(&fx, &events);
    let v = facts(&fx, &["R-1"]);
    let found = v["amendments"].as_array().unwrap();
    assert_eq!((found.len(), &found[0]["amend"]), (1, &json!("A-1")), "{v}");
    assert_eq!((&found[0]["ids"], &found[0]["covers"]), (&json!(["D-1"]), &json!(["D-1", "R-1"])));
    let v = facts(&fx, &["ZZ-1"]);
    let taken = of(&v, "changed_by_judge", "ZZ-1");
    assert_eq!((&taken["removed"], &taken["kind"]), (&json!(true), &json!("decision")));
}

#[test]
fn a_round_does_not_drop_what_was_approved_after_it_was_opened() {
    let fx = Fx::new().old_run();
    let r = |id: &str| text(id, "requirement", "words");
    let [opened, approved] = gate("req-r2", "requirements", &[r("R-1")]);
    let mut events = gate("req-r1", "requirements", &[r("R-1"), r("R-3")]).to_vec();
    events.push(json!({"kind": "amend.approve", "amend": "A-1", "content": all(&[gone("R-4"), gone("R-3")])}));
    events.push(opened);
    events.push(amend("A-2", Value::Null, &[r("R-2")]));
    events.push(amend("A-3", json!("judge"), &[r("R-5")]));
    // Approved before the round was opened, and written after that.
    events.push(json!({"kind": "amend.bind", "id": "R-4", "content_h": "h later"}));
    events.push(approved);
    let ids = |v: &Value, list: &str| -> Vec<String> {
        let list = v[list].as_array().unwrap().iter();
        list.map(|a| a["id"].as_str().unwrap().into()).collect()
    };
    old_log(&fx, &events);
    let v = facts(&fx, &[]);
    assert_eq!(ids(&v, "approved"), ["R-1", "R-2", "R-4"]);
    assert_eq!((ids(&v, "dropped"), ids(&v, "changed_by_judge")), (vec!["R-3".to_string()], vec!["R-5".to_string()]));
    // The next round is opened after them, so what it leaves out is gone.
    events.extend(gate("req-r3", "requirements", &[r("R-1")]));
    old_log(&fx, &events);
    let v = facts(&fx, &[]);
    assert_eq!((ids(&v, "approved"), ids(&v, "changed_by_judge")), (vec!["R-1".to_string()], vec![]));
    assert_eq!(v["dropped"].as_array().unwrap().len(), 4);
}

#[test]
fn the_judge_does_not_take_over_what_the_human_approved_before_it_was_written() {
    let fx = Fx::new().old_run();
    let bind = |id: &str| json!({"kind": "amend.bind", "id": id, "content_h": "h now"});
    old_log(
        &fx,
        &[
            amend("A-1", Value::Null, &[gone("D-1"), text("D-2", "decision", "old")]),
            amend("A-2", Value::Null, &[gone("D-2")]),
            amend("A-3", json!("judge"), &[gone("D-1"), gone("D-2")]),
            bind("D-1"),
            bind("D-2"),
        ],
    );
    let v = facts(&fx, &[]);
    assert_eq!(of(&v, "approved", "D-1")["source"], "amend:A-1", "{v}");
    assert_eq!(of(&v, "approved", "D-2")["source"], "amend:A-2");
    assert_eq!(v["changed_by_judge"], json!([]));
}

#[test]
fn a_number_that_is_used_again_belongs_to_another_checkpoint() {
    let fx = Fx::new().old_run();
    let k = |id: &str, words: &str| text(id, "checkpoint", words);
    let moved = |name: &str, renamed: Value, items: &[(String, Value)]| {
        let mut e = amend(name, Value::Null, items);
        e["renamed"] = renamed;
        e
    };
    let mut events = gate("plan-r1", "plan", &[k("K-1", "a"), k("K-3", "c")]).to_vec();
    let numbers = |events: &[Value]| -> Vec<String> {
        old_log(&fx, events);
        let v = facts(&fx, &["--kind", "checkpoint"]);
        let row = |a: &Value, field: &str| format!("{} {}", a["id"].as_str().unwrap(), a[field].as_str().unwrap());
        let list = |name: &str| v[name].as_array().unwrap().clone();
        let approved = list("approved").iter().map(|a| row(a, "renumbered_from")).collect::<Vec<_>>();
        let dropped = list("dropped").iter().map(|d| row(d, "renumbered_to")).collect::<Vec<_>>();
        [approved, vec!["|".into()], dropped].concat()
    };
    events.push(moved("A-1", json!([["K-3", "K-2"]]), &[k("K-2", "c"), gone("K-3")]));
    assert_eq!(numbers(&events), ["K-1 ", "K-2 K-3", "|", "K-3 K-2"]);
    // A new checkpoint takes the number 2, and the one that had it goes back to 3.
    events.push(moved("A-2", json!([["K-2", "K-3"]]), &[k("K-2", "new"), k("K-3", "c")]));
    assert_eq!(numbers(&events), ["K-1 ", "K-2 ", "K-3 K-2", "|"]);
    // Two move at once: each says the number it had.
    events.push(moved("A-3", json!([["K-2", "K-3"], ["K-3", "K-4"]]), &[gone("K-2"), k("K-3", "new"), k("K-4", "c")]));
    assert_eq!(numbers(&events), ["K-1 ", "K-3 K-2", "K-4 K-3", "|", "K-2 K-3"]);
    // Taken away and written anew, or written anew and taken away, a number says nothing of the one before.
    events.push(amend("A-4", Value::Null, &[gone("K-3"), k("K-2", "x")]));
    events.push(amend("A-5", Value::Null, &[k("K-3", "y"), gone("K-2")]));
    assert_eq!(numbers(&events), ["K-1 ", "K-3 ", "K-4 K-3", "|", "K-2 "]);
}

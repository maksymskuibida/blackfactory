//! K-11, the review of the fix of round 6: f2.1 (a changed answer takes the newest human turn and writes
//! its own event; only an unfinished retry reuses the earlier turn).

mod common;
use bf::events;
use common::*;
use serde_json::json;
use std::fs;

fn answered(p: &bf::store::Project) -> Vec<u64> {
    events::load_log(p)
        .unwrap()
        .events
        .iter()
        .filter(|e| e["kind"] == "question.answered")
        .filter_map(|e| e["turn"].as_u64())
        .collect()
}

fn answer(fx: &Fx, q: &str, key: &str) -> Out {
    let a = fx.root.join("ans.json");
    fs::write(&a, json!({"choice": key}).to_string()).unwrap();
    fx.bf(&["answer", q, "--file", a.to_str().unwrap()])
}

#[test]
fn f2_1_a_changed_answer_cites_the_later_turn_and_writes_its_own_event() {
    let fx = Fx::new();
    fx.must(&["ask", "--stage", "idea", "--title", "Who is it for?"]);
    fx.human("Option A.");
    let o = answer(&fx, "Q-1", "A");
    assert_eq!(o.code, 0, "{}", o.all());
    fx.human("No, option B.");
    let o = answer(&fx, "Q-1", "B");
    assert_eq!(o.code, 0, "{}", o.all());
    let p = fx.project();
    let turns = answered(&p);
    assert_eq!(turns.len(), 2, "{turns:?}");
    assert!(turns[1] > turns[0], "{turns:?}");
    let q = p.get_record("Q-1").unwrap().unwrap();
    assert_eq!(q["answered_turn"].as_u64(), Some(turns[1]));
    assert_eq!(q["answer"]["choice"], "B");
}

#[test]
fn f2_1_a_declined_close_question_acknowledged_later_cites_the_later_message() {
    let fx = Fx::new();
    let f = fx.root.join("f.json");
    let src = json!({"url": "https://example.org/law", "title": "The act", "read_on": "2026-11-01",
        "grade": "official", "why": "It is the publisher of the act."});
    let v = json!({"title": "Consent", "markets": ["Atlantis"], "risk": "tracking",
        "researched": true, "sources": [src], "lawyer_check": true, "severity": "high"});
    fs::write(&f, v.to_string()).unwrap();
    fx.must(&["legal", "finding", f.to_str().unwrap()]);
    let q = fx.must(&["legal", "questions", "--json"]).json();
    let qid = q["asked"][0]["question"].as_str().unwrap().to_string();
    fx.human("Not yet.");
    assert_eq!(answer(&fx, &qid, "B").code, 0);
    fx.human("Now I acknowledge it.");
    assert_eq!(answer(&fx, &qid, "A").code, 0);
    let p = fx.project();
    let turns = answered(&p);
    assert_eq!(turns.len(), 2, "{turns:?}");
    let rec = p.get_record(&qid).unwrap().unwrap();
    assert_eq!(rec["answered_turn"].as_u64(), Some(turns[1]));
    assert!(turns[1] > turns[0]);
    assert!(bf::legal::unacknowledged(&p).unwrap().is_empty());
}

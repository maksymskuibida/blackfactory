//! The mockup check as a named engine check and the hold it puts on the ui gate (C-29, R-25, R-26, TH-5, TH-7).

mod common;
use bf::mockup::{self, CheckResult};
use common::*;
use serde_json::json;
use std::fs;

const LINK: &str = "https://claude.ai/design/abc";
const CHECK: &str = "X-60";

fn snap(boards: &[&str]) -> Vec<u8> {
    let b: serde_json::Map<String, serde_json::Value> = boards
        .iter()
        .map(|k| (k.to_string(), json!({"x": 0, "y": 0, "w": 1, "h": 1})))
        .collect();
    serde_json::to_vec(&json!({ "boards": b })).unwrap()
}

fn screen(fx: &Fx, id: &str, states: &[(&str, &str)]) {
    let mut t = format!("id=\"{id}\"\nkind=\"screen\"\ntitle=\"A screen\"\n");
    for (n, a) in states {
        t.push_str(&format!("[[states]]\nname=\"{n}\"\nartboard=\"{a}\"\n"));
    }
    let f = fx.root.join("screen-put.toml");
    fs::write(&f, &t).unwrap();
    let o = fx.bf(&[
        "record",
        "put",
        "screen",
        "--file",
        f.to_str().unwrap(),
        "--replace",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn check_record(fx: &Fx) {
    let t = format!(
        "id=\"{CHECK}\"\nkind=\"check\"\ntitle=\"mockup\"\nhow=\"command\"\ncommand=\"bf mockup check\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"mockup-check\"\n"
    );
    let o = fx.put("check", &t);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn run_check(fx: &Fx) -> serde_json::Value {
    fx.must(&[
        "evidence", "run", CHECK, "--json", "--", "bf", "mockup", "check",
    ])
    .json()
}

fn blocker(fx: &Fx) -> Result<(), String> {
    let p = fx.project();
    let st = bf::events::replay(&p).unwrap();
    mockup::gate_blocker(&p, &st, "ui").map_err(|e| e.to_string())
}

fn result(fx: &Fx) -> CheckResult {
    let p = fx.project();
    let st = bf::events::replay(&p).unwrap();
    mockup::latest_result(&p, &st).unwrap()
}

fn attach(fx: &Fx, boards: &[&str]) -> String {
    mockup::attach(&fx.project(), &snap(boards), LINK)
        .unwrap()
        .hash
}

#[test]
fn the_mockup_check_is_a_named_engine_check_on_by_default() {
    let c = bf::checks::by_name("mockup-check").unwrap();
    assert!(c.required);
    assert_eq!(c.proof.name(), "command");
    assert!(mockup::check_sub(&[
        "bf".into(),
        "mockup".into(),
        "check".into()
    ]));
    assert!(!mockup::check_sub(&[
        "bf".into(),
        "mockup".into(),
        "check".into(),
        "x".into()
    ]));
}

#[test]
fn a_gate_with_no_states_is_not_held() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[]);
    assert_eq!(blocker(&fx), Ok(()));
    // No screens at all, and no snapshot: not held either.
    let fx = Fx::with_checks();
    assert_eq!(blocker(&fx), Ok(()));
}

#[test]
fn states_and_no_snapshot_hold_the_gate_naming_attach_and_the_human() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("empty", "a.html")]);
    let t = blocker(&fx).unwrap_err();
    assert!(t.contains("bf mockup attach"), "{t}");
    assert!(
        t.contains("only the human can settle an unreadable canvas"),
        "{t}"
    );
}

#[test]
fn the_receipt_holds_both_hashes_and_a_fresh_result_lets_the_gate_open() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("empty", "a.html")]);
    let h = attach(&fx, &["a.html"]);
    // Attached but not run: held, naming the run.
    let t = blocker(&fx).unwrap_err();
    assert!(t.contains("bf evidence run") && t.contains(CHECK), "{t}");
    let v = run_check(&fx);
    assert_eq!(v["exit"], 0, "{v}");
    assert_eq!(v["snapshot_hash"], h);
    let p = fx.project();
    assert_eq!(v["states_hash"], mockup::states_hash(&p).unwrap());
    let text = fs::read_to_string(
        fx.root
            .join("factory/receipts")
            .join(format!("{}.toml", v["id"].as_str().unwrap())),
    )
    .unwrap();
    assert!(text.contains(&h) && text.contains("states_hash"), "{text}");
    let r = result(&fx);
    assert!(r.passed && !r.stale && !r.canvas_not_read, "{r:?}");
    assert_eq!(r.ran_snapshot, h);
    assert_eq!(blocker(&fx), Ok(()));
}

#[test]
fn a_new_snapshot_makes_the_result_stale_until_the_check_runs_again() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("empty", "a.html")]);
    let a = attach(&fx, &["a.html"]);
    run_check(&fx);
    assert_eq!(blocker(&fx), Ok(()));
    let b = attach(&fx, &["a.html", "b.html"]);
    assert_ne!(a, b);
    let r = result(&fx);
    assert!(r.stale, "{r:?}");
    let t = blocker(&fx).unwrap_err();
    assert!(
        t.contains(&a) && t.contains(&b) && t.contains("bf evidence run"),
        "{t}"
    );
    // Running again on the same content is no repeat, and its result is current.
    let v = run_check(&fx);
    assert_eq!(v["snapshot_hash"], b);
    let r = result(&fx);
    assert!(!r.stale && r.passed, "{r:?}");
    assert_eq!(blocker(&fx), Ok(()));
}

#[test]
fn the_same_snapshot_attached_again_leaves_the_result_current() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("empty", "a.html")]);
    attach(&fx, &["a.html"]);
    run_check(&fx);
    attach(&fx, &["a.html"]);
    assert!(!result(&fx).stale);
    assert_eq!(blocker(&fx), Ok(()));
}

#[test]
fn a_change_to_the_states_after_the_check_ran_makes_it_stale() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("empty", "a.html")]);
    attach(&fx, &["a.html", "b.html"]);
    run_check(&fx);
    let before = result(&fx);
    screen(&fx, "S-1", &[("empty", "a.html"), ("full", "b.html")]);
    let r = result(&fx);
    assert!(
        r.stale && r.ran_states == before.ran_states && r.now_states != r.ran_states,
        "{r:?}"
    );
    assert!(blocker(&fx).unwrap_err().contains("bf evidence run"));
    run_check(&fx);
    assert_eq!(blocker(&fx), Ok(()));
}

#[test]
fn a_gap_holds_the_gate_and_the_refusal_names_it() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("empty", "gone.html")]);
    attach(&fx, &["a.html"]);
    let o = fx.bf(&["evidence", "run", CHECK, "--", "bf", "mockup", "check"]);
    assert_ne!(o.code, 0, "{}", o.all());
    let t = blocker(&fx).unwrap_err();
    assert!(t.contains("gone.html"), "{t}");
}

#[test]
fn a_receipt_edited_by_hand_does_not_count() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("empty", "a.html")]);
    let a = attach(&fx, &["a.html"]);
    let v = run_check(&fx);
    let b = attach(&fx, &["a.html", "b.html"]);
    let path = fx
        .root
        .join("factory/receipts")
        .join(format!("{}.toml", v["id"].as_str().unwrap()));
    let text = fs::read_to_string(&path).unwrap().replace(&a, &b);
    fs::write(&path, text).unwrap();
    assert!(result(&fx).receipt.is_none());
    assert!(blocker(&fx).is_err());
}

#[test]
fn only_a_quote_from_a_human_turn_settles_an_unreadable_canvas() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("empty", "a.html")]);
    let p = fx.project();
    // An agent's words with no human turn at all.
    assert!(mockup::settle_unreadable(&p, "the canvas is unreadable").is_err());
    assert!(blocker(&fx).is_err());
    // An older human turn that already holds the words, written before the hold arose (F-157).
    fx.human("Earlier I said: it is unreadable, go on without it.");
    let o = fx.bf(&["gate", "open", "ui"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let e = mockup::settle_unreadable(&p, "it is unreadable, go on without it");
    assert!(e.is_err());
    assert!(blocker(&fx).is_err());
    // A human turn after the hold that does not hold the agent's words.
    fx.human("Please carry on with the screens.");
    assert!(mockup::settle_unreadable(&p, "the canvas is unreadable").is_err());
    // A forged event citing no valid turn is ignored by the replay.
    bf::events::append(
        &p,
        "mockup.unreadable",
        json!({"turn": 999, "quote": "unreadable"}),
    )
    .unwrap();
    assert!(blocker(&fx).is_err());
    // A forged event citing the older turn is ignored too.
    bf::events::append(
        &p,
        "mockup.unreadable",
        json!({"turn": 1, "quote": "it is unreadable"}),
    )
    .unwrap();
    assert!(blocker(&fx).is_err());
    // The human's own words after the hold settle it, once.
    fx.human("I opened the canvas link and it is unreadable, go on without it.");
    let v = mockup::settle_unreadable(&p, "it is unreadable, go on without it").unwrap();
    assert_eq!(v["settled"], "canvas-unreadable");
    assert_eq!(blocker(&fx), Ok(()));
    let r = result(&fx);
    assert!(r.canvas_not_read);
    assert_eq!(
        r.settled_by.as_deref(),
        Some("it is unreadable, go on without it")
    );
    assert!(mockup::settle_unreadable(&p, "it is unreadable, go on without it").is_err());
    // A snapshot attached afterwards puts the check back in charge.
    attach(&fx, &["a.html"]);
    assert!(blocker(&fx).is_err());
    assert!(result(&fx).settled_by.is_none());
}

#[test]
fn the_bf_binary_settles_an_unreadable_canvas_with_the_humans_quote() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("empty", "a.html")]);
    // The refusal names the command.
    let o = fx.bf(&["gate", "open", "ui"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("bf mockup settle --quote"), "{}", o.all());
    // No quote, no human turn after the hold: refused.
    assert_ne!(fx.bf(&["mockup", "settle"]).code, 0);
    let words = "it is unreadable, go on without it";
    assert_ne!(fx.bf(&["mockup", "settle", "--quote", words]).code, 0);
    // A working copy never reaches the word.
    let wc = fx.project().work_dir().join("U-1");
    fs::create_dir_all(&wc).unwrap();
    fx.human("I opened the canvas link and it is unreadable, go on without it.");
    let o = fx.bf_in(&wc, &["mockup", "settle", "--quote", words]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert_eq!(blocker(&fx).is_err(), true);
    // The human's words after the hold settle it through the binary.
    let o = fx.bf(&["mockup", "settle", "--quote", words, "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["settled"], "canvas-unreadable");
    assert_eq!(blocker(&fx), Ok(()));
    let o = fx.bf(&["gate", "open", "ui"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn the_gate_open_command_is_refused_while_the_result_is_stale() {
    let fx = Fx::with_checks();
    check_record(&fx);
    screen(&fx, "S-1", &[("empty", "a.html")]);
    let first = attach(&fx, &["a.html"]);
    assert_eq!(run_check(&fx)["exit"], 0);
    let second = attach(&fx, &["a.html", "b.html"]);
    assert_ne!(first, second);
    let o = fx.bf(&["gate", "open", "ui"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("bf evidence run"), "{}", o.stderr);
    assert!(o.stderr.contains(&first), "{}", o.stderr);
    assert!(o.stderr.contains(&second), "{}", o.stderr);
}

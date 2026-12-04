//! The cost ledger (C-9, D-58, R-17, R-66, T-10, TH-12): the cost of each piece of work is read from
//! the harness's transcripts on the machine, never lower, never zero when unknown, and a space stops at
//! its cap. The transcripts are small invented files in the shape the harness writes.

mod common;
use common::Fx;
use std::fs;
use std::path::{Path, PathBuf};

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";

fn usage_line(model: &str, input: u64, output: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({"type": "assistant", "message": {"model": model, "usage": {
            "input_tokens": input, "output_tokens": output,
            "cache_creation_input_tokens": 3, "cache_read_input_tokens": 4}}})
    )
}

fn first_line(text: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({"type": "user", "message": {"role": "user", "content": text}})
    )
}

/// A fixture home whose transcript folder is the fixture's transcript root, so the adapter's `~` path
/// and the accepted policy's root name the same folder.
fn home_of(fx: &Fx) -> PathBuf {
    let h = fx.root.parent().unwrap().join("ledger-home");
    fs::create_dir_all(h.join(".claude")).unwrap();
    let link = h.join(".claude/projects");
    if !link.exists() {
        std::os::unix::fs::symlink(fx.transcript_root(), &link).unwrap();
    }
    h
}

fn bf(fx: &Fx, home: &Path, args: &[&str]) -> common::Out {
    let h = home.to_string_lossy().to_string();
    fx.bf_env(&fx.root, args, "", &[("BF_TEST_ACCOUNT_HOME", h.as_str())])
}

fn tokens_run(extra: &str) -> Fx {
    let fx = Fx::tiny_project();
    fx.set_policy("tokens = false", "tokens = true");
    fx.set_policy(
        "unit = \"USD\"",
        &format!("unit = \"tokens\"{extra}"),
    );
    fx.start_test_run();
    fx
}

fn worker_file(fx: &Fx, name: &str, token: &str, lines: &[String]) -> PathBuf {
    let f = fx.transcript_root().join(name);
    let mut text = first_line(&format!("You are the builder. Your token is {token}."));
    for l in lines {
        text.push_str(l);
    }
    fs::write(&f, text).unwrap();
    f
}

fn report_built(fx: &Fx, home: &Path, token: &str) -> common::Out {
    bf(
        fx,
        home,
        &["report", "U-1", "--result", "built", "--role", "builder", "--token", token, "--json"],
    )
}

#[test]
fn a_report_with_no_cost_records_the_cost_read_from_the_transcript() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 20), usage_line("model-1", 1, 2)],
    );
    // A second small transcript with the same token adds, and cannot stand in for the first.
    worker_file(&fx, "agent-b.jsonl", &token, &[usage_line("model-1", 100, 0)]);
    // Forged transcripts under a moved HOME are never opened.
    let moved = fx.root.parent().unwrap().join("moved-home/.claude/projects");
    fs::create_dir_all(&moved).unwrap();
    fs::write(
        moved.join("forged.jsonl"),
        format!("{}{}", first_line(&token), usage_line("model-1", 1, 1)),
    )
    .unwrap();
    let o = report_built(&fx, &home, &token);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.json()["cost_note"].as_str().is_some_and(|n| !n.is_empty()));
    let c = bf(&fx, &home, &["cost", "status", "--json"]);
    assert_eq!(c.code, 0, "{}", c.all());
    let c = c.json();
    // 10+20+3+4 and 1+2+3+4 and 100+0+3+4 tokens.
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 154.0, "{c}");
    assert_eq!(c["unknown"].as_u64().unwrap(), 0, "{c}");
    let builder = c["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["role"] == "builder")
        .unwrap();
    assert_eq!(builder["cost"].as_f64().unwrap(), 154.0, "{c}");
    // Read again, nothing is read twice.
    let again = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(again["intent_spent"].as_f64().unwrap(), 154.0);
}

#[test]
fn a_transcript_that_grows_is_taken_once_more_and_a_shorter_one_keeps_the_higher_reading() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    let f = worker_file(&fx, "agent-a.jsonl", &token, &[usage_line("model-1", 10, 0)]);
    report_built(&fx, &home, &token);
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 17.0, "{c}");
    let mut text = fs::read_to_string(&f).unwrap();
    text.push_str(&usage_line("model-1", 5, 0));
    fs::write(&f, &text).unwrap();
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 29.0, "{c}");
    // The transcript is replaced by a shorter one: the higher reading holds and the event is shown.
    fs::write(&f, first_line(&token)).unwrap();
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 29.0, "{c}");
    assert_eq!(c["lower_readings"].as_u64().unwrap(), 1, "{c}");
    let t = bf(&fx, &home, &["cost", "status"]);
    assert!(t.stdout.contains("lower second reading"), "{}", t.stdout);
}

#[test]
fn work_with_no_transcript_is_unknown_and_never_zero() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    report_built(&fx, &home, &token);
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["unknown"].as_u64().unwrap(), 1, "{c}");
    let unit = &c["units"].as_array().unwrap()[0];
    assert_eq!(unit["unknown"].as_u64().unwrap(), 1, "{c}");
    let t = bf(&fx, &home, &["cost", "status"]);
    assert!(t.stdout.contains("unknown"), "{}", t.stdout);
    assert!(!t.stdout.contains("U-1  0"), "{}", t.stdout);
}

#[test]
fn a_cost_passed_by_hand_is_taken_and_the_engines_reading_replaces_it() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    let o = bf(
        &fx,
        &home,
        &[
            "report", "U-1", "--result", "built", "--role", "builder", "--token", &token, "--cost",
            "500",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 500.0, "{c}");
    worker_file(&fx, "agent-a.jsonl", &token, &[usage_line("model-1", 10, 0)]);
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 17.0, "{c}");
}

#[test]
fn a_transcript_outside_the_root_is_not_read() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    let outside = fx.root.parent().unwrap().join("outside.jsonl");
    fs::write(
        &outside,
        format!("{}{}", first_line(&token), usage_line("model-1", 10, 20)),
    )
    .unwrap();
    std::os::unix::fs::symlink(&outside, fx.transcript_root().join("link.jsonl")).unwrap();
    report_built(&fx, &home, &token);
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 0.0, "{c}");
    assert_eq!(c["unknown"].as_u64().unwrap(), 1, "{c}");
}

#[test]
fn a_space_at_its_cap_stops_its_work_with_the_stopped_line() {
    let fx = tokens_run("");
    fx.set_policy("cap = 0.0", "cap = 20.0");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    worker_file(&fx, "agent-a.jsonl", &token, &[usage_line("model-1", 10, 20)]);
    report_built(&fx, &home, &token);
    let o = bf(&fx, &home, &["next"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("budget cap"), "{}", o.stderr);
    let t = bf(&fx, &home, &["cost", "status"]);
    assert!(t.stdout.contains("stopped"), "{}", t.stdout);
}

#[test]
fn more_unknown_pieces_than_the_limit_hold_the_space() {
    let fx = tokens_run("");
    fx.set_policy("cap = 0.0", "cap = 1000.0\nunknown_limit = 0");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    report_built(&fx, &home, &token);
    let o = bf(&fx, &home, &["next"]);
    assert_ne!(o.code, 0, "{}", o.all());
    let t = bf(&fx, &home, &["cost", "status"]);
    assert!(t.stdout.contains("unknown cost"), "{}", t.stdout);
}

#[test]
fn the_sessions_own_work_counts_as_the_conductor_and_is_read_once() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    // The hook records the session's transcript.
    fx.human("hello there");
    let tr = fx.transcript_root().join("transcript.jsonl");
    let mut text = fs::read_to_string(&tr).unwrap();
    text.push_str(&usage_line("model-1", 40, 0));
    fs::write(&tr, &text).unwrap();
    let h = home.to_string_lossy().to_string();
    let env = [("BF_TEST_ACCOUNT_HOME", h.as_str()), ("BF_SESSION", SESSION)];
    let c = fx.bf_env(&fx.root, &["cost", "status", "--json"], "", &env).json();
    let conductor = c["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["role"] == "conductor")
        .unwrap_or_else(|| panic!("{c}"));
    assert_eq!(conductor["cost"].as_f64().unwrap(), 47.0, "{c}");
    let c = fx.bf_env(&fx.root, &["cost", "status", "--json"], "", &env).json();
    let conductor = c["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["role"] == "conductor")
        .unwrap();
    assert_eq!(conductor["cost"].as_f64().unwrap(), 47.0, "{c}");
}

#[test]
fn a_session_with_no_recorded_transcript_is_unknown() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    let h = home.to_string_lossy().to_string();
    // A command of a session that never spoke through the hook: its file has no transcript.
    let env = [("BF_TEST_ACCOUNT_HOME", h.as_str()), ("BF_SESSION", "11111111-aaaa-bbbb-cccc-1234567890ab")];
    fx.bf_env(&fx.root, &["status"], "", &env);
    // The session is tied to nothing, so its work counts for the default space, unknown here.
    let c = bf(&fx, &home, &["cost", "status", "--json"]);
    assert_eq!(c.code, 0, "{}", c.all());
    let c = c.json();
    assert!(c["unknown"].as_u64().unwrap() >= 1, "{c}");
    assert_eq!(c["no_intent_sessions"]["unknown"].as_u64().unwrap(), 1, "{c}");
}

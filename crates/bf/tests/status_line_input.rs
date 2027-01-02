//! The status line prints with no input and comes back when its input stays open.

use crate::common;
use common::*;
use std::fs;

#[test]
fn the_status_line_returns_when_stdin_stays_open_and_silent() {
    use std::process::{Command, Stdio};
    let fx = Fx::new();
    let mut c = hermetic(Command::new(bin()))
        .env("BF_STATE_HOME", &fx.state_base)
        .arg("progress")
        .current_dir(&fx.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _held_open = c.stdin.take().unwrap();
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(20) {
        if c.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let returned = start.elapsed() < std::time::Duration::from_secs(20);
    if !returned {
        let _ = c.kill();
    }
    let status = c.wait().unwrap();
    assert!(
        returned && status.success(),
        "bf progress hung on an open stdin"
    );
}

#[test]
fn the_status_line_still_prints_with_no_input() {
    let fx = Fx::new();
    let o = fx.bf_stdin(&fx.root, &["progress"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.stdout.trim().is_empty());
}

/// A new session works on no intent. Its line names the open intents with what waits in each, and the status that the panel
/// reads holds the same.
#[test]
fn a_session_with_no_intent_sees_what_waits_in_the_open_ones() {
    let fx = Fx::light_intent();
    let records = fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("design.md"), "# Design\n\napprove: rule\n\n- N-1 | promise | It works.\n").unwrap();
    let new = [("CLAUDE_CODE_SESSION_ID", "11111111-2222-3333-4444-555555555555")];
    let line = |args: &[&str]| {
        let o = fx.bf_env(&fx.root, args, "", &new);
        assert_eq!(o.code, 0, "{}", o.all());
        o
    };
    let quiet = line(&["progress"]).stdout;
    assert_eq!(quiet, "no intent chosen \u{b7} first: nothing waits for the human\n");
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/plan"]);
    let waits = "first waits for the human's decision on a gate";
    let said = line(&["progress"]).stdout;
    assert_eq!(said, format!("no intent chosen \u{b7} {waits}\n"));
    let data = line(&["progress", "--json"]).json();
    assert_eq!(data["line"], said.trim_end());
    assert_eq!(data["intents"][0]["intent"], "first", "{data}");
    let status = line(&["status", "--json"]).json();
    assert_eq!(status["progress"], data["line"], "{status}");
    assert_eq!(status["waiting"], serde_json::json!([waits]), "{status}");
    // A record that does not read takes nothing else away.
    fs::write(records.join("design.md"), [0xff, 0xfe]).unwrap();
    assert!(line(&["progress"]).stdout.contains("first waits for"));
    line(&["status"]);
}

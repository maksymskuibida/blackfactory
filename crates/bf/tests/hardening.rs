//! Attacks on the trust layer, each as a regression test: a forged log line, a question taken for an
//! approval, a readable key, a fake program on the path, an edited check, a plan that grows after its
//! gate, a builder passing its own review, a guard that fails open, a rolled-back log, and more.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn guard_decision(fx: &Fx, cwd: &Path, tool: &str, input: Value) -> String {
    let payload = json!({"tool_name": tool, "tool_input": input, "cwd": cwd.to_string_lossy()});
    let o = fx.bf_stdin(cwd, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => "abstain".into(),
        s => serde_json::from_str::<Value>(s).unwrap()["hookSpecificOutput"]["permissionDecision"]
            .as_str()
            .unwrap()
            .to_string(),
    }
}

// ----------------------------------------------------------------

// ----------------------------------------------------------------

// ----------------------------------------------------------------

#[test]
fn the_hook_payload_must_be_complete_and_the_transcript_is_noted() {
    let fx = Fx::sandboxed().light();
    let send = |p: Value| fx.bf_stdin(&fx.root, &["human-turn", "--json"], &p.to_string());
    let base = |extra: Value| {
        let mut p = json!({"prompt": "approve", "cwd": fx.root.to_string_lossy()});
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    };
    // Only `prompt`: not a hook payload.
    assert_eq!(send(base(json!({}))).json()["recorded"], false);
    // Hook name but no session or transcript: a payload with no session id is the human's message with
    // no session id (D-51), recorded in the log of the current intent.
    let r = send(base(json!({"hook_event_name": "UserPromptSubmit"}))).json();
    assert_eq!(r["recorded"], true);
    assert_eq!(r["event"]["session"], "");
    // A transcript that does not exist (yet) is only noted: the harness may write it after the hook.
    let p = base(
        json!({"hook_event_name": "UserPromptSubmit", "session_id": "s", "transcript_path": "/nonexistent/t.jsonl"}),
    );
    let r = send(p).json();
    assert_eq!(r["recorded"], true);
    assert_eq!(r["event"]["transcript"], "absent");
    // A real one is recorded, and the check that ran is stored with the turn.
    let tr = fx.transcript_root().join("t.jsonl");
    fs::write(
        &tr,
        "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"approve\"}}\n",
    )
    .unwrap();
    let r = send(base(json!({"hook_event_name": "UserPromptSubmit", "session_id": "s", "transcript_path": tr.to_string_lossy()}))).json();
    assert_eq!(r["recorded"], true);
    assert_eq!(r["event"]["transcript"], "match");
    // The guard stops the obvious ways round the hook.
    for cmd in [
        "sh -c \"printf x | bf human-turn\"",
        "B=bf; $B human-turn < p.json",
        "b\\f human-turn < p.json",
        "python3 -c \"import os; os.system('bf human-turn')\"",
    ] {
        assert_eq!(
            guard_decision(&fx, &fx.root, "Bash", json!({"command": cmd})),
            "deny",
            "{cmd}"
        );
    }
}

// ----------------------------------------------------------------

#[test]
fn a_rolled_back_log_is_refused_whatever_way_it_was_rolled_back() {
    let fx = Fx::sandboxed().light();
    for words in ["one", "two", "three", "four"] {
        fx.human(words);
    }
    let log = fx.root.join("factory/log/events.jsonl");
    let full = fs::read_to_string(&log).unwrap();
    // 1. Cut the last events off.
    let kept: Vec<&str> = full.lines().collect();
    fs::write(&log, format!("{}\n", kept[..kept.len() - 3].join("\n"))).unwrap();
    for cmd in [
        vec!["status"],
        vec!["next"],
    ] {
        let o = fx.bf(&cmd);
        assert_eq!(
            o.code,
            2,
            "{cmd:?} must refuse after a rollback: {}",
            o.all()
        );
        assert!(
            o.stderr.contains("shorter") || o.stderr.contains("head"),
            "{}",
            o.stderr
        );
        assert_four_parts(&o.stderr);
    }
    // 2. Restore the old committed copy (what `git stash` or a checkout does).
    git(&fx.root, &["checkout", "--", "factory/log/events.jsonl"]);
    assert_eq!(fx.bf(&["status"]).code, 2);
    // The recipe never tells anyone to run a checkout.
    let o = fx.bf(&["status"]);
    assert!(!o.stderr.contains("git checkout"), "{}", o.stderr);
    // Putting the full copy back (the human's own recovery) makes everything work again.
    fs::write(&log, &full).unwrap();
    fx.must(&["status"]);
}

#[test]
fn the_human_can_accept_a_rollback_on_purpose_and_it_is_logged() {
    let fx = Fx::sandboxed().light();
    fx.human("one");
    fx.human("two");
    let log = fx.root.join("factory/log/events.jsonl");
    let full = fs::read_to_string(&log).unwrap();
    let kept: Vec<&str> = full.lines().collect();
    fs::write(&log, format!("{}\n", kept[..kept.len() - 1].join("\n"))).unwrap();
    assert_eq!(fx.bf(&["status"]).code, 2);
    // Accepting needs the human's message (the hook still records turns on a damaged log).
    let o = fx.bf(&["head", "accept", "--quote", "accept the old log"]);
    assert_eq!(o.code, 2);
    fx.human("Accept the log.");
    fx.must(&[
        "head",
        "accept",
        "--quote",
        "Accept the log",
    ]);
    fx.must(&["status"]);
    let l = fx.must(&["log", "--json"]).items();
    assert!(l
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "head.accept"));
}

// ----------------------------------------------------------------

// ----------------------------------------------------------------

// ----------------------------------------------------------------

// ----------------------------------------------------------------



// ----------------------------------------------------------------

// ----------------------------------------------------------------

// ----------------------------------------------------------------

#[test]
fn an_empty_or_relative_state_variable_never_puts_the_key_inside_the_project() {
    let tmp = tempfile::tempdir().unwrap();
    let home = fs::canonicalize(tmp.path()).unwrap();
    let proj = home.join("proj");
    fs::create_dir_all(&proj).unwrap();
    git(&proj, &["init", "-q", "-b", "main"]);
    fs::write(proj.join("README.md"), "x\n").unwrap();
    git(&proj, &["add", "-A"]);
    git(&proj, &["commit", "-q", "-m", "i"]);
    let o = std::process::Command::new(bin())
        .args(["init", "--name", "d"])
        .current_dir(&proj)
        .env_clear()
        .env("HOME", &home)
        .env("BF_TEST_ACCOUNT_HOME", &home)
        .env("PATH", "/usr/bin:/bin")
        .env("BF_STATE_HOME", "")
        .env("XDG_STATE_HOME", "relative/state")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(!proj.join("blackfactory").exists());
    assert!(!proj.join("relative").exists());
    assert!(home.join(".local/state/blackfactory").is_dir());
}

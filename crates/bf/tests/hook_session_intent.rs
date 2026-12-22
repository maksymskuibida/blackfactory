//! R-112 acceptance 11, C-54: `bf hook` opens the intent its payload's session is tied to, as
//! `bf human-turn` does, so every event does its work on a workspace with no flat first intent, acts on
//! the session's intent beside a flat first intent, and acts on no intent when the tied one cannot be
//! opened (F-810, F-812).

#[path = "support/large_fixture.rs"]
mod support;

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use support::*;

const SESSION: &str = "s1";

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Run {
    fn json(&self) -> Value {
        serde_json::from_str(&self.stdout).unwrap_or_else(|e| panic!("{e}: {}", self.stdout))
    }
    fn all(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }
}

struct Ws {
    _tmp: tempfile::TempDir,
    w: Written,
}

impl Ws {
    fn large() -> Ws {
        let (tmp, w) = temp(Form::Large);
        Ws { _tmp: tmp, w }
    }

    /// The session's file, tying it to `intent` of the default space, or to nothing.
    fn tie(&self, session: &str, intent: Option<&str>) {
        let dir = self.w.state_dir().join("sessions");
        fs::create_dir_all(&dir).unwrap();
        let f = json!({"space": intent.map(|_| "default"), "intent": intent});
        fs::write(dir.join(format!("{session}.json")), f.to_string()).unwrap();
    }

    fn hook(&self, event: &str, payload: Value, env: &[(&str, &str)]) -> Run {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bf"));
        let home = self.w.state_base.parent().unwrap().join("account-home");
        fs::create_dir_all(&home).unwrap();
        c.env("BF_STATE_HOME", &self.w.state_base)
            .env("BF_TEST_ACCOUNT_HOME", &home)
            .env("HOME", &home)
            .env("CLAUDE_CONFIG_DIR", &home)
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("BF_SESSION");
        for (k, v) in env {
            c.env(k, v);
        }
        let mut payload = payload;
        payload["cwd"] = json!(self.w.root.to_string_lossy());
        let mut child = c
            .args(["hook", event])
            .current_dir(&self.w.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .ok();
        let o = child.wait_with_output().unwrap();
        let r = Run {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            stderr: String::from_utf8_lossy(&o.stderr).to_string(),
        };
        assert_eq!(r.code, 0, "a hook always exits 0: {}", r.all());
        r
    }

    fn bf_json(&self, args: &[&str]) -> Value {
        let home = self.w.state_base.parent().unwrap().join("account-home");
        let o = Command::new(env!("CARGO_BIN_EXE_bf"))
            .args(args)
            .current_dir(&self.w.root)
            .env("BF_STATE_HOME", &self.w.state_base)
            .env("BF_TEST_ACCOUNT_HOME", &home)
            .env("HOME", &home)
            .env("CLAUDE_CONFIG_DIR", &home)
            .env("CLAUDE_CODE_SESSION_ID", SESSION)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }

    fn flat_marks(&self) -> PathBuf {
        self.w.state_dir().join("hooks.json")
    }

    fn journal(&self, intent: &str) -> PathBuf {
        self.w
            .state_dir()
            .join("intents/default")
            .join(intent)
            .join("waits.journal")
    }

    fn flat_journal(&self) -> PathBuf {
        self.w.state_dir().join("waits.journal")
    }
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_default()
}

fn lines_of(p: &Path) -> usize {
    read(p).lines().count()
}

/// A flat first intent beside `large`: the log of `large` with its seal taken off and its chain made
/// again, the human-absent flag on in it as in `large`, and its head in the state folder itself.
fn add_flat_first(ws: &Ws) {
    let src = ws.w.first_log(Form::Large);
    let flat = ws.w.root.join("factory/log");
    fs::create_dir_all(&flat).unwrap();
    let mut prev = String::new();
    let mut out = String::new();
    let mut count = 0u64;
    for line in read(&src).lines() {
        let mut m: serde_json::Map<String, Value> = serde_json::from_str(line).unwrap();
        m.remove("h");
        m.remove("_in");
        m.insert("prev".into(), json!(prev));
        let h = bf::events::event_hash(KEY, &prev, &m);
        m.insert("h".into(), json!(h));
        out.push_str(&serde_json::to_string(&m).unwrap());
        out.push('\n');
        prev = h;
        count += 1;
    }
    fs::write(flat.join("events.jsonl"), out).unwrap();
    let mut head: Value =
        serde_json::from_str(&read(&ws.w.first_head(Form::Large))).unwrap();
    head["count"] = json!(count);
    head["last_hash"] = json!(prev);
    fs::write(ws.w.state_dir().join("head.json"), head.to_string()).unwrap();
}

fn ask_payload(answer: &str) -> Value {
    let q = "What colour is the sky?";
    json!({
        "session_id": SESSION,
        "tool_name": "AskUserQuestion",
        "tool_input": {"questions": [{"question": q, "options": [{"label": "blue"}]}]},
        "tool_response": {"answers": {q: answer}},
    })
}

#[test]
fn each_event_does_its_work_on_a_workspace_with_no_flat_first_intent() {
    let ws = Ws::large();
    ws.tie(SESSION, Some("large"));
    let s = json!({"session_id": SESSION});

    let o = ws.hook("start", s.clone(), &[]);
    let ctx = o.json()["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(
        ctx.starts_with("The human-absent flag is on for this run"),
        "{}",
        o.all()
    );
    assert!(ctx.contains("human absent since"), "{}", o.all());

    let o = ws.hook("permission", json!({"session_id": SESSION, "tool_name": "Bash"}), &[]);
    let d = &o.json()["hookSpecificOutput"]["decision"];
    assert_eq!(d["behavior"], "deny", "{}", o.all());
    assert_eq!(
        d["message"].as_str().unwrap(),
        bf::strings::t("hooks.permission.denied", &[])
    );

    let o = ws.hook("elicitation", json!({"session_id": SESSION, "mcp_server_name": "x"}), &[]);
    assert_eq!(o.json()["hookSpecificOutput"]["action"], "decline", "{}", o.all());

    let before = lines_of(&ws.journal("large"));
    ws.hook("idle", json!({"session_id": SESSION, "message": "waiting for you"}), &[]);
    let journal = read(&ws.journal("large"));
    assert_eq!(journal.lines().count(), before + 1, "{journal}");
    assert!(journal.contains("waiting for you"), "{journal}");

    let tmp = tempfile::tempdir().unwrap();
    let stats = tmp.path().join("loads.json");
    let o = ws.hook(
        "ask-answer",
        ask_payload("blue"),
        &[("BF_TEST_LOAD_STATS", stats.to_str().unwrap())],
    );
    assert_eq!(o.stdout.trim(), "", "{}", o.all());
    let v: Value = serde_json::from_str(&read(&stats)).expect("stats written");
    assert_eq!(v["reads"].as_u64(), Some(1), "the log is loaded once: {v}");

    let o = ws.hook("stop", s, &[]);
    let v = o.json();
    assert_eq!(v["decision"], "block", "{}", o.all());
    let reason = v["reason"].as_str().unwrap_or("");
    assert_ne!(
        reason,
        bf::strings::t("hooks.stop.reason_late", &[]),
        "the late-stop reply is not the work of a stop"
    );
    let next = ws.bf_json(&["next", "--json"]);
    let steps: Vec<String> = next["directives"]
        .as_array()
        .expect("directives")
        .iter()
        .filter(|d| d["role"] != "human")
        .map(|d| {
            format!(
                "{} {}",
                d["role"].as_str().unwrap_or(""),
                d["action"].as_str().unwrap_or("")
            )
        })
        .collect();
    assert!(!steps.is_empty(), "{next}");
    assert!(
        steps.iter().any(|st| reason.contains(st.as_str())),
        "the reason names no step of bf next ({steps:?}): {reason}"
    );
}

#[test]
fn beside_a_flat_first_intent_idle_writes_the_journal_of_the_sessions_intent() {
    let ws = Ws::large();
    add_flat_first(&ws);
    ws.tie(SESSION, Some("large"));
    ws.hook("idle", json!({"session_id": SESSION, "message": "waiting for you"}), &[]);
    assert!(read(&ws.journal("large")).contains("waiting for you"));
    assert!(
        !ws.flat_journal().exists(),
        "a line was written for first: {}",
        read(&ws.flat_journal())
    );
}

#[test]
fn with_no_session_id_the_workspaces_current_intent_is_opened() {
    let ws = Ws::large();
    fs::write(
        ws.w.state_dir().join("current.json"),
        json!({"space": "default", "intent": "large"}).to_string(),
    )
    .unwrap();
    let o = ws.hook("permission", json!({"tool_name": "Bash"}), &[]);
    assert_eq!(
        o.json()["hookSpecificOutput"]["decision"]["behavior"],
        "deny",
        "{}",
        o.all()
    );
    ws.hook("idle", json!({"message": "no session"}), &[]);
    assert!(read(&ws.journal("large")).contains("no session"));
}

#[test]
fn a_session_tied_to_nothing_gets_no_answer_without_a_flat_first_intent() {
    let ws = Ws::large();
    ws.tie(SESSION, None);
    for (event, payload) in [
        ("permission", json!({"session_id": SESSION, "tool_name": "Bash"})),
        ("start", json!({"session_id": SESSION})),
        ("stop", json!({"session_id": SESSION})),
    ] {
        let o = ws.hook(event, payload, &[]);
        assert_eq!(o.stdout.trim(), "", "{event}: {}", o.all());
    }
    ws.hook("idle", json!({"session_id": SESSION, "message": "x"}), &[]);
    assert!(!ws.journal("large").exists());
    // A session with no file at all, and no current intent: the same.
    let o = ws.hook("permission", json!({"session_id": "nofile", "tool_name": "Bash"}), &[]);
    assert_eq!(o.stdout.trim(), "", "{}", o.all());
    let o = ws.hook("permission", json!({"tool_name": "Bash"}), &[]);
    assert_eq!(o.stdout.trim(), "", "{}", o.all());
}

#[test]
fn a_tied_intent_that_cannot_be_opened_gets_no_answer_and_no_line_for_first() {
    let ws = Ws::large();
    add_flat_first(&ws);
    ws.tie(SESSION, Some("large"));
    fs::remove_dir_all(ws.w.intent_dir("large")).unwrap();
    let o = ws.hook("permission", json!({"session_id": SESSION, "tool_name": "Bash"}), &[]);
    assert_eq!(o.stdout.trim(), "", "{}", o.all());
    ws.hook("idle", json!({"session_id": SESSION, "message": "lost"}), &[]);
    assert!(!ws.flat_journal().exists(), "{}", read(&ws.flat_journal()));
    // The "reached" mark of `first` is written before any filter: it is absent, so `first` was not opened.
    assert!(
        !ws.flat_marks().exists(),
        "first was opened: {}",
        read(&ws.flat_marks())
    );
    assert!(!ws.journal("large").exists());
    assert!(!ws.journal("first").exists());
}

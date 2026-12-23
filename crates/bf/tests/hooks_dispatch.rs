//! What the hook table says at the events of the harness and with an allowed tool call, and `bf ledger`.

use crate::common;
use common::*;
use serde_json::{json, Value};

/// A project whose session `s-dispatch` works on the fixture's intent, as a conductor's does.
fn fixture() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    let f = bf::session::files::SessionFile {
        space: Some(p.space().to_string()),
        intent: Some(p.intent().to_string()),
        ..Default::default()
    };
    bf::session::files::write(&p, "s-dispatch", &f).unwrap();
    fx
}

fn light(fx: &Fx, args: &[&str], stdin: &str) -> Out {
    fx.bf_stdin(&fx.root, args, stdin)
}

fn hook(fx: &Fx, event: &str, extra: Value) -> Value {
    let mut payload = json!({"session_id": "s-dispatch", "cwd": fx.root.to_string_lossy()});
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        payload[k] = v;
    }
    let o = light(fx, &["hook", event], &payload.to_string());
    assert_eq!(o.code, 0, "a hook never fails: {}", o.all());
    if o.stdout.trim().is_empty() {
        Value::Null
    } else {
        o.json()
    }
}

fn add(fx: &Fx, args: &[&str]) {
    let mut all = vec!["hooks", "add"];
    all.extend(args);
    fx.must(&all);
}

fn guard(fx: &Fx, command: &str) -> Value {
    let payload = json!({
        "session_id": "s-dispatch",
        "cwd": fx.root.to_string_lossy(),
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": {"command": command},
    });
    let root = fx.root.to_string_lossy().to_string();
    light(fx, &["guard", "--root", &root], &payload.to_string()).json()
}

fn context(v: &Value) -> &str {
    v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or("")
}

#[test]
fn a_stop_is_turned_back_once_with_what_was_registered() {
    let fx = fixture();
    add(&fx, &["stop", "--reminder", "Update the ledger."]);
    let v = hook(&fx, "stop", json!({}));
    assert_eq!(v["decision"], "block", "{v}");
    assert_eq!(v["reason"], "Update the ledger.");
    assert_eq!(hook(&fx, "stop", json!({})), Value::Null, "once in a turn");
    assert_eq!(
        hook(&fx, "stop", json!({"stop_hook_active": true})),
        Value::Null
    );
}

#[test]
fn a_session_start_is_told_and_a_once_entry_is_gone_after_it() {
    let fx = fixture();
    add(&fx, &["start", "--reminder", "Read the ledger.", "--end", "once"]);
    assert!(context(&hook(&fx, "start", json!({}))).contains("Read the ledger."));
    assert_eq!(hook(&fx, "start", json!({})), Value::Null);
}

#[test]
fn a_command_entry_speaks_with_its_output() {
    let fx = fixture();
    add(
        &fx,
        &["start", "--command", "printf 'from %s' \"$BF_HOOK_EVENT\""],
    );
    assert!(context(&hook(&fx, "start", json!({}))).contains("from start"));
}

#[test]
fn a_copy_to_a_new_place_is_allowed_and_told_about_cleanup_once() {
    let fx = fixture();
    let v = guard(&fx, "cp -r src /tmp/bf-dispatch-copy-target");
    assert_ne!(v["hookSpecificOutput"]["permissionDecision"], "deny", "{v}");
    assert!(context(&v).contains("bf cleanup add"), "{v}");
    assert_eq!(context(&guard(&fx, "cp -r src /tmp/bf-dispatch-copy-target")), "");
    assert_eq!(context(&guard(&fx, "ls")), "");
}

#[test]
fn a_pre_tool_entry_is_said_with_a_matching_call_only() {
    let fx = fixture();
    add(
        &fx,
        &["pre-tool", "--match", "make *", "--reminder", "Say what it builds."],
    );
    let v = guard(&fx, "make all");
    assert!(context(&v).contains("Say what it builds."), "{v}");
    assert_eq!(context(&guard(&fx, "ls")), "");
}

#[test]
fn the_ledger_is_given_as_data_and_written_beside_the_records() {
    let fx = Fx::light_intent();
    let dir = fx.project().layout.intent_git();
    let o = light(&fx, &["ledger", "--json"], "");
    assert_eq!(o.code, 0, "no ledger file: {}", o.all());
    assert!(o.json()["engine"]["waiting"].is_array(), "{}", o.all());
    std::fs::write(
        dir.join("ledger.md"),
        "# Where it stands\n\n## Waiting\n\n- L-1 | task | The human picks a name.\n  waits: you\n",
    )
    .unwrap();
    let o = light(&fx, &["ledger", "--json"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert_eq!(v["contract"], "ledger/1", "{v}");
    assert!(dir.join("data/ledger.json").is_file());
}

#[test]
fn a_repository_says_whether_it_is_public() {
    let fx = Fx::new();
    std::fs::write(
        fx.root.join("factory/workspace.toml"),
        "[[repo]]\nname = \"open\"\npath = \".\"\npublic = true\n\n[[repo]]\nname = \"unsaid\"\npath = \"lib\"\n",
    )
    .unwrap();
    let repos = fx.project().repos;
    let said: Vec<Option<bool>> = repos.iter().map(|r| r.public).collect();
    assert_eq!(said, [Some(true), None]);
}

#[test]
fn a_command_runs_at_the_stop_that_follows_a_reminder() {
    let fx = fixture();
    let mark = fx.root.join("ran-at-stop");
    add(&fx, &["stop", "--reminder", "Update the ledger."]);
    add(
        &fx,
        &["stop", "--command", &format!("touch '{}'", mark.display())],
    );
    hook(&fx, "stop", json!({}));
    std::fs::remove_file(&mark).unwrap();
    let v = hook(&fx, "stop", json!({"stop_hook_active": true}));
    assert_eq!(v, Value::Null);
    assert!(mark.is_file(), "the command ran though nothing is turned back");
}

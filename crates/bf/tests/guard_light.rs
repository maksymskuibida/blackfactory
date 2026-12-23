//! The guard of the one flow: it closes the engine's own logs, receipts and evidence, the state folder
//! with its keys and the signed table, and what poses as the human. Everything else is allowed, with no
//! word asked of the human for a record, the policy or the harness's folders.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

/// The one flow's project with the guard table written by the engine of the one flow.
fn project() -> Fx {
    // The first line of the intent's log is the engine's own and renews the guard table; a later turn of
    // a present human does not.
    Fx::light_intent()
}

fn decision(stdout: &str) -> String {
    match stdout.trim() {
        "" | "{}" => "abstain".into(),
        s => {
            let v: Value = serde_json::from_str(s).unwrap();
            v["hookSpecificOutput"]["permissionDecision"]
                .as_str()
                .unwrap()
                .to_string()
        }
    }
}

fn ask(fx: &Fx, tool: &str, input: Value) -> String {
    let payload = json!({
        "tool_name": tool,
        "tool_input": input,
        "cwd": fx.root.to_string_lossy(),
    });
    let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    decision(&o.stdout)
}

fn bash(fx: &Fx, cmd: &str) -> String {
    ask(fx, "Bash", json!({"command": cmd}))
}

fn write(fx: &Fx, path: &Path) -> String {
    ask(
        fx,
        "Write",
        json!({"file_path": path.to_string_lossy(), "content": "x"}),
    )
}

fn denied(d: &str) -> bool {
    d == "deny"
}

#[test]
fn the_table_of_the_one_flow_closes_the_signed_folder_and_nothing_of_the_old_flow() {
    let fx = project();
    let table: Value =
        serde_json::from_str(&std::fs::read_to_string(fx.root.join(".bf/guard.json")).unwrap())
            .unwrap();
    let closed = table["protected"].as_array().unwrap();
    assert!(closed.contains(&json!(".bf/")));
    for place in closed.iter().filter_map(|p| p.as_str()) {
        let last = place.trim_end_matches('/').rsplit('/').next().unwrap();
        assert!(
            matches!(last, ".bf" | "log" | "receipts" | "evidence"),
            "{place}"
        );
    }
    assert!(table["protected_write"].is_null());
}

#[test]
fn the_engines_logs_receipts_and_evidence_are_closed() {
    let fx = project();
    let log = fx.project().log_path();
    let intent = log.parent().unwrap().parent().unwrap().to_path_buf();
    for closed in [
        log.clone(),
        intent.join("receipts/r1.json"),
        intent.join("evidence/e1.json"),
        fx.root.join("factory/spaces/log/events.jsonl"),
        fx.root.join("factory/log/events.jsonl"),
    ] {
        assert!(denied(&write(&fx, &closed)), "{}", closed.display());
        let rel = closed.strip_prefix(&fx.root).unwrap().display().to_string();
        assert!(denied(&bash(&fx, &format!("echo x >> {rel}"))), "{rel}");
        assert!(denied(&bash(&fx, &format!("rm {rel}"))), "{rel}");
        assert!(denied(&bash(&fx, &format!("sed -i s/a/b/ {rel}"))), "{rel}");
    }
}

#[test]
fn the_state_folder_and_the_signed_table_are_closed() {
    let fx = project();
    let state = fx.project().state_dir();
    assert!(denied(&write(&fx, &state.join("key"))));
    assert!(denied(&bash(&fx, &format!("cat {}/key", state.display()))));
    assert!(denied(&ask(
        &fx,
        "Read",
        json!({"file_path": state.join("key").to_string_lossy()})
    )));
    assert!(denied(&write(&fx, &fx.root.join(".bf/guard.json"))));
    assert!(denied(&bash(&fx, "echo {} > .bf/guard.json")));
}

#[test]
fn what_poses_as_the_human_is_closed() {
    let fx = project();
    for cmd in [
        "bf human-turn",
        "echo '{}' | bf human-turn",
        "bf hook ask-answer",
        "bf hook stop",
        "sh -c 'bf human-turn'",
        "BF_SESSION=abc bf status",
    ] {
        assert!(denied(&bash(&fx, cmd)), "{cmd}");
    }
}

#[test]
fn everything_else_is_allowed() {
    let fx = project();
    let intent = fx.project().log_path();
    let intent = intent.parent().unwrap().parent().unwrap().to_path_buf();
    for open in [
        fx.root.join("src/hello.txt"),
        fx.root.join("factory/policy.toml"),
        fx.root.join(".claude/settings.json"),
        fx.root.join(".claude/agents/x.md"),
        fx.root.join(".claude/skills/x/SKILL.md"),
        fx.root.join(".claude/hooks/x.sh"),
        fx.root.join(".claude/commands/x.md"),
        fx.root.join(".git/config"),
        intent.join("records/x.toml"),
    ] {
        assert!(!denied(&write(&fx, &open)), "{}", open.display());
    }
    for cmd in [
        "ls",
        "rm -rf build",
        "git commit -m x",
        "echo x > factory/policy.toml",
        "echo x > .claude/hooks/x.sh",
        "echo x > .claude/settings.json",
        "bf a-word-the-engine-does-not-know",
        "bf status",
    ] {
        assert!(!denied(&bash(&fx, cmd)), "{cmd}");
    }
}

#[test]
fn a_planted_table_still_denies_and_a_missing_one_closes_the_fixed_list() {
    let fx = project();
    let table = fx.root.join(".bf/guard.json");
    let saved = std::fs::read_to_string(&table).unwrap();
    // Unsigned: the text of the table with its seal taken out.
    let mut v: Value = serde_json::from_str(&saved).unwrap();
    v.as_object_mut().unwrap().remove("sig");
    std::fs::write(&table, v.to_string()).unwrap();
    assert!(denied(&bash(&fx, "ls")));
    // Empty.
    std::fs::write(&table, "").unwrap();
    assert!(denied(&bash(&fx, "ls")));
    // Missing: git ignores the folder, so a clean takes it away. The fixed list still closes the log.
    std::fs::remove_file(&table).unwrap();
    assert!(!denied(&bash(&fx, "ls")));
    assert!(!denied(&bash(&fx, "bf status")));
    assert!(denied(&bash(&fx, "echo x >> factory/log/events.jsonl")));
    // Put back, the table serves again.
    std::fs::write(&table, saved).unwrap();
    assert!(!denied(&bash(&fx, "ls")));
}

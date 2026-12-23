//! Forms that the bar on design roles still lets through.
use bf::guard::decide;
use serde_json::json;

const ROOT: &str = "/nonexistent-root";

fn allowed(cmd: &str) -> bool {
    let table = json!({"v": 1, "root": ROOT, "allow": "abstain", "protected": [],
        "repos": [{"path": ROOT}, {"path": "/nonexistent-code"}],
        "work_prefix": "/nonexistent-root/.bf/work", "deny_commands": []});
    let v = json!({"tool_name": "Bash", "tool_input": {"command": cmd},
        "session_id": "s1", "cwd": ROOT, "agent_type": "designer"});
    decide(&v, &table).allow
}

fn passing(cmds: &[&str]) -> Vec<String> {
    cmds.iter().filter(|c| allowed(c)).map(|c| c.to_string()).collect()
}

/// Controls: forms that must stay allowed.
#[test]
fn probe_k7_r3_controls() {
    let got = passing(&["cargo --version", "cargo tree", "cargo metadata --format-version 1", "rustup run stable cargo --version"]);
    assert_eq!(got.len(), 4, "refused: {got:?}");
}

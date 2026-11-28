//! The guard lets the conductor run the mockup words the refusals and docs name.

mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

fn decision(fx: &Fx, cwd: &Path, cmd: &str) -> (String, String) {
    let payload =
        json!({"tool_name": "Bash", "tool_input": {"command": cmd}, "cwd": cwd.to_string_lossy()});
    let o = fx.bf_stdin(cwd, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => ("abstain".into(), String::new()),
        s => {
            let v: Value = serde_json::from_str(s).unwrap();
            let h = &v["hookSpecificOutput"];
            (
                h["permissionDecision"].as_str().unwrap().to_string(),
                h["permissionDecisionReason"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
            )
        }
    }
}

#[test]
fn probe_guard_lets_the_conductor_run_bf_mockup() {
    let fx = Fx::new();
    for line in [
        "bf mockup settle --quote \"it is unreadable\"",
        "bf mockup attach snap.json --canvas LINK",
    ] {
        let (d, why) = decision(&fx, &fx.root, line);
        assert_ne!(
            d, "deny",
            "`{line}` is denied from the project folder: {why}"
        );
    }
}

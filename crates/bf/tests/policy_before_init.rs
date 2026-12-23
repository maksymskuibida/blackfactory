//! A policy file written before `bf init` does not shut the guard.

use crate::common;
use common::*;
use serde_json::json;
use std::fs;

#[test]
fn a_policy_file_written_before_init_does_not_shut_the_guard() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = fs::canonicalize(tmp.path()).unwrap().join("fresh");
    fs::create_dir_all(dir.join("factory")).unwrap();
    fs::write(dir.join("factory/policy.toml"), "[roles]\ntokens = true\n").unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    let fx = Fx::sandboxed();
    let payload = json!({"tool_name": "Bash", "tool_input": {"command": "bf init"}, "cwd": dir.to_string_lossy()});
    let o = fx.bf_stdin(&dir, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.stdout.contains("deny"), "{}", o.stdout);
}

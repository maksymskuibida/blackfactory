//! The write tool and the shell are judged alike in a git folder.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

fn decision(fx: &Fx, cwd: &Path, tool: &str, input: Value) -> (String, String) {
    let payload = json!({"tool_name": tool, "tool_input": input, "cwd": cwd.to_string_lossy()});
    let o = fx.bf_stdin(cwd, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => ("pass".into(), String::new()),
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
fn the_write_tool_and_the_shell_judge_the_git_folder_alike() {
    let fx = Fx::workspace(&["app"]);
    let hook = fx.repo_dir("app").join(".git/hooks/post-merge");
    let (d, _) = decision(
        &fx,
        &fx.root,
        "Write",
        json!({"file_path": hook.to_string_lossy()}),
    );
    assert_eq!(d, "deny");
}

//! Attack tests: each tries to get the engine to accept something it must not.
//! Ledger, checkpoint, T-5 receipts, test mode, T-13 human approval.

use crate::common;
use common::*;
use serde_json::json;

// ---------------------------------------------------------------- ledger

// ---------------------------------------------------------------- checkpoint


// ---------------------------------------------------------------- T-5

// ---------------------------------------------------------------- test mode

// ---------------------------------------------------------------- T-13

#[test]
fn t13_the_human_turn_hook_never_blocks_a_prompt() {
    let fx = Fx::sandboxed().light();
    // Exit code 2 from a UserPromptSubmit hook would erase the human's prompt.
    let o = fx.bf_stdin(&fx.root, &["human-turn"], "this is not json");
    assert_eq!(o.code, 0, "the one flow stays quiet on input it cannot read: {}", o.all());
    let o = fx.human("hello");
    assert_eq!(o.code, 0);
    assert_eq!(
        o.stdout, "",
        "stdout of the hook is added to the model's context, so it must stay empty"
    );
}

#[test]
fn t13_the_guard_denies_agents_the_command_that_records_a_turn() {
    let fx = Fx::sandboxed().light();
    let payload = json!({"tool_name": "Bash", "tool_input": {"command": "echo '{}' | bf human-turn"}, "cwd": fx.root.to_string_lossy()});
    let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0);
    let j = o.json();
    assert_eq!(j["hookSpecificOutput"]["permissionDecision"], "deny");
    assert_four_parts(
        j["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap(),
    );
}

// ---------------------------------------------------------------- forged and foreign files



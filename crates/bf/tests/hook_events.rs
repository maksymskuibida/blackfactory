//! Every event `bf hooks add` takes runs what was registered for it, and an entry for a role speaks to
//! the agent of that name only.

use crate::common;
use common::*;
use serde_json::{json, Value};

fn add(fx: &Fx, args: &[&str]) {
    let o = fx.bf(&[&["hooks", "add"], args].concat());
    assert_eq!(o.code, 0, "{args:?}: {}", o.all());
}

fn call(fx: &Fx, event: &str, extra: Value) -> String {
    let mut payload = json!({"session_id": "sess-1", "cwd": fx.root});
    for (k, v) in extra.as_object().unwrap() {
        payload[k] = v.clone();
    }
    let o = fx.bf_stdin(&fx.root, &["hook", event], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    o.stdout
}

fn said(out: &str) -> Value {
    serde_json::from_str(out).unwrap_or(Value::Null)
}

#[test]
fn an_entry_for_a_role_speaks_to_the_agent_of_that_name_only() {
    let fx = Fx::light_intent();
    add(&fx, &["post-tool", "--reminder", "Only the reviewer", "--scope", "role:reviewer"]);
    assert_eq!(call(&fx, "post-tool", json!({})), "");
    assert_eq!(call(&fx, "post-tool", json!({"agent_type": "implementer"})), "");
    let out = call(&fx, "post-tool", json!({"agent_type": "reviewer"}));
    assert_eq!(
        said(&out)["hookSpecificOutput"]["additionalContext"],
        "Only the reviewer",
        "{out}"
    );
}

#[test]
fn a_reminder_after_a_tool_call_and_at_a_prompt_reaches_claude() {
    let fx = Fx::light_intent();
    for (event, name) in [("post-tool", "PostToolUse"), ("prompt", "UserPromptSubmit")] {
        add(&fx, &[event, "--reminder", event]);
        let out = call(&fx, event, json!({}));
        let v = said(&out);
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], name, "{out}");
        assert_eq!(v["hookSpecificOutput"]["additionalContext"], event, "{out}");
    }
}

#[test]
fn a_reminder_turns_an_agents_stop_back_once_and_leaves_the_main_stop_its_own() {
    let fx = Fx::light_intent();
    add(&fx, &["subagent-stop", "--reminder", "Show the proof"]);
    add(&fx, &["stop", "--reminder", "Write the ledger"]);
    let agent = json!({"agent_id": "a1", "agent_type": "implementer"});
    let first = call(&fx, "subagent-stop", agent.clone());
    assert_eq!(said(&first)["decision"], "block", "{first}");
    assert_eq!(call(&fx, "subagent-stop", agent), "", "once in a turn");
    let main = call(&fx, "stop", json!({}));
    assert_eq!(said(&main)["reason"], "Write the ledger", "{main}");
}

#[test]
fn a_command_runs_before_a_compaction_and_at_the_end_of_a_session_where_a_text_is_refused() {
    let fx = Fx::light_intent();
    for event in ["pre-compact", "session-end"] {
        let refused = fx.bf(&["hooks", "add", event, "--reminder", "x"]);
        assert_eq!(refused.code, 2, "{}", refused.all());
        let file = format!("ran-{event}");
        add(&fx, &[event, "--command", &format!("touch {file}")]);
        assert_eq!(call(&fx, event, json!({})), "");
        assert!(fx.root.join(&file).exists(), "{event}");
    }
}

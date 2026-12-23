//! The engine's answers to the harness's other hooks while the run's human-absent flag is on
//! (U-72, R-74, R-72, D-96).

use crate::common;
use common::*;
use serde_json::{json, Value};

const CMD: &str = "/factory:human-absent";

fn say(fx: &Fx, session: &str, text: &str) {
    let payload = json!({
        "session_id": session,
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

fn hook(fx: &Fx, event: &str, session: &str, extra: Value) -> Out {
    let mut payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy()});
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        payload[k] = v;
    }
    let o = fx.bf_stdin(&fx.root, &["hook", event], &payload.to_string());
    assert_eq!(o.code, 0, "a hook always exits 0: {}", o.all());
    o
}

fn status(fx: &Fx) -> Value {
    fx.must(&["absent", "status", "--json"]).json()
}

fn on(fx: &Fx) -> bool {
    status(fx)["on"] == true
}

/// The question older runs asked: its answers still count.
fn question() -> String {
    "You wrote to the run while the human-absent flag is on. Are you back? Answer `yes` to end the flag, or `stay absent` to keep it on."
        .to_string()
}

fn ask_payload(answer: &str) -> Value {
    let q = question();
    json!({
        "tool_name": "AskUserQuestion",
        "tool_input": {"questions": [{"question": q, "options": [{"label": "yes"}, {"label": "stay absent"}]}]},
        "tool_response": {"answers": {q.clone(): answer}},
    })
}

#[test]
fn a_permission_prompt_is_answered_no_while_the_flag_is_on_and_not_otherwise() {
    let fx = Fx::new().light();
    let o = hook(&fx, "permission", "s1", json!({"tool_name": "Bash"}));
    assert_eq!(o.stdout.trim(), "", "flag off: nothing is printed");
    say(&fx, "s1", CMD);
    // A session that never spoke is tied to nothing and is given nothing of this intent's flag (D-51).
    let o = hook(&fx, "permission", "other", json!({"tool_name": "Bash"}));
    assert_eq!(o.stdout.trim(), "", "a session tied to nothing is answered nothing");
    let o = hook(&fx, "permission", "s1", json!({"tool_name": "Bash"}));
    let d = &o.json()["hookSpecificOutput"];
    assert_eq!(d["hookEventName"], "PermissionRequest");
    assert_eq!(d["decision"]["behavior"], "deny");
    let message = d["decision"]["message"].as_str().unwrap();
    assert!(message.contains("The human is away") && message.contains("bf decision add"), "{message}");
    let o = hook(&fx, "permission", "s1", json!({}));
    assert_eq!(o.json()["hookSpecificOutput"]["decision"]["behavior"], "deny");
}

#[test]
fn a_tool_servers_request_is_declined() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    let o = hook(&fx, "elicitation", "s1", json!({"mcp_server_name": "x"}));
    assert_eq!(o.json()["hookSpecificOutput"]["action"], "decline");
}

#[test]
fn the_old_questions_stay_absent_still_clears_the_returning_marks() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    say(&fx, "s1", "hello");
    assert!(!status(&fx)["returning"].as_array().unwrap().is_empty());
    hook(&fx, "ask-answer", "s1", ask_payload("stay absent"));
    assert!(on(&fx));
    assert!(status(&fx)["returning"].as_array().unwrap().is_empty());
}

#[test]
fn the_ask_menus_yes_releases_only_where_the_flag_is_returning() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    let o = hook(&fx, "ask-answer", "s1", ask_payload("yes"));
    assert_eq!(o.stdout.trim(), "", "not returning yet");
    assert!(on(&fx));
    say(&fx, "s1", "hello");
    let mut other = ask_payload("yes");
    other["tool_input"]["questions"][0]["question"] = json!("Something else?");
    other["tool_response"] = json!({"answers": {"Something else?": "yes"}});
    hook(&fx, "ask-answer", "s1", other);
    assert!(on(&fx), "another question changes nothing");
    let mut sub = ask_payload("yes");
    sub["agent_id"] = json!("a1");
    hook(&fx, "ask-answer", "s1", sub);
    assert!(on(&fx), "a subagent's answer changes nothing");
    let o = hook(&fx, "ask-answer", "s1", ask_payload("yes"));
    assert!(!on(&fx));
    assert!(o.json()["systemMessage"].as_str().unwrap().contains("off"));
    assert_eq!(status(&fx)["last_release"]["by"], "ask");
}

#[test]
fn the_start_of_a_session_prints_the_flag_and_the_instruction() {
    let fx = Fx::new().light();
    assert_eq!(hook(&fx, "start", "n1", json!({"source": "startup"})).stdout.trim(), "");
    say(&fx, "s1", CMD);
    // A session tied to nothing is given nothing of the intent's flag (D-51): n2 is tied to the intent by
    // the fixture's stand-in for the human's words when it speaks.
    assert_eq!(hook(&fx, "start", "n2", json!({"source": "resume"})).stdout.trim(), "");
    say(&fx, "n2", "hello");
    let o = hook(&fx, "start", "n2", json!({"source": "resume"}));
    let c = o.json()["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(c.contains("human absent since"), "{c}");
    assert!(c.contains("bf decision add --important") && !c.contains("bf ask"), "{c}");
}

#[test]
fn a_notice_that_the_session_waits_is_journalled_and_shown() {
    let fx = Fx::new().light();
    say(&fx, "s1", CMD);
    let o = hook(&fx, "idle", "s1", json!({"message": "Claude is waiting for your input"}));
    assert_eq!(o.stdout.trim(), "");
    let v = status(&fx);
    assert!(v["waits"][0].as_str().unwrap().contains("waiting for your input"));
    let text = fx.must(&["absent", "status"]).stdout;
    assert!(text.contains("Waiting for input"), "{text}");
}

#[test]
fn an_event_never_reached_is_named_until_it_is_called() {
    let fx = Fx::new().light();
    let v = status(&fx);
    let never = |v: &Value| -> Vec<String> {
        v["hooks_never_reached"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect()
    };
    assert!(never(&v).contains(&"permission".to_string()));
    let text = fx.must(&["absent", "status"]).stdout;
    assert!(text.contains("permission (PermissionRequest)"), "{text}");
    hook(&fx, "permission", "s1", json!({}));
    assert!(!never(&status(&fx)).contains(&"permission".to_string()));
    assert!(never(&status(&fx)).contains(&"stop".to_string()));
    let o = {
        let payload = json!({"session_id": "s1", "cwd": fx.root.to_string_lossy(),
            "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": CMD});
        fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string())
    };
    assert!(o.stdout.contains("not yet called"), "{}", o.all());
}

#[test]
fn the_fragment_has_one_entry_for_each_event_of_the_adapter() {
    let frag: Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../harness/claude/settings.fragment.json"),
        )
        .unwrap(),
    )
    .unwrap();
    for e in bf::adapter::DATA.hook_events {
        let entries = frag["hooks"][e.harness].as_array().unwrap_or_else(|| panic!("{}", e.harness));
        let want = format!("bf hook {}", e.event);
        let hit = entries
            .iter()
            .find(|x| x["hooks"][0]["command"] == want.as_str())
            .unwrap_or_else(|| panic!("{want}"));
        assert_eq!(hit["matcher"].as_str().unwrap_or(""), e.matcher);
        assert_eq!(hit["hooks"][0]["timeout"], e.timeout);
        if !e.answer.is_empty() {
            assert!(serde_json::from_str::<Value>(e.answer).is_ok(), "{}", e.event);
        }
    }
}


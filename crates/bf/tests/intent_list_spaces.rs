//! `bf intent` with no words, and the list of all spaces.

use crate::common;
use common::*;
use serde_json::json;

fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": SESSION,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let line = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    std::io::Write::write_all(&mut f, line.as_bytes()).unwrap();
}

const SESSION: &str = "sess-reg";

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

#[test]
fn the_list_of_all_spaces_gives_each_space_its_own_heading() {
    let fx = Fx::new();
    let words = "create the space docs";
    say(&fx, words);
    let o = bfs(&fx, &["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Start the manual in space docs.";
    say(&fx, words);
    let o = bfs(
        &fx,
        &["--space", "docs", "intent", "new", "manual", "--quote", words],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let o = bfs(&fx, &["intent", "list", "--all-spaces"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains("Intents of the space docs"),
        "{}",
        o.stdout
    );
    assert!(
        o.stdout.contains("Intents of the space default"),
        "{}",
        o.stdout
    );
}

#[test]
fn a_bare_intent_is_refused_with_steps_that_name_quote() {
    let fx = Fx::new();
    let o = fx.bf(&["intent"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let steps = o.all();
    assert!(steps.contains("--quote <words>"), "{steps}");
    assert!(steps.contains("`use <name> --quote <words>`"), "{steps}");
}

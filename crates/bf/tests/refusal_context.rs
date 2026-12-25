//! A refusal names the space and the intent it knows, and a refused switch names a step that works.

use crate::common;
use common::*;
use serde_json::json;
use std::path::Path;

fn payload(root: &Path, session: Option<&str>, text: &str) -> String {
    let mut v = json!({
        "cwd": root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    });
    if let Some(s) = session {
        v["session_id"] = json!(s);
    }
    v.to_string()
}

fn make(w: &TwoIntents, name: &str) {
    let words = format!("create the intent {name}");
    w.bf_stdin(&["human-turn"], &payload(&w.root, None, &words));
    let o = w.bf_env(&["intent", "new", name, "--quote", &words], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
}

// ---- the refusals of a switch with no session id ---------------------------------------------------

#[test]
fn each_refusal_of_a_switch_with_no_id_names_a_step_that_works() {
    let w = TwoIntents::new();
    make(&w, "gamma");
    // `bf space use` takes the human's words of a session; with no session id --quote is no step for it.
    for args in [
        &["space", "use", "default"][..],
        &["space", "use", "default", "--quote", "go to space default"][..],
    ] {
        let o = w.bf_env(args, &[]);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert!(!o.all().contains("--quote"), "{args:?}: {}", o.all());
    }
    // The intent switch with no words may be sent again with them.
    let o = w.bf_env(&["intent", "use", "gamma"], &[]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("--quote"), "{}", o.all());
}

// ---- the context of a refusal raised while the context resolves -------------------------------------

#[test]
fn an_error_that_is_not_a_refusal_names_the_space_and_the_intent_in_json() {
    let fx = Fx::new();
    let o = fx.bf_env(&fx.root, &["-C", "/definitely/not/a/folder/of/bf", "next", "--json"], "", &[]);
    assert_ne!(o.code, 0, "{}", o.all());
    let j = o.json();
    assert!(j.get("space").is_some() && j.get("intent").is_some(), "{}", o.all());
}

#[test]
fn a_refusal_of_the_session_id_names_the_context_it_knows() {
    let w = TwoIntents::new();
    let o = w.bf_env(
        &["--intent", "alpha", "next", "--json"],
        &[("BF_SESSION", "bad id with spaces")],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    let j = o.json();
    assert_eq!(j["intent"], "alpha", "{}", o.all());
    assert_eq!(j["space"], "default", "{}", o.all());
}

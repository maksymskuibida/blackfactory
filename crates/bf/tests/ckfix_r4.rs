//! K-11, the checkpoint review's finding r2.1 (second half): the count of open intents that the gate
//! path hands to the decision rules leaves archived intents out. Under the amended design no turn is
//! marked any more, so the count is read through the function the gate path itself calls.

mod common;
use common::*;
use std::path::Path;

fn payload(root: &Path, text: &str) -> String {
    serde_json::json!({
        "cwd": root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    })
    .to_string()
}

#[test]
fn r2_1_an_archived_intent_is_not_counted_among_the_open_intents() {
    let fx = Fx::new();
    let say = |text: &str| {
        fx.bf_env(&fx.root, &["human-turn"], &payload(&fx.root, text), &[("BF_TEST_UNTIED", "1")])
    };
    say("create the intent billing");
    let o = fx.bf(&["intent", "new", "billing", "--quote", "create the intent billing"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let p = fx.project().with_intent("default", "billing").unwrap();
    assert_eq!(bf::decisions::intents_open(&p), 2);
    say("archive the intent first");
    let o = fx.bf(&["intent", "archive", "first", "--quote", "archive the intent first"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(bf::decisions::intents_open(&p), 1);
}

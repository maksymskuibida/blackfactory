//! `bf doctor` in a session with no intent reports on no log it did not read.

use crate::common;
use bf::session::files::{self, SessionFile};
use common::*;
use std::fs;
use std::path::Path;

fn payload(root: &Path, text: &str) -> String {
    serde_json::json!({
        "cwd": root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    })
    .to_string()
}

fn no_intent_session(fx: &Fx, session: &str, space: &str) {
    files::write(
        &fx.project(),
        session,
        &SessionFile {
            space: Some(space.into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
}

fn with_space_docs(fx: &Fx) {
    let words = "create the space docs";
    fx.bf_stdin(&fx.root, &["human-turn"], &payload(&fx.root, words));
    let o = fx.bf(&["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn rows(o: &Out) -> Vec<String> {
    o.json()["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["check"].as_str().unwrap_or("").to_string())
        .collect()
}

#[test]
fn doctor_of_a_session_with_no_intent_reports_no_row_about_a_log_it_never_read() {
    let fx = Fx::new();
    with_space_docs(&fx);
    no_intent_session(&fx, "sess-docs", "docs");
    no_intent_session(&fx, "sess-def", "default");
    for (session, space) in [("sess-docs", "docs"), ("sess-def", "default")] {
        let env = [("BF_SESSION", session)];
        let o = fx.bf_env(&fx.root, &["doctor", "--json"], "", &env);
        assert_eq!(o.code, 0, "{session}: {}", o.all());
        assert_eq!(o.json()["space"], space, "{}", o.all());
        assert!(o.json()["intent"].is_null(), "{}", o.all());
        let r = rows(&o);
        for gone in [
            "log head",
            "log chain",
            "frozen records",
            "ignored events",
            "human turns",
            "check settings",
        ] {
            assert!(!r.contains(&gone.to_string()), "{session}: row {gone} in {r:?}");
        }
        // --perf answers without a panic.
        let o = fx.bf_env(&fx.root, &["doctor", "--perf", "--json"], "", &env);
        assert!(!o.stderr.contains("panicked"), "{session}: {}", o.all());
        assert_eq!(o.code, 0, "{session}: {}", o.all());
        // The key missing: doctor answers and says why, with no panic.
        let key = fx.project().key_path();
        let saved = fs::read(&key).unwrap();
        fs::remove_file(&key).unwrap();
        let o = fx.bf_env(&fx.root, &["doctor", "--json"], "", &env);
        fs::write(&key, saved).unwrap();
        assert!(!o.stderr.contains("panicked"), "{session}: {}", o.all());
        assert!(o.code == 0 || o.code == 2, "{session}: {}", o.all());
    }
}

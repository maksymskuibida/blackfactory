//! K-11 checkpoint review round 4 probe: a worker token of one intent, sent by a session tied to another
//! intent, acts on the intent of the token while the output names the session intent (R-4, C-3).
mod common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;
use std::fs;

fn setup() -> TwoIntents {
    let w = TwoIntents::new();
    files::write(
        &w.project("default", "alpha"),
        "sess-beta",
        &SessionFile {
            space: Some("default".into()),
            intent: Some("beta".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let tokens = w.project("default", "alpha").tokens_path();
    fs::create_dir_all(tokens.parent().unwrap()).unwrap();
    fs::write(&tokens, json!({"U-1:builder": "tok-alpha"}).to_string()).unwrap();
    let o = w.bf_env(&["unit", "start", "U-1", "--intent", "alpha"], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    w
}

fn landed_in(w: &TwoIntents, intent: &str) -> bool {
    events::load_log(&w.project("default", intent))
        .unwrap()
        .events
        .iter()
        .any(|e| e["kind"] == "unit.report" && e["unit"] == "U-1" && e["result"] == "blocked")
}

#[test]
fn probe_k11_r4_token_of_alpha_from_a_session_tied_to_beta_names_the_intent_it_acts_on() {
    let w = setup();
    let o = w.bf_env(
        &["report", "U-1", "--result", "blocked", "--note", "stuck", "--token", "tok-alpha", "--json"],
        &[("BF_SESSION", "sess-beta")],
    );
    eprintln!("{}", o.all());
    if o.code == 0 {
        let named = o.json()["intent"].as_str().unwrap_or("").to_string();
        assert!(landed_in(&w, &named), "the output names {named} but the report landed elsewhere: alpha={} beta={}", landed_in(&w, "alpha"), landed_in(&w, "beta"));
    }
}

#[test]
fn probe_k11_r4_token_of_alpha_with_intent_flag_beta_is_refused_or_acts_on_beta() {
    let w = setup();
    let o = w.bf_env(
        &["--intent", "beta", "report", "U-1", "--result", "blocked", "--note", "stuck", "--token", "tok-alpha", "--json"],
        &[],
    );
    eprintln!("{}", o.all());
    assert!(!landed_in(&w, "alpha") || o.code != 0, "the flag named beta and the report landed in alpha (exit {})", o.code);
}

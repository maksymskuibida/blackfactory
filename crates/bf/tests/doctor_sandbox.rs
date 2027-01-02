//! `bf doctor` says when Claude Code's sandbox is on and `bf` cannot see its key.

use crate::common;
use common::*;
use std::fs;

const ROW: &str = "Claude Code's sandbox";

fn says_it(fx: &Fx, env: &[(&str, &str)]) -> bool {
    let o = fx.bf_env(&fx.root, &["doctor", "--json"], "", env);
    let checks = o.json()["checks"].as_array().cloned().expect("checks");
    checks.iter().any(|c| c["check"] == ROW)
}

#[test]
fn doctor_says_it_only_when_the_sandbox_is_on_and_there_is_no_key() {
    let fx = Fx::new();
    let claude = fx.root.join(".claude");
    fs::create_dir_all(&claude).unwrap();
    let local = claude.join("settings.local.json");
    let on = r#"{"sandbox": {"enabled": true}}"#;
    let off = r#"{"sandbox": {"enabled": false}}"#;

    fs::write(&local, on).unwrap();
    assert!(!says_it(&fx, &[]), "the key is there");

    fs::remove_file(bf::key::file(&fx.project().state_dir())).unwrap();
    assert!(says_it(&fx, &[]), "on in the local settings, no key");

    // The local file goes before the project's and the user's.
    let user = fx.root.join("user-config");
    fs::create_dir_all(&user).unwrap();
    fs::write(user.join("settings.json"), on).unwrap();
    let env = [("CLAUDE_CONFIG_DIR", user.to_str().unwrap())];
    fs::write(&local, off).unwrap();
    assert!(!says_it(&fx, &env), "turned off in the local settings");

    fs::remove_file(&local).unwrap();
    assert!(says_it(&fx, &env), "on in the user's settings");
    assert!(!says_it(&fx, &[]), "no file turns it on");
}

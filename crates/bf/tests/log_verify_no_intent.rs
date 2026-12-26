//! `bf log --verify` in a session that works on no intent: it checks the workspace log, and names it.

use crate::common;
use bf::session::files::{self, SessionFile};
use common::*;
use std::fs;

const SESSION: &str = "sess-none";

fn fixture() -> Fx {
    let fx = Fx::light_intent();
    let tie = SessionFile {
        space: Some("default".into()),
        intent: None,
        ..Default::default()
    };
    files::write(&fx.project(), SESSION, &tie).unwrap();
    fx.must(&["hooks", "add", "start", "--reminder", "Read on."]);
    fx
}

fn log(fx: &Fx, args: &[&str]) -> Out {
    let args: Vec<&str> = ["log"].into_iter().chain(args.iter().copied()).collect();
    fx.bf_env(&fx.root, &args, "", &[("BF_SESSION", SESSION)])
}

#[test]
fn it_checks_the_workspace_log_and_names_it() {
    let fx = fixture();
    let o = log(&fx, &["--verify"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("workspace: chain ok"), "{}", o.all());
    let v = log(&fx, &["--verify", "--json"]).json();
    let events = bf::events::load_workspace_log(&fx.project()).unwrap().events;
    assert_eq!(v["chain_ok"], true, "{v}");
    assert_eq!(v["workspace_events"], events.len(), "{v}");
    assert!(v["events"].is_null(), "{v}");
}

#[test]
fn a_broken_workspace_log_ends_it_with_two() {
    let fx = fixture();
    let path = fx.project().workspace_log_path();
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("Read on.", "Go on.")).unwrap();
    let o = log(&fx, &["--verify"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stdout.contains("workspace: chain BROKEN"), "{}", o.all());
    assert_eq!(log(&fx, &["--verify", "--json"]).json()["chain_ok"], false);
}

/// The log of an intent is not in the answer, so a fault there does not make the workspace log a broken one. `--all`
/// has every log. One event in full is still read from the log of an intent.
#[test]
fn the_log_of_an_intent_is_left_to_the_other_forms() {
    let fx = fixture();
    let path = fx.project().log_path();
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{text}{{}}\n")).unwrap();
    assert_eq!(log(&fx, &["--verify"]).code, 0);
    assert_eq!(log(&fx, &["--verify", "--all"]).code, 2);
    let with_one = fx.bf(&["log", "--verify"]);
    assert_eq!(with_one.code, 2, "{}", with_one.all());
    assert_ne!(log(&fx, &["--whole", "1"]).code, 0);
}

/// In the flat layout the first intent is open in every call. A session tied to nothing, and a call that names a space
/// alone, still check the workspace log and no other.
#[test]
fn a_flat_first_intent_is_not_checked_unnamed() {
    let fx = Fx::new().light();
    assert!(fx.root.join("factory/log/events.jsonl").is_file());
    let calls: [(&[&str], &str); 2] = [
        (&["--verify"], "sess-tied-to-nothing"),
        (&["--verify", "--space", "default"], "sess-tied-to-nothing"),
    ];
    let check = |args: &[&str], session: &str, json: bool| {
        let mut all = vec!["log"];
        all.extend(args);
        all.extend(json.then_some("--json"));
        fx.bf_env(&fx.root, &all, "", &[("BF_SESSION", session)])
    };
    // Without a workspace log the answer says that there is none, and counts no events of the intent.
    fs::remove_file(fx.project().workspace_log_path()).unwrap();
    let _ = fs::remove_file(fx.project().workspace_head_path());
    for (args, session) in calls {
        let v = check(args, session, true).json();
        assert!(v["events"].is_null(), "{args:?}: {v}");
        let o = check(args, session, false);
assert!(
            o.stdout.contains("There is no workspace log yet."),
            "{args:?}: {}",
            o.all()
        );
    }
    fx.must(&["hooks", "add", "start", "--reminder", "Read on."]);
    for (args, session) in calls {
        let o = check(args, session, false);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        assert!(o.stdout.contains("workspace: chain ok"), "{args:?}: {}", o.all());
    }
}

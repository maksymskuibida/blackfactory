//! K-11, the checkpoint review's later findings, against the design of D-51: the commands a session with
//! no intent may run, the steps of the refusals of a switch with no session id, and the context that
//! the refusals raised while the context resolves still name; the flags of the command groups; the
//! branch mark of a checkpoint.

mod common;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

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

// ---- a session in a space with no intent -----------------------------------------------------------

#[test]
fn a_command_spared_from_the_no_intent_refusal_never_opens_the_flat_first_intent() {
    let fx = Fx::new();
    files::write(
        &fx.project(),
        "sess-docs",
        &SessionFile {
            space: Some("docs".into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
    let env = [("BF_SESSION", "sess-docs")];
    let first_log = fx.root.join("factory/log/events.jsonl");
    let before = fs::read_to_string(&first_log).unwrap();
    let cases: [&[&str]; 9] = [
        &["status", "--json"],
        &["progress", "--json"],
        &["doctor", "--json"],
        &["log", "--json"],
        &["head", "accept", "--quote", "accept the log"],
        &["policy", "diff", "--json"],
        &["policy", "accept", "--quote", "accept the policy"],
        &["policy", "--json"],
        &["next", "--json"],
    ];
    for args in cases {
        let o = fx.bf_env(&fx.root, args, "", &env);
        let all = o.all();
        // Either the command is refused, or it answers about the space the session is in, with no
        // intent: never as default/first.
        if o.code == 0 && args.contains(&"--json") {
            let j = o.json();
            assert_eq!(j["space"], "docs", "{args:?}: {all}");
            assert!(j["intent"].is_null(), "{args:?}: {all}");
        } else {
            assert_eq!(o.code, 2, "{args:?}: {all}");
        }
    }
    assert_eq!(fs::read_to_string(&first_log).unwrap(), before, "the first intent's log changed");
    // A command that needs an intent is refused and names the space the session is in.
    let o = fx.bf_env(&fx.root, &["gate", "open", "idea", "--json"], "", &env);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(o.json()["space"], "docs", "{}", o.all());
    assert!(o.json()["intent"].is_null(), "{}", o.all());
    // The policy answers for the session's own space.
    let o = fx.bf_env(&fx.root, &["policy", "diff", "--json"], "", &env);
    assert_eq!(o.json()["space"], "docs", "{}", o.all());
    // A session of the default space with no intent: never an answer for another space.
    files::write(
        &fx.project(),
        "sess-def",
        &SessionFile {
            space: Some("default".into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
    for args in [
        &["policy", "diff", "--json"][..],
        &["policy", "accept", "--quote", "accept the policy"],
        &["log", "--json"],
    ] {
        let o = fx.bf_env(&fx.root, args, "", &[("BF_SESSION", "sess-def")]);
        assert!(o.code == 0 || o.code == 2, "{args:?}: {}", o.all());
        if o.code == 0 && args.contains(&"--json") {
            assert!(o.json()["intent"].is_null(), "{args:?}: {}", o.all());
        }
    }
    assert_eq!(fs::read_to_string(&first_log).unwrap(), before, "the first intent's log changed");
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

fn copy_of_alpha(w: &TwoIntents) -> PathBuf {
    let copy = w.root.join(".bf/work/default/alpha/U-1");
    fs::create_dir_all(&copy).unwrap();
    copy
}

#[test]
fn a_refusal_raised_while_the_context_resolves_names_the_space_and_the_intent() {
    let w = TwoIntents::new();
    let copy = copy_of_alpha(&w);
    let o = w.bf_in(&copy, &["--intent", "beta", "status", "--json"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let j = o.json();
    assert_eq!(j["space"], "default", "{}", o.all());
    assert_eq!(j["intent"], "alpha", "{}", o.all());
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

// ---- the flags of the command groups ---------------------------------------------------------------

#[test]
fn the_flags_reach_scan_legal_preset_and_uiux() {
    let w = TwoIntents::new();
    // No flat intent lies in this workspace, so a command that opened the project again from the folder
    // would be refused as having no intent chosen. With the flags it acts on alpha.
    for args in [
        &["--space", "default", "--intent", "alpha", "legal", "list", "--json"][..],
        &["--space", "default", "--intent", "alpha", "preset", "list", "--json"],
    ] {
        let o = w.bf_env(args, &[]);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        assert_eq!(o.json()["intent"], "alpha", "{args:?}: {}", o.all());
    }
    let o = w.bf_env(
        &["--space", "default", "--intent", "alpha", "uiux", "coverage", "X-NOPE", "--json"],
        &[],
    );
    assert!(!o.all().contains("no intent"), "{}", o.all());
    assert_eq!(o.json()["intent"], "alpha", "{}", o.all());
}

// ---- the branch mark of a checkpoint ---------------------------------------------------------------

#[test]
fn the_branch_mark_is_written_for_no_flat_intent_and_is_gone_once_the_working_copy_exists() {
    // The flat first intent never reads the mark, so none is written.
    let fx = Fx::tiny_run();
    let p = fx.project();
    bf::run::unit_start(&p, "U-1").unwrap();
    assert!(p.work_dir().join("K-1").join(".git").exists());
    assert!(!bf::lock::branch_is_made(&p, &p.checkpoint_branch("K-1")));
    // Another intent's mark did its work when the working copy was made, and is removed then.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    bf::run::unit_start(&a, "U-1").unwrap();
    assert!(a.work_dir().join("K-1").join(".git").exists());
    assert!(!bf::lock::branch_is_made(&a, &a.checkpoint_branch("K-1")));
}

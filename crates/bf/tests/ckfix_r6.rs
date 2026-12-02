//! K-11, the fourth review round (f3.1 to f3.4): a worker's command with its token run from the project folder by a
//! session with no intent acts on the intent of its token; `bf doctor` of a session with no intent
//! neither panics nor reports ok about a log never read; the default space is treated like a named one.

mod common;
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

/// A project with one unit started, so a builder's token exists.
fn with_unit() -> (Fx, String) {
    let fx = Fx::new();
    let recs: &[(&str, &str)] = &[
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A\"\nacceptance=[\"src/a.rs exists\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"Part A\"\ntext=\"Build a.\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.rs\"]\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"A\"\nhow=\"command\"\ncommand=\"test -f src/a.rs\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"All\"\nhow=\"command\"\ncommand=\"test -f src/a.rs\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Fixture.\"\ntitle=\"All\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-4\"]\n"),
    ];
    for (k, t) in recs {
        let o = fx.put(k, t);
        assert_eq!(o.code, 0, "{k}: {}", o.all());
    }
    fx.set_policy("tokens = false", "tokens = true");
    fs::create_dir_all(fx.root.join("src")).unwrap();
    fs::write(fx.root.join("src/a.rs"), "fn a() {}\n").unwrap();
    fx.commit_all("files");
    fx.start_test_run();
    fx.must(&["unit", "start", "U-1", "--json"]);
    let t = fx.take_token("U-1", "builder");
    (fx, t)
}

#[test]
fn a_workers_command_with_its_token_from_the_project_folder_acts_on_the_intent_of_the_token() {
    for (session, space) in [("sess-docs", "docs"), ("sess-def", "default")] {
        let (fx, t) = with_unit();
        with_space_docs(&fx);
        no_intent_session(&fx, session, space);
        let o = fx.bf_env(
            &fx.root,
            &["report", "U-1", "--result", "blocked", "--note", "stuck", "--token", &t, "--json"],
            "",
            &[("BF_SESSION", session)],
        );
        assert!(!o.stderr.contains("panicked"), "{session}: {}", o.all());
        assert_eq!(o.code, 0, "{session}: {}", o.all());
        let st = bf::events::replay(&fx.project()).unwrap();
        assert_eq!(st.units.get("U-1").unwrap().state, "blocked", "{session}");
    }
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

#[test]
fn doctor_of_a_session_with_no_intent_in_a_default_space_with_no_flat_intent_reads_its_policy() {
    let w = TwoIntents::new();
    files::write(
        &w.project("default", "alpha"),
        "sess-def",
        &SessionFile {
            space: Some("default".into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
    let o = w.bf_env(&["doctor", "--json"], &[("BF_SESSION", "sess-def")]);
    assert!(!o.stderr.contains("panicked"), "{}", o.all());
    assert_eq!(o.json()["space"], "default", "{}", o.all());
    assert!(o.json()["intent"].is_null(), "{}", o.all());
    assert!(!rows(&o).contains(&"log chain".to_string()), "{}", o.all());
    // The command is answered whole: exit 0 and a policy row that reads the accepted policy; the
    // records and the plan lie in an intent, so no row about them is there.
    assert_eq!(o.code, 0, "{}", o.all());
    let row = o.json()["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["check"] == "policy")
        .cloned()
        .expect("a policy row");
    assert_eq!(row["ok"], true, "{}", o.all());
    assert!(row["note"].as_str().unwrap().starts_with("Accepted"), "{}", o.all());
    let r = rows(&o);
    assert!(
        !r.iter().any(|c| c.contains("record") || c.contains("plan")),
        "{r:?}"
    );
}

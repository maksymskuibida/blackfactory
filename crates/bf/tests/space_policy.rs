//! U-17 (C-8, R-16, D-10, D-56, D-57): the policy of each space. Every test runs the engine as a child
//! process on a fixture project with a session id from `BF_SESSION`.

mod common;
use common::*;
use std::fs;
use std::io::Write;

const SESSION: &str = "sess-pol";

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

/// The human's message, recorded by the hook for the session of these tests.
fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = serde_json::json!({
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
        serde_json::json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn new_space(fx: &Fx, name: &str) {
    let words = format!("Make a new space called {name}.");
    say(fx, &words);
    let o = bfs(fx, &["space", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn new_intent(fx: &Fx, space: &str, name: &str) {
    let words = format!("Start the work {name} in space {space}.");
    say(fx, &words);
    let o = bfs(
        fx,
        &["--space", space, "intent", "new", name, "--quote", &words],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn space_file(fx: &Fx, space: &str) -> std::path::PathBuf {
    fx.root.join("factory/spaces").join(space).join("policy.toml")
}

/// A command that works in the intent: it is refused while the policy of its space waits. `bf status`
/// is not refused then, it prints the hold of the kind `policy` (S-11, D-61).
fn status_in(fx: &Fx, space: &str, intent: &str) -> Out {
    bfs(
        fx,
        &["--space", space, "--intent", intent, "next", "--json"],
    )
}

fn builder_tier(fx: &Fx, space: &str, intent: &str) -> String {
    let o = bfs(
        fx,
        &["--space", space, "--intent", intent, "policy", "--json"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()["work"]["builder"]["tier"]
        .as_str()
        .unwrap()
        .to_string()
}

fn edit(path: &std::path::Path, from: &str, to: &str) {
    let t = fs::read_to_string(path).unwrap();
    assert!(t.contains(from), "no `{from}` in {t}");
    fs::write(path, t.replace(from, to)).unwrap();
}

#[test]
fn a_new_space_gets_the_default_spaces_accepted_copy_and_never_the_file_on_disk() {
    let fx = Fx::new();
    // The file on disk differs from the accepted copy; the new space must read the accepted one.
    edit(
        &fx.root.join("factory/policy.toml"),
        "max_rounds = 3 ",
        "max_rounds = 9 ",
    );
    new_space(&fx, "docs");
    let text = fs::read_to_string(space_file(&fx, "docs")).unwrap();
    assert!(text.contains("max_rounds = 3"), "{text}");
    assert!(!text.contains("max_rounds = 9"), "{text}");
    // The space holds space sections only.
    for s in ["[exec]", "[guard]", "[human]", "[roles]", "[context]", "[evidence]"] {
        assert!(!text.contains(s), "{s} in {text}");
    }
    assert!(text.contains("[limits]"), "{text}");
    // It is accepted with the creation: nothing waits in the space.
    let state = fx.state_dir().join("spaces/docs/policy.accepted.toml");
    assert_eq!(fs::read_to_string(state).unwrap(), text);
    let d = bfs(&fx, &["policy", "diff", "--space", "docs", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    assert_eq!(d.json()["changed"], false);
}

#[test]
fn a_change_of_one_spaces_policy_is_accepted_for_that_space_only() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_space(&fx, "ops");
    new_intent(&fx, "docs", "manual");
    new_intent(&fx, "ops", "runbook");
    assert_eq!(status_in(&fx, "docs", "manual").code, 0);
    assert_eq!(status_in(&fx, "ops", "runbook").code, 0);
    // Both files change on disk.
    edit(
        &space_file(&fx, "docs"),
        "builder = \"standard\"",
        "builder = \"strong\"",
    );
    edit(
        &space_file(&fx, "ops"),
        "builder = \"standard\"",
        "builder = \"cheap\"",
    );
    for (s, i) in [("docs", "manual"), ("ops", "runbook")] {
        let o = bfs(&fx, &["--space", s, "--intent", i, "next"]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains("bf policy diff --space"), "{}", o.all());
    }
    // The change is listed with the intents of the space, the changed keys and the hash.
    let d = bfs(&fx, &["policy", "diff", "--space", "docs", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    let v = d.json();
    assert_eq!(v["changed"], true);
    assert!(v["keys"][0].as_str().unwrap().contains("tiers.builder"));
    assert!(v["hash"].as_str().unwrap().len() == 64);
    // Words that name no space do not accept a policy of a space.
    say(&fx, "Yes, accept the policy of space docs.");
    let o = bfs(
        &fx,
        &[
            "policy",
            "accept",
            "--space",
            "docs",
            "--quote",
            "accept the policy of space docs",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("docs"), "{}", o.stdout);
    // Docs is in force again with its own tier; ops is still refused and unchanged.
    assert_eq!(builder_tier(&fx, "docs", "manual"), "strong");
    let o = bfs(&fx, &["--space", "ops", "--intent", "runbook", "next"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = bfs(&fx, &["policy", "diff", "--space", "ops", "--json"]);
    assert_eq!(o.json()["changed"], true);
    // The audit of the workspace holds the space, the quote and the whole message.
    let ws = fs::read_to_string(fx.root.join("factory/spaces/log/events.jsonl")).unwrap();
    assert!(ws.contains("policy.accepted"), "{ws}");
    assert!(ws.contains("Yes, accept the policy of space docs."), "{ws}");
    // The same message does not accept a second time.
    edit(
        &space_file(&fx, "docs"),
        "builder = \"strong\"",
        "builder = \"cheap\"",
    );
    let o = bfs(
        &fx,
        &[
            "policy",
            "accept",
            "--space",
            "docs",
            "--quote",
            "accept the policy of space docs",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_workspace_section_in_another_spaces_file_is_refused() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    let f = space_file(&fx, "docs");
    let mut t = fs::read_to_string(&f).unwrap();
    t.push_str("\n[exec]\npath = \"/tmp\"\n");
    fs::write(&f, t).unwrap();
    say(&fx, "Yes, accept the policy of space docs.");
    let o = bfs(
        &fx,
        &[
            "policy",
            "accept",
            "--space",
            "docs",
            "--quote",
            "accept the policy of space docs",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("exec"), "{}", o.all());
    assert!(o.all().contains("factory/spaces/docs/policy.toml"), "{}", o.all());
    // The work of the space stays held.
    assert_eq!(status_in(&fx, "docs", "manual").code, 2);
}

#[test]
fn a_space_file_that_is_gone_holds_the_space_while_an_accepted_copy_exists() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_space(&fx, "ops");
    new_intent(&fx, "docs", "manual");
    new_intent(&fx, "ops", "runbook");
    fs::remove_file(space_file(&fx, "docs")).unwrap();
    assert_eq!(status_in(&fx, "docs", "manual").code, 2);
    assert_eq!(status_in(&fx, "ops", "runbook").code, 0);
    let d = bfs(&fx, &["policy", "diff", "--space", "docs", "--json"]);
    assert_eq!(d.json()["file_gone"], true);
    // A file that is gone cannot be accepted.
    say(&fx, "Yes, accept the policy of space docs.");
    let o = bfs(
        &fx,
        &[
            "policy",
            "accept",
            "--space",
            "docs",
            "--quote",
            "accept the policy of space docs",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn an_acceptance_is_refused_when_the_file_changed_since_the_diff_showed_it() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    edit(
        &space_file(&fx, "docs"),
        "builder = \"standard\"",
        "builder = \"strong\"",
    );
    let d = bfs(&fx, &["policy", "diff", "--space", "docs", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    edit(
        &space_file(&fx, "docs"),
        "verifier = \"standard\"",
        "verifier = \"cheap\"",
    );
    say(&fx, "Yes, accept the policy of space docs.");
    let o = bfs(
        &fx,
        &[
            "policy",
            "accept",
            "--space",
            "docs",
            "--quote",
            "accept the policy of space docs",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("changed since"), "{}", o.all());
}

#[test]
fn a_workspace_section_that_changed_holds_every_space_and_the_diff_says_so() {
    let fx = Fx::tiny_run();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    edit(
        &fx.root.join("factory/policy.toml"),
        "allow = \"abstain\"",
        "allow = \"allow\"",
    );
    // The space's own file did not change, and still the space is held.
    assert_eq!(status_in(&fx, "docs", "manual").code, 2);
    let d = bfs(&fx, &["policy", "diff", "--space", "docs", "--json"]);
    let v = d.json();
    assert!(!v["workspace_keys"].as_array().unwrap().is_empty(), "{v}");
    // The intent of the default space builds and is named as held.
    assert!(
        v["others_building"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == "default/first"),
        "{v}"
    );
    // A change of a space section of the default space's file holds no other space.
    edit(
        &fx.root.join("factory/policy.toml"),
        "allow = \"allow\"",
        "allow = \"abstain\"",
    );
    edit(
        &fx.root.join("factory/policy.toml"),
        "builder = \"standard\"",
        "builder = \"strong\"",
    );
    assert_eq!(status_in(&fx, "docs", "manual").code, 0);
    assert_eq!(status_in(&fx, "default", "first").code, 2);
}

#[test]
fn the_diff_lists_the_intents_of_the_space_that_build() {
    let fx = Fx::tiny_run();
    edit(
        &fx.root.join("factory/policy.toml"),
        "builder = \"standard\"",
        "builder = \"strong\"",
    );
    let d = bfs(&fx, &["policy", "diff", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    let v = d.json();
    assert_eq!(v["space"], "default");
    assert_eq!(v["building"][0], "first");
    assert!(v["diff"].as_str().unwrap().contains("strong"));
}

#[test]
fn the_defaults_of_an_old_project_read_in_code() {
    let pol: bf::store::Policy = toml::from_str("[limits]\nmax_rounds = 3\n").unwrap();
    assert_eq!(pol.tiers.get("fix_designer"), "strong");
    assert_eq!(pol.efforts.get("fix_designer"), "high");
    assert_eq!(pol.tiers.get("knowledge_writer"), "standard");
    assert_eq!(pol.efforts.get("knowledge_writer"), "medium");
    assert_eq!(pol.tiers.get("rule_proposer"), "strong");
    assert_eq!(pol.efforts.get("rule_proposer"), "medium");
    assert_eq!(pol.rules.note_bytes, 8000);
    assert_eq!(pol.budget.unknown_limit, 5);
    assert!(pol.budget.prices.is_empty());
    assert!(!pol.human.name_same_wait);
    assert_eq!(pol.budget.cap, 0.0);
}

#[test]
fn the_policy_in_force_takes_workspace_sections_from_the_default_and_space_sections_from_the_space() {
    let def: toml::Table =
        toml::from_str("[exec]\nsandbox = false\n[tiers]\nbuilder = \"cheap\"\n").unwrap();
    let sp: toml::Table = toml::from_str("[tiers]\nbuilder = \"strong\"\n").unwrap();
    let pol = bf::policy::space::compose(&def, Some(&sp)).unwrap();
    assert!(!pol.exec.sandbox);
    assert_eq!(pol.tiers.builder, "strong");
    let pol = bf::policy::space::compose(&def, None).unwrap();
    assert_eq!(pol.tiers.builder, "cheap");
}

#[test]
fn an_acceptance_with_no_listing_of_the_file_is_refused() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    edit(&space_file(&fx, "docs"), "builder = \"standard\"", "builder = \"strong\"");
    say(&fx, "Yes, accept the policy of space docs.");
    let o = bfs(&fx, &["policy", "accept", "--space", "docs", "--quote", "accept the policy of space docs"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("bf policy diff"), "{}", o.all());
    // After the listing the same words accept it.
    let d = bfs(&fx, &["policy", "diff", "--space", "docs"]);
    assert_eq!(d.code, 0, "{}", d.all());
    let o = bfs(&fx, &["policy", "accept", "--space", "docs", "--quote", "accept the policy of space docs"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_session_in_a_space_with_no_intent_accepts_that_spaces_policy_and_a_session_tied_to_nothing_does_not() {
    use bf::session::files::{self, SessionFile};
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    edit(&space_file(&fx, "docs"), "builder = \"standard\"", "builder = \"strong\"");
    // The session works in the space docs and in no intent.
    files::write(
        &fx.project(),
        SESSION,
        &SessionFile {
            space: Some("docs".into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
    let d = bfs(&fx, &["policy", "diff", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    assert_eq!(d.json()["space"], "docs", "{}", d.all());
    assert_eq!(d.json()["changed"], true, "{}", d.all());
    let words = "Yes, accept the policy of space docs.";
    say(&fx, words);
    let o = bfs(&fx, &["policy", "accept", "--quote", "accept the policy of space docs", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["space"], "docs", "{}", o.all());
    assert_eq!(o.json()["accepted"], true, "{}", o.all());
    let ws = fs::read_to_string(bf::store::layout::workspace_log(&fx.root)).unwrap();
    assert!(ws.contains("policy.accepted"), "{ws}");
    // A session tied to nothing is refused, and the refusal says so.
    let o = fx.bf_env(
        &fx.root,
        &["policy", "accept", "--quote", "accept the policy of space docs", "--json"],
        "",
        &[("BF_SESSION", "sess-none")],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("tied to no space"), "{}", o.all());
}

#[test]
fn an_accepted_copy_replaced_in_the_state_folder_holds_the_space() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    assert_eq!(status_in(&fx, "docs", "manual").code, 0);
    // The copy and the file are replaced together; the log still records the accepted hash.
    let acc = fx.state_dir().join("spaces/docs/policy.accepted.toml");
    let t = fs::read_to_string(&acc).unwrap().replace("builder = \"standard\"", "builder = \"cheap\"");
    fs::write(&acc, &t).unwrap();
    fs::write(space_file(&fx, "docs"), &t).unwrap();
    assert_eq!(status_in(&fx, "docs", "manual").code, 2);
}

#[test]
fn two_spaces_hold_their_intents_to_their_own_review_round_limits() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_space(&fx, "ops");
    new_intent(&fx, "docs", "manual");
    new_intent(&fx, "ops", "runbook");
    for (space, n) in [("docs", "5"), ("ops", "2")] {
        edit(&space_file(&fx, space), "max_rounds = 3", &format!("max_rounds = {n}"));
        bfs(&fx, &["policy", "diff", "--space", space]);
        let words = format!("Yes, accept the policy of space {space}.");
        say(&fx, &words);
        let o = bfs(&fx, &["policy", "accept", "--space", space, "--quote", &format!("accept the policy of space {space}")]);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let limit = |space: &str, intent: &str| {
        let mut p = bf::store::Project::discover_in(&fx.root, space, intent).unwrap();
        p.state_base = Some(fx.state_base.clone());
        p.reload_policy().unwrap();
        p.policy.limits.max_rounds
    };
    assert_eq!(limit("docs", "manual"), 5);
    assert_eq!(limit("ops", "runbook"), 2);
    assert_eq!(limit("default", "first"), 3);
}

#[test]
fn a_space_accepted_while_another_builds_leaves_the_policy_in_force_of_the_builder_unchanged() {
    let fx = Fx::tiny_run();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    let before = builder_tier(&fx, "default", "first");
    edit(&space_file(&fx, "docs"), "builder = \"standard\"", "builder = \"strong\"");
    let d = bfs(&fx, &["policy", "diff", "--space", "docs", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    say(&fx, "Yes, accept the policy of space docs.");
    let o = bfs(&fx, &["policy", "accept", "--space", "docs", "--quote", "accept the policy of space docs"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(builder_tier(&fx, "docs", "manual"), "strong");
    assert_eq!(builder_tier(&fx, "default", "first"), before);
    assert_eq!(status_in(&fx, "default", "first").code, 0);
    let d = bfs(&fx, &["policy", "diff", "--space", "default", "--json"]);
    assert_eq!(d.json()["building"][0], "first");
}

#[test]
fn the_default_acceptance_is_refused_while_another_space_builds_and_names_that_intent() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    let at = ["--space", "docs", "--intent", "manual"];
    let run = |extra: &[&str]| {
        let mut a: Vec<&str> = at.to_vec();
        a.extend_from_slice(extra);
        bfs(&fx, &a)
    };
    say(&fx, "yes, make this a test run with simulated approvals");
    let o = run(&["test-mode", "grant", "--quote", "make this a test run with simulated approvals"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // The plan review is switched off for this test.
    let o = run(&["checks", "propose", "plan-review=off:the test does not exercise it", "--scope", "default"]);
    assert_eq!(o.code, 0, "{}", o.all());
    say(&fx, "Yes, switch the plan review off for this test.");
    let o = run(&["checks", "set", "--quote", "switch the plan review off for this test"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = run(&["gate", "open", "plan"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = run(&["gate", "approve", "plan", "--simulated"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // A workspace section changes in the default space file.
    edit(&fx.root.join("factory/policy.toml"), "allow = \"abstain\"", "allow = \"allow\"");
    let d = bfs(&fx, &["policy", "diff", "--space", "default", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    assert!(d.json()["others_building"].as_array().unwrap().iter().any(|x| x == "docs/manual"), "{}", d.all());
    say(&fx, "Yes, accept the default policy.");
    let o = bfs(&fx, &["policy", "accept", "--space", "default", "--quote", "accept the default policy"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("docs/manual"), "{}", o.all());
    // The refusal names no flag that gets past it.
    assert!(!o.all().contains("--all-spaces"), "{}", o.all());
    let o = bfs(&fx, &["policy", "accept", "--space", "default", "--all-spaces", "--quote", "accept the default policy"]);
    assert_eq!(o.code, 2, "{}", o.all());
    // Both ways out are named in the refusal.
    assert!(o.all().contains("Put the old workspace sections back"), "{}", o.all());
    assert!(o.all().contains("archiving each one that builds"), "{}", o.all());
    // The way out that can come true: the other space's building intent is archived.
    say(&fx, "Archive manual in space docs, it is given up.");
    let o = bfs(&fx, &["--space", "docs", "intent", "archive", "manual", "--quote", "Archive manual in space docs"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let d = bfs(&fx, &["policy", "diff", "--space", "default", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    assert!(d.json()["others_building"].as_array().unwrap().is_empty(), "{}", d.all());
    // Archiving dropped the session's file; the words name the space with the word space beside it (TH-4).
    say(&fx, "Yes, accept the policy of space default now.");
    let o = bfs(&fx, &["policy", "accept", "--space", "default", "--quote", "accept the policy of space default now"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_space_with_a_recorded_copy_and_no_copy_nor_file_is_held_and_never_reads_the_defaults() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    assert_eq!(status_in(&fx, "docs", "manual").code, 0);
    fs::remove_file(space_file(&fx, "docs")).unwrap();
    fs::remove_file(fx.state_dir().join("spaces/docs/policy.accepted.toml")).unwrap();
    assert_eq!(status_in(&fx, "docs", "manual").code, 2);
    // The diff shows it as held, not as no change.
    let d = bfs(&fx, &["policy", "diff", "--space", "docs", "--json"]);
    assert_eq!(d.code, 0, "{}", d.all());
    assert_eq!(d.json()["copy_gone"], true, "{}", d.all());
    assert_eq!(d.json()["changed"], true, "{}", d.all());
    let t = bfs(&fx, &["policy", "diff", "--space", "docs"]);
    assert!(!t.stdout.contains("No difference"), "{}", t.stdout);
}

#[test]
fn the_same_message_does_not_accept_a_policy_twice() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    let q = "accept the policy of space docs";
    edit(&space_file(&fx, "docs"), "builder = \"standard\"", "builder = \"strong\"");
    bfs(&fx, &["policy", "diff", "--space", "docs"]);
    say(&fx, "Yes, accept the policy of space docs.");
    let o = bfs(&fx, &["policy", "accept", "--space", "docs", "--quote", q]);
    assert_eq!(o.code, 0, "{}", o.all());
    // A new change, listed anew: only the message is the same.
    edit(&space_file(&fx, "docs"), "builder = \"strong\"", "builder = \"cheap\"");
    let d = bfs(&fx, &["policy", "diff", "--space", "docs"]);
    assert_eq!(d.code, 0, "{}", d.all());
    let o = bfs(&fx, &["policy", "accept", "--space", "docs", "--quote", q]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("already used"), "{}", o.all());
}

#[test]
fn a_tampered_accepted_copy_of_the_default_space_holds_an_intent_of_another_space() {
    let fx = Fx::new();
    new_space(&fx, "docs");
    new_intent(&fx, "docs", "manual");
    assert_eq!(status_in(&fx, "docs", "manual").code, 0);
    let acc = fx.state_dir().join("policy.accepted.toml");
    let t = fs::read_to_string(&acc).unwrap();
    fs::write(&acc, format!("{t}\n# tampered\n")).unwrap();
    assert_eq!(status_in(&fx, "docs", "manual").code, 2);
}

#[test]
fn a_listing_made_against_an_older_accepted_copy_does_not_accept_in_another_intent() {
    let fx = Fx::new();
    new_intent(&fx, "default", "second");
    let pol = fx.root.join("factory/policy.toml");
    let go = |name: &str| {
        let words = format!("Go to {name} now.");
        say(&fx, &words);
        let o = bfs(&fx, &["--space", "default", "intent", "use", name, "--quote", &words]);
        assert_eq!(o.code, 0, "{}", o.all());
    };
    let at = |name: &'static str| ["--space", "default", "--intent", name];
    let call = |name: &'static str, extra: &[&str]| {
        let mut a: Vec<&str> = at(name).to_vec();
        a.extend_from_slice(extra);
        bfs(&fx, &a)
    };
    // The file changes and is listed in the first intent.
    go("first");
    edit(&pol, "builder = \"standard\"", "builder = \"strong\"");
    assert_eq!(call("first", &["policy", "diff"]).code, 0);
    // Another change is listed and accepted in the second.
    go("second");
    edit(&pol, "builder = \"strong\"", "builder = \"cheap\"");
    assert_eq!(call("second", &["policy", "diff"]).code, 0);
    say(&fx, "Yes, accept the second policy.");
    let o = call("second", &["policy", "accept", "--quote", "accept the second policy"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // The file goes back to what the first intent listed: its listing was made against an older copy.
    edit(&pol, "builder = \"cheap\"", "builder = \"strong\"");
    go("first");
    say(&fx, "Yes, accept the first policy.");
    let o = call("first", &["policy", "accept", "--quote", "accept the first policy"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("no longer the accepted one"), "{}", o.all());
}

//! K-11, the checkpoint review round 4 and the findings accepted before: a role token acts on the
//! intent it was issued for and the output names that intent; the policy listing of a session in no
//! intent; the decisions' locks.
//!
//! Every test goes through the real commands.

mod common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::json;
use std::fs;

fn token_setup() -> TwoIntents {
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

fn reports_in(w: &TwoIntents, intent: &str) -> usize {
    events::load_log(&w.project("default", intent))
        .unwrap()
        .events
        .iter()
        .filter(|e| e["kind"] == "unit.report" && e["unit"] == "U-1" && e["result"] == "blocked")
        .count()
}

#[test]
fn r4_1_a_token_of_alpha_in_a_session_tied_to_beta_prints_alpha_in_both_forms() {
    let w = token_setup();
    let args = [
        "report", "U-1", "--result", "blocked", "--note", "stuck", "--token", "tok-alpha",
    ];
    let mut json_args = args.to_vec();
    json_args.push("--json");
    let o = w.bf_env(&json_args, &[("BF_SESSION", "sess-beta")]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["intent"], "alpha", "{}", o.all());
    assert_eq!(o.json()["space"], "default", "{}", o.all());
    assert_eq!(reports_in(&w, "alpha"), 1);
    assert_eq!(reports_in(&w, "beta"), 0);
    // The human form names the token's intent too.
    let o = w.bf_env(&args, &[("BF_SESSION", "sess-beta")]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("alpha"), "{}", o.all());
    assert!(!o.all().contains("beta"), "{}", o.all());
}

#[test]
fn r4_1_a_token_command_that_names_another_intent_is_refused() {
    let w = token_setup();
    for flags in [["--intent", "beta"], ["--space", "other"]] {
        let mut a = flags.to_vec();
        a.extend([
            "report", "U-1", "--result", "blocked", "--note", "stuck", "--token", "tok-alpha",
        ]);
        let o = w.bf_env(&a, &[]);
        assert_ne!(o.code, 0, "{}", o.all());
        assert!(o.all().contains("alpha"), "{}", o.all());
    }
    assert_eq!(reports_in(&w, "alpha"), 0);
    assert_eq!(reports_in(&w, "beta"), 0);
    // The token's own intent named is no refusal.
    let o = w.bf_env(
        &[
            "--intent", "alpha", "report", "U-1", "--result", "blocked", "--note", "stuck",
            "--token", "tok-alpha",
        ],
        &[],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(reports_in(&w, "alpha"), 1);
}

// ---- the decisions' events and locks ------------------------------------------------------------------

const A: &str = "sess-a";

fn hook(fx: &Fx, session: &str, text: &str) -> Out {
    use std::io::Write;
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": session,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_env(
        &fx.root,
        &["human-turn"],
        &payload.to_string(),
        &[("BF_TEST_UNTIED", "1")],
    );
    let line = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
    o
}

fn bfs(fx: &Fx, session: &str, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", session)])
}

fn tie(fx: &Fx, id: &str, space: &str, intent: &str) {
    files::write(
        &fx.project(),
        id,
        &SessionFile {
            space: Some(space.into()),
            intent: Some(intent.into()),
            ..Default::default()
        },
    )
    .unwrap();
    fx.project().write_guard().unwrap();
}

fn ctx_of(space: &str, intent: Option<&str>, session: &str) -> bf::session::Ctx {
    bf::session::Ctx {
        space: space.into(),
        intent: intent.map(str::to_string),
        session_id: Some(session.into()),
        source: bf::session::SessionSource::Variable,
        conductor: false,
        named: bf::session::Named::Session,
        no_space: false,
    }
}

/// The number of the message with these words in the log of the intent.
fn turn_of(p: &bf::store::Project, text: &str) -> u64 {
    events::load_log(p)
        .unwrap()
        .events
        .iter()
        .find(|e| e["kind"] == "human.turn" && e["text"].as_str().is_some_and(|t| t.contains(text)))
        .map(|e| e["seq"].as_u64().unwrap())
        .unwrap_or_else(|| panic!("no message {text}"))
}

#[test]
fn r4_2_an_event_citing_a_message_a_mark_took_is_refused_under_the_log_lock() {
    let fx = Fx::new();
    tie(&fx, A, "default", "first");
    hook(&fx, A, "Hello.");
    let words = "Yes, approved. Start new work, beta.";
    hook(&fx, A, words);
    let p = fx.project();
    let seq = turn_of(&p, words);
    // The creation of beta uses the message: a mark in the log the message lies in.
    let o = bfs(&fx, A, &["intent", "new", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    // A decision that judged the message free before the mark appends its event now: refused, not
    // written and ignored on replay while the command prints done.
    let before = events::load_log(&p).unwrap().events.len();
    let r = events::append(
        &p,
        "gate.approve",
        json!({"gate": "idea-r1", "turn": seq, "simulated": false, "quote": words}),
    );
    assert!(r.is_err(), "the event citing a used message was written");
    assert_eq!(events::load_log(&p).unwrap().events.len(), before);
    // An event that cites no used message is written as before.
    assert!(events::append(&p, "gate.approve", json!({"gate": "x", "turn": seq + 1000, "simulated": false})).is_ok());
}

#[test]
fn f1_1_a_fix_opening_citing_a_message_a_mark_took_is_refused_under_the_log_lock() {
    let fx = Fx::new();
    tie(&fx, A, "default", "first");
    hook(&fx, A, "Hello.");
    let words = "Yes, fix those findings. Start new work, beta.";
    hook(&fx, A, words);
    let p = fx.project();
    let seq = turn_of(&p, words);
    let o = bfs(&fx, A, &["intent", "new", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    // A fix opened by a pick cites its message under `human.turn`, judged before the mark was written.
    let before = events::load_log(&p).unwrap().events.len();
    let r = events::append(
        &p,
        "checkpoint.fix.open",
        json!({"checkpoint": "K-1", "opened_by": "pick", "human": {"turn": seq, "quote": words}}),
    );
    assert!(r.is_err(), "the fix opening citing a used message was written");
    assert_eq!(events::load_log(&p).unwrap().events.len(), before);
}

#[test]
fn fu_112_a_hook_message_sent_while_a_decision_command_prints_is_recorded() {
    let fx = Fx::new();
    tie(&fx, A, "default", "first");
    hook(&fx, A, "Hello.");
    let w = "Please start new work, delta.";
    hook(&fx, A, w);
    let o = bfs(&fx, A, &["intent", "new", "delta", "--quote", w]);
    assert_eq!(o.code, 0, "{}", o.all());
    tie(&fx, A, "default", "first");
    let words = "Yes, go to delta now.";
    hook(&fx, A, words);
    let p = fx.project();
    let ctx = ctx_of("default", Some("first"), A);
    let said = bf::intents::judge_move(
        &p,
        &ctx,
        &bf::decisions::Named::id("delta"),
        "default",
        words,
    )
    .expect("the decision");
    // The move is the decision's last event.
    bf::intents::move_session(&p, &ctx, "default", Some("delta"), &said).unwrap();
    // The command is printing now: its words are still in hand, its locks are not held. A hook message
    // sent meanwhile is recorded within the hook's wait.
    let late = "A late message while it prints.";
    let o = hook(&fx, A, late);
    assert_eq!(o.code, 0, "{}", o.all());
    let logs = [
        events::load_log(&p.clone().with_intent("default", "delta").unwrap()).unwrap(),
        events::load_log(&p.clone().with_intent("default", "first").unwrap()).unwrap(),
        events::load_workspace_log(&p).unwrap(),
    ];
    let seen = logs.iter().any(|l| {
        l.events.iter().any(|e| {
            e["kind"] == "human.turn" && e["text"].as_str().is_some_and(|t| t.contains(late))
        })
    });
    assert!(seen, "the late message was not recorded: {}", o.all());
    drop(said);
}

// ---- f4.1: `bf policy diff` of a session in the default space with no intent -------------------------

fn session_in(project: &bf::store::Project, id: &str, space: Option<&str>) {
    files::write(
        project,
        id,
        &SessionFile {
            space: space.map(str::to_string),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
}

fn payload(root: &std::path::Path, text: &str) -> String {
    json!({"cwd": root.to_string_lossy(), "hook_event_name": "UserPromptSubmit", "prompt": text})
        .to_string()
}

/// The three sessions with no intent, on one layout: `run` runs a command with the session's id.
fn policy_diff_with_no_intent(
    run: &dyn Fn(&[&str], &str) -> Out,
    project: &bf::store::Project,
    workspace_log: &std::path::Path,
) {
    session_in(project, "s-def", Some("default"));
    session_in(project, "s-docs", Some("docs"));
    session_in(project, "s-none", None);
    let policy = project.policy_path();
    let text = fs::read_to_string(&policy).unwrap();
    fs::write(&policy, text.replacen("builder = \"standard\"", "builder = \"strong\"", 1)).unwrap();
    // The default space: the listing lies in an intent's log, which the session has none of.
    let o = run(&["policy", "diff", "--json"], "s-def");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.all().contains("panicked"), "{}", o.all());
    assert!(o.all().contains("in the space `default` and in no intent"), "{}", o.all());
    // A named space: the listing goes to the workspace log.
    let docs = project.root.join("factory/spaces/docs/policy.toml");
    let text = fs::read_to_string(&docs).unwrap();
    fs::write(&docs, text.replacen("builder = \"standard\"", "builder = \"strong\"", 1)).unwrap();
    let o = run(&["policy", "diff", "--json"], "s-docs");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        fs::read_to_string(workspace_log).unwrap().contains("policy.listed"),
        "{}",
        o.all()
    );
    // A session tied to nothing: refused or answered, never a panic.
    let o = run(&["policy", "diff", "--json"], "s-none");
    assert!(!o.all().contains("panicked"), "{}", o.all());
    assert_ne!(o.code, 101, "{}", o.all());
}

#[test]
fn f4_1_policy_diff_with_no_intent_never_panics_on_the_flat_layout() {
    let fx = Fx::new();
    let words = "create the space docs";
    fx.bf_stdin(&fx.root, &["human-turn"], &payload(&fx.root, words));
    let o = fx.bf(&["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    policy_diff_with_no_intent(
        &|args, s| fx.bf_env(&fx.root, args, "", &[("BF_SESSION", s)]),
        &fx.project(),
        &fx.project().workspace_log_path(),
    );
}

#[test]
fn f4_1_policy_diff_with_no_intent_never_panics_on_the_two_intent_layout() {
    let w = TwoIntents::new();
    let words = "create the space docs";
    w.bf_stdin(&["human-turn"], &payload(&w.root, words));
    let o = w.bf_env(&["space", "new", "docs", "--quote", words], &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let p = w.project("default", "alpha");
    policy_diff_with_no_intent(
        &|args, s| w.bf_env(args, &[("BF_SESSION", s)]),
        &p,
        &p.workspace_log_path(),
    );
}

//! The tokens of the one flow: one use, bound to their key and kind, and the only thing that lets a session
//! tied to no intent run the verifier's two commands.

use crate::common;
use bf::flowcmd::token;
use bf::flowcmd::verdict;
use bf::context::caller::{self, Caller};
use bf::refusal::Fail;
use bf::statecache::Cx;
use bf::verify::record::{record, Handed};
use bf::verify::start::{start, Started};
use bf::verify::tokens;
use common::*;
use std::fs;
use std::path::PathBuf;

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n";
const RESULTS: &str = "- N-1 | pass | It loads.\n  steps: Opened it.\n";
/// A session with an id and no file of its own: it is tied to no intent.
const UNTIED: &str = "a1111111-1111-4111-8111-111111111111";

fn who(session: &str) -> Caller {
    Caller {
        session: session.into(),
        agent: String::new(),
        agent_type: String::new(),
    }
}

fn setup() -> (Fx, bf::store::Project) {
    let fx = Fx::light_intent();
    let p = fx.project();
    let dir = p.records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), DESIGN).unwrap();
    for name in ["load", "x"] {
        registered(&p, name, &["true"]);
    }
    (fx, p)
}

fn started(p: &bf::store::Project) -> Started {
    start(&mut Cx::new(p), &who("asker"), &[]).unwrap()
}

fn results(fx: &Fx) -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("results.md");
    fs::write(&f, RESULTS).unwrap();
    let _ = fx;
    (d, f)
}

fn count(p: &bf::store::Project) -> usize {
    bf::events::load_log(p).unwrap().events.len()
}

fn no_intent_text() -> String {
    bf::strings::raw("cli.refusal.session_no_intent.because")
        .unwrap()
        .to_string()
}

fn untied(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", UNTIED)])
}

/// The caller pass of `bf verify record`, as the guard files it for the untied session.
fn record_pass(fx: &Fx, token: &str) {
    let key = fx.project().read_key().unwrap();
    let sd = fx.state_dir();
    caller::write_pass_in(&key, &sd, &format!("verify record {token}"), &who(UNTIED)).unwrap();
}

/// A token of the judge, as an ask would leave it in the log.
fn judge_token(p: &bf::store::Project) -> String {
    let token = token::fresh().unwrap();
    let line = serde_json::json!({"asker": "main/", "items": [], "token_hash": token::hash(&token)});
    bf::context::record::append(p, "verdict.asked", line).unwrap();
    token
}

/// The human approves the design as it stands.
fn approve_design(fx: &Fx, p: &bf::store::Project) {
    bf::flowcmd::gate::open(&mut Cx::new(p), "plan", "design", None).unwrap();
    bf::run::page_set(p, "gate-plan", "https://example.com/pages/plan").unwrap();
    assert_eq!(fx.human("Yes, I approve the plan.").code, 0);
    let word = bf::flowcmd::word::WordIn {
        quote: "I approve the plan".into(),
        gate: Some(("plan".into(), vec![])),
        ..Default::default()
    };
    bf::flowcmd::word::record(&mut Cx::new(p), &word).unwrap();
}

#[test]
fn a_session_tied_to_nothing_runs_the_verifiers_commands_with_its_token() {
    let (fx, p) = setup();
    let s = started(&p);
    let o = untied(&fx, &["verify", "run", "--token", &s.token, "load"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.all().contains(&no_intent_text()), "{}", o.all());
    let (_d, file) = results(&fx);
    record_pass(&fx, &s.token);
    let file = file.to_string_lossy().to_string();
    let o = untied(&fx, &["verify", "record", "--token", &s.token, "--file", &file]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_verifier_token_exempts_only_the_two_commands_of_its_verification() {
    let (fx, p) = setup();
    let s = started(&p);
    let before = count(&p);
    let t = s.token.as_str();
    for args in [
        &["verify", "start", "--token", t][..],
        &["verify", "show", "--token", t][..],
        &["gate", "open", "plan", "--token", t][..],
        &["verdict", "give", "--token", t, "--file", "-"][..],
        &["decision", "add", "--token", t][..],
        &["change", "file", "--token", t][..],
    ] {
        let o = untied(&fx, args);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        // Only the judge's answer takes a token too, and it is another kind.
        let is_taken = args[..2] == ["verdict", "give"];
        let no = if is_taken { no_intent_text() } else { "has no option `--token`".to_string() };
        assert!(o.stderr.contains(&no), "{args:?}: {}", o.all());
    }
    assert_eq!(count(&p), before, "nothing was written");
    assert_eq!(tokens::n_of(&p, t), Some(1), "the token still counts");
}

#[test]
fn no_other_token_exempts_the_verifiers_commands() {
    let (fx, p) = setup();
    let old = started(&p);
    let _new = started(&p);
    let judge = judge_token(&p);
    for token in ["made-up", old.token.as_str(), judge.as_str()] {
        let o = untied(&fx, &["verify", "run", "--token", token, "load"]);
        assert_eq!(o.code, 2, "{token}: {}", o.all());
        assert!(o.stderr.contains(&no_intent_text()), "{token}: {}", o.all());
    }
    assert!(bf::evidence::load_receipts(&p).unwrap().is_empty());
}

#[test]
fn a_token_of_one_kind_is_refused_for_another() {
    let (fx, p) = setup();
    approve_design(&fx, &p);
    fs::write(fx.root.join(".git/info/exclude"), ".claude/\n").unwrap();
    let s = started(&p);
    // An edit after the start: the judge is asked, so a real verdict is open beside a real verification.
    fs::write(p.records_dir().join("design.md"), DESIGN.replace("a second", "one second")).unwrap();
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents/judge.md"),
        agents.join("judge.md"),
    )
    .unwrap();
    let asked = verdict::ask(&mut Cx::new(&p), &Ok(bf::context::caller::Caller { session: "main".into(), agent: "".into(), agent_type: "".into() })).unwrap();
    assert_eq!(asked.items.len(), 1);
    let give = |token: &str| {
        verdict::give(&mut Cx::new(&p), &Ok(bf::context::caller::Caller { session: "main".into(), agent: "judge-1".into(), agent_type: "judge".into() }), token, "- N-1 | fix | Wording.")
    };
    let (_d, file) = results(&fx);
    let dirs = vec![fx.root.display().to_string()];
    let hand_in = |token: &str| {
        record(
            &mut Cx::new(&p),
            &who("verifier"),
            &Handed {
                token,
                file: &file,
                dirs: &dirs,
            },
        )
    };
    let r = hand_in(&asked.token);
    assert!(matches!(r, Err(Fail::Refused(_))), "{r:?}");
    let r = give(&s.token);
    assert!(matches!(r, Err(Fail::Refused(_))), "{r:?}");
    // Each token does what it is for, so the kind alone made the difference.
    assert_eq!(give(&asked.token).unwrap().fixes, ["N-1"]);
    assert!(hand_in(&s.token).unwrap().passing);
    // The brief of a new verification says so and shows the approved text.
    let again = started(&p);
    let fix = bf::strings::t("verify.brief.state_fix", &[("id", "N-1")]);
    assert!(again.brief.contains(&fix) && again.brief.contains("in a second."), "{}", again.brief);
}

#[test]
fn a_verifiers_token_is_gone_after_its_record() {
    let (fx, p) = setup();
    let s = started(&p);
    let (_d, file) = results(&fx);
    let dirs = vec![fx.root.display().to_string()];
    let handed = Handed {
        token: &s.token,
        file: &file,
        dirs: &dirs,
    };
    record(&mut Cx::new(&p), &who("verifier"), &handed).unwrap();
    assert_eq!(tokens::n_of(&p, &s.token), None);
    let r = record(&mut Cx::new(&p), &who("verifier"), &handed);
    assert!(matches!(r, Err(Fail::Refused(_))), "{r:?}");
}

#[test]
fn a_token_never_recorded_is_dropped_when_a_verification_is_started_again() {
    let (_fx, p) = setup();
    let old = started(&p);
    let new = started(&p);
    assert_eq!(tokens::n_of(&p, &old.token), None);
    assert_eq!(tokens::n_of(&p, &new.token), Some(2));
}

#[test]
fn a_lost_token_is_replaced_by_starting_the_verification_again() {
    let (fx, p) = setup();
    let lost = started(&p);
    let again = started(&p);
    assert_ne!(lost.token, again.token);
    let o = fx.bf_in(&fx.root, &["verify", "run", "--token", &lost.token, "x"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = fx.bf_in(&fx.root, &["verify", "run", "--token", &again.token, "x"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_project_that_ignores_the_factory_folder_still_starts_a_verification() {
    let (fx, p) = setup();
    fs::create_dir_all(fx.root.join(".git/info")).unwrap();
    fs::write(fx.root.join(".git/info/exclude"), "factory/\n.bf/\n").unwrap();
    let s = started(&p);
    let (_d, file) = results(&fx);
    let dirs = vec![fx.root.display().to_string()];
    let done = record(
        &mut Cx::new(&p),
        &who("verifier"),
        &Handed {
            token: &s.token,
            file: &file,
            dirs: &dirs,
        },
    );
    assert!(done.is_ok(), "{done:?}");
}

#[test]
fn the_final_page_shows_what_is_on_the_cleanup_list_with_its_size() {
    let (fx, p) = setup();
    let left = fx.root.parent().unwrap().join("left-behind");
    fs::create_dir_all(&left).unwrap();
    fs::write(left.join("big"), vec![0u8; 20_000]).unwrap();
    let target = left.to_string_lossy().to_string();
    fx.must(&["cleanup", "add", "copy", &target, "--why", "a copy to compare with"]);
    let mut cx = Cx::new(&p);
    let g = bf::flowcmd::gather::gather(&mut cx, None, bf::flowcmd::gather::Want { content: true })
        .unwrap();
    let standing = bf::flow::decide::decide(&g.input());
    let (_, _, extra) = bf::flowcmd::final_page::final_parts(&mut cx, &g, &standing).unwrap();
    let list = extra.iter().find(|s| s.name == "Cleanup list").unwrap();
    assert_eq!(list.entries.len(), 1);
    let line = &list.entries[0].sentence;
    assert!(line.contains(&target) && line.contains("KB"), "{line}");
}

#[test]
fn a_new_commit_with_the_same_files_leaves_the_verification_current() {
    let (fx, p) = setup();
    let s = started(&p);
    let (_d, file) = results(&fx);
    let dirs = vec![fx.root.display().to_string()];
    record(
        &mut Cx::new(&p),
        &who("verifier"),
        &Handed {
            token: &s.token,
            file: &file,
            dirs: &dirs,
        },
    )
    .unwrap();
    // The records alone: the factory's folder is no part of the content.
    git(&fx.root, &["add", "-A"]);
    git(&fx.root, &["commit", "-q", "--allow-empty", "-m", "keep the records"]);
    let shown = fx.must(&["verify", "show", "--json"]).json();
    assert_eq!(shown["current"], true, "{shown}");
}

/// The text of a token of an engine of before goes with the next act, and an archived intent leaves none open.
#[test]
fn the_acts_of_an_archived_intent_are_over_and_the_old_file_of_tokens_goes() {
    let (fx, p) = setup();
    fs::write(p.tokens_path(), r#"{"verify-1:verifier":"kept-as-text"}"#).unwrap();
    let s = started(&p);
    assert!(!p.tokens_path().exists());
    let lines = bf::events::load_log(&p).unwrap().events.len();
    let archived = serde_json::json!({"space": p.space(), "intent": p.intent(), "intent_lines": lines});
    let line = bf::events::Event::new("intent.archived", archived);
    bf::context::record::append_to(&p, &bf::events::Scope::Workspace, line).unwrap();
    assert_eq!(tokens::n_of(&p, &s.token), None);
    let next = started(&p);
    assert_eq!(tokens::n_of(&p, &next.token), Some(2), "a start after it counts");
    let _ = fx;
}

/// Tie the session `main` to an intent `other` that lies beside the one in hand.
fn tied_elsewhere(fx: &Fx) {
    let other = fx.project().with_intent("default", "other").unwrap();
    fs::create_dir_all(other.records_dir()).unwrap();
    bf::context::record::append(&other, "scan.run", serde_json::json!({})).unwrap();
    bf::session::files::update(&other, "main", |f| {
        (f.space, f.intent) = (Some("default".into()), Some("other".into()));
        Ok(())
    })
    .unwrap();
    fx.project().write_guard().unwrap();
}

/// A call of an agent of that session, first to the guard and then as the command, with the session as it is tied.
fn from_elsewhere(fx: &Fx, agent: (&str, &str), args: &[&str], stdin: &str) -> Out {
    let call = serde_json::json!({"tool_name": "Bash", "session_id": "main", "cwd": fx.root,
        "agent_type": agent.0, "agent_id": agent.1, "tool_use_id": "t1",
        "tool_input": {"command": format!("bf {}", args.join(" "))}});
    let as_tied = ("BF_TEST_UNTIED", "1");
    let o = fx.bf_env(&fx.root, &["guard"], &call.to_string(), &[as_tied]);
    assert!(o.code == 0 && !o.stdout.contains("\"deny\""), "{}", o.all());
    fx.bf_env(&fx.root, args, stdin, &[as_tied, ("CLAUDE_CODE_SESSION_ID", "main")])
}

#[test]
fn a_verifier_of_a_session_tied_to_another_intent_runs_and_records_as_the_brief_says() {
    let (fx, p) = setup();
    tied_elsewhere(&fx);
    let s = start(&mut Cx::new(&p), &who("main"), &[]).unwrap();
    let verifier = ("verifier", "v-1");
    let run = ["verify", "run", "--token", &s.token, "load"];
    let o = from_elsewhere(&fx, verifier, &run, "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(bf::evidence::load_receipts(&p).unwrap()[0].v["intent"], p.intent());
    let (_d, file) = results(&fx);
    let file = file.to_string_lossy().to_string();
    let record = ["verify", "record", "--token", &s.token, "--file", &file];
    let o = from_elsewhere(&fx, verifier, &record, "");
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The verifier's job names the intent with `--intent`, so the engine meets its session by those commands.
#[test]
fn a_verifier_that_names_the_intent_has_a_time_it_was_first_met() {
    let (fx, p) = setup();
    let s = started(&p);
    let t = s.token.as_str();
    let t0 = bf::util::now_secs();
    let o = untied(&fx, &["verify", "run", "--intent", "first", "--token", t, "load"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let met = bf::session::files::read(&p, UNTIED).unwrap().map(|f| f.first_seen);
    assert!(met.is_some_and(|at| at >= t0), "{met:?}");
    let (_d, file) = results(&fx);
    record_pass(&fx, t);
    let file = file.to_string_lossy().to_string();
    let o = untied(&fx, &["verify", "record", "--intent", "first", "--token", t, "--file", &file]);
    assert_eq!(o.code, 0, "{}", o.all());
    let shown = fx.must(&["verify", "show"]).stdout;
    assert!(shown.contains("first met the engine in this project at "), "{shown}");
}

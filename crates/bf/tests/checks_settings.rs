//! U-2: the check settings: proposal, recorded choice for the project and for one run, and state.

mod common;
use bf::checks;
use bf::events;
use common::Fx;

const OFF: &str = "secret-scan=off:no secrets can exist in a docs-only project";

fn names_off(v: &serde_json::Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["required"] == false)
        .map(|x| x["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_default_choice_needs_a_human_quote_after_the_proposal_and_shows_the_reason() {
    let fx = Fx::with_checks();
    fx.human("please keep the checks as they are, thanks");
    // Nothing proposed yet.
    let o = fx.refused(&["checks", "set", "--quote", "keep the checks"]);
    assert!(o.all().contains("no proposal"), "{}", o.all());

    let p = fx.must(&["checks", "propose", OFF, "--json"]).json();
    assert_eq!(p["changed"], false);
    assert!(p["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["name"] == "secret-scan" && x["change"] == "off" && x["reason"].is_string()));
    // The proposal changed nothing.
    let s = fx.must(&["checks", "state", "--json"]).json();
    assert!(names_off(&s, "default").is_empty());

    // The only human message came before the proposal.
    let o = fx.refused(&["checks", "set", "--quote", "keep the checks"]);
    assert!(o.all().contains("human"), "{}", o.all());
    // No quote at all.
    fx.human("yes, switch that one off");
    fx.refused(&["checks", "set"]);
    // A quote that is not in the message.
    fx.refused(&["checks", "set", "--quote", "switch everything off"]);
    // A quote of a question.
    fx.human("Should I switch that one off? Is this right?");
    fx.refused(&["checks", "set", "--quote", "Is this right?"]);
    // Changes that differ from the proposal.
    fx.refused(&[
        "checks",
        "set",
        "accessibility=off:later",
        "--quote",
        "yes, switch that one off",
    ]);

    let o = fx.must(&["checks", "set", "--quote", "yes, switch that one off"]);
    assert!(o.stdout.contains("no secrets can exist"), "{}", o.stdout);
    let s = fx.must(&["checks", "state", "--json"]).json();
    assert_eq!(names_off(&s, "default"), vec!["secret-scan"]);
    let file = std::fs::read_to_string(fx.root.join("factory/checks.json")).unwrap();
    assert!(file.contains("secret-scan"));
    // The message is used: it cannot confirm a second proposal.
    fx.must(&[
        "checks",
        "propose",
        "accessibility=off:not a screen product",
    ]);
    fx.refused(&["checks", "set", "--quote", "yes, switch that one off"]);
}

#[test]
fn a_check_switched_off_needs_a_reason_and_a_known_name() {
    let fx = Fx::with_checks();
    fx.refused(&["checks", "propose", "secret-scan=off:"]);
    fx.refused(&["checks", "propose", "secret-scan=off"]);
    fx.refused(&["checks", "propose", "no-such-check=off:x"]);
    fx.refused(&["checks", "propose", "secret-scan=off:x", "--scope", "run"]);
}

#[test]
fn a_new_run_starts_from_the_default_and_a_run_choice_leaves_the_default_alone() {
    let fx = Fx::with_checks();
    fx.tiny();
    fx.name_every_check("R-1");
    fx.human("yes, test run with simulated approvals");
    fx.must(&[
        "test-mode",
        "grant",
        "--quote",
        "yes, test run with simulated approvals",
    ]);
    // Set the project default before any run.
    fx.must(&["checks", "propose", OFF, "--scope", "default"]);
    fx.human("agreed, secret scan is off for the project");
    fx.must(&["checks", "set", "--quote", "agreed, secret scan is off"]);

    fx.must(&["run", "start"]);
    let log = std::fs::read_to_string(fx.root.join("factory/log/events.jsonl")).unwrap();
    let start = log
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .find(|e| e["kind"] == "run.start")
        .unwrap();
    assert_eq!(
        start["checks_off"]["secret-scan"],
        "no secrets can exist in a docs-only project"
    );
    let st = events::replay(&fx.project()).unwrap();
    let names: Vec<_> = checks::required_in_run(&st, "run-1")
        .iter()
        .map(|c| c.name)
        .collect();
    assert!(!names.contains(&"secret-scan"));
    assert!(names.contains(&"accessibility"));

    // A change for this run only.
    fx.must(&[
        "checks",
        "propose",
        "legal-audit=off:the run changes no code",
        "secret-scan=on",
    ]);
    fx.human("fine, do it for this run only");
    fx.must(&["checks", "set", "--quote", "do it for this run only"]);
    let s = fx.must(&["checks", "state", "--json"]).json();
    assert_eq!(names_off(&s, "run_checks"), vec!["legal-audit"]);
    assert_eq!(names_off(&s, "default"), vec!["secret-scan"]);
    let st = events::replay(&fx.project()).unwrap();
    assert!(checks::required_now(&st)
        .iter()
        .any(|c| c.name == "secret-scan"));
    assert!(!checks::required_now(&st)
        .iter()
        .any(|c| c.name == "legal-audit"));

    // The next run starts from the default again.
    fx.run_checks_all_off();
    fx.must(&["run", "stop"]);
    fx.must(&["run", "start"]);
    let st = events::replay(&fx.project()).unwrap();
    let names: Vec<_> = checks::required_in_run(&st, "run-2")
        .iter()
        .map(|c| c.name)
        .collect();
    assert!(names.contains(&"legal-audit"));
    assert!(!names.contains(&"secret-scan"));
    // The first run keeps its own choice.
    let first: Vec<_> = checks::required_in_run(&st, "run-1")
        .iter()
        .map(|c| c.name)
        .collect();
    assert!(!first.contains(&"legal-audit"));
}

#[test]
fn a_setting_event_without_a_valid_turn_is_ignored_on_replay() {
    let fx = Fx::with_checks();
    fx.must(&["checks", "propose", OFF, "--scope", "default"]);
    let p = fx.project();
    // An agent that writes the event itself, with no human turn behind it.
    events::append(
        &p,
        "checks.set",
        serde_json::json!({"scope":"default","proposal":1,"turn":1,"quote":"x",
            "changes": [{"check":"secret-scan","off":"because"}]}),
    )
    .unwrap();
    let st = events::replay(&p).unwrap();
    assert!(st.checks_default.is_empty());
    assert!(!st.ignored.is_empty());
}

fn start_test_run(fx: &Fx) {
    fx.tiny();
    fx.name_every_check("R-1");
    fx.human("yes, test run with simulated approvals");
    fx.must(&[
        "test-mode",
        "grant",
        "--quote",
        "yes, test run with simulated approvals",
    ]);
    fx.must(&["run", "start"]);
}

#[test]
fn a_proposal_is_confirmed_once_and_only_in_its_own_run() {
    let fx = Fx::with_checks();
    start_test_run(&fx);
    fx.must(&["checks", "propose", OFF]);
    fx.human("yes, switch that one off");
    fx.must(&["checks", "set", "--quote", "yes, switch that one off"]);
    // Already recorded: a later message cannot record it again.
    fx.human("yes, once more please");
    let o = fx.refused(&["checks", "set", "--quote", "yes, once more please"]);
    assert!(o.all().contains("no proposal"), "{}", o.all());
    // A proposal of run-1 cannot be recorded into run-2.
    fx.must(&["checks", "propose", "legal-audit=off:later"]);
    fx.run_checks_all_off();
    fx.must(&["run", "stop"]);
    fx.must(&["run", "start"]);
    fx.human("yes, do the legal one too");
    fx.refused(&["checks", "set", "--quote", "yes, do the legal one too"]);
    let s = fx.must(&["checks", "state", "--json"]).json();
    assert!(names_off(&s, "run_checks")
        .iter()
        .all(|n| n != "legal-audit"));
}

#[test]
fn a_proposal_for_both_shows_the_default_and_the_run() {
    let fx = Fx::with_checks();
    start_test_run(&fx);
    let p = fx
        .must(&["checks", "propose", OFF, "--scope", "both", "--json"])
        .json();
    assert!(p["default_checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["name"] == "secret-scan" && x["reason"].is_string()));
    let o = fx.must(&["checks", "propose", OFF, "--scope", "both"]);
    assert!(o.stdout.contains("project default"), "{}", o.stdout);
}

#[test]
fn the_run_page_shows_the_reason_of_a_switched_off_check() {
    let fx = Fx::with_checks();
    fx.must(&["checks", "propose", OFF, "--scope", "default"]);
    fx.human("agreed, secret scan is off for the project");
    fx.must(&["checks", "set", "--quote", "agreed, secret scan is off"]);
    let v = fx.must(&["view", "run"]).json();
    assert!(v.to_string().contains("no secrets can exist"), "{v}");
}

#[test]
fn a_setting_that_cites_an_older_proposal_than_the_one_answered_is_ignored_on_replay() {
    let fx = Fx::with_checks();
    fx.must(&["checks", "propose", OFF, "--scope", "default"]);
    let a = events::replay(&fx.project()).unwrap().checks_proposals[0].seq;
    fx.must(&[
        "checks",
        "propose",
        "accessibility=on",
        "--scope",
        "default",
    ]);
    fx.human("yes, go ahead with the harmless one");
    let st = events::replay(&fx.project()).unwrap();
    let turn = st.turns.last().unwrap().seq;
    // The agent cites proposal A against the human's answer to proposal B.
    events::append(
        &fx.project(),
        "checks.set",
        serde_json::json!({"scope":"default","proposal":a,"turn":turn,
            "quote":"yes, go ahead with the harmless one",
            "changes": [{"check":"secret-scan","off":"no secrets can exist in a docs-only project"}]}),
    )
    .unwrap();
    let st = events::replay(&fx.project()).unwrap();
    assert!(st.checks_default.is_empty());
    assert!(!st.ignored.is_empty());
}

#[test]
fn the_list_of_checks_works_outside_a_project() {
    let fx = Fx::with_checks();
    let outside = tempfile::TempDir::new().unwrap();
    let o = fx.must_in(outside.path(), &["checks", "list", "--json"]);
    let v = o.json();
    assert_eq!(v["checks"].as_array().unwrap().len(), checks::all().len());
    let o = fx.must_in(outside.path(), &["checks", "list"]);
    assert!(o.stdout.contains("secret-scan"), "{}", o.stdout);
    // The commands that read the settings still need a project.
    let o = fx.bf_in(outside.path(), &["checks", "state"]);
    assert_ne!(o.code, 0, "{}", o.all());
}

#[test]
fn the_mirror_file_is_written_again_from_the_log() {
    let fx = Fx::with_checks();
    fx.must(&["checks", "propose", OFF, "--scope", "default"]);
    fx.human("yes, switch the secret scan off for the project");
    fx.must(&["checks", "set", "--quote", "switch the secret scan off"]);
    let file = fx.root.join("factory").join("checks.json");
    let kept = std::fs::read_to_string(&file).unwrap();
    // Gone, or changed by hand: the command writes what the log says.
    std::fs::remove_file(&file).unwrap();
    assert!(fx.bf(&["doctor"]).all().contains("mirror file is missing"));
    fx.must(&["checks", "mirror"]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), kept);
    std::fs::write(&file, "{\"off\": {}}\n").unwrap();
    fx.must(&["checks", "mirror"]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), kept);
    let o = fx.must(&["doctor"]);
    assert!(o.stdout.contains("check settings: ok"), "{}", o.stdout);
    // It decides nothing: the choice is still the one in the log.
    let s = fx.must(&["checks", "state", "--json"]).json();
    assert_eq!(names_off(&s, "default"), vec!["secret-scan".to_string()]);
}

// ---- R-18: a new intent starts from the default of its space ----

const SPACE_SESSION: &str = "sess-chk";

fn sbf(fx: &Fx, args: &[&str]) -> common::Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SPACE_SESSION)])
}

fn say_as_space_session(fx: &Fx, text: &str) {
    use std::io::Write;
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = serde_json::json!({
        "session_id": SPACE_SESSION,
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
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&tr).unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn make_space(fx: &Fx, name: &str) {
    let words = format!("Make a new space called {name}.");
    say_as_space_session(fx, &words);
    let o = sbf(fx, &["space", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn make_intent(fx: &Fx, space: &str, name: &str) {
    let words = format!("Start the work {name} in space {space}.");
    say_as_space_session(fx, &words);
    let o = sbf(fx, &["--space", space, "intent", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn default_off_of(fx: &Fx, space: &str, intent: &str) -> Vec<String> {
    let o = sbf(fx, &["--space", space, "--intent", intent, "checks", "state", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    names_off(&o.json(), "default")
}

#[test]
fn a_check_off_as_the_default_of_one_space_is_off_for_its_new_intents_only() {
    let fx = Fx::new();
    let first_before = default_off_of(&fx, "default", "first");
    make_space(&fx, "docs");
    make_space(&fx, "ops");
    make_intent(&fx, "docs", "early");
    make_intent(&fx, "docs", "manual");
    // The human changes the default of the space docs, in the intent manual.
    let o = sbf(&fx, &["--space", "docs", "--intent", "manual", "checks", "propose", OFF, "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    say_as_space_session(&fx, "yes, switch that one off for docs");
    let o = sbf(&fx, &["--space", "docs", "--intent", "manual", "checks", "set", "--quote", "switch that one off for docs"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(default_off_of(&fx, "docs", "manual"), vec!["secret-scan".to_string()]);
    // An intent of docs made before the change keeps its own settings.
    assert!(default_off_of(&fx, "docs", "early").is_empty());
    // A new intent of docs starts from the default of its space; one of another space does not.
    make_intent(&fx, "docs", "guide");
    make_intent(&fx, "ops", "runbook");
    assert_eq!(default_off_of(&fx, "docs", "guide"), vec!["secret-scan".to_string()]);
    assert!(default_off_of(&fx, "ops", "runbook").is_empty());
    // The default of docs shows no change in the default space.
    assert_eq!(default_off_of(&fx, "default", "first"), first_before);
    // The setting copied into the new intent is its own: changing the space again changes
    // no intent that exists.
    make_intent(&fx, "docs", "third");
    let o = sbf(&fx, &["--space", "docs", "--intent", "third", "checks", "propose", "secret-scan=on", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    say_as_space_session(&fx, "yes, switch it on again for docs");
    let o = sbf(&fx, &["--space", "docs", "--intent", "third", "checks", "set", "--quote", "switch it on again for docs"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(default_off_of(&fx, "docs", "guide"), vec!["secret-scan".to_string()]);
    make_intent(&fx, "docs", "later");
    assert!(default_off_of(&fx, "docs", "later").is_empty());
}

#[test]
fn a_check_off_for_one_run_and_the_plan_questions_do_not_reach_a_new_intent_of_the_space() {
    let fx = Fx::new();
    make_space(&fx, "docs");
    make_intent(&fx, "docs", "manual");
    let at = ["--space", "docs", "--intent", "manual"];
    let run = |extra: &[&str]| {
        let mut a: Vec<&str> = at.to_vec();
        a.extend_from_slice(extra);
        sbf(&fx, &a)
    };
    say_as_space_session(&fx, "yes, make this a test run with simulated approvals");
    let o = run(&["test-mode", "grant", "--quote", "make this a test run with simulated approvals"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = run(&["run", "start"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // The two plan questions wait in this intent.
    let o = run(&["checks", "wave", "propose", "none"]);
    assert_eq!(o.code, 0, "{}", o.all());
    say_as_space_session(&fx, "No wave checks for this run.");
    let o = run(&["checks", "wave", "set", "--quote", "No wave checks"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // A check switched off for this run only.
    let o = run(&["checks", "propose", "legal-audit=off:the run changes no code", "--scope", "run", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    say_as_space_session(&fx, "fine, do it for this run only");
    let o = run(&["checks", "set", "--quote", "do it for this run only"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // A new intent of the same space has the check on and the questions still unanswered.
    make_intent(&fx, "docs", "guide");
    // The answer given in manual answers nothing here: no proposal waits in this intent.
    say_as_space_session(&fx, "No wave checks for this run either.");
    let o = sbf(&fx, &["--space", "docs", "--intent", "guide", "checks", "wave", "set", "--quote", "No wave checks"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!default_off_of(&fx, "docs", "guide").contains(&"legal-audit".to_string()));
    let s = sbf(&fx, &["--space", "docs", "--intent", "guide", "checks", "state", "--json"]).json();
    assert!(!names_off(&s, "checks").contains(&"legal-audit".to_string()));
}

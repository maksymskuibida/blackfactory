//! The human asks for a check of an open checkpoint to run again (`bf checkpoint check <K> --rerun <X-ids>
//! --person-asked --quote "..."`), and findings the human accepted give the checkpoint review its receipt. A
//! checkpoint whose required check no one can settle gets one human directive that names the ways out.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// One unit, one checkpoint listing a command check (X-2), the review (X-3) and the `extra` agent checks
/// `(id, named)`. The unit lands; nothing of the checkpoint has run yet.
fn project(fx: &Fx, extra: &[(&str, &str)]) {
    project_with(fx, extra, false, true);
}

/// Named checks a command proves; any other extra is an agent check.
const COMMAND_NAMED: [&str; 1] = ["secret-scan"];

/// `project`, with the checkpoint stopping for the human (`stop`), and with the unit started and landed
/// only when `land` is set.
fn project_with(fx: &Fx, extra: &[(&str, &str)], stop: bool, land: bool) {
    let mut ids = vec!["\"X-2\"".to_string(), "\"X-3\"".to_string()];
    let mut recs: Vec<(&str, String)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
    ];
    for (id, named) in extra {
        ids.push(format!("\"{id}\""));
        // `human` stands for a check that only the human's gate settles.
        if *named == "human" {
            recs.push(("check", format!("id=\"{id}\"\nkind=\"check\"\ntitle=\"look\"\nhow=\"human\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n")));
            continue;
        }
        if COMMAND_NAMED.contains(named) {
            recs.push(("check", format!("id=\"{id}\"\nkind=\"check\"\ntitle=\"{named}\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"{named}\"\n")));
            continue;
        }
        recs.push(("check", format!("id=\"{id}\"\nkind=\"check\"\ntitle=\"{named}\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"{named}\"\n")));
    }
    let stop_line = if stop { "stop=true\n" } else { "" };
    recs.push(("checkpoint", format!("id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\n{stop_line}title=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[{}]\n", ids.join(","))));
    for (k, t) in recs {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
    let mut propose = vec![
        "checks",
        "propose",
        "checkpoint-review=on",
        "idea-review=off:the test does not exercise it",
        "requirements-review=off:the test does not exercise it",
        "architecture-review=off:the test does not exercise it",
        "plan-review=off:the test does not exercise it",
    ];
    // The audits the test does not list are off, so the close asks only for what the checkpoint lists.
    for (name, on, off) in [
        ("security-audit", "security-audit=on", "security-audit=off:the test does not exercise it"),
        ("legal-audit", "legal-audit=on", "legal-audit=off:the test does not exercise it"),
        (
            "built-uiux-verification",
            "built-uiux-verification=on",
            "built-uiux-verification=off:the test does not exercise it",
        ),
    ] {
        propose.push(if extra.iter().any(|(_, n)| *n == name) { on } else { off });
    }
    let named_on: Vec<String> = extra
        .iter()
        .filter(|(_, n)| COMMAND_NAMED.contains(n))
        .map(|(_, n)| format!("{n}=on"))
        .collect();
    propose.extend(named_on.iter().map(|x| x.as_str()));
    propose.extend(["--scope", "default"]);
    fx.must(&propose);
    fx.human("Yes, the checkpoint review is on.");
    fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    if !land {
        return;
    }
    let wc = PathBuf::from(
        fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
            .as_str()
            .unwrap(),
    );
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/a.txt"), "from the unit\n").unwrap();
    fx.must_in(&wc, &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt"]);
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
}

fn areas() -> Value {
    json!([{"area": "the close rule", "how": "read"}])
}

fn finding(title: &str, severity: &str) -> Value {
    json!({"title": title, "severity": severity, "where": "src/a.txt:1", "action": "change it"})
}

/// Opens a review round, runs the command check in the reviewer's copy and reports `findings`.
fn review(fx: &Fx, findings: Value) -> Out {
    fx.must(&["brief", "K-1", "--role", "reviewer"]);
    let copy = fx.work("K-1-review");
    // The reviewer runs the command check once per content; a repeat is stated.
    let first = fx.bf_in(&copy, &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
    if first.code != 0 {
        assert!(first.all().contains("--attempt"), "{}", first.all());
    }
    fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": areas(), "findings": findings}).to_string(),
    )
}

fn audit(fx: &Fx, role: &str, check: &str, findings: Value) -> Out {
    fx.must(&["brief", "K-1", "--role", role, "--check", check]);
    fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", role, "--check", check, "--result", "findings", "--findings", "-", "--json"],
        &json!({"areas": areas(), "findings": findings}).to_string(),
    )
}

fn next(fx: &Fx) -> Value {
    fx.must(&["next", "--json"]).json()
}

fn directive(fx: &Fx, action: &str) -> Option<Value> {
    next(fx)["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["action"] == action)
        .cloned()
}

fn status(fx: &Fx) -> Value {
    fx.must(&["status", "--json"]).json()
}

fn reviews(fx: &Fx) -> u64 {
    status(fx)["checkpoint_reviews"][0]["reviews"].as_u64().unwrap()
}

/// The engine's receipts for a check (`attach`), in file order.
fn receipts_of(fx: &Fx, check: &str) -> Vec<Value> {
    let mut paths: Vec<PathBuf> = fs::read_dir(fx.root.join("factory/receipts"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("toml"))
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|p| toml::from_str::<Value>(&fs::read_to_string(p).unwrap_or_default()).ok())
        .filter(|v| v["check"] == check && v["type"] == "attach")
        .collect()
}

/// The human asks in a new message, and the conductor passes their words on.
fn rerun(fx: &Fx, ids: &str, words: &str) -> Out {
    fx.human(words);
    fx.bf(&["checkpoint", "check", "K-1", "--rerun", ids, "--person-asked", "--quote", words])
}

#[test]
fn an_accepted_medium_review_finding_gives_the_review_its_receipt_and_the_close_passes() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 1");
    project(&fx, &[]);
    let o = review(&fx, json!([finding("a gap", "medium")]));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(receipts_of(&fx, "X-3").is_empty());
    fx.human("I accept r1.1, it is fine as it is.");
    fx.must(&["checkpoint", "finding", "K-1", "--accept", "r1.1", "--reason", "the human gave this reason for the accept", "--quote", "I accept r1.1"]);
    let r = receipts_of(&fx, "X-3");
    assert_eq!(r.len(), 1, "{r:?}");
    let says = r[0]["reason"].as_str().unwrap();
    assert!(says.contains("ended") && says.contains("r1.1"), "{says}");
    assert_eq!(
        directive(&fx, "close-checkpoint").map(|d| d["checkpoint"].clone()),
        Some(json!("K-1"))
    );
    fx.must(&["checkpoint", "close", "K-1"]);
}

#[test]
fn a_log_of_an_older_engine_with_no_review_receipt_heals_at_close() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 1");
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([finding("a gap", "medium")])).code, 0);
    // The accept as an older engine logged it: the settle event, and no receipt after it.
    fx.human("I accept r1.1 as it is.");
    let p = fx.project();
    let st = bf::events::replay(&p).unwrap();
    let turn = st.turns.last().unwrap().seq;
    bf::events::append(
        &p,
        "checkpoint.finding.settle",
        json!({"checkpoint": "K-1", "ids": [{"round": 1, "index": 1}], "fate": "accepted", "reason": "",
               "turn": turn, "quote": "I accept r1.1 as it is."}),
    )
    .unwrap();
    assert!(receipts_of(&fx, "X-3").is_empty());
    fx.must(&["checkpoint", "close", "K-1"]);
    assert_eq!(receipts_of(&fx, "X-3").len(), 1);
}

#[test]
fn a_person_asked_review_runs_again_after_it_passed_and_does_not_count() {
    let fx = Fx::new();
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([])).code, 0);
    assert_eq!(reviews(&fx), 1);
    assert!(directive(&fx, "close-checkpoint").is_some());
    let o = rerun(&fx, "X-3", "Please run the review again.");
    assert_eq!(o.code, 0, "{}", o.all());
    // The earlier round and its receipt no longer settle the review: the close refuses and names the review.
    let d = directive(&fx, "review-checkpoint").expect("the review is offered again");
    assert_eq!(d["review_kind"], "person_asked", "{d}");
    assert_eq!(d["person_asked"]["quote"], "Please run the review again.", "{d}");
    let c = fx.refused(&["checkpoint", "close", "K-1"]);
    assert!(c.stderr.contains("checkpoint review"), "{}", c.stderr);
    let st = status(&fx);
    assert_eq!(st["check_reruns"][0]["state"], "waiting", "{st}");
    assert!(fx.must(&["status"]).stdout.contains("Please run the review again."));
    assert_eq!(review(&fx, json!([])).code, 0);
    assert_eq!(reviews(&fx), 1, "the asked round does not count against the limit");
    assert_eq!(status(&fx)["check_reruns"][0]["state"], "ran");
    assert_eq!(receipts_of(&fx, "X-3").len(), 2);
    let closed = fx.must(&["checkpoint", "close", "K-1"]);
    assert!(closed.stdout.contains("Please run the review again."), "{}", closed.stdout);
}

#[test]
fn a_person_asked_review_at_the_limit_is_given_and_never_parks() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 1");
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([])).code, 0);
    assert_eq!(reviews(&fx), 1);
    assert_eq!(rerun(&fx, "X-3", "Run the review once more.").code, 0);
    assert!(directive(&fx, "review-checkpoint").is_some());
    let o = review(&fx, json!([finding("a new gap", "medium")]));
    assert_eq!(o.code, 0, "{}", o.all());
    let st = status(&fx);
    assert_eq!(st["checkpoint_reviews"][0]["parked"], false, "{st}");
    assert_eq!(st["checkpoint_reviews"][0]["reviews"], 1, "{st}");
    // Its finding is handled as any other: a fix opens for it.
    assert!(st["checkpoint_fix"].is_object(), "{st}");
}

#[test]
fn a_person_asked_review_of_a_parked_checkpoint_is_given() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 1");
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([finding("a gap", "medium")])).code, 0);
    assert!(directive(&fx, "decide-checkpoint-review").is_some());
    assert_eq!(rerun(&fx, "X-3", "Review it again, please.").code, 0);
    assert!(directive(&fx, "decide-checkpoint-review").is_none());
    let d = directive(&fx, "review-checkpoint").expect("the asked review is offered while parked");
    assert_eq!(d["review_kind"], "person_asked", "{d}");
    assert_eq!(review(&fx, json!([])).code, 0);
    assert_eq!(reviews(&fx), 1);
    // The finding of the first round is still open and still the human's: findings are handled as before.
    assert!(directive(&fx, "decide-checkpoint-review").is_some());
    fx.human("I accept r1.1.");
    fx.must(&["checkpoint", "finding", "K-1", "--accept", "r1.1", "--reason", "the human gave this reason for the accept", "--quote", "I accept r1.1."]);
    fx.must(&["checkpoint", "close", "K-1"]);
}

#[test]
fn a_person_asked_audit_runs_again_after_it_reported() {
    let fx = Fx::new();
    project(&fx, &[("X-4", "security-audit")]);
    assert_eq!(review(&fx, json!([])).code, 0);
    let o = audit(&fx, "security-auditor", "X-4", json!([]));
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(receipts_of(&fx, "X-4").len(), 1);
    assert!(directive(&fx, "audit-checkpoint").is_none());
    assert_eq!(rerun(&fx, "X-4", "Audit the security again.").code, 0);
    let d = directive(&fx, "audit-checkpoint").expect("the audit is offered again");
    assert_eq!(d["check"], "X-4");
    assert_eq!(d["person_asked"]["quote"], "Audit the security again.", "{d}");
    assert!(fx.refused(&["checkpoint", "close", "K-1"]).code != 0);
    let o = audit(&fx, "security-auditor", "X-4", json!([]));
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(receipts_of(&fx, "X-4").len(), 2);
    fx.must(&["checkpoint", "close", "K-1"]);
}

#[test]
fn a_uiux_check_with_missing_coverage_is_a_dead_end_that_a_person_asked_round_ends() {
    let fx = Fx::new();
    project(&fx, &[("X-6", "built-uiux-verification")]);
    assert_eq!(review(&fx, json!([])).code, 0);
    // The audit reports clean while the journey's step has no outcome: no receipt, and no round is due.
    let o = audit(&fx, "uiux-verifier", "X-6", json!([]));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(receipts_of(&fx, "X-6").is_empty());
    let n = next(&fx);
    for d in n["directives"].as_array().unwrap() {
        if d["action"] == "run-checkpoint-checks" {
            let names: Vec<&str> = d["checks"].as_array().unwrap().iter().filter_map(|c| c.as_str()).collect();
            assert!(!names.contains(&"X-6") && !names.contains(&"X-3"), "{d}");
        }
    }
    let d = directive(&fx, "decide-check").expect("one human directive names the dead end");
    assert_eq!(d["role"], "human", "{d}");
    assert!(d["rerun_command"].as_str().unwrap().contains("--rerun X-6 --person-asked"), "{d}");
    let steps: Vec<&str> = d["steps"].as_array().unwrap().iter().filter_map(|x| x.as_str()).collect();
    assert!(steps[0].contains("--person-asked"), "{steps:?}");
    assert!(steps.iter().any(|x| x.contains("built-uiux-verification=off")), "{steps:?}");
    // The close names the person-asked run again as its first step.
    let c = fx.refused(&["checkpoint", "close", "K-1"]);
    let first = c.stderr.lines().find(|l| l.contains("--person-asked")).unwrap_or("");
    assert!(!first.is_empty(), "{}", c.stderr);
    // The human asks; the verifier records the step; the new round completes the coverage.
    assert_eq!(rerun(&fx, "X-6", "Verify the UI again.").code, 0);
    let d = directive(&fx, "audit-checkpoint").expect("the UI/UX audit is offered again");
    assert_eq!(d["check"], "X-6");
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("seen.txt");
    fs::write(&f, "what was seen\n").unwrap();
    fx.must_in(
        &fx.work("K-1"),
        &["evidence", "attach", "X-6", f.to_str().unwrap(), "--outcome", "met", "--says", "J-1 step 1: the page opens"],
    );
    let o = audit(&fx, "uiux-verifier", "X-6", json!([]));
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(receipts_of(&fx, "X-6").len(), 1);
    fx.must(&["checkpoint", "close", "K-1"]);
}

#[test]
fn a_person_asked_command_check_runs_again_after_it_passed() {
    let fx = Fx::new();
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([])).code, 0);
    assert!(directive(&fx, "close-checkpoint").is_some());
    assert_eq!(rerun(&fx, "X-2", "Run the file check again.").code, 0);
    let d = directive(&fx, "run-checkpoint-checks").expect("the verifier runs it again");
    assert_eq!(d["checks"], json!(["X-2"]), "{d}");
    assert_eq!(d["person_asked"][0]["quote"], "Run the file check again.", "{d}");
    assert!(fx.refused(&["checkpoint", "close", "K-1"]).code != 0);
    fx.must_in(
        &fx.work("K-1"),
        &["evidence", "run", "X-2", "--attempt", "2", "--reason", "the human asked for it to run again", "--", "test", "-f", "src/a.txt"],
    );
    assert!(directive(&fx, "run-checkpoint-checks").is_none());
    fx.must(&["checkpoint", "close", "K-1"]);
}

#[test]
fn the_words_are_taken_once_and_the_request_needs_a_human_message_and_the_flag() {
    let fx = Fx::new();
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([])).code, 0);
    // No message of the human holds the words.
    let o = fx.refused(&["checkpoint", "check", "K-1", "--rerun", "X-3", "--person-asked", "--quote", "Run it again."]);
    assert_ne!(o.code, 0);
    // Without the flag the engine does not take it.
    fx.human("Run it again.");
    let o = fx.refused(&["checkpoint", "check", "K-1", "--rerun", "X-3", "--quote", "Run it again."]);
    assert!(o.stderr.contains("--person-asked"), "{}", o.stderr);
    fx.must(&["checkpoint", "check", "K-1", "--rerun", "X-3", "--person-asked", "--quote", "Run it again."]);
    // The same message asks once.
    let o = fx.refused(&["checkpoint", "check", "K-1", "--rerun", "X-3", "--person-asked", "--quote", "Run it again."]);
    assert_ne!(o.code, 0);
    // A new message asks again, with no limit, even before the first request ran.
    assert_eq!(rerun(&fx, "X-3", "And once more after that.").code, 0);
    assert_eq!(status(&fx)["check_reruns"].as_array().unwrap().len(), 2);
}

#[test]
fn a_check_only_the_human_gate_settles_has_nothing_to_run() {
    let fx = Fx::new();
    project(&fx, &[("X-8", "human")]);
    let o = rerun(&fx, "X-8", "Run X-8 again.");
    assert_ne!(o.code, 0);
    assert!(o.stderr.contains("checkpoint-step gate"), "{}", o.stderr);
    let o = rerun(&fx, "X-9", "Run X-9 again.");
    assert!(o.stderr.contains("X-9 is not a check that K-1 lists"), "{}", o.stderr);
}

/// The human switches the named check `name` on or off for the run, in their own words.
fn switch(fx: &Fx, name: &str, on: bool, words: &str) {
    let change = if on {
        format!("{name}=on")
    } else {
        format!("{name}=off:the human switched it off")
    };
    fx.must(&["checks", "propose", "--scope", "run", &change]);
    fx.human(words);
    fx.must(&["checks", "set", "--quote", words]);
}

fn appended_older_accept(fx: &Fx, words: &str) {
    fx.human(words);
    let p = fx.project();
    let st = bf::events::replay(&p).unwrap();
    let turn = st.turns.last().unwrap().seq;
    bf::events::append(
        &p,
        "checkpoint.finding.settle",
        json!({"checkpoint": "K-1", "ids": [{"round": 1, "index": 1}], "fate": "accepted", "reason": "",
               "turn": turn, "quote": words}),
    )
    .unwrap();
}

#[test]
fn a_log_of_an_older_engine_with_no_review_receipt_heals_at_bf_next() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 1");
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([finding("a gap", "medium")])).code, 0);
    appended_older_accept(&fx, "I accept r1.1 as it stands.");
    assert!(receipts_of(&fx, "X-3").is_empty());
    assert!(directive(&fx, "close-checkpoint").is_some());
    assert_eq!(receipts_of(&fx, "X-3").len(), 1);
    // A second look writes nothing more.
    next(&fx);
    assert_eq!(receipts_of(&fx, "X-3").len(), 1);
}

#[test]
fn no_receipt_heals_from_a_round_before_a_request_or_with_a_blocking_finding_open() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 1");
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([finding("a gap", "medium")])).code, 0);
    // The blocking finding is open: neither `bf next` nor the close writes the receipt.
    next(&fx);
    assert_ne!(fx.bf(&["checkpoint", "close", "K-1"]).code, 0);
    assert!(receipts_of(&fx, "X-3").is_empty());
    // The human asks for the review again, then ends the finding of the round before the request.
    assert_eq!(rerun(&fx, "X-3", "Review it again first.").code, 0);
    fx.human("I accept r1.1.");
    fx.must(&["checkpoint", "finding", "K-1", "--accept", "r1.1", "--reason", "the human gave this reason for the accept", "--quote", "I accept r1.1."]);
    assert!(directive(&fx, "review-checkpoint").is_some());
    assert_ne!(fx.bf(&["checkpoint", "close", "K-1"]).code, 0);
    assert!(receipts_of(&fx, "X-3").is_empty(), "a round before the request settles nothing");
}

#[test]
fn a_request_for_a_check_switched_off_never_holds_the_close_and_applies_once_it_is_on() {
    let fx = Fx::new();
    project(&fx, &[("X-5", "secret-scan")]);
    // The reviewer runs both command checks in its copy, then reports clean.
    fx.must(&["brief", "K-1", "--role", "reviewer"]);
    let copy = fx.work("K-1-review");
    for x in ["X-2", "X-5"] {
        fx.must_in(&copy, &["evidence", "run", x, "--", "test", "-f", "src/a.txt"]);
    }
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": areas(), "findings": []}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(directive(&fx, "close-checkpoint").is_some());
    assert_eq!(rerun(&fx, "X-5", "Run the secret scan again.").code, 0);
    let d = directive(&fx, "run-checkpoint-checks").expect("the verifier runs it again");
    assert_eq!(d["checks"], json!(["X-5"]), "{d}");
    assert!(fx.refused(&["checkpoint", "close", "K-1"]).stderr.contains("X-5"));
    // Switched off, the request holds nothing: `bf next` and the close agree.
    switch(&fx, "secret-scan", false, "Switch the secret scan off for this run.");
    assert!(directive(&fx, "run-checkpoint-checks").is_none());
    assert!(directive(&fx, "close-checkpoint").is_some());
    let st = status(&fx);
    assert_eq!(st["check_reruns"][0]["state"], "off", "{st}");
    assert!(st["check_reruns"][0]["off"][0].as_str().unwrap().contains("secret-scan=on"), "{st}");
    // Switched on again, the request applies again.
    switch(&fx, "secret-scan", true, "Switch the secret scan back on.");
    let d = directive(&fx, "run-checkpoint-checks").expect("the request applies again");
    assert_eq!(d["checks"], json!(["X-5"]), "{d}");
    assert!(fx.refused(&["checkpoint", "close", "K-1"]).code != 0);
    fx.must_in(
        &fx.work("K-1"),
        &["evidence", "run", "X-5", "--attempt", "2", "--reason", "the human asked for it to run again", "--", "test", "-f", "src/a.txt"],
    );
    fx.must(&["checkpoint", "close", "K-1"]);
}

#[test]
fn a_request_while_a_round_of_the_same_check_is_open_applies_after_that_round() {
    let fx = Fx::new();
    project(&fx, &[]);
    fx.must(&["brief", "K-1", "--role", "reviewer"]);
    // The round is open when the human asks: the request is taken.
    assert_eq!(rerun(&fx, "X-3", "Review it again after this round.").code, 0);
    let copy = fx.work("K-1-review");
    fx.must_in(&copy, &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": areas(), "findings": []}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // That round settles nothing; the asked round follows.
    assert!(receipts_of(&fx, "X-3").is_empty());
    let d = directive(&fx, "review-checkpoint").expect("the asked round follows");
    assert_eq!(d["review_kind"], "person_asked", "{d}");
    assert_eq!(review(&fx, json!([])).code, 0);
    assert_eq!(receipts_of(&fx, "X-3").len(), 1);
    fx.must(&["checkpoint", "close", "K-1"]);
}

#[test]
fn a_request_while_a_fix_is_open_is_taken_and_says_it_applies_when_the_fix_ends() {
    let fx = Fx::new();
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([finding("a gap", "medium")])).code, 0);
    assert!(status(&fx)["checkpoint_fix"].is_object());
    let o = rerun(&fx, "X-3", "Review it again once the fix is in.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("a fix of K-1 is open"), "{}", o.stdout);
    assert_eq!(status(&fx)["check_reruns"].as_array().unwrap().len(), 1);
}

#[test]
fn the_same_log_replays_to_the_same_requests() {
    let fx = Fx::new();
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([])).code, 0);
    assert_eq!(rerun(&fx, "X-3", "Run the review again.").code, 0);
    assert_eq!(rerun(&fx, "X-2", "And the file check.").code, 0);
    let p = fx.project();
    let a = bf::events::replay(&p).unwrap();
    let b = bf::events::replay(&p).unwrap();
    assert_eq!(a.ck_reruns.len(), 2);
    assert_eq!(format!("{:?}", a.ck_reruns), format!("{:?}", b.ck_reruns));
    assert_eq!(a.ignored, b.ignored);
    assert_eq!(status(&fx)["check_reruns"], status(&fx)["check_reruns"]);
}

#[test]
fn a_log_from_before_requests_replays_with_none() {
    let p = crate::old_project::OldProject::copy();
    let o = p.run(&["status", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["check_reruns"], json!([]));
    let n = p.run(&["next", "--json"]);
    assert_eq!(n.code, 0, "{}", n.all());
    assert!(!n.stdout.contains("person_asked"), "{}", n.stdout);
}

#[test]
fn a_design_stage_check_is_settled_at_its_stage_and_is_refused() {
    let fx = Fx::new();
    project(&fx, &[("X-7", "plan-review")]);
    let o = rerun(&fx, "X-7", "Run the plan review again.");
    assert_ne!(o.code, 0);
    assert!(o.stderr.contains("design stage"), "{}", o.stderr);
}

#[test]
fn a_request_before_the_checkpoint_has_a_working_copy_records_nothing_and_keeps_the_words() {
    let fx = Fx::new();
    project_with(&fx, &[], false, false);
    let o = rerun(&fx, "X-3", "Run the review again when it can.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("no working copy yet"), "{}", o.stdout);
    assert_eq!(status(&fx)["check_reruns"], json!([]));
    // The human's words stay unused.
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st
        .turns
        .iter()
        .filter(|t| t.text.contains("Run the review again when it can."))
        .all(|t| !t.used));
}

#[test]
fn a_later_request_for_the_same_check_shows_the_earlier_one_as_replaced() {
    let fx = Fx::new();
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([])).code, 0);
    assert_eq!(rerun(&fx, "X-3", "Run the review again.").code, 0);
    assert_eq!(rerun(&fx, "X-3", "Run it again, with fresh eyes.").code, 0);
    assert_eq!(review(&fx, json!([])).code, 0);
    let st = status(&fx);
    assert_eq!(st["check_reruns"][0]["state"], "replaced", "{st}");
    assert_eq!(st["check_reruns"][1]["state"], "ran", "{st}");
}

#[test]
fn a_dead_end_on_a_checkpoint_that_stops_keeps_its_gate_offered() {
    let fx = Fx::new();
    project_with(&fx, &[("X-6", "built-uiux-verification")], true, true);
    assert_eq!(review(&fx, json!([])).code, 0);
    let o = audit(&fx, "uiux-verifier", "X-6", json!([]));
    assert_eq!(o.code, 0, "{}", o.all());
    let n = next(&fx);
    let actions: Vec<&str> = n["directives"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["action"].as_str())
        .collect();
    assert!(actions.contains(&"decide-check"), "{n}");
    assert!(actions.contains(&"open-gate") || actions.contains(&"decide-gate"), "{n}");
}

#[test]
fn a_checkpoint_closes_when_the_check_asked_for_is_switched_off() {
    let fx = Fx::new();
    project(&fx, &[("X-5", "secret-scan")]);
    fx.must(&["brief", "K-1", "--role", "reviewer"]);
    let copy = fx.work("K-1-review");
    for x in ["X-2", "X-5"] {
        fx.must_in(&copy, &["evidence", "run", x, "--", "test", "-f", "src/a.txt"]);
    }
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": areas(), "findings": []}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(rerun(&fx, "X-5", "Run the secret scan again.").code, 0);
    switch(&fx, "secret-scan", false, "Switch the secret scan off for this run.");
    assert!(directive(&fx, "close-checkpoint").is_some());
    fx.must(&["checkpoint", "close", "K-1"]);
}

#[test]
fn a_design_stage_review_the_close_does_not_need_is_not_offered_to_the_verifier() {
    let fx = Fx::new();
    // The checkpoint lists a design-stage review that is on and has no receipt at the checkpoint's content.
    project(&fx, &[("X-7", "plan-review")]);
    switch(&fx, "plan-review", true, "Switch the plan review on.");
    assert_eq!(review(&fx, json!([])).code, 0);
    assert!(receipts_of(&fx, "X-7").is_empty());
    let n = next(&fx);
    assert!(
        !n["directives"].as_array().unwrap().iter().any(|d| d["action"] == "run-checkpoint-checks"),
        "{n}"
    );
    assert!(directive(&fx, "close-checkpoint").is_some(), "{n}");
    fx.must(&["checkpoint", "close", "K-1"]);
}

/// The human skips checks in a new message, and the conductor passes their words on.
fn skip(fx: &Fx, ids: &str, words: &str) -> Out {
    fx.human(words);
    fx.bf(&["checkpoint", "check", "K-1", "--skip", ids, "--quote", words])
}

#[test]
fn a_skipped_command_check_is_not_run_not_offered_and_listed_at_the_close() {
    let fx = Fx::new();
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([])).code, 0);
    let o = skip(&fx, "X-2", "Skip the file check, it proves nothing new.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("X-2 skipped"), "{}", o.stdout);
    assert!(directive(&fx, "run-checkpoint-checks").is_none());
    let closed = fx.must(&["checkpoint", "close", "K-1"]);
    assert!(
        closed.stdout.contains("skipped by the human, not run: X-2")
            && closed.stdout.contains("Skip the file check, it proves nothing new."),
        "{}",
        closed.stdout
    );
    fx.must(&["log", "--verify"]);
}

#[test]
fn a_skip_holds_when_the_check_passed_or_failed_and_at_any_content() {
    let fx = Fx::new();
    project(&fx, &[]);
    // A failed run of X-2 puts it in the verifier's hands; the skip ends that at once.
    fx.bf_in(&fx.work("K-1"), &["evidence", "run", "X-2", "--", "false"]);
    assert_eq!(skip(&fx, "X-2", "Skip X-2 whatever it says.").code, 0);
    assert!(directive(&fx, "run-checkpoint-checks").is_none());
    assert!(directive(&fx, "decide-check").is_none());
    // The content of the checkpoint changes: the skip still holds.
    fs::write(fx.work("K-1").join("src/b.txt"), "more\n").unwrap();
    assert!(directive(&fx, "run-checkpoint-checks").is_none());
}

#[test]
fn a_later_request_to_run_a_skipped_check_again_ends_the_skip() {
    let fx = Fx::new();
    project(&fx, &[]);
    assert_eq!(review(&fx, json!([])).code, 0);
    assert_eq!(rerun(&fx, "X-2", "Run X-2 again.").code, 0);
    assert!(directive(&fx, "run-checkpoint-checks").is_some());
    // A skip after the request settles it: nothing is offered and the close does not wait.
    assert_eq!(skip(&fx, "X-2", "Skip X-2.").code, 0);
    assert!(directive(&fx, "run-checkpoint-checks").is_none());
    assert!(directive(&fx, "close-checkpoint").is_some());
    assert_eq!(rerun(&fx, "X-2", "Actually run X-2 again.").code, 0);
    let d = directive(&fx, "run-checkpoint-checks").expect("the check is offered again");
    assert_eq!(d["checks"], json!(["X-2"]), "{d}");
}

#[test]
fn a_skip_needs_the_words_of_a_new_message_and_a_check_the_checkpoint_lists() {
    let fx = Fx::new();
    project(&fx, &[("X-8", "human")]);
    // No message of the human holds the words.
    let o = fx.refused(&["checkpoint", "check", "K-1", "--skip", "X-2", "--quote", "Skip it."]);
    assert_ne!(o.code, 0);
    assert_eq!(skip(&fx, "X-2", "Skip it.").code, 0);
    // The same message asks once.
    let o = fx.refused(&["checkpoint", "check", "K-1", "--skip", "X-2", "--quote", "Skip it."]);
    assert_ne!(o.code, 0);
    let o = skip(&fx, "X-9", "Skip X-9 too.");
    assert!(o.stderr.contains("X-9 is not a check that K-1 lists"), "{}", o.stderr);
    let o = skip(&fx, "X-8", "Skip the look too.");
    assert!(o.stderr.contains("checkpoint-step gate"), "{}", o.stderr);
    let o = skip(&fx, "X-3", "Skip the review too.");
    assert!(o.stderr.contains("checkpoint review"), "{}", o.stderr);
    let o = skip(&fx, "", "Skip nothing.");
    assert!(o.stderr.contains("no check was named"), "{}", o.stderr);
}

#[test]
fn a_skip_before_the_checkpoint_has_a_working_copy_records_nothing_and_keeps_the_words() {
    let fx = Fx::new();
    project_with(&fx, &[], false, false);
    let o = skip(&fx, "X-2", "Skip the file check.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("no working copy yet"), "{}", o.stdout);
    let log = fs::read_to_string(fx.project().log_path()).unwrap();
    assert!(!log.contains("checkpoint.check.human_skip"), "nothing is recorded");
}

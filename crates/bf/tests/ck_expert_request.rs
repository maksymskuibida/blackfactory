//! U-108 (D-117, A-43): the reviewer of a checkpoint asks for a security audit in its report. The ask is an
//! entry of the report with `asks = "security"`: kept on the round, no finding, no fix; it holds the review's
//! pass until an audit round of the source `security-ask` has reported on that content, and that round's
//! findings are review findings of the checkpoint.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// One unit, one checkpoint listing a command check, the review (X-3), a security audit (X-4), a legal audit
/// (X-5) and the `extra` agent checks `(id, named)`.
fn project(fx: &Fx, extra: &[(&str, &str)]) {
    let mut ids = vec!["X-2", "X-3", "X-4", "X-5"]
        .into_iter()
        .map(|x| format!("\"{x}\""))
        .collect::<Vec<_>>();
    let mut recs: Vec<(&str, String)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
        ("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"security\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"security-audit\"\n".to_string()),
        ("check", "id=\"X-5\"\nkind=\"check\"\ntitle=\"legal\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"legal-audit\"\n".to_string()),
    ];
    for (id, named) in extra {
        ids.push(format!("\"{id}\""));
        recs.push(("check", format!("id=\"{id}\"\nkind=\"check\"\ntitle=\"{named}\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"{named}\"\n")));
    }
    recs.push(("checkpoint", format!("id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[{}]\n", ids.join(","))));
    for (k, t) in recs {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
    fx.must(&[
        "checks",
        "propose",
        "checkpoint-review=on", "idea-review=off:the test does not exercise it", "requirements-review=off:the test does not exercise it", "architecture-review=off:the test does not exercise it", "plan-review=off:the test does not exercise it",
        "--scope",
        "default",
    ]);
    fx.human("Yes, the checkpoint review is on.");
    fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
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

fn ask() -> Value {
    json!({"title": "Look at the key handling", "text": "The unit reads a secret from the environment.", "asks": "security"})
}

/// The checkpoint review runs and reports `findings` (its copy runs the checkpoint's command check once).
fn review(fx: &Fx, findings: Value) -> Out {
    let o = fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    assert!(o.json()["path"].is_string());
    fx.bf_in(&fx.work("K-1-review"), &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
    fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": areas(), "findings": findings}).to_string(),
    )
}

fn audit_brief(fx: &Fx, role: &str, check: &str) -> Out {
    fx.bf(&["brief", "K-1", "--role", role, "--check", check, "--json"])
}

fn audit_report(fx: &Fx, role: &str, check: &str, body: Value) -> Out {
    fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", role, "--check", check, "--result", "findings", "--findings", "-", "--json"],
        &body.to_string(),
    )
}

fn status(fx: &Fx) -> Value {
    fx.must(&["status", "--json"]).json()["checkpoint_reviews"][0].clone()
}

fn rounds(fx: &Fx) -> Vec<Value> {
    status(fx)["rounds"].as_array().cloned().unwrap_or_default()
}

fn directives(fx: &Fx) -> Vec<Value> {
    fx.must(&["next", "--json"]).json()["directives"].as_array().cloned().unwrap_or_default()
}

fn audits(fx: &Fx) -> Vec<String> {
    directives(fx)
        .iter()
        .filter(|d| d["action"] == "audit-checkpoint")
        .map(|d| d["check"].as_str().unwrap_or("").to_string())
        .collect()
}

fn actions(fx: &Fx) -> Vec<String> {
    directives(fx).iter().filter_map(|d| d["action"].as_str().map(String::from)).collect()
}

fn log_text(fx: &Fx) -> String {
    fs::read_to_string(fx.root.join("factory/log/events.jsonl")).unwrap()
}

/// The review asks, with nothing else.
fn asked(fx: &Fx) {
    project(fx, &[]);
    let o = review(fx, json!([ask()]));
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn an_ask_only_review_opens_no_fix_and_offers_the_ask_audit_alone() {
    let fx = Fx::new();
    asked(&fx);
    let rs = rounds(&fx);
    assert_eq!(rs[0]["asks"].as_array().unwrap().len(), 1, "{rs:?}");
    assert_eq!(rs[0]["findings"], 0, "{rs:?}");
    assert!(!log_text(&fx).contains("checkpoint.fix.open"));
    assert!(!actions(&fx).iter().any(|a| a == "review-checkpoint" || a == "decide-checkpoint-fix"), "{:?}", actions(&fx));
    assert_eq!(audits(&fx), vec!["security-ask".to_string()]);
    let d = directives(&fx).into_iter().find(|d| d["action"] == "audit-checkpoint").unwrap();
    assert_eq!(d["role"], "security-auditor");
    assert!(d["ask"].as_str().unwrap().contains("key handling"), "{d}");
    assert_eq!(d["commands"][0], "bf brief K-1 --role security-auditor --check security-ask");
    // Every other audit waits, and only the ask's brief opens.
    assert_ne!(audit_brief(&fx, "security-auditor", "X-4").code, 0);
    assert_ne!(audit_brief(&fx, "legal-auditor", "X-5").code, 0);
    let o = audit_brief(&fx, "security-auditor", "security-ask");
    assert_eq!(o.code, 0, "{}", o.all());
    let md = fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap();
    assert!(md.contains("key handling"), "{md}");
    // The close is refused naming the ask.
    let o = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("asked for a security audit") && o.all().contains("key handling"), "{}", o.all());
}

#[test]
fn no_ask_means_no_ask_round() {
    let fx = Fx::new();
    project(&fx, &[]);
    let o = review(&fx, json!([]));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!audits(&fx).contains(&"security-ask".to_string()));
    assert_ne!(audit_brief(&fx, "security-auditor", "security-ask").code, 0);
}

#[test]
fn a_clean_ask_round_passes_the_review_counts_no_review_and_the_checkpoint_closes() {
    let fx = Fx::new();
    asked(&fx);
    assert_eq!(audit_brief(&fx, "security-auditor", "security-ask").code, 0);
    let o = audit_report(&fx, "security-auditor", "security-ask", json!({"areas": areas(), "findings": []}));
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["receipt"], false);
    assert_eq!(status(&fx)["reviews"], 1);
    assert_eq!(rounds(&fx)[1]["source"], "security-ask");
    // The review has passed and the ask is answered.
    assert!(!audits(&fx).contains(&"security-ask".to_string()));
    assert_eq!(status(&fx)["reviews"], 1);
    let o = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_medium_entry_of_the_ask_round_goes_into_the_fix_and_the_next_ask_round_confirms_it() {
    let fx = Fx::new();
    asked(&fx);
    assert_eq!(audit_brief(&fx, "security-auditor", "security-ask").code, 0);
    let o = audit_report(
        &fx,
        "security-auditor",
        "security-ask",
        json!({"areas": areas(), "findings": [finding("The secret is logged", "medium")]}),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    for (role, check) in [("security-auditor", "X-4"), ("legal-auditor", "X-5")] {
        assert_eq!(audit_brief(&fx, role, check).code, 0);
        let o = audit_report(&fx, role, check, json!({"areas": areas(), "findings": []}));
        assert_eq!(o.code, 0, "{}", o.all());
    }
    // One fix opens for the ask round's medium finding.
    fx.must(&["next", "--json"]);
    assert!(log_text(&fx).lines().any(|l| l.contains("checkpoint.fix.open") && l.contains("The secret is logged")));
    fx.pass_checkpoint_fix("changed by the fix\n");
    let o = fx.must(&["status", "--json"]).json();
    let outcomes = o["checkpoint_reviews"][0]["rounds"][1]["outcomes"].to_string();
    assert!(outcomes.contains("answered"), "{outcomes}");
    // The review runs again on the changed content and files nothing; the ask round is due again.
    let o = review(&fx, json!([]));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(audits(&fx).contains(&"security-ask".to_string()), "{:?}", audits(&fx));
    assert_ne!(fx.bf(&["checkpoint", "close", "K-1"]).code, 0);
    let o = audit_brief(&fx, "security-auditor", "security-ask");
    assert_eq!(o.code, 0, "{}", o.all());
    let md = fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap();
    assert!(md.contains("r2.1") && md.contains("The secret is logged"), "{md}");
    let o = audit_report(&fx, "security-auditor", "security-ask", json!({"areas": areas(), "findings": [], "confirmed": ["r2.1"]}));
    assert_eq!(o.code, 0, "{}", o.all());
    let outcomes = rounds(&fx)[1]["outcomes"].to_string();
    assert!(outcomes.contains("fixed"), "{outcomes}");
    assert!(!audits(&fx).contains(&"security-ask".to_string()));
}

#[test]
fn an_ask_with_a_medium_finding_of_the_reviewers_own_fails_as_today_and_still_asks() {
    let fx = Fx::new();
    project(&fx, &[]);
    let o = review(&fx, json!([finding("wrong answer", "medium"), ask()]));
    assert_eq!(o.code, 0, "{}", o.all());
    // The fix holds the medium finding alone; the ask is kept on the round.
    let log = log_text(&fx);
    let open = log.lines().find(|l| l.contains("checkpoint.fix.open")).expect("a fix opened");
    assert!(open.contains("wrong answer") && !open.contains("key handling"), "{open}");
    let rs = rounds(&fx);
    assert_eq!(rs[0]["findings"], 1, "{rs:?}");
    assert_eq!(rs[0]["asks"].as_array().unwrap().len(), 1, "{rs:?}");
    // The review has not passed, so no audit is offered, the ask's included.
    assert!(audits(&fx).is_empty(), "{:?}", audits(&fx));
    assert_ne!(audit_brief(&fx, "security-auditor", "security-ask").code, 0);
}

#[test]
fn a_log_with_no_ask_gives_the_same_rounds() {
    let fx = Fx::new();
    project(&fx, &[]);
    let o = review(&fx, json!([finding("old style", "low")]));
    assert_eq!(o.code, 0, "{}", o.all());
    for line in log_text(&fx).lines().filter(|l| l.contains("checkpoint.review.done")) {
        let v: Value = serde_json::from_str(line).unwrap();
        assert!(v.get("asks").is_none(), "{line}");
    }
    let rs = rounds(&fx);
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0]["source"], "");
    assert_eq!(rs[0]["findings"], 1);
    assert_eq!(rs[0]["asks"].as_array().unwrap().len(), 0);
    assert_eq!(status(&fx)["reviews"], 1);
}

#[test]
fn an_ask_with_no_title_and_no_text_is_refused() {
    let fx = Fx::new();
    project(&fx, &[]);
    let o = review(&fx, json!([{"asks": "security"}]));
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("neither a title nor a text"), "{}", o.all());
    assert!(rounds(&fx).iter().all(|r| r["asks"].as_array().map_or(true, |a| a.is_empty())));
}

#[test]
fn the_review_switched_off_after_a_fix_of_an_ask_round_finding_lets_the_checkpoint_close() {
    let fx = Fx::new();
    asked(&fx);
    assert_eq!(audit_brief(&fx, "security-auditor", "security-ask").code, 0);
    let o = audit_report(
        &fx,
        "security-auditor",
        "security-ask",
        json!({"areas": areas(), "findings": [finding("The secret is logged", "medium")]}),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    for (role, check) in [("security-auditor", "X-4"), ("legal-auditor", "X-5")] {
        assert_eq!(audit_brief(&fx, role, check).code, 0);
        let o = audit_report(&fx, role, check, json!({"areas": areas(), "findings": []}));
        assert_eq!(o.code, 0, "{}", o.all());
    }
    fx.must(&["next", "--json"]);
    fx.pass_checkpoint_fix("changed by the fix\n");
    // The human switches the checkpoint review off for the run.
    fx.must(&["checks", "propose", "checkpoint-review=off:faster", "--scope", "run"]);
    fx.human("Yes, switch the checkpoint review off.");
    fx.must(&["checks", "set", "--quote", "switch the checkpoint review off"]);
    // No ask round is offered, and the answered finding no longer waits for one.
    assert!(!audits(&fx).contains(&"security-ask".to_string()), "{:?}", audits(&fx));
    for (role, check) in [("security-auditor", "X-4"), ("legal-auditor", "X-5")] {
        if audits(&fx).contains(&check.to_string()) {
            assert_eq!(audit_brief(&fx, role, check).code, 0);
            let o = audit_report(&fx, role, check, json!({"areas": areas(), "findings": [], "confirmed": []}));
            assert_eq!(o.code, 0, "{}", o.all());
        }
    }
    let o = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

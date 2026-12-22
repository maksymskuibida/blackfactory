//! U-23: the order of the checkpoint's review and verifier, and the review's receipt when the human has ended
//! every critical, high and medium finding of the latest review (R-36, R-37).

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// One unit, one checkpoint with a command check and the review as a named check.
fn project(fx: &Fx) {
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\",\"X-3\"]\n"),
    ] {
        let r = fx.put(k, t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
    fx.must(&[
        "checks",
        "propose",
        "checkpoint-review=on",
        "idea-review=off:the test does not exercise it",
        "requirements-review=off:the test does not exercise it",
        "architecture-review=off:the test does not exercise it",
        "plan-review=off:the test does not exercise it",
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
    fx.must_in(
        &wc,
        &[
            "evidence",
            "run",
            "X-1",
            "--unit",
            "U-1",
            "--",
            "test",
            "-f",
            "src/a.txt",
        ],
    );
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
}

fn directive(fx: &Fx, action: &str) -> Option<Value> {
    let n = fx.must(&["next", "--json"]).json();
    n["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["action"] == action)
        .cloned()
}

fn brief_text(fx: &Fx) -> String {
    let o = fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap()
}

fn report(fx: &Fx, list: Value) -> Out {
    let body = json!({"areas": [
        {"area": "the close rule", "how": "read"},
        {"area": "the file check", "how": "built and run"}
    ], "findings": list, "confirmed": []});
    fx.bf_stdin(
        &fx.root,
        &[
            "report",
            "K-1",
            "--role",
            "reviewer",
            "--result",
            "findings",
            "--findings",
            "-",
        ],
        &body.to_string(),
    )
}

fn receipts_of(fx: &Fx, check: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for e in fs::read_dir(fx.root.join("factory/receipts"))
        .unwrap()
        .flatten()
    {
        if e.path().extension().and_then(|x| x.to_str()) != Some("toml") {
            continue;
        }
        if let Ok(v) = toml::from_str::<Value>(&fs::read_to_string(e.path()).unwrap_or_default()) {
            if v["check"] == check && v["type"] == "attach" {
                out.push(v);
            }
        }
    }
    out
}

#[test]
fn ck_order_no_verifier_directive_while_the_review_round_is_open() {
    let fx = Fx::new();
    project(&fx);
    assert!(directive(&fx, "review-checkpoint").is_some());
    brief_text(&fx);
    assert!(directive(&fx, "run-checkpoint-checks").is_none());
    // The verifier's brief is refused while the round is open, with the four parts.
    let o = fx.refused(&["brief", "K-1", "--role", "verifier"]);
    assert!(
        o.stderr.contains("review round of K-1 is open"),
        "{}",
        o.stderr
    );
}

#[test]
fn ck_order_the_verifiers_token_is_kept_only_when_no_review_round_is_open() {
    let fx = Fx::new();
    project(&fx);
    fx.set_policy("tokens = false", "tokens = true");
    brief_text(&fx);
    let tokens = fx.state_dir().join("tokens.json");
    let has_verifier = || {
        fs::read_to_string(&tokens)
            .unwrap_or_default()
            .contains("K-1:verifier")
    };
    // A verifier token that exists while the review round is open is not kept by `bf next`.
    fs::write(&tokens, "{\"K-1:verifier\":\"abc123\"}").unwrap();
    let n = fx.must(&["next", "--json"]).json();
    assert!(!has_verifier(), "kept while the round is open");
    let tok = n["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["action"] == "review-checkpoint")
        .and_then(|d| d["token"].as_str())
        .expect("the reviewer's token")
        .to_string();
    let body = json!({"areas": [{"area": "the close rule", "how": "read"}], "confirmed": [], "findings": [
        {"title": "no edge case", "severity": "high", "where": "src/a.txt:1", "action": "handle it"}]});
    let o = fx.bf_stdin(
        &fx.root,
        &[
            "report",
            "K-1",
            "--role",
            "reviewer",
            "--result",
            "findings",
            "--findings",
            "-",
            "--token",
            &tok,
        ],
        &body.to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    // After the report the verifier's directive carries a token and it is kept.
    fx.must(&["next", "--json"]);
    assert!(has_verifier(), "no verifier token after the report");
}

#[test]
fn ck_order_after_a_findings_report_the_verifiers_brief_is_taken() {
    let fx = Fx::new();
    project(&fx);
    assert!(directive(&fx, "run-checkpoint-checks").is_none());
    brief_text(&fx);
    let o = report(
        &fx,
        json!([{"title": "no edge case", "severity": "high", "where": "src/a.txt:1", "action": "handle it"}]),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["brief", "K-1", "--role", "verifier"]);
}

#[test]
fn ck_order_a_high_finding_the_human_accepts_gets_the_review_its_receipt_naming_it() {
    let fx = Fx::new();
    project(&fx);
    brief_text(&fx);
    let o = report(
        &fx,
        json!([{"title": "no edge case", "severity": "high", "where": "src/a.txt:1", "action": "handle it"}]),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    assert!(receipts_of(&fx, "X-3").is_empty());
    fx.human("The edge case never happens here, accept it.");
    fx.must(&[
        "checkpoint",
        "finding",
        "K-1",
        "--reason",
        "the human gave this reason for the accept",
        "--accept",
        "r1.1",
        "--quote",
        "accept it",
    ]);
    let rs = receipts_of(&fx, "X-3");
    assert_eq!(rs.len(), 1, "{rs:?}");
    let says = rs[0]["reason"].as_str().unwrap();
    assert!(says.contains("r1.1 accepted"), "{says}");
}

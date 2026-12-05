//! K-12 checkpoint review round 2 probe: a cost passed by hand with a report of checkpoint work.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

fn project(fx: &Fx) {
    let recs: Vec<(&str, String)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[\"X-2\",\"X-3\"]\n".to_string()),
    ];
    for (k, t) in recs {
        let r = fx.put(k, &t);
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

/// R-66 acceptance 6, TH-12: a cost the conductor passes with the report of a checkpoint review, for a
/// harness that reports none, is still taken: the spend grows by it, or at the least the work counts unknown.
#[test]
fn probe_k12_r2_a_hand_cost_of_a_checkpoint_review_is_taken() {
    let fx = Fx::new();
    project(&fx);
    fx.set_policy("unit = \"USD\"", "unit = \"tokens\"");
    fx.set_policy("tokens = false", "tokens = true");
    let before = fx.must(&["cost", "status", "--json"]).json();
    let d = fx.must(&["next", "--json"]).json()["directives"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|d| d["action"] == "review-checkpoint")
        .expect("the review directive");
    let tok = d["token"].as_str().unwrap().to_string();
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    fx.bf_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let o = fx.bf_stdin(&fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-", "--cost", "5000", "--token", &tok],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": [{"title": "small", "severity": "low", "where": "src/a.txt:1", "action": "change it"}]}).to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["next", "--json"]);
    let after: Value = fx.must(&["cost", "status", "--json"]).json();
    let spent = |v: &Value| v["spent"].as_f64().unwrap_or(0.0);
    let unknown = |v: &Value| v["unknown"].as_u64().unwrap_or(0);
    assert!(
        spent(&after) >= spent(&before) + 5000.0 || unknown(&after) > unknown(&before),
        "the hand cost 5000 of the checkpoint review is lost: spent {} -> {}, unknown {} -> {}: {after}",
        spent(&before), spent(&after), unknown(&before), unknown(&after)
    );
}

// The probe as the checkpoint review stored it, kept whole and compiled out. The test above is its
// permanent test.
#[rustfmt::skip]
#[cfg(any())]
mod reviewer_probe {
//! K-12 checkpoint review round 2 probe: a cost passed by hand with a report of checkpoint work.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

fn project(fx: &Fx) {
    let recs: Vec<(&str, String)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[\"X-2\",\"X-3\"]\n".to_string()),
    ];
    for (k, t) in recs {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
    fx.must(&["checks", "propose", "checkpoint-review=on",
        "idea-review=off:the test does not exercise it",
        "requirements-review=off:the test does not exercise it",
        "architecture-review=off:the test does not exercise it",
        "plan-review=off:the test does not exercise it",
        "--scope", "default"]);
    fx.human("Yes, the checkpoint review is on.");
    fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    let wc = PathBuf::from(fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"].as_str().unwrap());
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/a.txt"), "from the unit\n").unwrap();
    fx.must_in(&wc, &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt"]);
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
}

/// R-66 acceptance 6, TH-12: a cost the conductor passes with the report of a checkpoint review, for a
/// harness that reports none, is still taken: the spend grows by it, or at the least the work counts unknown.
#[test]
fn probe_k12_r2_a_hand_cost_of_a_checkpoint_review_is_taken() {
    let fx = Fx::new();
    project(&fx);
    fx.set_policy("unit = \"USD\"", "unit = \"tokens\"");
    fx.set_policy("tokens = false", "tokens = true");
    let before = fx.must(&["cost", "status", "--json"]).json();
    let d = fx.must(&["next", "--json"]).json()["directives"].as_array().cloned().unwrap_or_default()
        .into_iter().find(|d| d["action"] == "review-checkpoint").expect("the review directive");
    let tok = d["token"].as_str().unwrap().to_string();
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    fx.bf_in(&fx.work("K-1-review"), &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
    let o = fx.bf_stdin(&fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-", "--cost", "5000", "--token", &tok],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": [{"title": "small", "severity": "low", "where": "src/a.txt:1", "action": "change it"}]}).to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["next", "--json"]);
    let after: Value = fx.must(&["cost", "status", "--json"]).json();
    let spent = |v: &Value| v["spent"].as_f64().unwrap_or(0.0);
    let unknown = |v: &Value| v["unknown"].as_u64().unwrap_or(0);
    assert!(
        spent(&after) >= spent(&before) + 5000.0 || unknown(&after) > unknown(&before),
        "the hand cost 5000 of the checkpoint review is lost: spent {} -> {}, unknown {} -> {}: {after}",
        spent(&before), spent(&after), unknown(&before), unknown(&after)
    );
}
}

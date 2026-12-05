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

fn usage_line(model: &str, input: u64, output: u64) -> String {
    format!(
        "{}\n",
        json!({"type": "assistant", "message": {"model": model, "usage": {
        "input_tokens": input, "output_tokens": output,
        "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0}}})
    )
}

/// R-66, TH-12: the same report of a checkpoint review sent again (a repeat the engine takes as the same
/// report) with a cost passed by hand must not change what the work cost. The transcript holds 1000 tokens.
#[test]
fn probe_k12_r3_a_repeated_checkpoint_report_with_a_hand_cost_lowers_no_spend() {
    let fx = Fx::new();
    project(&fx);
    fx.set_policy("unit = \"USD\"", "unit = \"tokens\"");
    fx.set_policy("tokens = false", "tokens = true");
    let home = fx.root.parent().unwrap().join("probe-home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    let link = home.join(".claude/projects");
    if !link.exists() {
        std::os::unix::fs::symlink(fx.transcript_root(), &link).unwrap();
    }
    let h = home.to_string_lossy().to_string();
    let env = [("BF_TEST_ACCOUNT_HOME", h.as_str())];
    let before = fx
        .bf_env(&fx.root, &["cost", "status", "--json"], "", &env)
        .json();
    let d = fx.bf_env(&fx.root, &["next", "--json"], "", &env).json()["directives"]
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
    let body = json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": [{"title": "small", "severity": "low", "where": "src/a.txt:1", "action": "change it"}]}).to_string();
    let o = fx.bf_env(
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
        &body,
        &env,
    );
    assert_eq!(o.code, 0, "first report: {}", o.all());
    let o = fx.bf_env(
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
            "--cost",
            "5000",
            "--token",
            &tok,
        ],
        &body,
        &env,
    );
    eprintln!("second report: code {} {}", o.code, o.all());
    let f = fx.transcript_root().join("agent-reviewer.jsonl");
    let mut text = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": format!("You are the checkpoint reviewer. Your token is {tok}.")}})
    );
    text.push_str(&usage_line("model-1", 500, 500));
    fs::write(&f, text).unwrap();
    fx.bf_env(&fx.root, &["next", "--json"], "", &env);
    let after: Value = fx
        .bf_env(&fx.root, &["cost", "status", "--json"], "", &env)
        .json();
    let spent = |v: &Value| v["spent"].as_f64().unwrap_or(0.0);
    let unknown = |v: &Value| v["unknown"].as_u64().unwrap_or(0);
    eprintln!(
        "spent {} -> {}, unknown {} -> {}: {after}",
        spent(&before),
        spent(&after),
        unknown(&before),
        unknown(&after)
    );
    assert!(
        spent(&after) >= spent(&before) + 1000.0 && unknown(&after) <= unknown(&before),
        "the repeated report lowered or lost the cost: spent {} -> {}, unknown {} -> {}: {after}",
        spent(&before),
        spent(&after),
        unknown(&before),
        unknown(&after)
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

fn usage_line(model: &str, input: u64, output: u64) -> String {
    format!("{}\n", json!({"type": "assistant", "message": {"model": model, "usage": {
        "input_tokens": input, "output_tokens": output,
        "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0}}}))
}

/// R-66, TH-12: the same report of a checkpoint review sent again (a repeat the engine takes as the same
/// report) with a cost passed by hand must not change what the work cost. The transcript holds 1000 tokens.
#[test]
fn probe_k12_r3_a_repeated_checkpoint_report_with_a_hand_cost_lowers_no_spend() {
    let fx = Fx::new();
    project(&fx);
    fx.set_policy("unit = \"USD\"", "unit = \"tokens\"");
    fx.set_policy("tokens = false", "tokens = true");
    let home = fx.root.parent().unwrap().join("probe-home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    let link = home.join(".claude/projects");
    if !link.exists() {
        std::os::unix::fs::symlink(fx.transcript_root(), &link).unwrap();
    }
    let h = home.to_string_lossy().to_string();
    let env = [("BF_TEST_ACCOUNT_HOME", h.as_str())];
    let before = fx.bf_env(&fx.root, &["cost", "status", "--json"], "", &env).json();
    let d = fx.bf_env(&fx.root, &["next", "--json"], "", &env).json()["directives"]
        .as_array().cloned().unwrap_or_default()
        .into_iter().find(|d| d["action"] == "review-checkpoint").expect("the review directive");
    let tok = d["token"].as_str().unwrap().to_string();
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    fx.bf_in(&fx.work("K-1-review"), &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
    let body = json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": [{"title": "small", "severity": "low", "where": "src/a.txt:1", "action": "change it"}]}).to_string();
    let o = fx.bf_env(&fx.root, &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-", "--token", &tok], &body, &env);
    assert_eq!(o.code, 0, "first report: {}", o.all());
    let o = fx.bf_env(&fx.root, &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-", "--cost", "5000", "--token", &tok], &body, &env);
    eprintln!("second report: code {} {}", o.code, o.all());
    let f = fx.transcript_root().join("agent-reviewer.jsonl");
    let mut text = format!("{}\n", json!({"type": "user", "message": {"role": "user", "content": format!("You are the checkpoint reviewer. Your token is {tok}.")}}));
    text.push_str(&usage_line("model-1", 500, 500));
    fs::write(&f, text).unwrap();
    fx.bf_env(&fx.root, &["next", "--json"], "", &env);
    let after: Value = fx.bf_env(&fx.root, &["cost", "status", "--json"], "", &env).json();
    let spent = |v: &Value| v["spent"].as_f64().unwrap_or(0.0);
    let unknown = |v: &Value| v["unknown"].as_u64().unwrap_or(0);
    eprintln!("spent {} -> {}, unknown {} -> {}: {after}", spent(&before), spent(&after), unknown(&before), unknown(&after));
    assert!(
        spent(&after) >= spent(&before) + 1000.0 && unknown(&after) <= unknown(&before),
        "the repeated report lowered or lost the cost: spent {} -> {}, unknown {} -> {}: {after}",
        spent(&before), spent(&after), unknown(&before), unknown(&after)
    );
}
}

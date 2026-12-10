//! A checkpoint whose IDs are proven only by a design review (FU-141). A design review judges the records of a
//! design stage or an amendment and is settled there, so no receipt at a checkpoint's content can settle it. The
//! plan check refuses the shape, `bf doctor` names it in a plan that already has it, `bf next` never gives the
//! check to the verifier, and the close says what to add.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

const REVIEW: &str = "amendment-review";

/// One unit that delivers R-1 and J-1, one checkpoint K-1 that proves both. X-2 (a command) and X-3 (the
/// checkpoint review) prove R-1. J-1 is proven by X-7, a design review, and, when `beside` is set, also by X-4, a
/// command on the built content. Nothing is approved yet.
fn records(fx: &Fx, beside: bool) {
    let list = if beside {
        "\"X-2\",\"X-3\",\"X-4\",\"X-7\""
    } else {
        "\"X-2\",\"X-3\",\"X-7\""
    };
    let mut recs: Vec<(&str, String)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
        ("check", format!("id=\"X-7\"\nkind=\"check\"\ntitle=\"amendment review\"\nhow=\"agent\"\nproves=[\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"{REVIEW}\"\n")),
        ("checkpoint", format!("id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[{list}]\n")),
    ];
    if beside {
        recs.push(("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"c4\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"J-1\"]\nscope=\"checkpoint\"\n".to_string()));
    }
    for (k, t) in recs {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}", r.all());
    }
    fx.commit_all("records");
}

/// The settings: the checkpoint review on, the review `REVIEW` on or off, every other named check off.
fn settings(fx: &Fx, review_on: bool) {
    let review = if review_on {
        format!("{REVIEW}=on")
    } else {
        format!("{REVIEW}=off:the human switched it off")
    };
    let mut propose = vec![
        "checks",
        "propose",
        "checkpoint-review=on",
        "idea-review=off:the test does not exercise it",
        "requirements-review=off:the test does not exercise it",
        "architecture-review=off:the test does not exercise it",
        "plan-review=off:the test does not exercise it",
        "security-audit=off:the test does not exercise it",
        "legal-audit=off:the test does not exercise it",
        "built-uiux-verification=off:the test does not exercise it",
    ];
    propose.push(&review);
    propose.extend(["--scope", "default"]);
    fx.must(&propose);
    fx.human("Yes, the checkpoint review is on.");
    fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
}

/// A project whose plan is approved, its run started and its unit landed. `beside` puts X-4 beside the review.
/// `review_on` is whether the review is on when the plan is approved: a plan with the review as the only proof
/// is approved with it off, and the human switches it on for the run later, as in the run this was seen in.
fn approved_and_landed(fx: &Fx, beside: bool, review_on: bool) {
    records(fx, beside);
    settings(fx, review_on);
    fx.must(&["plan", "check"]);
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

/// The human switches the review on for the run, as `bf checks propose --scope run` and `bf checks set` do.
fn review_on_for_the_run(fx: &Fx) {
    fx.must(&["checks", "propose", "--scope", "run", &format!("{REVIEW}=on")]);
    fx.human("Yes, switch the amendment review on for this run.");
    fx.must(&["checks", "set", "--quote", "switch the amendment review on for this run"]);
}

/// The checkpoint review passes with no finding; the reviewer runs the command checks the checkpoint lists in
/// its copy.
fn review(fx: &Fx, beside: bool) {
    fx.must(&["brief", "K-1", "--role", "reviewer"]);
    let copy = fx.work("K-1-review");
    let ids: &[&str] = if beside { &["X-2", "X-4"] } else { &["X-2"] };
    for x in ids {
        fx.must_in(&copy, &["evidence", "run", x, "--", "test", "-f", "src/a.txt"]);
    }
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": []}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn next(fx: &Fx) -> Value {
    fx.must(&["next", "--json"]).json()
}

fn actions(n: &Value) -> Vec<String> {
    n["directives"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["action"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn the_plan_check_refuses_an_id_only_a_design_review_proves_and_says_what_to_add() {
    let fx = Fx::new();
    records(&fx, false);
    settings(&fx, true);
    let o = fx.refused(&["plan", "check"]);
    let all = o.all();
    assert!(all.contains("K-1 proves J-1 only with X-7 (amendment-review)"), "{all}");
    assert!(all.contains("add a check on the built content that proves J-1"), "{all}");
    // R-1 has other proof, so it is not named as a problem.
    assert!(!all.contains("proves R-1"), "{all}");
    // The plan gate does not open on it either.
    let g = fx.refused(&["gate", "open", "plan"]);
    assert!(g.all().contains("only with X-7"), "{}", g.all());
}

#[test]
fn a_check_on_the_built_content_beside_the_review_clears_the_problem() {
    let fx = Fx::new();
    records(&fx, true);
    settings(&fx, true);
    fx.must(&["plan", "check"]);
}

#[test]
fn a_review_the_human_switched_off_is_no_problem() {
    let fx = Fx::new();
    records(&fx, false);
    settings(&fx, false);
    fx.must(&["plan", "check"]);
}

#[test]
fn the_checkpoint_review_alone_may_prove_an_id() {
    // The checkpoint review judges what was built and gets a receipt at the checkpoint's content.
    let fx = Fx::new();
    records(&fx, true);
    settings(&fx, true);
    let path = fx.root.join("factory/records/X-4.toml");
    let mut x: Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    x["how"] = json!("agent");
    x["named"] = json!("checkpoint-review");
    x.as_object_mut().unwrap().remove("command");
    fs::write(&path, toml::to_string(&x).unwrap()).unwrap();
    let mut k: Value = toml::from_str(&fs::read_to_string(fx.root.join("factory/records/K-1.toml")).unwrap()).unwrap();
    k["checks"] = json!(["X-2", "X-3", "X-4"]);
    fs::write(fx.root.join("factory/records/K-1.toml"), toml::to_string(&k).unwrap()).unwrap();
    let o = fx.bf(&["plan", "check"]);
    assert!(!o.all().contains("only with"), "{}", o.all());
}

#[test]
fn bf_next_never_gives_a_design_review_to_the_verifier_and_names_the_repair() {
    let fx = Fx::new();
    approved_and_landed(&fx, false, false);
    review(&fx, false);
    // Before the human switches the review on, nothing is wrong: the close waives what only it proves.
    assert!(actions(&next(&fx)).iter().any(|x| x == "close-checkpoint"));
    review_on_for_the_run(&fx);
    let n = next(&fx);
    let a = actions(&n);
    assert!(!a.iter().any(|x| x == "run-checkpoint-checks"), "{n}");
    assert!(!a.iter().any(|x| x == "close-checkpoint"), "{n}");
    let d = n["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["action"] == "fix-checkpoint-gaps")
        .unwrap_or_else(|| panic!("{n}"));
    let gaps = d["gaps"].to_string();
    assert!(gaps.contains("J-1: only X-7 (amendment-review) prove it"), "{gaps}");
    let steps = d["steps"].to_string();
    assert!(steps.contains("bf amend open --repair K-1"), "{steps}");
    // Asked again, it is the same.
    assert_eq!(actions(&next(&fx)), a);
}

#[test]
fn the_close_names_the_repair_instead_of_asking_for_a_run() {
    let fx = Fx::new();
    approved_and_landed(&fx, false, false);
    review(&fx, false);
    review_on_for_the_run(&fx);
    let o = fx.refused(&["checkpoint", "close", "K-1"]);
    let all = o.all();
    assert!(all.contains("J-1: only X-7 (amendment-review) prove it"), "{all}");
    assert!(all.contains("bf amend open --repair K-1"), "{all}");
    assert!(!all.contains("no sealed passing receipt at this content"), "{all}");
}

fn doctor_row(fx: &Fx) -> Value {
    let v = fx.bf(&["doctor", "--json"]).json();
    v["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["check"] == "checkpoint proofs")
        .cloned()
        .unwrap_or_else(|| panic!("{v}"))
}

#[test]
fn the_doctor_names_a_plan_that_has_the_shape_and_the_repair() {
    let fx = Fx::new();
    approved_and_landed(&fx, false, false);
    assert_eq!(doctor_row(&fx)["ok"], true);
    review_on_for_the_run(&fx);
    let r = doctor_row(&fx);
    assert_eq!(r["ok"], false, "{r}");
    let note = r["note"].as_str().unwrap();
    assert!(note.contains("K-1 proves J-1 only with X-7 (amendment-review)"), "{note}");
    assert!(note.contains("bf amend open --repair K-1"), "{note}");
}

#[test]
fn a_closed_checkpoint_is_not_named() {
    let fx = Fx::new();
    approved_and_landed(&fx, false, false);
    review(&fx, false);
    fx.must(&["checkpoint", "close", "K-1"]);
    review_on_for_the_run(&fx);
    assert_eq!(doctor_row(&fx)["ok"], true);
}

#[test]
fn the_verifier_brief_leaves_a_design_review_out() {
    let fx = Fx::new();
    approved_and_landed(&fx, true, true);
    review(&fx, true);
    let path = fx.must(&["brief", "K-1", "--role", "verifier"]).stdout;
    let path = path.lines().find(|l| l.ends_with(".md")).unwrap_or_else(|| panic!("{path}")).trim();
    let md = fs::read_to_string(path).unwrap();
    assert!(md.contains("X-4"), "{md}");
    assert!(!md.contains("X-7"), "{md}");
}

#[test]
fn the_repair_the_messages_name_mends_the_plan() {
    let fx = Fx::new();
    approved_and_landed(&fx, false, false);
    review_on_for_the_run(&fx);
    assert_eq!(doctor_row(&fx)["ok"], false);
    // The steps of the directive: open a plan repair for the checkpoint, put the new check, list it, narrow, approve.
    let id = fx.must(&["id", "new", "check"]).stdout.trim().to_string();
    assert!(id.starts_with("X-"), "{id}");
    let opened = fx.must(&["amend", "open", "--repair", "K-1", &id, "--json"]).json();
    let new_check = fx.root.join("x4.toml");
    fs::write(
        &new_check,
        format!("id=\"{id}\"\nkind=\"check\"\ntitle=\"c4\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"J-1\"]\nscope=\"checkpoint\"\n"),
    )
    .unwrap();
    let o = fx.bf(&["record", "put", "check", "--file", new_check.to_str().unwrap()]);
    assert_eq!(o.code, 0, "{}", o.all());
    let k_file = fx.root.join("k1.toml");
    let mut k = fx.must(&["record", "get", "K-1", "--json"]).json();
    k["checks"] = json!(["X-2", "X-3", id, "X-7"]);
    fs::write(&k_file, toml::to_string(&k).unwrap()).unwrap();
    let o = fx.bf(&["record", "put", "checkpoint", "--file", k_file.to_str().unwrap(), "--replace"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let keep: Vec<String> = opened["impact_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    let f = fx.root.join("narrow.json");
    fs::write(&f, json!({"amend": "A-1", "keep": keep, "waive": []}).to_string()).unwrap();
    let o = fx.bf(&["amend", "narrow", "--file", f.to_str().unwrap()]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.human("Yes, approve the new check.");
    let o = fx.bf(&["amend", "approve", "A-1", "--quote", "approve the new check"]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["plan", "check"]);
    assert_eq!(doctor_row(&fx)["ok"], true);
    // The next step is the checkpoint review, which the repair does not skip; no gap names the review again.
    let n = next(&fx);
    assert!(actions(&n).iter().any(|x| x == "review-checkpoint"), "{n}");
    assert!(!n.to_string().contains("only X-7"), "{n}");
}

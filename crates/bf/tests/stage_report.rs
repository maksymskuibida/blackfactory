//! A stage agent of a split amendment reports with `bf report <A-n> --stage <stage> ...` and its
//! stage token; the general designer's report is unchanged.

mod common;
use common::Fx;

fn tok(fx: &Fx, args: &[&str]) -> String {
    fx.must(args).json()["token"].as_str().unwrap().to_string()
}

/// A split amendment A-1 with the stages `requirements` and `architecture`.
fn split_fx() -> (Fx, String) {
    let fx = Fx::new();
    fx.tiny();
    fx.set_policy("tokens = false", "tokens = true");
    fx.must(&["amend", "open", "R-2", "C-1", "--json"]);
    let general = tok(&fx, &["roles", "token", "A-1", "designer", "--json"]);
    fx.must(&[
        "review", "split", "A-1", "--stage", "requirements=R-2", "--stage", "architecture=C-1",
        "--token", &general,
    ]);
    (fx, general)
}

fn stage_token(fx: &Fx, stage: &str, role: &str) -> String {
    tok(fx, &["review", "token", "--subject", "A-1", "--stage", stage, "--role", role, "--json"])
}

#[test]
fn a_stage_token_reports_the_stage_and_is_spent() {
    let (fx, _) = split_fx();
    let t = stage_token(&fx, "requirements", "designer");
    let o = fx.bf(&["report", "A-1", "--stage", "requirements", "--role", "designer", "--result", "built", "--token", &t]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = fx.bf(&["log"]);
    assert!(log.stdout.contains("unit.role-report"), "{}", log.all());
    // The token is spent: the same report again is refused.
    let o = fx.bf(&["report", "A-1", "--stage", "requirements", "--role", "designer", "--result", "built", "--token", &t]);
    assert_ne!(o.code, 0, "{}", o.all());
}

#[test]
fn the_stage_form_is_refused_in_each_wrong_case() {
    let (fx, _) = split_fx();
    let t = stage_token(&fx, "requirements", "designer");
    let base = |extra: &[&str]| {
        let mut a = vec!["report"];
        a.extend_from_slice(extra);
        fx.bf(&a)
    };
    // A subject that is not an amendment.
    let o = base(&["design", "--stage", "requirements", "--role", "designer", "--result", "built", "--token", &t]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("amendment"), "{}", o.stderr);
    // A stage the split did not name.
    let o = base(&["A-1", "--stage", "legal", "--role", "lawyer", "--result", "built", "--token", &t]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("did not name"), "{}", o.stderr);
    // A role that is not of the stage.
    let o = base(&["A-1", "--stage", "requirements", "--role", "lawyer", "--result", "built", "--token", &t]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("worked by"), "{}", o.stderr);
    // A wrong token, and none.
    let o = base(&["A-1", "--stage", "requirements", "--role", "designer", "--result", "built", "--token", "nope"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("stage token"), "{}", o.stderr);
    let o = base(&["A-1", "--stage", "requirements", "--role", "designer", "--result", "built"]);
    assert_ne!(o.code, 0, "{}", o.all());
    // The token of another stage does not do.
    let other = stage_token(&fx, "architecture", "designer");
    let o = base(&["A-1", "--stage", "requirements", "--role", "designer", "--result", "built", "--token", &other]);
    assert_ne!(o.code, 0, "{}", o.all());
    // The right token still works after all those refusals.
    let o = base(&["A-1", "--stage", "requirements", "--role", "designer", "--result", "built", "--token", &t]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn the_general_designers_report_still_works_and_its_refusal_names_the_stage_form() {
    let (fx, general) = split_fx();
    let o = fx.bf(&["report", "A-1", "--role", "uiux-designer", "--result", "built", "--token", &general]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("--stage <stage>"), "{}", o.stderr);
    let o = fx.bf(&["report", "A-1", "--role", "designer", "--result", "built", "--token", &general]);
    assert_eq!(o.code, 0, "{}", o.all());
}

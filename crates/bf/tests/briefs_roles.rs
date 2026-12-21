//! U-22: the roles and the briefs. The three new roles, the UI/UX verifier's findings, the whole file
//! list of a builder with `bf unit owns`, the later checks and the findings in a reviewer's brief, the
//! fix designer's brief and the space and intent every brief names first.

mod common;
use common::*;
use std::fs;
use std::path::PathBuf;

fn brief(fx: &Fx, subject: &str, role: &str) -> String {
    let v = fx
        .must(&["brief", subject, "--role", role, "--json"])
        .json();
    fs::read_to_string(v["path"].as_str().unwrap()).unwrap()
}

fn token(fx: &Fx, subject: &str, role: &str) -> String {
    fx.must(&["roles", "token", subject, role, "--json"]).json()["token"]
        .as_str()
        .unwrap()
        .to_string()
}

/// U-1 started and still running, tokens on.
fn running_unit(fx: &Fx) -> PathBuf {
    fx.tiny();
    fx.start_test_run();
    fx.set_policy("tokens = false", "tokens = true");
    let o = fx.must(&["unit", "start", "U-1", "--json"]);
    PathBuf::from(o.json()["working_copy"].as_str().unwrap())
}

#[test]
fn the_list_of_roles_gains_three_and_says_which_name_the_note() {
    let fx = Fx::new();
    let v = fx.must(&["roles", "list", "--json"]).json();
    let roles = v["roles"].as_array().unwrap();
    for n in ["fix-designer", "knowledge-writer", "rule-proposer"] {
        let r = roles
            .iter()
            .find(|r| r["name"] == n)
            .unwrap_or_else(|| panic!("{n}"));
        assert_eq!(r["note"], false, "{n}");
        assert!(!r["summary"].as_str().unwrap().is_empty(), "{n}");
        assert!(!r["runs"].as_array().unwrap().is_empty(), "{n}");
    }
    let fix = roles.iter().find(|r| r["name"] == "fix-designer").unwrap();
    assert_eq!(fix["stage"], "built");
    assert_eq!(fix["tier"], "builder");
    for n in ["designer", "design-reviewer", "uiux-designer"] {
        let r = roles.iter().find(|r| r["name"] == n).unwrap();
        assert_eq!(r["note"], true, "{n}");
    }
    for n in [
        "uiux-verifier",
        "security-auditor",
        "legal-auditor",
        "fix-designer",
    ] {
        let r = roles.iter().find(|r| r["name"] == n).unwrap();
        assert_eq!(r["note"], false, "{n}");
    }
}

#[test]
fn the_uiux_verifier_files_findings_and_its_brief_lists_the_command() {
    let fx = Fx::tiny_project();
    let one = fx
        .must(&["roles", "show", "uiux-verifier", "--json"])
        .json();
    assert!(one["writes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|w| w.as_str().unwrap().contains("bf record put finding")));
    let md = brief(&fx, "U-1", "uiux-verifier");
    assert!(md.contains("`bf record put finding`"), "{md}");
}

#[test]
fn a_finding_with_the_uiux_verifiers_token_is_accepted_from_a_working_copy() {
    let fx = Fx::new();
    let wc = running_unit(&fx);
    let tok = token(&fx, "U-1", "uiux-verifier");
    let f = wc.join("rec.toml");
    fs::write(
        &f,
        "kind=\"finding\"\ntitle=\"A screen state is missing\"\nunit=\"U-1\"\nseverity=\"medium\"\nwhere=\"S-1\"\naction=\"Show the empty state\"\n",
    )
    .unwrap();
    let o = fx.bf_in(
        &wc,
        &[
            "record",
            "put",
            "finding",
            "--file",
            f.to_str().unwrap(),
            "--token",
            &tok,
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // No token, no finding.
    let o = fx.bf_in(
        &wc,
        &["record", "put", "finding", "--file", f.to_str().unwrap()],
    );
    assert!(o.code != 0, "{}", o.all());
}

#[test]
fn unit_owns_answers_inside_and_outside_and_names_the_entry() {
    let fx = Fx::tiny_project();
    let a = fx
        .must(&["unit", "owns", "U-1", "src/hello.txt", "--json"])
        .json();
    assert_eq!(a["inside"], true);
    assert_eq!(a["pattern"], "src/hello.txt");
    assert!(a["line"].as_str().unwrap().contains("`src/hello.txt`"));
    let b = fx
        .must(&["unit", "owns", "U-1", "src/other.rs", "--json"])
        .json();
    assert_eq!(b["inside"], false);
    assert!(b["pattern"].is_null());
    let line = b["line"].as_str().unwrap();
    assert!(line.contains("reviewer"), "{line}");
    // From a working copy the unit is the copy's own.
    let fx = Fx::new();
    let wc = running_unit(&fx);
    let o = fx.must_in(&wc, &["unit", "owns", "src/hello.txt", "--json"]);
    assert_eq!(o.json()["inside"], true);
    let o = fx.must_in(&wc, &["unit", "owns", "docs/x.md", "--json"]);
    assert_eq!(o.json()["inside"], false);
}

#[test]
fn a_builders_brief_holds_the_whole_list_one_path_a_line() {
    let fx = Fx::tiny_project();
    let files: Vec<String> = (0..168).map(|i| format!("\"src/gen/f{i}.txt\"")).collect();
    let o = fx.put(
        "unit",
        &format!(
            "id=\"U-9\"\nkind=\"unit\"\ntitle=\"Many\"\ndelivers=[\"R-1\"]\nfiles=[{}]\ncheckpoint=\"K-1\"\nestimate=1\n",
            files.join(",")
        ),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let md = brief(&fx, "U-9", "builder");
    for i in 0..168 {
        assert!(
            md.lines().any(|l| l == format!("- `src/gen/f{i}.txt`")),
            "f{i}"
        );
    }
    assert!(md.contains("bf unit owns <path>"), "{md}");
    assert!(md.contains("recommendation"), "{md}");
    // The implementer's file carries the sentence.
    let role = fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../harness/claude/agents/implementer.md"),
    )
    .unwrap();
    assert!(role.contains("a file outside the list needs its reason in your report"));
}

fn later_plan(fx: &Fx) {
    for (k, t) in [
        ("unit", "id=\"U-3\"\nkind=\"unit\"\ntitle=\"Late\"\ndelivers=[\"R-1\"]\nfiles=[\"src/late.txt\"]\ncheckpoint=\"K-2\"\nestimate=1\n"),
        ("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"Reads the greeting\"\nhow=\"command\"\ncommand=\"test -f src/hello.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nneeds=[\"src/hello.txt\"]\n"),
        ("check", "id=\"X-5\"\nkind=\"check\"\ntitle=\"Reads docs\"\nhow=\"command\"\ncommand=\"test -f docs/other.md\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nneeds=[\"docs/other.md\"]\n"),
        ("check", "id=\"X-6\"\nkind=\"check\"\ntitle=\"Names nothing\"\nhow=\"command\"\ncommand=\"true\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("checkpoint", "id=\"K-2\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"Late\"\nafter=[\"U-3\"]\nproves=[\"R-1\"]\nchecks=[\"X-4\",\"X-5\",\"X-6\"]\n"),
    ] {
        let o = fx.put(k, t);
        assert_eq!(o.code, 0, "{k}: {}", o.all());
    }
    fx.commit_all("late plan");
}

#[test]
fn a_reviewers_brief_lists_the_later_checks_that_read_its_content() {
    let fx = Fx::tiny_project();
    later_plan(&fx);
    let md = brief(&fx, "U-1", "reviewer");
    assert!(
        md.contains("## Later checks that read this content"),
        "{md}"
    );
    assert!(
        md.contains("X-4") && md.contains("test -f src/hello.txt"),
        "{md}"
    );
    assert!(md.contains("not to be removed as unused"), "{md}");
    assert!(!md.contains("X-5") && !md.contains("X-6"), "{md}");
    // A unit whose content no later check names gets no such section.
    let md = brief(&fx, "U-2", "reviewer");
    assert!(!md.contains("Later checks"), "{md}");
}

#[test]
fn a_reviewers_brief_lists_the_findings_already_filed() {
    let fx = Fx::tiny_project();
    let o = fx.put(
        "finding",
        "id=\"F-1\"\nkind=\"finding\"\ntitle=\"A secret in the diff\"\nunit=\"U-1\"\nseverity=\"high\"\nwhere=\"src/hello.txt\"\naction=\"Remove the key\"\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let md = brief(&fx, "U-1", "security-auditor");
    assert!(md.contains("## Findings already filed"), "{md}");
    assert!(md.contains("F-1"), "{md}");
    let md = brief(&fx, "U-1", "reviewer");
    assert!(md.contains("F-1"), "{md}");
}

#[test]
fn the_fix_designers_brief_names_the_report_and_the_layers_and_no_note() {
    let fx = Fx::tiny_project();
    let p = fx.project();
    let path = bf::roles::design::fix_designer_brief(
        &p,
        "K-1",
        "The review found a gap in the close rule.",
        &[("Team".to_string(), "Keep fixes small.".to_string())],
    )
    .unwrap();
    let md = fs::read_to_string(path).unwrap();
    assert!(md.contains("# Brief: K-1 as fix-designer"), "{md}");
    assert!(
        md.contains("The review found a gap in the close rule."),
        "{md}"
    );
    assert!(
        md.contains("### Team") && md.contains("Keep fixes small."),
        "{md}"
    );
    assert!(!md.to_lowercase().contains("code knowledge"), "{md}");
    // The engine writes the same brief through `bf brief`.
    let md = brief(&fx, "K-1", "fix-designer");
    assert!(md.contains("# Brief: K-1 as fix-designer"), "{md}");
}

#[test]
fn every_brief_names_its_space_and_intent_right_after_its_title() {
    let fx = Fx::tiny_project();
    fx.put(
        "threat",
        "id=\"T-1\"\nkind=\"threat\"\ntitle=\"t\"\nprotects=\"x\"\nattack=\"y\"\nmitigation=\"z\"\n",
    );
    for (subject, role) in [
        ("U-1", "builder"),
        ("U-1", "reviewer"),
        ("U-1", "verifier"),
        ("U-1", "uiux-verifier"),
        ("K-1", "verifier"),
        ("K-1", "fix-designer"),
        ("design", "lawyer"),
    ] {
        let md = brief(&fx, subject, role);
        let lines: Vec<&str> = md.lines().collect();
        assert!(lines[0].starts_with("# Brief:"), "{subject} {role}: {md}");
        assert!(
            lines[2].starts_with("Space: ") && lines[2].contains("Intent: "),
            "{subject} {role}: {md}"
        );
    }
}

// ---- the plan check: the notes and the validation of `needs`

#[test]
fn the_plan_notes_a_later_check_that_names_no_path_and_says_nothing_of_one_that_does() {
    let fx = Fx::tiny_project();
    later_plan(&fx);
    let pl = bf::plan::load(&fx.project()).unwrap();
    let notes = pl.notes.join("\n");
    assert!(
        notes.contains("X-6") && notes.contains("names no path in `needs`"),
        "{notes}"
    );
    assert!(!notes.contains("X-4") && !notes.contains("X-5"), "{notes}");
    // A note is no refusal.
    assert!(
        !pl.problems.iter().any(|x| x.contains("X-6")),
        "{:?}",
        pl.problems
    );
    // The unit checks of a later checkpoint are told too, as the briefs list them.
    let o = fx.put("check", "id=\"X-8\"\nkind=\"check\"\ntitle=\"Late unit check\"\nhow=\"command\"\ncommand=\"true\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-3\"\n");
    assert_eq!(o.code, 0, "{}", o.all());
    let pl = bf::plan::load(&fx.project()).unwrap();
    assert!(pl.notes.join("\n").contains("X-8"), "{:?}", pl.notes);
}

#[test]
fn a_needs_entry_shaped_like_a_check_id_must_name_a_check() {
    let fx = Fx::tiny_project();
    later_plan(&fx);
    let o = fx.put("check", "id=\"X-7\"\nkind=\"check\"\ntitle=\"Waits\"\nhow=\"command\"\ncommand=\"true\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nneeds=[\"X-77\",\"x-3\",\"src/hello.txt\"]\n");
    assert_eq!(o.code, 0, "{}", o.all());
    let pl = bf::plan::load(&fx.project()).unwrap();
    let bad = pl.problems.join("\n");
    assert!(bad.contains("X-7") && bad.contains("X-77"), "{bad}");
    assert!(bad.contains("x-3"), "{bad}");
    assert!(!bad.contains("src/hello.txt"), "{bad}");
    // Named rightly, and mixed with a path, it is no problem.
    let o = fx.put("check", "id=\"X-9\"\nkind=\"check\"\ntitle=\"Waits\"\nhow=\"command\"\ncommand=\"true\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nneeds=[\"X-3\",\"src/hello.txt\"]\n");
    assert_eq!(o.code, 0, "{}", o.all());
    let pl = bf::plan::load(&fx.project()).unwrap();
    assert!(
        !pl.problems.iter().any(|x| x.contains("X-9")),
        "{:?}",
        pl.problems
    );
}

// ---- R-51 on an amendment and on the UI stage

#[test]
fn the_uiux_verifiers_stage_token_files_a_finding_of_the_ui_stage_and_of_its_amendment() {
    use bf::checks::review::may_put_finding;
    let fx = Fx::new();
    fx.tiny();
    fx.must(&["amend", "open", "R-2", "C-1", "--json"]);
    fx.set_policy("tokens = false", "tokens = true");
    let p = fx.project();
    let st = bf::events::replay(&p).unwrap();
    let tok = bf::run::issue_token(&p, "A-1:uiux-verifier:ui").unwrap();
    let rec = |extra: &str| -> serde_json::Value {
        toml::from_str(&format!(
            "id=\"F-1\"\nkind=\"finding\"\ntitle=\"t\"\nseverity=\"low\"\n{extra}"
        ))
        .unwrap()
    };
    // A finding of the UI stage of the amendment, and one of the amendment itself.
    may_put_finding(
        &p,
        &st,
        &rec("amendment=\"A-1\"\ngate=\"ui\"\n"),
        None,
        Some(&tok),
    )
    .unwrap();
    may_put_finding(&p, &st, &rec("amendment=\"A-1\"\n"), None, Some(&tok)).unwrap();
    // No token, and a wrong one, are refused.
    assert!(may_put_finding(
        &p,
        &st,
        &rec("amendment=\"A-1\"\ngate=\"ui\"\n"),
        None,
        None
    )
    .is_err());
    assert!(may_put_finding(&p, &st, &rec("amendment=\"A-1\"\n"), None, Some("nope")).is_err());
    // A request for a stage review stays with the solo amendment reviewer.
    assert!(may_put_finding(
        &p,
        &st,
        &rec("amendment=\"A-1\"\nasks=\"plan\"\n"),
        None,
        Some(&tok)
    )
    .is_err());
    // The UI stage of the design (no amendment) is no gate that needs a token.
    may_put_finding(&p, &st, &rec("gate=\"ui\"\n"), None, None).unwrap();
}

// ---- later checks and findings in the checkpoint reviewer's and the fix's briefs

fn later_records(fx: &Fx) {
    for (k, t) in [
        ("requirement", "id=\"R-2\"\nkind=\"requirement\"\ntitle=\"Later\"\nacceptance=[\"y\"]\n"),
        ("unit", "id=\"U-2\"\nkind=\"unit\"\ntitle=\"Late\"\ndelivers=[\"R-2\"]\nfiles=[\"src/late.txt\"]\ncheckpoint=\"K-2\"\nestimate=1\n"),
        ("check", "id=\"X-7\"\nkind=\"check\"\ntitle=\"Late unit\"\nhow=\"command\"\ncommand=\"true\"\nproves=[\"R-2\"]\nscope=\"unit\"\nunit=\"U-2\"\n"),
        ("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"Reads a\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-2\"]\nscope=\"checkpoint\"\nneeds=[\"src/a.txt\"]\n"),
        ("check", "id=\"X-5\"\nkind=\"check\"\ntitle=\"Reads docs\"\nhow=\"command\"\ncommand=\"test -f docs/other.md\"\nproves=[\"R-2\"]\nscope=\"checkpoint\"\nneeds=[\"docs/other.md\"]\n"),
        ("check", "id=\"X-6\"\nkind=\"check\"\ntitle=\"Names nothing\"\nhow=\"command\"\ncommand=\"true\"\nproves=[\"R-2\"]\nscope=\"checkpoint\"\n"),
        ("checkpoint", "id=\"K-2\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"Late\"\nafter=[\"U-2\"]\nproves=[\"R-2\"]\nchecks=[\"X-4\",\"X-5\",\"X-6\"]\n"),
    ] {
        let r = fx.put(k, t);
        assert_eq!(r.code, 0, "{k}: {}", r.all());
    }
}

fn assert_later(md: &str, what: &str) {
    assert!(
        md.contains("## Later checks that read this content"),
        "{what}: {md}"
    );
    assert!(
        md.contains("X-4") && md.contains("test -f src/a.txt"),
        "{what}: {md}"
    );
    assert!(md.contains("not to be removed as unused"), "{what}: {md}");
    assert!(!md.contains("X-5") && !md.contains("X-6"), "{what}: {md}");
}

fn assert_place(md: &str, what: &str) {
    let lines: Vec<&str> = md.lines().collect();
    assert!(
        lines[0].starts_with("# Brief:")
            && lines[2].starts_with("Space: ")
            && lines[2].contains("Intent: "),
        "{what}: {md}"
    );
}

#[test]
fn the_checkpoint_reviewers_brief_lists_later_checks_and_the_findings_filed() {
    let fx = Fx::new();
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\",\"X-3\"]\n".to_string()),
    ] {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}", r.all());
    }
    later_records(&fx);
    // The last checkpoint lists the review check too, as the plan requires.
    fs::write(
        fx.root.join("factory/records/K-2.toml"),
        "id=\"K-2\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"Late\"\nafter=[\"U-2\"]\nproves=[\"R-2\"]\nchecks=[\"X-4\",\"X-5\",\"X-6\",\"X-3\"]\n",
    )
    .unwrap();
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
    let o = fx.put(
        "finding",
        "id=\"F-1\"\nkind=\"finding\"\ntitle=\"An earlier gap\"\nunit=\"U-1\"\nseverity=\"low\"\nwhere=\"src/a.txt\"\naction=\"Look again\"\noutcome=\"fixed\"\n",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let md = brief(&fx, "K-1", "reviewer");
    assert_later(&md, "checkpoint reviewer");
    assert!(
        md.contains("## Findings already filed") && md.contains("F-1"),
        "{md}"
    );
    assert_place(&md, "checkpoint reviewer");
}

const MANY: usize = 100;

/// A checkpoint whose check fails, so its fix is open; later checks name `src/a.txt`; U-1 lists many files.
fn open_fix(fx: &Fx) -> PathBuf {
    let many: Vec<String> = (0..MANY)
        .map(|i| format!("\"docs/gen/f{i}.txt\""))
        .collect();
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"x\"\nacceptance=[\"y\"]\n".to_string()),
        ("unit", format!("id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\",\"tests/a_test.txt\",{}]\ncheckpoint=\"K-1\"\n", many.join(","))),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"grep -q fixed src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n".to_string()),
    ] {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}", r.all());
    }
    later_records(fx);
    fx.commit_all("records");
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
    let k = fx.work("K-1");
    let o = fx.bf_in(
        &k,
        &[
            "evidence",
            "run",
            "X-2",
            "--",
            "grep",
            "-q",
            "fixed",
            "src/a.txt",
        ],
    );
    assert!(!o.all().is_empty());
    let n = fx.must(&["next", "--json"]).json();
    assert!(
        n["directives"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["action"] == "fix-checkpoint"),
        "{n}"
    );
    k
}

#[test]
fn the_fix_briefs_list_later_checks_the_whole_file_list_and_name_space_and_intent() {
    let fx = Fx::new();
    let k = open_fix(&fx);
    for role in ["builder", "reviewer", "fix-designer"] {
        let md = brief(&fx, "K-1", role);
        assert_later(&md, role);
        assert_place(&md, role);
    }
    // The builder's list is whole past 80 entries, one path a line.
    let md = brief(&fx, "K-1", "builder");
    for i in 0..MANY {
        assert!(
            md.lines().any(|l| l == format!("- `docs/gen/f{i}.txt`")),
            "f{i}"
        );
    }
    assert!(md.contains("bf unit owns <path>"), "{md}");
    // The same function the engine calls for the fix designer takes the report and the layers.
    let path =
        bf::roles::design::fix_designer_brief(&fx.project(), "K-1", "A report.", &[]).unwrap();
    let md = fs::read_to_string(path).unwrap();
    assert!(
        md.contains("## The checkpoint's code") && md.contains("bf/K-1"),
        "{md}"
    );
    // `bf unit owns` from the checkpoint's copy.
    let o = fx.must_in(&k, &["unit", "owns", "docs/gen/f99.txt", "--json"]);
    assert_eq!(o.json()["inside"], true, "{}", o.all());
    let o = fx.must_in(&k, &["unit", "owns", "docs/elsewhere.md", "--json"]);
    assert_eq!(o.json()["inside"], false);
    assert!(o.json()["line"].as_str().unwrap().contains("reviewer"));
    // The answer agrees with what the reviewer is shown: matching is by case.
    let o = fx.must_in(&k, &["unit", "owns", "DOCS/gen/f1.txt", "--json"]);
    assert_eq!(o.json()["inside"], false);
}

#[test]
fn a_review_brief_and_a_unit_brief_name_space_and_intent_too() {
    let fx = Fx::tiny_project();
    let o = fx.must(&["review", "brief", "requirements", "--json"]);
    let md = fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap();
    assert_place(&md, "design review brief");
    assert_eq!(md.matches("Space: ").count(), 1, "{md}");
}

#[test]
fn the_uiux_verifiers_stage_token_files_only_its_own_kind_of_finding() {
    use bf::checks::review::may_put_finding;
    let fx = Fx::new();
    fx.tiny();
    fx.must(&["amend", "open", "R-2", "C-1", "--json"]);
    fx.set_policy("tokens = false", "tokens = true");
    let p = fx.project();
    let st = bf::events::replay(&p).unwrap();
    let tok = bf::run::issue_token(&p, "A-1:uiux-verifier:ui").unwrap();
    let rec = |extra: &str| -> serde_json::Value {
        toml::from_str(&format!(
            "id=\"F-1\"\nkind=\"finding\"\ntitle=\"t\"\nseverity=\"low\"\n{extra}"
        ))
        .unwrap()
    };
    // Another stage's finding is refused under the verifier's token.
    assert!(may_put_finding(
        &p,
        &st,
        &rec("amendment=\"A-1\"\ngate=\"requirements\"\n"),
        None,
        Some(&tok)
    )
    .is_err());
    // A finding another reviewer filed is not re-put by the verifier; its own (gate ui) is.
    let theirs = rec("amendment=\"A-1\"\ngate=\"requirements\"\n");
    assert!(may_put_finding(
        &p,
        &st,
        &rec("amendment=\"A-1\"\ngate=\"ui\"\n"),
        Some(&theirs),
        Some(&tok)
    )
    .is_err());
    let solo = rec("amendment=\"A-1\"\nasks=\"plan\"\n");
    assert!(may_put_finding(
        &p,
        &st,
        &rec("amendment=\"A-1\"\n"),
        Some(&solo),
        Some(&tok)
    )
    .is_err());
    let own = rec("amendment=\"A-1\"\ngate=\"ui\"\n");
    may_put_finding(&p, &st, &own, Some(&own), Some(&tok)).unwrap();
    // A request for a stage review stays refused, new or not.
    assert!(may_put_finding(
        &p,
        &st,
        &rec("amendment=\"A-1\"\ngate=\"ui\"\nasks=\"plan\"\n"),
        None,
        Some(&tok)
    )
    .is_err());
}

//! U-25 (R-64, D-22, D-30, TH-14, R-81 acceptance 10): the designer of a checkpoint fix. After a review files a
//! critical, high or medium finding, a strong-tier designer designs the fix and says `go` or `ask`; the engine
//! holds the builder on `ask` only, and the fix's builder and reviewer work from the stored design.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// One unit landed, one checkpoint with a command check and the review; the design switch on.
fn project(fx: &Fx) {
    fx.set_policy("fix_design = false", "fix_design = true");
    let ids = ["\"X-2\"", "\"X-3\""];
    let recs: Vec<(&str, String)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
        ("checkpoint", format!("id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[{}]\n", ids.join(","))),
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

fn finding(title: &str, severity: &str) -> Value {
    json!({"title": title, "severity": severity, "where": "src/a.txt:1", "action": "change it"})
}

fn review_with(fx: &Fx, findings: Vec<Value>) {
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    fx.bf_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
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
        ],
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": findings})
            .to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn state(fx: &Fx) -> bf::events::State {
    bf::events::replay(&fx.project()).unwrap()
}

fn fix(fx: &Fx) -> bf::events::CkFixOpen {
    state(fx).ck_fix.expect("a fix is open")
}

fn directives(fx: &Fx) -> Vec<Value> {
    fx.must(&["next", "--json"]).json()["directives"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn directive(fx: &Fx, action: &str) -> Option<Value> {
    directives(fx).into_iter().find(|d| d["action"] == action)
}

fn events_of(fx: &Fx, kind: &str) -> Vec<Value> {
    fs::read_to_string(fx.root.join("factory/log/events.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["kind"] == kind)
        .collect()
}

fn item(id: &str) -> Value {
    json!({"id": id, "what": "change the line", "where": ["src/a.txt"]})
}

fn designed(fx: &Fx, word: Option<&str>, why: &str, items: Value) -> Out {
    let mut a = vec![
        "report",
        "K-1",
        "--result",
        "built",
        "--role",
        "fix-designer",
    ];
    if let Some(w) = word {
        a.extend(["--word", w]);
    }
    if !why.is_empty() {
        a.extend(["--why", why]);
    }
    a.extend(["--findings", "-"]);
    fx.bf_stdin(&fx.root, &a, &items.to_string())
}

fn fix_brief(fx: &Fx, role: &str) -> String {
    let o = fx.must(&["brief", "K-1", "--role", role, "--json"]);
    fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap()
}

/// The review files a high finding (r1.1) and the fix is open at its design.
fn open_design(fx: &Fx) {
    project(fx);
    review_with(fx, vec![finding("the big problem", "high")]);
    assert_eq!(fix(fx).design_step, "work");
}

fn yes(fx: &Fx, said: &str, quote: &str) -> Out {
    fx.human(said);
    fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--design-yes",
        "--quote",
        quote,
        "--json",
    ])
}

#[test]
fn a_high_finding_starts_the_designer_before_any_builder() {
    let fx = Fx::new();
    open_design(&fx);
    let d = directive(&fx, "design-checkpoint-fix").expect("the designer's directive");
    assert_eq!(d["role"], "fix-designer", "{d}");
    assert_eq!(d["tier"], "strong", "{d}");
    assert!(directive(&fx, "fix-checkpoint").is_none());
    // The designer's brief names the findings and no note of code knowledge.
    let md = fix_brief(&fx, "fix-designer");
    assert!(md.contains("the big problem"), "{md}");
    assert!(!md.to_lowercase().contains("code knowledge"), "{md}");
    // The builder cannot report while the design is made.
    let o = fx.bf(&["report", "K-1", "--role", "builder", "--result", "built"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_review_with_only_low_findings_starts_no_designer() {
    let fx = Fx::new();
    project(&fx);
    review_with(&fx, vec![finding("a small thing", "low")]);
    let designing = state(&fx)
        .ck_fix
        .map(|f| f.design_step == "work")
        .unwrap_or(false);
    assert!(!designing);
    assert!(directive(&fx, "design-checkpoint-fix").is_none());
}

#[test]
fn a_report_needs_one_of_the_two_words_and_a_reason_for_ask() {
    let fx = Fx::new();
    open_design(&fx);
    let o = designed(&fx, None, "", json!([item("r1.1")]));
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("--word") && o.stderr.contains("go") && o.stderr.contains("ask"),
        "{}",
        o.stderr
    );
    let o = designed(&fx, Some("maybe"), "", json!([item("r1.1")]));
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("--word"), "{}", o.stderr);
    let o = designed(&fx, Some("ask"), "", json!([item("r1.1")]));
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("--why"), "{}", o.stderr);
    // The plain role report with no word is refused too, and nothing was stored.
    let o = fx.bf(&[
        "report",
        "K-1",
        "--role",
        "fix-designer",
        "--result",
        "built",
    ]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(events_of(&fx, "checkpoint.fix.design").is_empty());
    assert_eq!(fix(&fx).design_step, "work");
}

#[test]
fn a_design_names_every_finding_and_stays_inside_the_units_files() {
    let fx = Fx::new();
    open_design(&fx);
    // No item for r1.1.
    let o = designed(&fx, Some("go"), "", json!([item("r9.9")]));
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("r1.1"), "{}", o.stderr);
    // A file of no unit in an unmarked item.
    let bad = json!([{"id": "r1.1", "what": "x", "where": ["src/elsewhere.txt"]}]);
    let o = designed(&fx, Some("go"), "", bad);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("src/elsewhere.txt"), "{}", o.stderr);
    // An item that says what changes but names no file.
    let o = designed(
        &fx,
        Some("go"),
        "",
        json!([{"id": "r1.1", "what": "x", "where": []}]),
    );
    assert_eq!(o.code, 2, "{}", o.all());
    // A go that marks an item for a change of the plan asks instead.
    let marked = json!([{"id": "r1.1", "marked": true, "record": "U-1"}]);
    let o = designed(&fx, Some("go"), "", marked);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("ask"), "{}", o.stderr);
    assert!(events_of(&fx, "checkpoint.fix.design").is_empty());
}

#[test]
fn a_go_starts_the_builder_at_once_and_both_briefs_carry_the_design() {
    let fx = Fx::new();
    open_design(&fx);
    let o = designed(&fx, Some("go"), "", json!([item("r1.1")]));
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fix(&fx).design_step, "");
    let d = directive(&fx, "fix-checkpoint").expect("the builder's directive");
    assert!(
        d["design"].as_str().unwrap().contains("change the line"),
        "{d}"
    );
    assert!(directive(&fx, "design-checkpoint-fix").is_none());
    let md = fix_brief(&fx, "builder");
    assert!(
        md.contains("The design of the fix") && md.contains("change the line"),
        "{md}"
    );
    let md = fix_brief(&fx, "reviewer");
    assert!(
        md.contains("The design of the fix") && md.contains("change the line"),
        "{md}"
    );
}

#[test]
fn an_ask_holds_the_builder_until_the_humans_words_written_after_it() {
    let fx = Fx::new();
    open_design(&fx);
    fx.human("Before the design: go ahead with anything.");
    let o = designed(
        &fx,
        Some("ask"),
        "the plan may need a change",
        json!([item("r1.1")]),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fix(&fx).design_step, "ask");
    // The human is asked with the design and the reason; no builder directive is given.
    let d = directive(&fx, "decide-fix-design").expect("the ask directive");
    assert!(
        d["note"]
            .as_str()
            .unwrap()
            .contains("the plan may need a change"),
        "{d}"
    );
    assert!(directive(&fx, "fix-checkpoint").is_none());
    let o = fx.bf(&["report", "K-1", "--role", "builder", "--result", "built"]);
    assert_eq!(o.code, 2, "{}", o.all());
    // Words written before the engine asked are refused.
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--design-yes",
        "--quote",
        "go ahead with anything",
    ]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(fix(&fx).design_step, "ask");
    // Words after it release the builder.
    let o = yes(&fx, "Yes, build it like that.", "build it like that");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fix(&fx).design_step, "");
    assert!(directive(&fx, "fix-checkpoint").is_some());
    // The same message decides nothing else.
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--design-redo",
        "--quote",
        "build it like that",
    ]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn the_engine_reads_only_the_word_two_designs_with_the_same_items_differ_by_it() {
    let fx = Fx::new();
    open_design(&fx);
    let o = designed(&fx, Some("go"), "", json!([item("r1.1")]));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(directive(&fx, "fix-checkpoint").is_some());
    let fx2 = Fx::new();
    open_design(&fx2);
    let o = designed(&fx2, Some("ask"), "unsure", json!([item("r1.1")]));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(directive(&fx2, "fix-checkpoint").is_none());
}

#[test]
fn a_marked_item_fills_the_marked_records_and_no_builder_works_on_it() {
    let fx = Fx::new();
    open_design(&fx);
    let items = json!([{"id": "r1.1", "marked": true, "record": "U-1"}]);
    let o = designed(&fx, Some("ask"), "the unit's files need a change", items);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        bf::ckfix::design::marked_records(&state(&fx)),
        vec!["U-1".to_string()]
    );
    // Every item is marked: after the yes there is no builder and the fix closes with no review.
    let o = yes(
        &fx,
        "Yes, I will decide the change.",
        "I will decide the change",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let st = state(&fx);
    assert!(st.ck_fix.is_none(), "the fix closed");
    assert!(directive(&fx, "fix-checkpoint").is_none());
    // The finding is answered by no fix: it is not counted as fixed.
    assert!(st.ck_fixes.last().unwrap().ids.is_empty());
}

#[test]
fn fix_design_the_judge_token_is_refused_for_a_repair_naming_a_record_a_stored_design_marked() {
    let fx = Fx::new();
    open_design(&fx);
    let items = json!([{"id": "r1.1", "marked": true, "record": "U-1"}]);
    let o = designed(&fx, Some("ask"), "the unit's files need a change", items);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(events_of(&fx, "checkpoint.fix.design").len(), 1);
    let open = fx
        .must(&["amend", "open", "--repair", "U-1", "--json"])
        .json();
    let aid = open["amend"].as_str().unwrap().to_string();
    let f = fx.root.join("narrow.json");
    fs::write(
        &f,
        json!({"amend": aid, "keep": open["impact_ids"], "waive": []}).to_string(),
    )
    .unwrap();
    fx.must(&["amend", "narrow", "--file", f.to_str().unwrap()]);
    let o = fx.refused(&["roles", "token", &aid, "judge"]);
    assert!(
        o.stderr.contains("U-1") && o.stderr.contains("marked"),
        "{}",
        o.stderr
    );
}

#[test]
fn a_marked_item_next_to_a_plain_one_is_no_work_of_the_builder() {
    let fx = Fx::new();
    project(&fx);
    review_with(
        &fx,
        vec![
            finding("the big problem", "high"),
            finding("the second problem", "medium"),
        ],
    );
    let items = json!([item("r1.1"), {"id": "r1.2", "marked": true, "record": "U-1"}]);
    let o = designed(&fx, Some("ask"), "the second needs the plan changed", items);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = yes(&fx, "Yes, go on with the first.", "go on with the first");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(fix(&fx).design_step.is_empty());
    let md = fix_brief(&fx, "builder");
    assert!(md.contains("no work of the fix"), "{md}");
}

#[test]
fn words_that_turn_the_design_down_send_it_back_and_the_commits_stay() {
    let fx = Fx::new();
    open_design(&fx);
    let o = designed(&fx, Some("go"), "", json!([item("r1.1")]));
    assert_eq!(o.code, 0, "{}", o.all());
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), "changed by the fix\n").unwrap();
    common::git(&k, &["add", "-A"]);
    common::git(&k, &["commit", "-q", "-m", "fix"]);
    fx.human("No, do it another way.");
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--design-redo",
        "--quote",
        "do it another way",
        "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    // The builder gets no directive until the new design is in; the designer does, with the words.
    assert_eq!(fix(&fx).design_step, "work");
    assert!(directive(&fx, "fix-checkpoint").is_none());
    assert!(directive(&fx, "design-checkpoint-fix").is_some());
    let md = fix_brief(&fx, "fix-designer");
    assert!(
        md.contains("do it another way") && md.contains("src/a.txt"),
        "{md}"
    );
    // The new design must say what stays of the work done.
    let o = designed(&fx, Some("go"), "", json!([item("r1.1")]));
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("commits"), "{}", o.stderr);
    let o = designed(
        &fx,
        Some("go"),
        "",
        json!([item("r1.1"), {"id": "commits", "what": "the line stays, the test is added", "where": ["tests/a_test.txt"]}]),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(directive(&fx, "fix-checkpoint").is_some());
    assert_eq!(fix(&fx).designs, 2);
}

#[test]
fn a_design_report_under_another_token_is_refused_and_no_command_without_words_releases_an_ask() {
    let fx = Fx::new();
    open_design(&fx);
    fx.set_policy("tokens = false", "tokens = true");
    let d = directive(&fx, "design-checkpoint-fix").expect("the designer's directive");
    let tok = d["token"].as_str().unwrap().to_string();
    let a = |t: &str| {
        fx.bf_stdin(
            &fx.root,
            &[
                "report",
                "K-1",
                "--result",
                "built",
                "--role",
                "fix-designer",
                "--word",
                "go",
                "--findings",
                "-",
                "--token",
                t,
            ],
            &json!([item("r1.1")]).to_string(),
        )
    };
    let o = a("not-the-token");
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(fix(&fx).design_step, "work");
    let o = a(&tok);
    assert_eq!(o.code, 0, "{}", o.all());
    // No quote, no release; no flag changes a stored word.
    let o = fx.bf(&["checkpoint", "fix", "K-1", "--design-yes"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn the_skill_names_the_word_and_the_rule_of_the_word() {
    let t = fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../harness/claude/skills/fix-design/SKILL.md"),
    )
    .unwrap();
    assert!(!t.contains("--result designed"));
    assert!(t.contains("Decide the word yourself"), "{t}");
    assert!(t.contains("`go`") && t.contains("`ask`"), "{t}");
    assert!(t.contains("never ask for no reason"), "{t}");
}

/// The report form no harness file holds any more is in the brief the engine writes for the designer.
#[test]
fn the_fix_designers_brief_carries_the_report_form_with_the_word() {
    let fx = Fx::new();
    open_design(&fx);
    let md = fix_brief(&fx, "fix-designer");
    assert!(
        md.contains("--result built --role fix-designer --word go|ask --why"),
        "{md}"
    );
    assert!(!md.contains("--result designed"), "{md}");
}

fn filed(fx: &Fx, quote: &str) {
    let said = format!("{quote} Please fix it.");
    fx.human(&said);
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--human",
        "--quote",
        quote,
        "--fix",
        "--fix-quote",
        "Please fix it.",
        "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn fix_design_a_human_finding_filed_while_the_design_runs_joins_at_once_outside_the_design() {
    // Filed while the designer works.
    let fx = Fx::new();
    open_design(&fx);
    filed(&fx, "The footer is wrong.");
    let adds = events_of(&fx, "checkpoint.fix.add");
    assert_eq!(adds.len(), 1, "{adds:?}");
    assert_eq!(adds[0]["human"], true);
    assert_eq!(adds[0]["step"], "design");
    let f = fix(&fx);
    assert_eq!(
        f.design_step, "work",
        "the design in progress is not disturbed"
    );
    assert!(
        f.outside_design.contains(&"r2.1".to_string()),
        "{:?}",
        f.outside_design
    );
    assert!(state(&fx).ignored.is_empty(), "{:?}", state(&fx).ignored);
    // No second designer directive is given.
    let ds = directives(&fx);
    assert_eq!(
        ds.iter()
            .filter(|d| d["action"] == "design-checkpoint-fix")
            .count(),
        1,
        "{ds:?}"
    );
    assert_eq!(events_of(&fx, "checkpoint.fix.open").len(), 1);
    let o = designed(&fx, Some("go"), "", json!([item("r1.1")]));
    assert_eq!(o.code, 0, "{}", o.all());
    let md = fix_brief(&fx, "builder");
    assert!(md.contains("The footer is wrong."), "{md}");
    assert!(md.contains("outside"), "{md}");

    // Filed while an `ask` design waits for the human's yes.
    let fx = Fx::new();
    open_design(&fx);
    let o = designed(
        &fx,
        Some("ask"),
        "unsure of the close rule",
        json!([item("r1.1")]),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    filed(&fx, "The header is wrong.");
    let adds = events_of(&fx, "checkpoint.fix.add");
    assert_eq!(adds.len(), 1, "{adds:?}");
    assert_eq!(adds[0]["step"], "design");
    let f = fix(&fx);
    assert_eq!(f.design_step, "ask");
    assert!(f.outside_design.contains(&"r2.1".to_string()));
    assert!(directive(&fx, "design-checkpoint-fix").is_none());
    assert!(directive(&fx, "fix-checkpoint").is_none());
    assert_eq!(events_of(&fx, "checkpoint.fix.open").len(), 1);
    // The yes approves the design only; the builder's first brief names the finding outside it.
    let o = yes(&fx, "Yes, build that.", "build that");
    assert_eq!(o.code, 0, "{}", o.all());
    let md = fix_brief(&fx, "builder");
    assert!(
        md.contains("The header is wrong.") && md.contains("outside"),
        "{md}"
    );
}

#[test]
fn fix_design_a_design_turned_down_while_the_fix_is_in_review_goes_back_to_the_builder() {
    let fx = Fx::new();
    open_design(&fx);
    let o = designed(&fx, Some("go"), "", json!([item("r1.1")]));
    assert_eq!(o.code, 0, "{}", o.all());
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), "changed by the fix\n").unwrap();
    common::git(&k, &["add", "-A"]);
    common::git(&k, &["commit", "-q", "-m", "fix"]);
    let o = fx.bf_stdin(
        &k,
        &["report", "K-1", "--role", "builder", "--result", "built"],
        "",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fix(&fx).phase, "review");
    fx.human("No, do it another way.");
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--design-redo",
        "--quote",
        "do it another way",
        "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = designed(
        &fx,
        Some("go"),
        "",
        json!([item("r1.1"), {"id": "commits", "what": "the line stays", "where": ["tests/a_test.txt"]}]),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fix(&fx).phase, "fix");
    assert!(directive(&fx, "fix-checkpoint").is_some());
    assert!(directive(&fx, "review-checkpoint-fix").is_none());
}

#[test]
fn fix_design_a_yes_on_an_all_marked_design_still_starts_a_builder_for_a_human_finding() {
    let fx = Fx::new();
    open_design(&fx);
    let o = designed(
        &fx,
        Some("ask"),
        "the plan must change",
        json!([{"id": "r1.1", "marked": true, "record": "U-1"}]),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    filed(&fx, "The header is wrong.");
    let o = yes(&fx, "Yes, build that.", "build that");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["closed"], false, "{}", o.all());
    assert!(fix(&fx).design_step.is_empty());
    assert!(directive(&fx, "fix-checkpoint").is_some());
}

#[test]
fn fix_design_a_wrong_result_is_refused_naming_the_result_flag() {
    let fx = Fx::new();
    open_design(&fx);
    let o = fx.bf_stdin(
        &fx.root,
        &[
            "report",
            "K-1",
            "--result",
            "designed",
            "--role",
            "fix-designer",
            "--word",
            "go",
            "--findings",
            "-",
        ],
        &json!([item("r1.1")]).to_string(),
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("--result built") && !o.stderr.contains("`--word` with"),
        "{}",
        o.stderr
    );
}

#[test]
fn fix_design_the_designers_brief_carries_areas_acceptance_and_marks_the_outside_finding() {
    let fx = Fx::new();
    open_design(&fx);
    filed(&fx, "The footer is wrong.");
    let md = fix_brief(&fx, "fix-designer");
    assert!(md.contains("the close rule"), "{md}");
    assert!(md.contains("src/a.txt exists"), "{md}");
    assert!(md.contains("r1.1"), "{md}");
    assert!(
        md.contains("r2.1") && md.contains("outside the design"),
        "{md}"
    );
    assert!(!md.contains("finding 2"), "{md}");
}

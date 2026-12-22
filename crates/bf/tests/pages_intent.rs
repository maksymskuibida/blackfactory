//! U-33: the data of an intent's pages: the heading every page carries with its space and its intent, the
//! index with its rows of what waits, the gate page's lists under a record, the checkpoint page's facts and
//! sections, the run page's cost and the plan page's tests and heavy limit (S-2, S-6 to S-10, D-34, D-35).

mod common;
use common::*;
use serde_json::Value;
use std::fs;

fn recs(fx: &Fx, list: &[(&str, &str)]) {
    for (k, t) in list {
        let o = fx.put(k, t);
        assert_eq!(o.code, 0, "{k}: {}", o.all());
    }
}

fn plan_project(fx: &Fx, extra: &[(&str, &str)]) {
    recs(
        fx,
        &[
            ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A\"\nacceptance=[\"src/a.rs exists\"]\n"),
            ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"Part A\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.rs\"]\ntests=\"cargo nextest run --package=x a::\"\ncheckpoint=\"K-1\"\nestimate=1\n"),
            ("unit", "id=\"U-2\"\nkind=\"unit\"\ntitle=\"Part B\"\ndelivers=[\"R-1\"]\nfiles=[\"src/b.rs\"]\nfull_suite=\"the build script reads every test\"\ncheckpoint=\"K-1\"\nestimate=1\n"),
            ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"A\"\nhow=\"command\"\ncommand=\"test -f src/a.rs\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
            ("check", "id=\"X-11\"\nkind=\"check\"\ntitle=\"A\"\nhow=\"command\"\ncommand=\"test -f src/a.rs\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
            ("check", "id=\"X-12\"\nkind=\"check\"\ntitle=\"B\"\nhow=\"command\"\ncommand=\"test -f src/a.rs\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-2\"\n"),
            ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"All\"\nafter=[\"U-1\",\"U-2\"]\nproves=[\"R-1\"]\nchecks=[\"X-1\"]\n"),
        ],
    );
    recs(fx, extra);
    fx.commit_all("records");
}

fn section<'a>(page: &'a Value, id: &str) -> &'a Value {
    page["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("no section {id}: {page}"))
}

fn has_section(page: &Value, id: &str) -> bool {
    page["sections"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == id)
}

fn text_of(v: &Value) -> String {
    v.to_string()
}

fn strip_value(page: &Value, label: &str) -> String {
    page["page"]["context"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["label"] == label)
        .unwrap_or_else(|| panic!("no strip item {label}: {page}"))["value"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn every_page_of_an_intent_carries_its_space_and_its_intent_in_its_heading() {
    let fx = Fx::new();
    plan_project(&fx, &[]);
    let me = fx.project();
    let (space, intent) = (me.space().to_string(), me.intent().to_string());
    for kind in ["index", "plan", "run", "ledger", "coverage", "checkpoint"] {
        let args: Vec<&str> = if kind == "checkpoint" {
            vec!["view", kind, "K-1", "--json"]
        } else {
            vec!["view", kind, "--json"]
        };
        let page = fx.must(&args).json();
        assert_contract(kind, &page);
        assert_eq!(page["space"], space, "{kind}");
        assert_eq!(page["intent"], intent, "{kind}");
        let ctx = page["page"]["context"].as_array().unwrap();
        assert!(ctx.len() >= 3, "{kind}: {page}");
        assert_eq!(ctx[0]["value"], space.as_str(), "{kind}");
        assert_eq!(ctx[1]["value"], intent.as_str(), "{kind}");
        assert!(!ctx[2]["value"].as_str().unwrap().is_empty(), "{kind}");
        let crumbs = page["page"]["crumbs"].as_array().unwrap();
        assert_eq!(crumbs[1], space.as_str(), "{kind}");
        assert_eq!(crumbs[2], intent.as_str(), "{kind}");
        assert_eq!(
            page["page"]["crumb_hrefs"].as_array().unwrap().len(),
            crumbs.len(),
            "{kind}"
        );
    }
    let idx = fx.must(&["view", "index", "--json"]).json();
    assert!(!strip_value(&idx, "Intent").is_empty());
}

#[test]
fn the_index_of_a_new_intent_says_what_the_design_does_first_and_nothing_waits() {
    let fx = Fx::new();
    let page = fx.must(&["view", "index", "--json"]).json();
    assert_contract("index", &page);
    let open = section(&page, "open");
    let rows = open["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{page}");
    assert_eq!(rows[0]["id"], "first-step");
    assert!(rows[0]["needs_you"].is_null() || rows[0]["needs_you"] == false);
    assert_eq!(page["page"]["status"]["tone"], "ok");
    assert!(!has_section(&page, "state"), "{page}");
    assert!(!has_section(&page, "gates"), "{page}");
    assert!(has_section(&page, "decisions"), "{page}");
}

#[test]
fn the_index_lists_a_step_of_the_human_as_a_row_with_its_tag_and_its_link() {
    let fx = Fx::new();
    plan_project(&fx, &[]);
    let o = fx.must(&["gate", "open", "plan"]);
    let _ = o;
    // The round's page is published: only then is the gate the human's step.
    fx.must(&["page", "set", "gate-plan-r1", "https://example.com/p/gate-plan-r1"]);
    let page = fx.must(&["view", "index", "--json"]).json();
    assert_contract("index", &page);
    let rows = section(&page, "open")["rows"].as_array().unwrap();
    let gate = rows
        .iter()
        .find(|r| r["id"].as_str().is_some_and(|i| i.starts_with("gate:")))
        .unwrap_or_else(|| panic!("no gate row: {page}"));
    assert_eq!(gate["needs_you"], true);
    assert!(gate["href"].as_str().unwrap().contains("gate-"), "{gate}");
    assert_eq!(gate["tags"][0]["tone"], "wait");
    assert!(!gate["tags"][0]["text"].as_str().unwrap().is_empty());
    assert_eq!(page["page"]["status"]["tone"], "wait");
    assert_eq!(page["page"]["facts"][1]["value"], rows.len().to_string());
}

#[test]
fn the_index_decisions_section_lists_the_creation_of_a_first_intent_with_no_message() {
    let fx = Fx::new();
    let page = fx.must(&["view", "index", "--json"]).json();
    let dec = section(&page, "decisions");
    assert_eq!(dec["open"], false);
    let rows = dec["rows"].as_array().unwrap();
    assert!(!rows.is_empty(), "{page}");
    assert!(
        text_of(&rows[rows.len() - 1]).contains("No message created it"),
        "{page}"
    );
}

#[test]
fn the_plan_page_shows_tests_the_full_suite_tag_and_the_heavy_limit_tile() {
    let fx = Fx::new();
    plan_project(
        &fx,
        &[
            ("plan_settings", "id=\"PL-1\"\nkind=\"plan_settings\"\ntitle=\"Limits\"\nheavy_limit=2\n"),
            ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"Heavy\"\nhow=\"command\"\ncommand=\"test -f src/a.rs\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nheavy=true\n"),
        ],
    );
    let page = fx.must(&["view", "plan", "--json"]).json();
    assert_contract("plan", &page);
    let facts = page["page"]["facts"].as_array().unwrap();
    let heavy = facts.last().unwrap();
    assert_eq!(heavy["value"], "2", "{page}");
    assert!(
        page["page"]["lede"].as_str().unwrap().contains("X-2"),
        "{page}"
    );
    let units = section(&page, "units")["rows"].as_array().unwrap();
    let u1 = units.iter().find(|r| r["id"] == "U-1").unwrap();
    assert!(u1["body"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["type"] == "code" && b["text"] == "cargo nextest run --package=x a::"));
    let u2 = units.iter().find(|r| r["id"] == "U-2").unwrap();
    assert_eq!(u2["tags"][0]["tone"], "info");
    let heavy_rows = section(&page, "heavy")["rows"].as_array().unwrap();
    assert!(heavy_rows
        .iter()
        .any(|r| r["id"] == "X-2" && r["tags"][0]["text"] == "heavy"));
}

#[test]
fn the_plan_page_with_no_heavy_check_shows_the_word_for_none() {
    let fx = Fx::new();
    plan_project(&fx, &[]);
    let page = fx.must(&["view", "plan", "--json"]).json();
    let heavy = page["page"]["facts"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(heavy["value"], "none", "{page}");
}

#[test]
fn the_run_page_shows_the_recorded_cost_by_unit_and_by_role_and_the_meter() {
    // A run is going: before one starts, the cost section holds the one line that none has (R-46).
    let fx = Fx::new();
    landed(&fx);
    let page = fx.must(&["view", "run", "--json"]).json();
    assert_contract("run", &page);
    let cost = section(&page, "cost");
    let rows = cost["rows"].as_array().unwrap();
    assert!(rows.iter().any(|r| r["id"] == "cost-total"), "{page}");
    assert!(rows.iter().any(|r| r["id"] == "cost-unit"), "{page}");
    assert!(rows.iter().any(|r| r["id"] == "cost-role"), "{page}");
    assert!(rows
        .iter()
        .any(|r| r["id"] == "cost-no-cap" || !cost["blocks"].as_array().unwrap().is_empty()));
    let events = section(&page, "events")["rows"].as_array().unwrap();
    for r in events {
        assert!(r.to_string().len() < 4000, "{r}");
    }
    assert!(events.iter().any(|r| r["id"] == "events-whole-note"));
}

#[test]
fn the_checkpoint_page_has_the_review_facts_and_one_calm_line_before_any_review() {
    let fx = Fx::new();
    plan_project(&fx, &[]);
    let page = fx.must(&["view", "checkpoint", "K-1", "--json"]).json();
    assert_contract("checkpoint", &page);
    let facts = page["page"]["facts"].as_array().unwrap();
    assert!(facts.len() >= 5, "{page}");
    let recovery = facts
        .iter()
        .find(|f| f["label"] == "Recovery reviews")
        .unwrap();
    assert_eq!(recovery["value"], "0");
    assert_eq!(recovery["sub"], "not counted against the limit");
    assert!(!has_section(&page, "findings"));
    assert!(!has_section(&page, "design"));
    let reviews = section(&page, "reviews")["rows"].as_array().unwrap();
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0]["id"], "reviews-none");
}

#[test]
fn a_gate_page_lists_the_documents_a_record_rests_on_and_marks_a_missing_one() {
    let fx = Fx::new();
    recs(
        &fx,
        &[(
            "decision",
            "id=\"D-1\"\nkind=\"decision\"\ntitle=\"Pick\"\nstage=\"architecture\"\nchosen=\"One\"\nrejected=\"Two\"\ntext=\"It follows documents/standard.md and documents/absent.md.\"\n",
        )],
    );
    {
        let p = fx.project();
        let lock = bf::lock::workspace(&p, "test").unwrap();
        bf::spacefiles::write(
            &p,
            &lock,
            "default",
            &[bf::spacefiles::Change::put(
                "documents/standard.md",
                b"A standard.\n".to_vec(),
            )],
            "space.edit.accepted",
            json!({"change": "t"}),
        )
        .unwrap();
    }
    let page = fx.must(&["view", "gate", "architecture", "--json"]).json();
    assert_contract("gate", &page);
    let row = section(&page, "decision")["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "D-1")
        .unwrap()
        .clone();
    let all = text_of(&row["body"]);
    assert!(all.contains("Rests on these documents"), "{row}");
    assert!(all.contains("standard.md (read)"), "{row}");
    assert!(all.contains("absent.md (missing from the folder)"), "{row}");
    assert_eq!(row["needs_you"], true);
    assert!(page["answer"]["prompt"]
        .as_str()
        .unwrap()
        .contains(fx.project().intent()));
}

fn put_document(fx: &Fx, path: &str, bytes: &[u8]) {
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    bf::spacefiles::write(
        &p,
        &lock,
        "default",
        &[bf::spacefiles::Change::put(path, bytes.to_vec())],
        "space.edit.accepted",
        json!({"change": "t"}),
    )
    .unwrap();
}

fn plan_row_of(fx: &Fx, id: &str) -> Value {
    let page = fx.must(&["view", "gate", "plan", "--json"]).json();
    section(&page, "unit")["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap()
        .clone()
}

#[test]
fn a_unit_row_of_the_plan_gate_lists_the_documents_it_names_and_a_missing_one_needs_the_human() {
    let fx = Fx::new();
    plan_project(&fx, &[]);
    put_document(&fx, "documents/standard.md", b"A standard.\n");
    recs(
        &fx,
        &[(
            "unit",
            "id=\"U-3\"\nkind=\"unit\"\ntitle=\"Part C follows documents/standard.md and documents/absent.md\"\ndelivers=[\"R-1\"]\nfiles=[\"src/c.rs\"]\nfull_suite=\"x\"\ncheckpoint=\"K-1\"\nestimate=1\n",
        )],
    );
    fx.commit_all("unit");
    let row = plan_row_of(&fx, "U-3");
    let all = text_of(&row["body"]);
    assert!(all.contains("Rests on these documents"), "{row}");
    assert!(all.contains("standard.md (read)"), "{row}");
    assert!(all.contains("absent.md (missing from the folder)"), "{row}");
    assert_eq!(row["needs_you"], true);
}

#[test]
fn a_pdf_space_document_is_tagged_not_read_with_the_reason_of_its_kind() {
    let fx = Fx::new();
    plan_project(&fx, &[]);
    put_document(&fx, "documents/spec.pdf", b"%PDF-1.4 binary");
    recs(
        &fx,
        &[(
            "unit",
            "id=\"U-3\"\nkind=\"unit\"\ntitle=\"Part C follows documents/spec.pdf\"\ndelivers=[\"R-1\"]\nfiles=[\"src/c.rs\"]\nfull_suite=\"x\"\ncheckpoint=\"K-1\"\nestimate=1\n",
        )],
    );
    fx.commit_all("unit");
    let all = text_of(&plan_row_of(&fx, "U-3")["body"]);
    assert!(
        all.contains("spec.pdf (not read, it is not a plain text or Markdown file"),
        "{all}"
    );
}

#[test]
fn a_markdown_space_document_that_is_not_plain_text_is_tagged_with_its_own_reason() {
    let fx = Fx::new();
    plan_project(&fx, &[]);
    put_document(&fx, "documents/bad.md", &[0x41, 0x00, 0xff, 0xfe, 0x42]);
    recs(
        &fx,
        &[(
            "unit",
            "id=\"U-3\"\nkind=\"unit\"\ntitle=\"Part C follows documents/bad.md\"\ndelivers=[\"R-1\"]\nfiles=[\"src/c.rs\"]\nfull_suite=\"x\"\ncheckpoint=\"K-1\"\nestimate=1\n",
        )],
    );
    fx.commit_all("unit");
    let all = text_of(&plan_row_of(&fx, "U-3")["body"]);
    assert!(
        all.contains("bad.md (not read, its text is not plain text)"),
        "{all}"
    );
    assert!(!all.contains("of a kind"), "{all}");
}

#[test]
fn a_gate_page_never_opened_with_no_record_says_what_is_missing() {
    let fx = Fx::new();
    let page = fx.must(&["view", "gate", "requirements", "--json"]).json();
    assert_contract("gate", &page);
    assert!(text_of(&page).contains("never opened"), "{page}");
}

// ---- the checkpoint, the run and the gate pages with a fix, a question, a mark and a link (S-6, S-7, S-9) ----

use serde_json::json;
use std::io::Write;
use std::path::PathBuf;

/// One unit landed, one checkpoint listing a command check (X-2) and the review (X-3); the run started.
fn landed(fx: &Fx) {
    let recs: Vec<(&str, &str)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n"),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n"),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[\"X-2\",\"X-3\"]\n"),
    ];
    recs_vec(fx, &recs);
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

fn recs_vec(fx: &Fx, list: &[(&str, &str)]) {
    recs(fx, list);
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
    let body = json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": findings});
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
        &body.to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn fix_phase(fx: &Fx) -> Value {
    fx.must(&["status", "--json"]).json()["checkpoint_fix"]["open"]["phase"].clone()
}

fn open_fix(fx: &Fx) {
    review_with(fx, vec![finding("the big problem", "high")]);
    assert_eq!(fix_phase(fx), "fix");
}

fn built_with(fx: &Fx, text: &str) {
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), text).unwrap();
    common::git(&k, &["add", "-A"]);
    common::git(&k, &["commit", "-q", "-m", "fix"]);
    fx.must_in(
        &k,
        &["report", "K-1", "--role", "builder", "--result", "built"],
    );
}

fn fix_review(fx: &Fx, findings: Vec<Value>) -> Out {
    fx.bf_stdin(
        &fx.work("K-1"),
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
        &json!({ "findings": findings }).to_string(),
    )
}

fn cpage(fx: &Fx) -> Value {
    fx.must(&["view", "checkpoint", "K-1", "--json"]).json()
}

fn rows_of(pg: &Value, id: &str) -> Vec<Value> {
    pg["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .unwrap_or_default()
}

fn body_of(row: &Value) -> String {
    row["body"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|b| b.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn tag_texts(row: &Value) -> Vec<String> {
    row["tags"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|t| t["text"].as_str().unwrap_or("").to_string())
        .collect()
}

fn key(k: &str) -> String {
    let t = bf::strings::t(k, &[]);
    assert!(!t.is_empty(), "the key {k} has no text");
    t
}

#[test]
fn a_fix_names_each_round_as_a_round_of_the_same_fix_and_its_review_a_fix_review() {
    let fx = Fx::new();
    landed(&fx);
    open_fix(&fx);
    built_with(&fx, "changed by the fix\n");
    let o = fix_review(&fx, vec![finding("low one", "low")]);
    assert_eq!(o.code, 0, "{}", o.all());
    let pg = cpage(&fx);
    assert_contract("checkpoint", &pg);
    let fixes = rows_of(&pg, "fixes");
    let body = body_of(fixes.last().expect("the open fix"));
    assert!(
        body.contains("Round 1 of the same fix: Fix review judged content"),
        "{body}"
    );
    assert!(!body.contains("Review round"), "{body}");
    assert!(
        body.contains("Set off by: findings of the checkpoint review."),
        "{body}"
    );
    assert!(
        body.contains("Files changed: recorded when the fix finishes."),
        "{body}"
    );
    assert!(body.contains("Units: none attributed yet."), "{body}");
}

#[test]
fn a_parked_fix_carries_its_tag_and_its_step_and_waits_for_the_human() {
    let fx = Fx::new();
    fx.set_policy("max_rounds = 3", "max_rounds = 1");
    landed(&fx);
    open_fix(&fx);
    built_with(&fx, "changed by the fix\n");
    assert_eq!(
        fix_review(&fx, vec![finding("still wrong", "high")]).code,
        0
    );
    built_with(&fx, "changed again\n");
    assert_eq!(fix_review(&fx, vec![finding("and again", "high")]).code, 0);
    assert_eq!(fix_phase(&fx), "parked");
    let pg = cpage(&fx);
    let fixes = rows_of(&pg, "fixes");
    let row = fixes.last().unwrap();
    assert_eq!(row["needs_you"], true, "{row}");
    assert!(
        tag_texts(row).contains(&key("page.waits.kind.fix_parked")),
        "{row}"
    );
    let step = bf::waits::sentence(
        bf::waits::Kind::FixParked,
        "",
        "K-1",
        "",
        &json!({"checkpoint": "K-1"}),
    );
    assert!(body_of(row).contains(&step), "{row}");
    assert!(body_of(row).contains("Round 2 of the same fix"), "{row}");
}

#[test]
fn a_finding_decided_while_a_fix_is_open_says_it_left_the_fix_and_the_fix_says_it_had_commits() {
    let fx = Fx::new();
    landed(&fx);
    review_with(
        &fx,
        vec![
            finding("the big problem", "high"),
            finding("the other problem", "high"),
        ],
    );
    built_with(&fx, "changed by the fix\n");
    fx.human("I accept finding r1.2, accept it for K-1.");
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--accept",
        "r1.2",
        "--reason",
        "the human gave this reason for the accept",
        "--quote",
        "accept it for K-1",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let pg = cpage(&fx);
    let row = rows_of(&pg, "findings")
        .into_iter()
        .find(|r| r["id"] == "r1.2")
        .expect("the finding row");
    assert!(
        body_of(&row).contains(&key("page.finding.left_fix")),
        "{row}"
    );
    let fixes = rows_of(&pg, "fixes");
    let fix = body_of(fixes.last().expect("the open fix"));
    assert!(fix.contains(&key("page.fix.had_commits")), "{fix}");
}

#[test]
fn a_receipt_written_from_the_humans_decisions_is_tagged_and_lists_the_findings() {
    let fx = Fx::new();
    landed(&fx);
    open_fix(&fx);
    fx.human("I accept finding r1.1, accept it for K-1.");
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--accept",
        "r1.1",
        "--reason",
        "the human gave this reason for the accept",
        "--quote",
        "accept it for K-1",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let pg = cpage(&fx);
    assert_contract("checkpoint", &pg);
    let reviews = rows_of(&pg, "reviews");
    let row = reviews
        .iter()
        .find(|r| r["id"] == "round-1")
        .unwrap_or_else(|| panic!("no review row: {pg}"));
    assert!(
        tag_texts(row).contains(&key("page.review.receipt.by_decisions")),
        "{row}"
    );
    assert!(body_of(row).contains("r1.1 accepted"), "{row}");
}

#[test]
fn a_review_with_no_decision_receipt_carries_no_decisions_tag() {
    let fx = Fx::new();
    landed(&fx);
    open_fix(&fx);
    let pg = cpage(&fx);
    let reviews = rows_of(&pg, "reviews");
    let row = reviews.iter().find(|r| r["id"] == "round-1").unwrap();
    assert!(
        !tag_texts(row).contains(&key("page.review.receipt.by_decisions")),
        "{row}"
    );
}

#[test]
fn a_workers_question_on_the_checkpoint_is_one_row_above_the_findings() {
    let fx = Fx::new();
    landed(&fx);
    let o = fx.bf(&[
        "ask",
        "--unit",
        "K-1",
        "--title",
        "Which of the two should win?",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let pg = cpage(&fx);
    assert_contract("checkpoint", &pg);
    let sections = pg["sections"].as_array().unwrap();
    assert_eq!(sections[0]["id"], "question", "{pg}");
    let rows = rows_of(&pg, "question");
    assert_eq!(rows.len(), 1, "{pg}");
    assert_eq!(rows[0]["needs_you"], true);
    assert_eq!(rows[0]["title"], "Which of the two should win?");
    assert!(tag_texts(&rows[0]).contains(&key("page.waits.kind.worker_question")));
    // The run page leads the same entry to a row of its own.
    let run = fx.must(&["view", "run", "--json"]).json();
    assert_contract("run", &run);
    let units = rows_of(&run, "units");
    let q = units
        .iter()
        .find(|r| {
            r["id"]
                .as_str()
                .is_some_and(|i| i.starts_with("worker_question:"))
        })
        .unwrap_or_else(|| panic!("no question row: {run}"));
    assert_eq!(q["needs_you"], true);
    assert!(tag_texts(q).contains(&key("page.waits.kind.worker_question")));
}

#[test]
fn a_check_marked_failed_waits_for_the_human_with_its_tag_and_its_step() {
    let fx = Fx::new();
    landed(&fx);
    // The checkpoint's working copy exists once its review is briefed.
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    assert!(fx.work("K-1").join(".git").exists());
    let o = fx.bf_stdin(
        &fx.work("K-1"),
        &["evidence", "fail", "X-2", "--reason", "the service is down"],
        "",
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let pg = cpage(&fx);
    assert_contract("checkpoint", &pg);
    let proofs = rows_of(&pg, "proofs");
    let row = proofs
        .iter()
        .find(|r| r["needs_you"] == true)
        .unwrap_or_else(|| panic!("no waiting proof: {pg}"));
    assert!(
        tag_texts(row).contains(&key("page.waits.kind.check")),
        "{row}"
    );
    let step = bf::waits::sentence(bf::waits::Kind::Check, "failed", "X-2", "", &json!({}));
    assert!(body_of(row).contains(&step), "{row}");
    // An unmarked proof row carries no tag and no step.
    let fx2 = Fx::new();
    landed(&fx2);
    for r in rows_of(&cpage(&fx2), "proofs") {
        assert_eq!(r["needs_you"], false, "{r}");
        assert!(tag_texts(&r).is_empty(), "{r}");
    }
}

#[test]
fn a_unit_whose_report_is_taken_carries_its_tag_and_no_step() {
    let fx = Fx::new();
    landed(&fx);
    let held = bf::lock::taking(&fx.project(), "U-1").unwrap();
    assert!(held.is_some());
    let run = fx.must(&["view", "run", "--json"]).json();
    let units = rows_of(&run, "units");
    let u1 = units.iter().find(|r| r["id"] == "U-1").unwrap();
    assert!(
        tag_texts(u1).contains(&key("page.run.unit.report_taken")),
        "{u1}"
    );
    assert_eq!(u1["needs_you"], false, "{u1}");
    drop(held);
    let run = fx.must(&["view", "run", "--json"]).json();
    let units = rows_of(&run, "units");
    let u1 = units.iter().find(|r| r["id"] == "U-1").unwrap();
    assert!(
        !tag_texts(u1).contains(&key("page.run.unit.report_taken")),
        "{u1}"
    );
}

#[test]
fn the_run_page_says_when_the_main_branch_holds_work_the_intent_lacks_and_asks_no_step() {
    let fx = Fx::new();
    landed(&fx);
    fs::create_dir_all(fx.root.join("src")).unwrap();
    fs::write(fx.root.join("src/main_work.txt"), "from main\n").unwrap();
    common::git(&fx.root, &["add", "src/main_work.txt"]);
    common::git(&fx.root, &["commit", "-q", "-m", "work on main"]);
    let run = fx.must(&["view", "run", "--json"]).json();
    assert_contract("run", &run);
    let units = rows_of(&run, "units");
    let row = units
        .iter()
        .find(|r| {
            r["id"]
                .as_str()
                .is_some_and(|i| i.starts_with("main-ahead-"))
        })
        .unwrap_or_else(|| panic!("no main-ahead row: {run}"));
    assert_eq!(row["needs_you"], false, "{row}");
    assert!(
        row["title"]
            .as_str()
            .unwrap()
            .contains("bf checkpoint sync K-1"),
        "{row}"
    );
}

#[test]
fn the_workspace_space_and_rules_kinds_are_routed_to_the_workspace_module() {
    let fx = Fx::new();
    for kind in ["workspace", "space", "rules"] {
        let o = fx.bf(&["view", kind, "--json"]);
        assert_eq!(o.code, 0, "{kind}: {}", o.all());
        assert_eq!(o.json()["kind"], kind);
    }
    assert_eq!(fx.bf(&["view", "index", "--json"]).code, 0);
    assert!(bf::view::workspace::handles("rules") && !bf::view::workspace::handles("index"));
}

#[test]
fn an_archived_intent_has_one_line_under_the_header_that_names_the_way_back() {
    let fx = Fx::new();
    fx.human("archive the intent first");
    let o = fx.bf(&[
        "intent",
        "archive",
        "first",
        "--quote",
        "archive the intent first",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf(&[
        "--space", "default", "--intent", "first", "view", "index", "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let page = o.json();
    assert_contract("index", &page);
    assert_eq!(page["sections"][0]["id"], "archived", "{page}");
    let row = &page["sections"][0]["rows"][0];
    assert_eq!(row["title"], key("page.index.archived.note"), "{page}");
    assert_eq!(
        page["page"]["status"]["text"],
        key("page.index.status.archived")
    );
    // A live intent has no such line.
    let live = Fx::new();
    assert!(!has_section(
        &live.must(&["view", "index", "--json"]).json(),
        "archived"
    ));
}

// ---- the gate page of an intent that links to another (S-6, R-28) ----

const SESSION: &str = "sess-links";

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": SESSION,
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
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

/// The first intent holds the tiny design approved at every gate, and a second intent `beta` is made.
fn two_intents(fx: &Fx) {
    fx.tiny();
    fx.human("yes, this is a test run");
    fx.must(&["test-mode", "grant", "--quote", "yes, this is a test run"]);
    for kind in ["idea", "requirements", "ui", "architecture", "plan"] {
        if kind != "idea" {
            fx.must(&["gate", "open", kind]);
        }
        let gid = format!("{kind}-r1");
        let a = fx.bf(&["gate", "approve", &gid, "--simulated", "--json"]);
        if kind != "idea" {
            assert_eq!(a.code, 0, "{kind}: {}", a.all());
        }
    }
    let words = "Start the beta work.";
    say(fx, words);
    let o = bfs(fx, &["intent", "new", "beta", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = fx.root.join("beta-rec.toml");
    fs::write(
        &f,
        "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"Leans on the first\"\nacceptance=[\"it holds\"]\nlinks=[\"first:R-1\"]\n",
    )
    .unwrap();
    let o = bfs(
        fx,
        &[
            "record",
            "put",
            "requirement",
            "--intent",
            "beta",
            "--file",
            f.to_str().unwrap(),
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn linked_row(fx: &Fx) -> Value {
    let o = bfs(
        fx,
        &["view", "gate", "requirements", "--intent", "beta", "--json"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let page = o.json();
    assert_contract("gate", &page);
    rows_of(&page, "requirement")
        .into_iter()
        .find(|r| r["id"] == "R-1")
        .unwrap_or_else(|| panic!("no R-1 row: {page}"))
}

#[test]
fn a_linked_record_leads_to_the_gate_page_of_the_other_intent() {
    let fx = Fx::new();
    two_intents(&fx);
    let row = linked_row(&fx);
    assert_eq!(row["refs_label"], key("page.gate.linked.label"), "{row}");
    let chip = &row["refs"][0];
    assert_eq!(chip["intent"], "first", "{row}");
    assert_eq!(chip["id"], "R-1", "{row}");
    let target = chip["target"]
        .as_str()
        .unwrap_or_else(|| panic!("a plain chip: {row}"));
    assert!(target.ends_with("gate-requirements-r1.html"), "{target}");
    let body = body_of(&row);
    assert!(body.contains(&key("page.gate.linked.label")), "{row}");
    assert!(!body.contains(&key("page.gate.linked.changed")), "{row}");
}

#[test]
fn a_linked_line_whose_target_changed_carries_the_changed_tag() {
    let fx = Fx::new();
    two_intents(&fx);
    // The log of the linking intent keeps a hash of the target that is not the target's hash now.
    let mut p = bf::store::Project::discover_in(&fx.root, "default", "beta").unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    let own = bf::evidence::record_hash(&p.require_record("R-1").unwrap());
    bf::events::append_to(
        &p,
        &bf::events::Scope::Intent {
            space: "default".into(),
            intent: "beta".into(),
        },
        bf::events::Event::new(
            "link.checked",
            json!({"from": "R-1", "link": "first:R-1", "hash": "0000", "from_h": own}),
        ),
    )
    .unwrap();
    let row = linked_row(&fx);
    assert!(
        body_of(&row).contains(&key("page.gate.linked.changed")),
        "{row}"
    );
    assert_eq!(row["refs"][0]["changed"], true, "{row}");
}

// ---- the design of the fix on the checkpoint page (S-7, D-34, R-81) ----

/// A project whose checkpoint fixes start with a designer, one unit landed.
fn design_fx() -> Fx {
    let fx = Fx::new();
    fx.set_policy("fix_design = false", "fix_design = true");
    landed(&fx);
    fx
}

fn designed(fx: &Fx, word: &str, why: &str, items: Value) -> Out {
    let mut a = vec![
        "report",
        "K-1",
        "--result",
        "built",
        "--role",
        "fix-designer",
        "--word",
        word,
    ];
    if !why.is_empty() {
        a.extend(["--why", why]);
    }
    a.extend(["--findings", "-"]);
    fx.bf_stdin(&fx.root, &a, &items.to_string())
}

fn design_items() -> Value {
    json!([{"id": "r1.1", "what": "change the line", "where": ["src/a.txt"]}])
}

/// The row of the newest design, not the designing line nor a human finding beside it.
fn the_design(pg: &Value) -> Value {
    rows_of(pg, "design")
        .into_iter()
        .find(|r| {
            r["id"].as_str().is_some_and(|i| {
                i.starts_with("design-")
                    && i != "design-designing"
                    && !i.starts_with("design-outside")
            })
        })
        .unwrap_or_else(|| panic!("no design row: {pg}"))
}

#[test]
fn an_ask_design_waits_with_its_picks_until_the_yes_and_then_reads_as_started() {
    let fx = design_fx();
    review_with(&fx, vec![finding("the big problem", "high")]);
    let pg = cpage(&fx);
    assert_eq!(rows_of(&pg, "design")[0]["id"], "design-designing", "{pg}");
    let o = designed(&fx, "ask", "the plan may need a change", design_items());
    assert_eq!(o.code, 0, "{}", o.all());
    let pg = cpage(&fx);
    assert_contract("checkpoint", &pg);
    let row = the_design(&pg);
    assert_eq!(row["needs_you"], true, "{row}");
    assert_eq!(row["picks"].as_array().unwrap().len(), 2, "{row}");
    assert!(
        body_of(&row).contains(&key("page.fix.builder.held")),
        "{row}"
    );
    assert!(tag_texts(&row).contains(&key("page.fix.word.ask")), "{row}");
    // The human's yes: the stored word stays ask, but nothing waits and the builder is at work.
    fx.human("Yes, build it like that.");
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--design-yes",
        "--quote",
        "build it like that",
        "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let pg = cpage(&fx);
    assert_contract("checkpoint", &pg);
    let row = the_design(&pg);
    assert_eq!(row["needs_you"], false, "{row}");
    assert!(row["picks"].is_null(), "{row}");
    let body = body_of(&row);
    assert!(body.contains(&key("page.fix.builder.started")), "{row}");
    assert!(!body.contains(&key("page.fix.builder.held")), "{row}");
    assert!(tag_texts(&row).contains(&key("page.fix.word.ask")), "{row}");
    for r in rows_of(&pg, "design") {
        assert_eq!(r["needs_you"], false, "{r}");
    }
}

#[test]
fn a_design_the_human_turned_down_is_folded_with_their_words_under_the_designing_line() {
    let fx = design_fx();
    review_with(&fx, vec![finding("the big problem", "high")]);
    let o = designed(&fx, "ask", "the plan may need a change", design_items());
    assert_eq!(o.code, 0, "{}", o.all());
    fx.human("No, change it and keep the file.");
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--design-redo",
        "--quote",
        "change it and keep the file",
        "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let pg = cpage(&fx);
    assert_contract("checkpoint", &pg);
    let rows = rows_of(&pg, "design");
    assert_eq!(rows[0]["id"], "design-designing", "{pg}");
    let row = the_design(&pg);
    assert_eq!(row["needs_you"], false, "{row}");
    assert!(row["picks"].is_null(), "{row}");
    assert_eq!(
        row["title"],
        bf::strings::t("page.fix.design.row_turned_down", &[("n", "1")]),
        "{row}"
    );
    let body = body_of(&row);
    assert!(body.contains("change it and keep the file"), "{row}");
    assert!(!body.contains(&key("page.fix.builder.held")), "{row}");
    assert!(!body.contains(&key("page.fix.builder.started")), "{row}");
    for r in &rows {
        assert_eq!(r["needs_you"], false, "{r}");
    }
}

#[test]
fn a_finding_names_the_design_item_that_answers_it_and_a_human_finding_taken_in_the_design_stands_beside_it(
) {
    let fx = design_fx();
    review_with(&fx, vec![finding("the big problem", "high")]);
    fx.human("The footer is wrong. Please fix it.");
    let o = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--human",
        "--quote",
        "The footer is wrong.",
        "--fix",
        "--fix-quote",
        "Please fix it.",
        "--json",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = designed(&fx, "go", "", design_items());
    assert_eq!(o.code, 0, "{}", o.all());
    let pg = cpage(&fx);
    assert_contract("checkpoint", &pg);
    let row = rows_of(&pg, "findings")
        .into_iter()
        .find(|r| r["id"] == "r1.1")
        .expect("the finding row");
    let line = bf::strings::t(
        "page.finding.design_item",
        &[("id", "r1.1"), ("what", "change the line")],
    );
    assert!(body_of(&row).contains(&line), "{row}");
    let outside = rows_of(&pg, "design")
        .into_iter()
        .find(|r| {
            r["id"]
                .as_str()
                .is_some_and(|i| i.starts_with("design-outside-"))
        })
        .unwrap_or_else(|| panic!("no human finding beside the design: {pg}"));
    let id = outside["id"]
        .as_str()
        .unwrap()
        .trim_start_matches("design-outside-")
        .to_string();
    assert_eq!(
        tag_texts(&outside),
        vec![bf::strings::t("page.fix.outside_design", &[("ids", &id)])],
        "{outside}"
    );
    assert_eq!(outside["needs_you"], false, "{outside}");
}

// ---- the run page before a run, an amendment that answers a finding, a parked sync (S-8, S-9) ----

#[test]
fn the_run_page_of_an_intent_in_design_names_its_open_gate_and_holds_one_line_in_each_section() {
    let fx = Fx::new();
    plan_project(&fx, &[]);
    fx.must(&["gate", "open", "plan"]);
    let run = fx.must(&["view", "run", "--json"]).json();
    assert_contract("run", &run);
    let none = key("page.run.none_yet");
    for id in ["units", "cost", "events"] {
        let rows = rows_of(&run, id);
        assert_eq!(rows[0]["id"], "none-yet", "{id}: {run}");
        assert_eq!(rows[0]["title"], none.as_str(), "{id}");
    }
    assert_eq!(rows_of(&run, "cost").len(), 1, "{run}");
    assert_eq!(rows_of(&run, "events").len(), 1, "{run}");
    let units = rows_of(&run, "units");
    let gate = units
        .iter()
        .find(|r| r["id"] == "none-gate")
        .unwrap_or_else(|| panic!("{run}"));
    assert!(gate["title"].as_str().unwrap().contains("plan"), "{gate}");
    assert_eq!(gate["needs_you"], false);
    // Nothing on the page says to start a run.
    assert!(!text_of(&run).contains("bf run start"), "{run}");
}

#[test]
fn the_run_page_of_an_intent_in_design_names_its_open_questions_when_no_gate_is_open() {
    let fx = Fx::new();
    fx.must(&["ask", "--stage", "idea", "--title", "Which one?"]);
    let run = fx.must(&["view", "run", "--json"]).json();
    assert_contract("run", &run);
    let units = rows_of(&run, "units");
    let row = units
        .iter()
        .find(|r| r["id"] == "none-questions")
        .unwrap_or_else(|| panic!("no question line: {run}"));
    assert_eq!(
        row["title"],
        bf::strings::t("page.run.none_questions", &[("count", "1")]),
        "{row}"
    );
}

#[test]
fn the_findings_an_approved_amendment_answers_no_longer_need_the_human() {
    let fx = Fx::new();
    landed(&fx);
    review_with(&fx, vec![finding("the big problem", "high")]);
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    // The stages the amendment does not touch are named by the agent's sentences (a non-repair amendment).
    for (id, stage) in [
        ("D-91", "requirements"),
        ("D-92", "ui"),
        ("D-93", "architecture"),
    ] {
        let f = fx.root.join(format!("{id}.toml"));
        fs::write(
            &f,
            format!("id=\"{id}\"\nkind=\"decision\"\ntitle=\"The {stage} stage is not affected\"\nmaker=\"agent\"\nstage=\"{stage}\"\n"),
        )
        .unwrap();
        fx.must(&["record", "put", "decision", "--file", f.to_str().unwrap()]);
    }
    let opened = fx
        .must(&[
            "amend",
            "open",
            "U-1",
            "D-91",
            "D-92",
            "D-93",
            "--answers",
            "K-1/r1.1",
            "--json",
        ])
        .json();
    // While the amendment is open and while it is narrowed, the row waits for the human.
    let run = fx.must(&["view", "run", "--json"]).json();
    let rows = rows_of(&run, "A-1-answers");
    assert_eq!(rows.len(), 1, "{run}");
    assert_eq!(rows[0]["needs_you"], true, "{run}");
    let keep: Vec<String> = opened["impact_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    let n = fx.root.join("narrow.json");
    fs::write(
        &n,
        json!({"amend": "A-1", "keep": keep, "waive": []}).to_string(),
    )
    .unwrap();
    fx.must(&["amend", "narrow", "--file", n.to_str().unwrap()]);
    let run = fx.must(&["view", "run", "--json"]).json();
    let rows = rows_of(&run, "A-1-answers");
    assert_eq!(rows[0]["needs_you"], true, "{run}");
    // The test does not exercise the amendment review, so the human switches it off.
    fx.must(&[
        "checks",
        "propose",
        "amendment-review=off:the test does not exercise it",
        "--scope",
        "default",
    ]);
    fx.human("Yes, switch the amendment review off for this test.");
    fx.must(&[
        "checks",
        "set",
        "--quote",
        "switch the amendment review off for this test",
    ]);
    fx.human("Yes, approve the amendment.");
    fx.must(&[
        "amend",
        "approve",
        "A-1",
        "--quote",
        "approve the amendment",
    ]);
    let run = fx.must(&["view", "run", "--json"]).json();
    assert_contract("run", &run);
    let rows = rows_of(&run, "A-1-answers");
    assert_eq!(rows.len(), 1, "{run}");
    assert_eq!(rows[0]["id"], "K-1/r1.1", "{run}");
    assert_eq!(rows[0]["needs_you"], false, "{run}");
}

#[test]
fn a_parked_sync_of_the_main_branch_is_a_row_of_the_run_page_with_its_tag_and_its_step() {
    let fx = Fx::new();
    landed(&fx);
    fs::create_dir_all(fx.root.join("src")).unwrap();
    fs::write(fx.root.join("src/a.txt"), "from main\n").unwrap();
    common::git(&fx.root, &["add", "src/a.txt"]);
    common::git(&fx.root, &["commit", "-q", "-m", "work on main"]);
    fx.human("Yes, bring main into the checkpoint, and let the agents sort out conflicts.");
    let o = fx.must(&[
        "checkpoint",
        "sync",
        "K-1",
        "--local",
        "--quote",
        "bring main into the checkpoint",
        "--json",
    ]);
    assert_eq!(o.json()["sync_open"], true, "{}", o.all());
    fx.set_policy("max_rounds = 3", "max_rounds = 1");
    fx.must_in(
        &fx.work("K-1"),
        &["report", "K-1", "--role", "builder", "--result", "blocked"],
    );
    let st = fx.must(&["status", "--json"]).json();
    assert_eq!(st["sync_open"]["phase"], "parked", "{st}");
    let run = fx.must(&["view", "run", "--json"]).json();
    assert_contract("run", &run);
    let units = rows_of(&run, "units");
    let row = units
        .iter()
        .find(|r| {
            r["id"]
                .as_str()
                .is_some_and(|i| i.starts_with("sync_parked:"))
        })
        .unwrap_or_else(|| panic!("no parked-sync row: {run}"));
    assert_eq!(row["needs_you"], true, "{row}");
    assert!(
        tag_texts(row).contains(&key("page.waits.kind.sync_parked")),
        "{row}"
    );
    let step = bf::strings::t("page.waits.step.sync_parked", &[("thing", "K-1")]);
    let stalled = bf::strings::t("page.waits.step.sync_parked_stalled", &[("thing", "K-1")]);
    let title = row["title"].as_str().unwrap();
    assert!(title.contains(&step) || title.contains(&stalled), "{row}");
}

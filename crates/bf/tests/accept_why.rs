//! U-175 (C-35, D-205, R-109, TH-29): the four forms that accept findings refuse an accept with neither
//! `--reason` nor `--follow-up`, take either, keep what the human gave with each finding and show it beside
//! the outcome; a put never accepts a finding; the judge's accept works as before.

mod common;
use bf::checks::review;
use bf::events;
use bf::unitaccept::why;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const REASON: &str = "the edge case cannot happen in this product";

fn text_of(v: &Value) -> String {
    v.to_string()
}

fn log_events(fx: &Fx, kind: &str) -> Vec<Value> {
    events::load_log(&fx.project())
        .unwrap()
        .events
        .into_iter()
        .filter(|e| e["kind"] == kind)
        .collect()
}

fn outcome(fx: &Fx, id: &str) -> String {
    fx.must(&["record", "get", id, "--json"]).json()["outcome"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

fn record(fx: &Fx, id: &str) -> Value {
    fx.must(&["record", "get", id, "--json"]).json()
}

// ------------------------------------------------------------------------------------------------
// The helper itself.

#[test]
fn a_stored_reason_is_taken_apart_into_the_reason_and_the_follow_up_of_its_lead() {
    assert_eq!(
        why::split("follow-up F-12: the retry path is tested there"),
        ("the retry path is tested there".to_string(), "F-12".to_string())
    );
    assert_eq!(
        why::split("  Follow-Up other:Q-3:   later "),
        ("later".to_string(), "other:Q-3".to_string())
    );
    assert_eq!(
        why::split("follow-up F-12:"),
        (String::new(), "F-12".to_string())
    );
    // No lead, a lead with no ID and a word that is not a lead are all reason.
    for plain in [
        "because it is fine",
        "follow-up: soon",
        "follow-up",
        "follow-up F-1 is where it goes",
        "",
    ] {
        assert_eq!(why::split(plain), (plain.trim().to_string(), String::new()), "{plain}");
    }
    let w = why::Why {
        reason: "fine".into(),
        follow_up: "F-3".into(),
    };
    assert_eq!(w.stored(), "follow-up F-3: fine");
    assert_eq!(why::split(&w.stored()), ("fine".to_string(), "F-3".to_string()));
    let only = why::Why {
        reason: String::new(),
        follow_up: "F-3".into(),
    };
    assert_eq!(why::split(&only.stored()), (String::new(), "F-3".to_string()));
    assert_eq!(
        why::Why {
            reason: "fine".into(),
            follow_up: String::new()
        }
        .stored(),
        "fine"
    );
}

#[test]
fn an_accept_with_neither_gives_no_line_and_each_given_part_gives_one() {
    assert!(why::lines("", "").is_empty());
    assert!(why::lines_of_stored("").is_empty());
    assert_eq!(why::lines("fine", "").len(), 1);
    assert_eq!(why::lines("", "F-3").len(), 1);
    assert_eq!(why::lines("fine", "F-3").len(), 2);
    let both = why::lines_of_stored("follow-up F-3: fine");
    assert_eq!(both, why::lines("fine", "F-3"));
    assert!(both[0].contains("fine") && both[1].contains("F-3"), "{both:?}");
    let rec = json!({"accept_reason": "fine", "follow_up": "F-3"});
    assert_eq!(why::of_record(&rec), ("fine".to_string(), "F-3".to_string()));
    assert_eq!(why::of_record(&json!({})), (String::new(), String::new()));
}

// ------------------------------------------------------------------------------------------------
// A design review: `bf review finding --accept` and the message form for a finding record.

const CHECKS: [(&str, &str); 5] = [
    ("X-11", "idea-review"),
    ("X-12", "requirements-review"),
    ("X-13", "architecture-review"),
    ("X-14", "plan-review"),
    ("X-15", "amendment-review"),
];

fn put_ok(fx: &Fx, kind: &str, text: &str) {
    let o = fx.put(kind, text);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn review_setup() -> Fx {
    let fx = Fx::with_checks();
    fx.tiny();
    for (id, name) in CHECKS {
        put_ok(
            &fx,
            "check",
            &format!(
                "id=\"{id}\"\nkind=\"check\"\ntitle=\"{name}\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"{name}\"\n"
            ),
        );
    }
    fx
}

/// What the hooks do for a failed outcome on a review check: the rules, the sealed receipt and the event.
fn fail_review(fx: &Fx, check: &str) {
    let p = fx.project();
    let st = events::replay(&p).unwrap();
    let rec = p.get_record(check).unwrap().unwrap();
    let a = review::on_attach(&p, &st, &rec, "failed", None, None, None)
        .unwrap()
        .expect("a design review check");
    let mut v = json!({
        "type": "fail", "check": check, "reason": "I read every record of the stage",
        "file_hash": "ab12", "file_name": "review.md", "content_hash": "c0",
        "at": "2026-01-01T00:00:00Z", "check_hash": bf::evidence::record_hash(&rec),
    });
    for (k, x) in a.fields().as_object().unwrap() {
        v[k] = x.clone();
    }
    let n = fs::read_dir(p.receipts_dir()).map(|d| d.count()).unwrap_or(0) + 1;
    let id = format!("rc-{n:05}");
    v["id"] = json!(id);
    let key = bf::evidence::read_key(&p).unwrap();
    v["seal"] = json!(bf::evidence::seal(&key, &v));
    fs::create_dir_all(p.receipts_dir()).unwrap();
    fs::write(
        p.receipts_dir().join(format!("{id}.toml")),
        toml::to_string_pretty(&bf::store::strip_nulls(v)).unwrap(),
    )
    .unwrap();
    events::append(&p, "evidence.attach", json!({"receipt": id, "check": check})).unwrap();
}

fn idea_finding(id: &str) -> String {
    format!(
        "id=\"{id}\"\nkind=\"finding\"\ntitle=\"Title of {id}\"\ngate=\"idea\"\nseverity=\"high\"\naction=\"Change it\"\n"
    )
}

/// Three findings of the idea review, which has reported and failed.
fn idea_review() -> Fx {
    let fx = review_setup();
    for id in ["F-1", "F-2", "F-3"] {
        put_ok(&fx, "finding", &idea_finding(id));
    }
    fail_review(&fx, "X-11");
    fx
}

fn words_of(fx: &Fx, id: &str) -> String {
    review::findings(&fx.project(), "idea")
        .unwrap()
        .into_iter()
        .find(|f| f.id == id)
        .unwrap()
        .words
}

#[test]
fn bf_review_finding_refuses_an_accept_with_neither_a_follow_up_that_names_nothing_and_a_lead() {
    let fx = idea_review();
    fx.human("I accept the points about the scope.");
    let q = "accept the points about the scope";
    let o = fx.refused(&["review", "finding", "idea", "--accept", "F-1", "--quote", q]);
    assert!(o.stderr.contains("neither a reason nor a follow-up"), "{}", o.stderr);
    let o = fx.refused(&[
        "review", "finding", "idea", "--accept", "F-1", "--quote", q, "--follow-up", "R-99",
    ]);
    assert!(o.stderr.contains("R-99"), "{}", o.stderr);
    let o = fx.refused(&[
        "review", "finding", "idea", "--accept", "F-1", "--quote", q, "--reason",
        "Follow-up R-1: it is there",
    ]);
    assert!(o.stderr.contains("follow-up <ID>:"), "{}", o.stderr);
    // Nothing was written by any of the refusals.
    assert_eq!(outcome(&fx, "F-1"), "");
    assert!(log_events(&fx, review::ACCEPT_EVENT).is_empty());
    // The same words are still free to be used by a call that gives either.
    fx.must(&[
        "review", "finding", "idea", "--accept", "F-1", "--quote", q, "--follow-up", "R-1",
    ]);
    assert_eq!(outcome(&fx, "F-1"), "accepted");
}

#[test]
fn bf_review_finding_keeps_one_reason_and_one_follow_up_with_each_finding_and_shows_them() {
    let fx = idea_review();
    fx.human("I accept the points about the scope.");
    let v = fx
        .must(&[
            "review",
            "finding",
            "idea",
            "--accept",
            "F-1,F-2",
            "--reason",
            REASON,
            "--follow-up",
            "R-2",
            "--quote",
            "accept the points about the scope",
            "--json",
        ])
        .json();
    assert_eq!(v["reason"], REASON, "{v}");
    assert_eq!(v["follow_up"], "R-2", "{v}");
    for id in ["F-1", "F-2"] {
        let rec = record(&fx, id);
        assert_eq!(rec["outcome"], "accepted", "{rec}");
        assert_eq!(rec["accept_reason"], REASON, "{rec}");
        assert_eq!(rec["follow_up"], "R-2", "{rec}");
        // The review rows carry the words and, after them, a line for each.
        let w = words_of(&fx, id);
        assert!(w.contains("accept the points about the scope"), "{w}");
        assert!(w.contains(REASON) && w.contains("R-2"), "{w}");
        // The page's markdown joins the lines of one paragraph: the words, the reason and the follow-up each
        // stand in a paragraph of their own, kept apart by a blank line.
        let paras: Vec<&str> = w.split("\n\n").collect();
        assert_eq!(paras.len(), 3, "{w:?}");
        assert!(paras[0].contains("accept the points about the scope"), "{w:?}");
        assert!(paras[1].contains(REASON) && !paras[1].contains("R-2"), "{w:?}");
        assert!(paras[2].contains("R-2") && !paras[2].contains(REASON), "{w:?}");
    }
    let e = &log_events(&fx, review::ACCEPT_EVENT)[0];
    assert_eq!(e["reason"], format!("follow-up R-2: {REASON}"), "{e}");
    // A reason alone leaves no follow-up, and the other finding is not touched.
    fx.human("I accept the third point as well.");
    fx.must(&[
        "review", "finding", "idea", "--accept", "F-3", "--reason", REASON, "--quote",
        "accept the third point as well",
    ]);
    let rec = record(&fx, "F-3");
    assert_eq!(rec["accept_reason"], REASON, "{rec}");
    assert!(rec.get("follow_up").is_none_or(|x| x.is_null()), "{rec}");
    let w = words_of(&fx, "F-3");
    assert!(w.contains(REASON) && !w.contains("R-2"), "{w}");
}

#[test]
fn the_message_form_keeps_what_the_human_gave_with_findings_of_a_design_review() {
    let fx = idea_review();
    fx.human("I accept F-1 and F-2 as they are.");
    let q = "accept F-1 and F-2 as they are";
    let o = fx.refused(&[
        "checkpoint", "finding", "--message", "--accept", "F-1,F-2", "--quote", q,
    ]);
    assert!(o.stderr.contains("neither a reason nor a follow-up"), "{}", o.stderr);
    let o = fx.refused(&[
        "checkpoint", "finding", "--message", "--accept", "F-1,F-2", "--quote", q, "--follow-up",
        "R-99",
    ]);
    assert!(o.stderr.contains("R-99"), "{}", o.stderr);
    assert_eq!(outcome(&fx, "F-1"), "");
    let o = fx.must(&[
        "checkpoint",
        "finding",
        "--message",
        "--accept",
        "F-1,F-2",
        "--reason",
        REASON,
        "--follow-up",
        "R-2",
        "--quote",
        q,
    ]);
    // The output of the form shows what was kept, beside the outcome.
    assert!(o.stdout.contains(REASON) && o.stdout.contains("R-2"), "{}", o.stdout);
    for id in ["F-1", "F-2"] {
        let rec = record(&fx, id);
        assert_eq!(rec["accept_reason"], REASON, "{rec}");
        assert_eq!(rec["follow_up"], "R-2", "{rec}");
        let w = words_of(&fx, id);
        assert!(w.contains(REASON) && w.contains("R-2"), "{w}");
    }
    let e = &log_events(&fx, review::ACCEPT_EVENT)[0];
    assert_eq!(e["reason"], format!("follow-up R-2: {REASON}"), "{e}");
}

// ------------------------------------------------------------------------------------------------
// A checkpoint review: `bf checkpoint finding --accept` and the message form.

fn ck_plan(fx: &Fx) {
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A\"\nacceptance=[\"src/a.txt exists\"]\n"),
        ("requirement", "id=\"R-2\"\nkind=\"requirement\"\ntitle=\"B\"\nacceptance=[\"src/b.txt exists\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("unit", "id=\"U-2\"\nkind=\"unit\"\ntitle=\"u2\"\ndelivers=[\"R-2\"]\nfiles=[\"src/b.txt\"]\ncheckpoint=\"K-2\"\ndepends_on=[\"U-1\"]\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"c4\"\nhow=\"command\"\ncommand=\"test -f src/b.txt\"\nproves=[\"R-2\"]\nscope=\"checkpoint\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n"),
        ("check", "id=\"X-5\"\nkind=\"check\"\ntitle=\"c5\"\nhow=\"command\"\ncommand=\"test -f src/b.txt\"\nproves=[\"R-2\"]\nscope=\"unit\"\nunit=\"U-2\"\n"),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-2\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
        ("checkpoint", "id=\"K-2\"\nkind=\"checkpoint\"\nstop_why=\"Fixture.\"\ntitle=\"k2\"\nafter=[\"U-2\"]\nproves=[\"R-2\"]\nchecks=[\"X-4\",\"X-3\"]\n"),
    ] {
        let r = fx.put(k, t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
}

fn ck_start(fx: &Fx) {
    fx.must(&[
        "checks",
        "propose",
        "checkpoint-review=on", "idea-review=off:the test does not exercise it", "requirements-review=off:the test does not exercise it", "architecture-review=off:the test does not exercise it", "plan-review=off:the test does not exercise it",
        "--scope",
        "default",
    ]);
    fx.human("Yes, set the checkpoint review that way.");
    fx.must(&["checks", "set", "--quote", "set the checkpoint review that way"]);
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
        &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt"],
    );
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
}

fn high(title: &str, line: u32) -> Value {
    json!({"title": title, "severity": "high", "where": format!("src/a.txt:{line}"), "action": "make it right"})
}

/// Round 1 of the checkpoint review files four high findings and the fix opened for them is aborted: the
/// human decides each.
fn four_findings_state(fx: &Fx) {
    ck_plan(fx);
    ck_start(fx);
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    let body = json!({"areas": [{"area": "the close rule", "how": "read"}],
                      "findings": [high("one", 1), high("two", 2), high("three", 3), high("four", 4)]});
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &body.to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    fs::remove_file(fx.project().briefs_dir().join("K-1-reviewer.md")).unwrap();
}

fn four_findings() -> Fx {
    Fx::state_copy("accept_why::four", four_findings_state)
}

fn fates(fx: &Fx) -> Vec<String> {
    let st = fx.must(&["status", "--json"]).json();
    st["checkpoint_reviews"][0]["rounds"][0]["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["fate"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn bf_checkpoint_finding_refuses_an_accept_with_neither_and_keeps_what_the_human_gave_in_the_settle() {
    let fx = four_findings();
    fx.human("Accept r1.1 and r1.2 please.");
    let q = "Accept r1.1 and r1.2 please";
    let o = fx.refused(&["checkpoint", "finding", "K-1", "--accept", "r1.1,r1.2", "--quote", q]);
    assert!(o.stderr.contains("neither a reason nor a follow-up"), "{}", o.stderr);
    let o = fx.refused(&[
        "checkpoint", "finding", "K-1", "--accept", "r1.1,r1.2", "--quote", q, "--follow-up", "F-77",
    ]);
    assert!(o.stderr.contains("F-77"), "{}", o.stderr);
    let o = fx.refused(&[
        "checkpoint", "finding", "K-1", "--accept", "r1.1,r1.2", "--quote", q, "--reason",
        "follow-up R-1: smuggled",
    ]);
    assert!(o.stderr.contains("follow-up <ID>:"), "{}", o.stderr);
    assert_eq!(fates(&fx), vec!["open"; 4]);
    assert!(log_events(&fx, "checkpoint.finding.settle").is_empty());
    // One reason and one follow-up cover both findings of the call, and the output shows them beside the
    // outcome, in the text and in the JSON.
    let o = fx.must(&[
        "checkpoint", "finding", "K-1", "--accept", "r1.1,r1.2", "--reason", REASON,
        "--follow-up", "R-2", "--quote", q,
    ]);
    let shown = o.all();
    assert!(shown.contains(REASON) && shown.contains("R-2"), "{shown}");
    let settles = log_events(&fx, "checkpoint.finding.settle");
    assert_eq!(settles.len(), 1, "{settles:?}");
    assert_eq!(settles[0]["reason"], format!("follow-up R-2: {REASON}"), "{settles:?}");
    // The fate of each beside the word accepted shows the reason and the follow-up.
    let f = fates(&fx);
    for fate in &f[..2] {
        assert!(fate.starts_with("accepted") && fate.contains(REASON) && fate.contains("R-2"), "{f:?}");
    }
    assert_eq!(&f[2..], ["open", "open"]);
    // A follow-up alone takes the accept too, and a reason alone.
    fx.human("Accept r1.3 please.");
    let v = fx
        .must(&[
            "checkpoint", "finding", "K-1", "--accept", "r1.3", "--follow-up", "R-1", "--quote",
            "Accept r1.3 please", "--json",
        ])
        .json();
    assert_eq!(v["follow_up"], "R-1", "{v}");
    assert_eq!(v["reason"], "", "{v}");
    fx.human("Accept r1.4 please.");
    fx.must(&[
        "checkpoint", "finding", "K-1", "--accept", "r1.4", "--reason", REASON, "--quote",
        "Accept r1.4 please",
    ]);
    let settles = log_events(&fx, "checkpoint.finding.settle");
    assert_eq!(settles[1]["reason"], "follow-up R-1:", "{settles:?}");
    assert_eq!(settles[2]["reason"], REASON, "{settles:?}");
    fx.must(&["log", "--verify"]);
}

#[test]
fn the_message_form_keeps_what_the_human_gave_for_findings_of_a_checkpoint_review() {
    let fx = four_findings();
    fx.human("Accept r1.1 and r1.2, decline r1.3.");
    let q = "Accept r1.1 and r1.2, decline r1.3";
    let base = [
        "checkpoint", "finding", "--message", "--accept", "K-1/r1.1,K-1/r1.2", "--decline",
        "K-1/r1.3", "--quote", q,
    ];
    // A decline with a reason is not an accept with one: the accepts still need theirs.
    let mut a = base.to_vec();
    a.extend(["--reason", "it is how it is meant to be", "--follow-up", "F-77"]);
    let o = fx.refused(&a);
    assert!(o.stderr.contains("F-77"), "{}", o.stderr);
    assert_eq!(fates(&fx), vec!["open"; 4]);
    let mut a = base.to_vec();
    a.extend(["--reason", "it is how it is meant to be", "--follow-up", "R-2"]);
    let o = fx.must(&a);
    assert!(o.stdout.contains("it is how it is meant to be") && o.stdout.contains("R-2"), "{}", o.stdout);
    let settles = log_events(&fx, "checkpoint.finding.settle");
    let accepted: Vec<&Value> = settles.iter().filter(|e| e["fate"] == "accepted").collect();
    assert_eq!(accepted.len(), 1, "{settles:?}");
    assert_eq!(
        accepted[0]["reason"], "follow-up R-2: it is how it is meant to be",
        "{settles:?}"
    );
    let declined: Vec<&Value> = settles.iter().filter(|e| e["fate"] == "declined").collect();
    assert_eq!(declined[0]["reason"], "it is how it is meant to be", "{settles:?}");
    let f = fates(&fx);
    assert!(f[0].contains("it is how it is meant to be") && f[0].contains("R-2"), "{f:?}");
    // A message that only declines needs no accept reason.
    fx.human("Decline r1.4 please.");
    fx.must(&[
        "checkpoint", "finding", "--message", "--decline", "K-1/r1.4", "--reason", "not a defect",
        "--quote", "Decline r1.4 please",
    ]);
}

// ------------------------------------------------------------------------------------------------
// A finding of a checkpoint fix's review, and the checkpoint page.

const K_CHECK: &str = "grep -q fixed src/a.txt";

fn fix_plan(fx: &Fx) {
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"x\"\nacceptance=[\"y\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", format!("id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"{K_CHECK}\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n")),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n".to_string()),
    ] {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
}

fn land_unit(fx: &Fx) {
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
        &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt"],
    );
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
}

fn run_check(fx: &Fx, k: &Path) {
    fx.must_in(k, &["evidence", "run", "X-2", "--", "grep", "-q", "fixed", "src/a.txt"]);
}

/// A fix of the failed checkpoint check, built and waiting for its review.
fn fix_in_review(fx: &Fx) -> PathBuf {
    fix_plan(fx);
    land_unit(fx);
    let k = fx.work("K-1");
    fx.bf_in(&k, &["evidence", "run", "X-2", "--", "grep", "-q", "fixed", "src/a.txt"]);
    fx.must(&["next", "--json"]);
    fs::write(k.join("src/a.txt"), "fixed\n").unwrap();
    git(&k, &["add", "-A"]);
    git(&k, &["commit", "-q", "-m", "the fix"]);
    run_check(fx, &k);
    fx.must_in(&k, &["report", "K-1", "--role", "builder", "--result", "built"]);
    k
}

fn low(title: &str) -> Value {
    json!({"title": title, "severity": "low", "where": "src/a.txt", "action": "tidy"})
}

fn section_rows<'a>(page: &'a Value, section: &str) -> &'a Vec<Value> {
    page["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == section)
        .unwrap_or_else(|| panic!("no section {section}: {page}"))["rows"]
        .as_array()
        .unwrap()
}

fn row_text(page: &Value, section: &str, id: &str) -> String {
    let row = section_rows(page, section)
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no row {id} in {section}: {page}"));
    text_of(row)
}

/// The finding rows of the checkpoint page, wherever the page keeps them.
fn finding_row_text(page: &Value, id: &str) -> String {
    let mut found = Vec::new();
    for s in page["sections"].as_array().unwrap() {
        for r in s["rows"].as_array().into_iter().flatten() {
            if r["id"] == id {
                found.push(text_of(r));
            }
        }
    }
    assert!(!found.is_empty(), "no row {id}: {page}");
    found.join("\n")
}

#[test]
fn a_fix_finding_accepted_by_either_form_keeps_what_the_human_gave_and_the_page_shows_it() {
    let fx = Fx::new();
    let k = fix_in_review(&fx);
    let o = fx.bf_stdin(
        &k,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!([low("name"), low("comment"), low("spelling")]).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.human("Accept the first two, they are fine.");
    let q = "Accept the first two, they are fine";
    // The form that names one checkpoint, with neither: refused, and nothing is settled.
    let o = fx.refused(&[
        "checkpoint", "finding", "K-1", "--accept", "K-1-FF-1.1,K-1-FF-1.2", "--quote", q,
    ]);
    assert!(o.stderr.contains("neither a reason nor a follow-up"), "{}", o.stderr);
    assert!(log_events(&fx, "checkpoint.fix.finding.settle").is_empty());
    let o = fx.refused(&[
        "checkpoint", "finding", "K-1", "--accept", "K-1-FF-1.1", "--quote", q, "--follow-up", "R-99",
    ]);
    assert!(o.stderr.contains("R-99"), "{}", o.stderr);
    let o = fx.must(&[
        "checkpoint", "finding", "K-1", "--accept", "K-1-FF-1.1,K-1-FF-1.2", "--reason", REASON,
        "--follow-up", "R-1", "--quote", q,
    ]);
    // The output shows what the human gave beside the outcome.
    let shown = o.all();
    assert!(shown.contains(REASON) && shown.contains("R-1"), "{shown}");
    let settles = log_events(&fx, "checkpoint.fix.finding.settle");
    assert_eq!(settles.len(), 1, "{settles:?}");
    assert_eq!(settles[0]["reason"], format!("follow-up R-1: {REASON}"), "{settles:?}");
    assert_eq!(settles[0]["quote"], q, "{settles:?}");
    // The replay takes the event as before: nothing is ignored.
    let st = fx.must(&["status", "--json"]).json();
    assert!(st["ignored_events"].as_array().is_none_or(|a| a.is_empty()), "{st}");
    let page = fx.must(&["view", "checkpoint", "K-1", "--json"]).json();
    for id in ["K-1-1.1", "K-1-1.2"] {
        let row = row_text(&page, "accepted", id);
        assert!(row.contains(q) && row.contains(REASON) && row.contains("R-1"), "{row}");
    }
    for id in ["K-1-FF-1.1", "K-1-FF-1.2"] {
        let row = finding_row_text(&page, id);
        assert!(row.contains(REASON) && row.contains("R-1"), "{row}");
    }
    // The third finding is still open and shows no line of the kind.
    let open = finding_row_text(&page, "K-1-FF-1.3");
    assert!(!open.contains(REASON), "{open}");
    // The message form, for the last one: a follow-up alone.
    fx.human("Accept K-1/f1.3 as well.");
    let q2 = "Accept K-1/f1.3 as well";
    let o = fx.refused(&[
        "checkpoint", "finding", "--message", "--accept", "K-1/f1.3", "--quote", q2,
    ]);
    assert!(o.stderr.contains("neither a reason nor a follow-up"), "{}", o.stderr);
    fx.must(&[
        "checkpoint", "finding", "--message", "--accept", "K-1/f1.3", "--follow-up", "R-1",
        "--quote", q2,
    ]);
    let settles = log_events(&fx, "checkpoint.fix.finding.settle");
    assert_eq!(settles.len(), 2, "{settles:?}");
    assert_eq!(settles[1]["reason"], "follow-up R-1:", "{settles:?}");
    let page = fx.must(&["view", "checkpoint", "K-1", "--json"]).json();
    let row = row_text(&page, "accepted", "K-1-1.3");
    assert!(row.contains(q2) && row.contains("R-1"), "{row}");
    let row = finding_row_text(&page, "K-1-FF-1.3");
    assert!(row.contains("R-1"), "{row}");
    fx.must(&["log", "--verify"]);
}

// ------------------------------------------------------------------------------------------------
// A finding of a unit: `bf unit accept`.

fn unit_finding(fx: &Fx, id: &str, severity: &str) {
    let o = fx.put(
        "finding",
        &format!("id=\"{id}\"\nkind=\"finding\"\ntitle=\"t {id}\"\nunit=\"U-1\"\nseverity=\"{severity}\"\n"),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn parked_unit() -> Fx {
    let fx = Fx::tiny_run();
    fx.must(&["unit", "start", "U-1"]);
    unit_finding(&fx, "F-1", "high");
    unit_finding(&fx, "F-2", "low");
    unit_finding(&fx, "F-3", "medium");
    let p = fx.project();
    events::append(
        &p,
        "unit.report",
        json!({"unit": "U-1", "result": "findings", "from": "review", "to": "parked",
               "findings": ["F-1", "F-2", "F-3"], "round": 1, "content": "c", "head": "h", "covered": "all"}),
    )
    .unwrap();
    events::append(
        &p,
        "unit.park",
        json!({"unit": "U-1", "reason": "more than 3 review rounds"}),
    )
    .unwrap();
    fx
}

#[test]
fn bf_unit_accept_refuses_neither_and_keeps_what_the_human_gave_on_each_finding_and_the_page() {
    let fx = parked_unit();
    fx.human("I accept F-1 and F-2 as they are.");
    let q = "I accept F-1 and F-2 as they are";
    let o = fx.refused(&["unit", "accept", "U-1", "F-1", "F-2", "--quote", q]);
    assert!(o.stderr.contains("neither a reason nor a follow-up"), "{}", o.stderr);
    let o = fx.refused(&[
        "unit", "accept", "U-1", "F-1", "F-2", "--quote", q, "--follow-up", "R-99",
    ]);
    assert!(o.stderr.contains("R-99"), "{}", o.stderr);
    let o = fx.refused(&[
        "unit", "accept", "U-1", "F-1", "F-2", "--quote", q, "--reason", "follow-up R-1: x",
    ]);
    assert!(o.stderr.contains("follow-up <ID>:"), "{}", o.stderr);
    assert_eq!(outcome(&fx, "F-1"), "");
    assert!(log_events(&fx, "unit.finding.accept").is_empty());
    let v = fx
        .must(&[
            "unit", "accept", "U-1", "F-1", "F-2", "--quote", q, "--reason", REASON, "--follow-up",
            "R-2", "--json",
        ])
        .json();
    // The output of the form shows both beside the outcome.
    let line = v["line"].as_str().unwrap();
    assert!(line.contains(REASON) && line.contains("R-2"), "{line}");
    for id in ["F-1", "F-2"] {
        let rec = record(&fx, id);
        assert_eq!(rec["outcome"], "accepted", "{rec}");
        assert_eq!(rec["accept_reason"], REASON, "{rec}");
        assert_eq!(rec["follow_up"], "R-2", "{rec}");
    }
    let e = log_events(&fx, "unit.finding.accept");
    assert_eq!(e.len(), 1);
    assert_eq!(e[0]["reason"], format!("follow-up R-2: {REASON}"), "{e:?}");
    let page = fx.must(&["view", "checkpoint", "K-1", "--json"]).json();
    for id in ["U-1-F-1", "U-1-F-2"] {
        let row = row_text(&page, "accepted", id);
        assert!(row.contains(q) && row.contains(REASON) && row.contains("R-2"), "{row}");
    }
    // A reason alone, then a follow-up alone for the last one.
    fx.human("I accept F-3 too.");
    let v = fx
        .must(&["unit", "accept", "U-1", "F-3", "--quote", "I accept F-3 too", "--follow-up", "R-1", "--json"])
        .json();
    assert_eq!(v["state"], "reviewed", "{v}");
    let rec = record(&fx, "F-3");
    assert_eq!(rec["follow_up"], "R-1", "{rec}");
    assert!(rec.get("accept_reason").is_none_or(|x| x.is_null()), "{rec}");
    let page = fx.must(&["view", "checkpoint", "K-1", "--json"]).json();
    let row = row_text(&page, "accepted", "U-1-F-3");
    assert!(row.contains("R-1") && !row.contains(REASON), "{row}");
}

#[test]
fn an_accept_made_without_a_reason_shows_as_before() {
    let fx = parked_unit();
    fx.human("I accept F-1 as it is.");
    // What an accept looked like before the reason was kept: the event and the record hold neither.
    let p = fx.project();
    let st = events::replay(&p).unwrap();
    let turn = st.turns.last().unwrap().seq;
    events::append(
        &p,
        "unit.finding.accept",
        json!({"unit": "U-1", "findings": [{"id": "F-1", "severity": "high"}], "records_only": [],
               "settled_all": false, "turn": turn, "quote": "I accept F-1 as it is", "read_as": ["F-1"]}),
    )
    .unwrap();
    let mut rec = fx.project().get_record("F-1").unwrap().unwrap();
    rec["outcome"] = json!("accepted");
    fx.project().write_record(&rec).unwrap();
    let page = fx.must(&["view", "checkpoint", "K-1", "--json"]).json();
    let row = row_text(&page, "accepted", "U-1-F-1");
    assert!(row.contains("I accept F-1 as it is"), "{row}");
    let reason_line = bf::strings::raw("accept_why.line.reason").unwrap();
    let follow_line = bf::strings::raw("accept_why.line.follow_up").unwrap();
    assert!(!row.contains(reason_line.split('{').next().unwrap()), "{row}");
    assert!(!row.contains(follow_line.split('{').next().unwrap()), "{row}");
}

#[test]
fn a_judges_accept_works_as_before_and_names_no_follow_up() {
    let fx = parked_unit();
    let p = fx.project();
    let v = bf::unitaccept::accept_judged(
        &p,
        "U-1",
        &[("F-2".to_string(), "a low finding the judge may pass".to_string())],
        1,
    );
    // The judge's form keeps its own signature and writes the verdict's reason as it did.
    v.unwrap();
    let e = log_events(&fx, "unit.finding.accept");
    assert_eq!(e[0]["reason"], "a low finding the judge may pass", "{e:?}");
    assert_eq!(e[0]["by"], bf::judge::findings::BY, "{e:?}");
    let rec = record(&fx, "F-2");
    assert_eq!(rec["outcome"], "accepted", "{rec}");
    assert!(rec.get("accept_reason").is_none_or(|x| x.is_null()), "{rec}");
    assert!(rec.get("follow_up").is_none_or(|x| x.is_null()), "{rec}");
    // Its reason is a plain reason: no lead, so no follow-up is read out of it.
    assert_eq!(
        why::split("a low finding the judge may pass"),
        ("a low finding the judge may pass".to_string(), String::new())
    );
}

// ------------------------------------------------------------------------------------------------
// The put path and the list of the forms that set accepted.

#[test]
fn a_put_never_moves_a_finding_to_accepted_not_a_units_nor_a_gates() {
    let fx = parked_unit();
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("f.toml");
    for body in [
        "id=\"F-2\"\nkind=\"finding\"\ntitle=\"t\"\nunit=\"U-1\"\noutcome=\"accepted\"\n",
        "id=\"F-90\"\nkind=\"finding\"\ntitle=\"t\"\ngate=\"idea\"\noutcome=\"accepted\"\n",
        "id=\"F-91\"\nkind=\"finding\"\ntitle=\"t\"\nunit=\"U-1\"\noutcome=\"accepted\"\n",
    ] {
        fs::write(&f, body).unwrap();
        let o = fx.refused(&["record", "put", "finding", "--file", f.to_str().unwrap()]);
        assert!(o.stderr.contains("never accepted by a put"), "{}", o.stderr);
    }
    assert_eq!(outcome(&fx, "F-2"), "");
    // A finding put open is taken as before.
    fs::write(&f, "id=\"F-92\"\nkind=\"finding\"\ntitle=\"t\"\nunit=\"U-1\"\n").unwrap();
    fx.must(&["record", "put", "finding", "--file", f.to_str().unwrap()]);
}

/// R-109, TH-29: a put sets or changes neither `accept_reason` nor `follow_up`; only the four accept forms
/// write them, so text the human never gave cannot show as theirs.
#[test]
fn a_put_that_sets_accept_reason_on_an_open_unit_finding_is_refused_and_leaves_the_record() {
    let fx = parked_unit();
    let before = record(&fx, "F-3");
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("f.toml");
    fs::write(
        &f,
        "id=\"F-3\"\nkind=\"finding\"\ntitle=\"t F-3\"\nunit=\"U-1\"\nseverity=\"medium\"\naccept_reason=\"the human agreed\"\n",
    )
    .unwrap();
    let o = fx.refused(&["record", "put", "finding", "--file", f.to_str().unwrap()]);
    assert!(o.stderr.contains("accept_reason"), "{}", o.stderr);
    assert_eq!(record(&fx, "F-3"), before);
    // A new finding put with either field is refused as well, and is not written.
    for field in ["accept_reason", "follow_up"] {
        fs::write(
            &f,
            format!("id=\"F-80\"\nkind=\"finding\"\ntitle=\"t\"\nunit=\"U-1\"\n{field}=\"x\"\n"),
        )
        .unwrap();
        let o = fx.refused(&["record", "put", "finding", "--file", f.to_str().unwrap()]);
        assert!(o.stderr.contains(field), "{}", o.stderr);
    }
    assert!(fx.project().get_record("F-80").unwrap().is_none());
}

#[test]
fn a_put_that_changes_follow_up_of_an_accepted_design_finding_is_refused_and_a_plain_re_put_passes() {
    let fx = idea_review();
    fx.human("I accept the points about the scope.");
    fx.must(&[
        "review", "finding", "idea", "--accept", "F-1", "--reason", REASON, "--follow-up", "R-2",
        "--quote", "accept the points about the scope",
    ]);
    let before = record(&fx, "F-1");
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("f.toml");
    let body = |reason: &str, follow_up: &str| {
        format!(
            "{}outcome=\"accepted\"\naccept_reason=\"{reason}\"\nfollow_up=\"{follow_up}\"\n",
            idea_finding("F-1")
        )
    };
    fs::write(&f, body(REASON, "R-3")).unwrap();
    let o = fx.refused(&["record", "put", "finding", "--file", f.to_str().unwrap()]);
    assert!(o.stderr.contains("follow_up"), "{}", o.stderr);
    fs::write(&f, body("another reason", "R-2")).unwrap();
    let o = fx.refused(&["record", "put", "finding", "--file", f.to_str().unwrap()]);
    assert!(o.stderr.contains("accept_reason"), "{}", o.stderr);
    assert_eq!(record(&fx, "F-1"), before);
    // The same words again are taken.
    fs::write(&f, body(REASON, "R-2")).unwrap();
    fx.must(&["record", "put", "finding", "--file", f.to_str().unwrap()]);
    assert_eq!(record(&fx, "F-1")["accept_reason"], REASON);
    assert_eq!(record(&fx, "F-1")["follow_up"], "R-2");
}

#[test]
fn a_reason_planted_on_a_unit_finding_is_gone_when_the_judge_accepts_it() {
    let fx = parked_unit();
    // A record written outside a put (a put refuses it now) carries a planted reason and follow-up.
    let p = fx.project();
    let mut rec = record(&fx, "F-2");
    rec["accept_reason"] = json!("text the human never gave");
    rec["follow_up"] = json!("R-2");
    p.write_record(&rec).unwrap();
    bf::unitaccept::accept_judged(
        &p,
        "U-1",
        &[("F-2".to_string(), "a low finding the judge may pass".to_string())],
        1,
    )
    .unwrap();
    let rec = record(&fx, "F-2");
    assert_eq!(rec["outcome"], "accepted", "{rec}");
    assert!(rec.get("accept_reason").is_none_or(|x| x.is_null()), "{rec}");
    assert!(rec.get("follow_up").is_none_or(|x| x.is_null()), "{rec}");
    for role in ["builder", "reviewer"] {
        let md = path_text(&fx.must(&["brief", "U-1", "--role", role]));
        assert!(!md.contains("text the human never gave"), "{role}: {md}");
        assert_eq!(item_block(&md, "- F-2 ").len(), 1, "{role}: {md}");
    }
}

/// Every place in the engine that sets a finding's outcome to accepted, by file and the number of places,
/// each a form the human uses or the judge's (R-109, acceptance 4). A new place fails this test until the
/// list names it, which is where a reviewer asks whether it asks for a reason.
const SETS_ACCEPTED: &[(&str, usize, &str)] = &[
    ("cli/review.rs", 1, "bf review finding --accept"),
    ("findings_message.rs", 1, "bf checkpoint finding --message --accept"),
    ("unitaccept.rs", 2, "bf unit accept (the human's) and accept_judged (the judge's)"),
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn the_forms_that_set_a_finding_accepted_are_the_four_human_forms_and_the_judges() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut found: Vec<(String, usize)> = Vec::new();
    let mut settles: Vec<String> = Vec::new();
    for f in files {
        let text = fs::read_to_string(&f).unwrap();
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        let n = text.matches("[\"outcome\"] = json!(\"accepted\")").count();
        if n > 0 {
            found.push((rel.clone(), n));
        }
        // The events that settle a checkpoint finding or a fix finding as accepted.
        if text.contains("\"checkpoint.finding.settle\"") || text.contains("\"checkpoint.fix.finding.settle\"") {
            settles.push(rel);
        }
    }
    found.sort();
    let mut want: Vec<(String, usize)> = SETS_ACCEPTED
        .iter()
        .map(|(f, n, _)| (f.to_string(), *n))
        .collect();
    want.sort();
    assert_eq!(found, want, "a place sets a finding's outcome to accepted that this list does not name");
    // The events of the checkpoint forms are written only by the human's forms, the judge's and the replay.
    settles.sort();
    let known = [
        "accept.rs",
        "ckreview.rs",
        "decisions.rs",
        "ckfix.rs",
        "events.rs",
        "rules.rs",
        "view/checkpoint.rs",
        "oldrun/facts.rs",
    ];
    for s in &settles {
        assert!(known.contains(&s.as_str()), "{s} writes or reads a settle event: name it here");
    }
    // The forms the human has are the four; each refuses neither (tests above), and `bf record put` is
    // tried here against a gate finding and a unit finding (the put test).
    assert_eq!(SETS_ACCEPTED.len(), 3, "the checkpoint forms are covered by the settle events");
}

// ------------------------------------------------------------------------------------------------
// U-191: the briefs, the rules page and the decision list show an accepted finding's reason and follow-up.

fn path_text(o: &Out) -> String {
    fs::read_to_string(o.stdout.trim()).unwrap_or_else(|e| panic!("{}: {e}", o.stdout))
}

/// The line of a list item that starts with `prefix`, and the lines indented under it.
fn item_block(md: &str, prefix: &str) -> Vec<String> {
    let mut lines = md.lines().skip_while(|l| !l.starts_with(prefix));
    let mut out: Vec<String> = lines.next().map(str::to_string).into_iter().collect();
    for l in lines {
        if l.starts_with("  ") {
            out.push(l.to_string());
        } else {
            break;
        }
    }
    assert!(!out.is_empty(), "no item {prefix}: {md}");
    out
}

/// What the human gave, as the indented lines of a brief.
fn shown(reason: &str, follow_up: &str) -> Vec<String> {
    why::lines(reason, follow_up)
        .into_iter()
        .map(|l| format!("  {l}"))
        .collect()
}

/// The items of the lists in the body of a page row, as text.
fn list_items(row: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for b in row["body"].as_array().into_iter().flatten() {
        for i in b["items"].as_array().into_iter().flatten() {
            out.push(i.as_str().map(str::to_string).unwrap_or_else(|| i.to_string()));
        }
    }
    out
}

/// The item of a page list that names `id` and the items after it, up to the next that names a finding.
fn page_block(items: &[String], id: &str) -> Vec<String> {
    let at = items
        .iter()
        .position(|i| i.contains(id))
        .unwrap_or_else(|| panic!("no line for {id}: {items:?}"));
    let mut out = vec![items[at].clone()];
    for i in &items[at + 1..] {
        if i.contains("K-1:") {
            break;
        }
        out.push(i.clone());
    }
    out
}

#[test]
fn a_unit_findings_reason_and_follow_up_show_in_its_briefs_and_the_decision_list() {
    let fx = parked_unit();
    fx.human("I accept F-1 and F-2 as they are.");
    fx.must(&[
        "unit", "accept", "U-1", "F-1", "F-2", "--quote", "I accept F-1 and F-2 as they are",
        "--reason", REASON, "--follow-up", "R-2",
    ]);
    for role in ["builder", "reviewer"] {
        let md = path_text(&fx.must(&["brief", "U-1", "--role", role]));
        for id in ["F-1", "F-2"] {
            let b = item_block(&md, &format!("- {id} "));
            assert!(b[0].ends_with("(accepted)"), "{role}: {b:?}");
            assert_eq!(b[1..], shown(REASON, "R-2")[..], "{role} {id}: {b:?}");
        }
        // A finding still open shows its outcome and nothing after it.
        assert_eq!(item_block(&md, "- F-3 ").len(), 1, "{role}: {md}");
    }
    // The terminal's decision list gives both beside the outcome.
    let audit = fx.must(&["audit"]).stdout;
    let lines = why::lines(REASON, "R-2");
    let at = audit.find("accepted").expect(&audit);
    let after = &audit[at..];
    assert!(after.contains(&lines[0]) && after.contains(&lines[1]), "{audit}");
    assert!(after.find(&lines[0]).unwrap() < after.find("quote:").unwrap(), "{audit}");
}

fn ck_started_state(fx: &Fx) {
    ck_plan(fx);
    ck_start(fx);
}

#[test]
fn the_checkpoint_reviewers_brief_shows_what_the_human_gave_with_a_units_accepted_finding() {
    let fx = Fx::state_copy("accept_why::ck_started", ck_started_state);
    let p = fx.project();
    let rec = |id: &str, outcome: &str| {
        json!({"id": id, "kind": "finding", "title": format!("t {id}"), "unit": "U-1",
               "severity": "high", "outcome": outcome})
    };
    // What `bf unit accept` keeps on the record, and an accept of before the change that kept nothing.
    let mut kept = rec("F-1", "accepted");
    why::Why {
        reason: REASON.into(),
        follow_up: "R-2".into(),
    }
    .keep(&mut kept);
    p.write_record(&kept).unwrap();
    p.write_record(&rec("F-2", "accepted")).unwrap();
    p.write_record(&rec("F-3", "")).unwrap();
    let md = path_text(&fx.must(&["brief", "K-1", "--role", "reviewer"]));
    let b = item_block(&md, "- F-1 ");
    assert!(b[0].ends_with("(accepted)"), "{b:?}");
    assert_eq!(b[1..], shown(REASON, "R-2")[..], "{b:?}");
    assert_eq!(item_block(&md, "- F-2 ").len(), 1, "{md}");
    assert!(item_block(&md, "- F-2 ")[0].ends_with("(accepted)"), "{md}");
    assert_eq!(item_block(&md, "- F-3 ").len(), 1, "{md}");
}

#[test]
fn the_next_design_review_brief_shows_what_the_human_gave_with_an_accepted_finding() {
    let fx = idea_review();
    fx.human("I accept the points about the scope.");
    fx.must(&[
        "review", "finding", "idea", "--accept", "F-1", "--reason", REASON, "--quote",
        "accept the points about the scope",
    ]);
    // An accept of before the change: the outcome with no reason on the record.
    let mut old = record(&fx, "F-2");
    old["outcome"] = json!("accepted");
    fx.project().write_record(&old).unwrap();
    let o = fx.must(&["review", "brief", "idea", "--json"]);
    let md = fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap();
    let b = item_block(&md, "- F-1 ");
    assert!(b[0].ends_with("(accepted)"), "{b:?}");
    assert_eq!(b[1..], shown(REASON, "")[..], "{b:?}");
    assert_eq!(item_block(&md, "- F-2 ").len(), 1, "{md}");
    assert_eq!(item_block(&md, "- F-3 ").len(), 1, "{md}");
}

fn four_open_state(fx: &Fx) {
    ck_plan(fx);
    ck_start(fx);
    fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
    let body = json!({"areas": [{"area": "the close rule", "how": "read"}],
                      "findings": [high("one", 1), high("two", 2), high("three", 3), high("four", 4)]});
    let o = fx.bf_stdin(
        &fx.root,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &body.to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // The reviewer's brief names the build folder: a kept state holds none.
    fs::remove_file(fx.project().briefs_dir().join("K-1-reviewer.md")).unwrap();
}

#[test]
fn a_finding_decided_while_a_fix_is_open_shows_what_the_human_gave_in_the_fix_builders_brief() {
    let fx = Fx::state_copy("accept_why::four_open", four_open_state);
    fx.must(&["next", "--json"]);
    fx.human("I accept r1.1 and decline r1.2.");
    fx.must(&[
        "checkpoint", "finding", "K-1", "--accept", "r1.1", "--reason", REASON, "--follow-up",
        "R-1", "--quote", "I accept r1.1",
    ]);
    fx.human("Decline r1.2, it is not for this product.");
    fx.must(&[
        "checkpoint", "finding", "K-1", "--decline", "r1.2", "--reason", "not for this product",
        "--quote", "Decline r1.2",
    ]);
    let md = path_text(&fx.must(&["brief", "K-1", "--role", "builder"]));
    let b = item_block(&md, "- r1.1,");
    assert!(b[0].contains("accepted by the human"), "{b:?}");
    assert_eq!(b[1..], shown(REASON, "R-1")[..], "{b:?}");
    // The decline keeps what it showed.
    assert_eq!(item_block(&md, "- r1.2,").len(), 1, "{md}");
}

fn propose_rule(fx: &Fx, id: &str, findings: &[&str]) {
    let text = format!("Rule {id}.");
    events::append_to(
        &fx.project(),
        &events::Scope::Workspace,
        events::Event::new(
            "rule.proposed",
            json!({"space": fx.project().space(), "intent": fx.project().intent(), "round": 1,
                   "id": id, "rule": id, "text": text,
                   "hash": bf::util::sha256_hex(text.as_bytes()), "layer": "project",
                   "findings": findings, "touches": "none"}),
        ),
    )
    .unwrap();
}

/// The lines under a finding on the rules page: the list of its rule, from the line that names `id`.
fn rules_page_block(fx: &Fx, rule: &str, id: &str) -> Vec<String> {
    let page = fx.must(&["view", "rules", "--json"]).json();
    let row = section_rows(&page, "proposed")
        .iter()
        .find(|r| r["id"] == rule)
        .unwrap_or_else(|| panic!("no rule {rule}: {page}"))
        .clone();
    page_block(&list_items(&row), id)
}

fn open_proposer_brief(fx: &Fx) -> String {
    let p = fx.project();
    events::append(&p, "checkpoint.close", json!({"checkpoint": "K-1"})).unwrap();
    bf::rules::open_round(&p).unwrap().expect("a round is due");
    bf::rules::proposer_brief(&p, bf::rules::ROLE)
}

#[test]
fn a_checkpoint_review_finding_accepted_with_a_reason_shows_it_on_the_rules_page_and_once_in_the_brief() {
    let fx = four_findings();
    fx.human("Accept r1.1 please.");
    fx.must(&[
        "checkpoint", "finding", "K-1", "--accept", "r1.1", "--reason", REASON, "--follow-up",
        "R-1", "--quote", "Accept r1.1 please",
    ]);
    propose_rule(&fx, "P-1", &["K-1:r1.1", "K-1:r1.2"]);
    let b = rules_page_block(&fx, "P-1", "K-1:r1.1");
    assert_eq!(b.len(), 3, "{b:?}");
    assert_eq!(b[1..], why::lines(REASON, "R-1")[..], "{b:?}");
    // A finding still open has no line of the kind.
    assert_eq!(rules_page_block(&fx, "P-1", "K-1:r1.2").len(), 1);
    // The proposer's brief has the reason where the outcome already holds it, and no second line.
    let md = open_proposer_brief(&fx);
    let b = item_block(&md, "- K-1:r1.1 ");
    assert_eq!(b.len(), 1, "{b:?}");
    assert!(b[0].contains(REASON) && b[0].contains("R-1"), "{b:?}");
    assert_eq!(md.matches(REASON).count(), 1, "{md}");
}

fn judge_cmd(fx: &Fx, kind: &[&str], subject: &str, tok: &str, body: &Value) -> Out {
    let cmd = format!(
        "bf {} {subject} --judge --file - --token {tok} --model strong <<'EOF'\n{body}\nEOF",
        kind.join(" ")
    );
    let payload = json!({"tool_name": "Bash", "tool_input": {"command": cmd},
        "cwd": fx.root.to_string_lossy(), "session_id": "sess-1",
        "agent_type": "repair-judge", "agent_id": "agent-1"});
    let g = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert_eq!(g.code, 0, "{}", g.all());
    let mut args: Vec<&str> = kind.to_vec();
    args.extend([subject, "--judge", "--file", "-", "--token", tok, "--model", "strong"]);
    fx.bf_stdin(&fx.root, &args, &body.to_string())
}

#[test]
fn a_fix_finding_the_human_accepted_shows_what_they_gave_and_the_judges_shows_as_before() {
    let fx = Fx::new();
    let k = fix_in_review(&fx);
    let o = fx.bf_stdin(
        &k,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!([low("name"), low("comment"), low("spelling")]).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/judge/repair-judge.base.md"),
        agents.join("repair-judge.md"),
    )
    .unwrap();
    let payload = json!({"session_id": "c1", "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit",
        "prompt": "/factory:human-absent"});
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let tok = fx.must(&["roles", "token", "K-1", "judge", "--json"]).json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    // The judge accepts the first and keeps the other two for the human.
    let body = json!({"findings": [
        {"id": "K-1-FF-1.1", "verdict": "accept", "reason": "a naming nit"},
        {"id": "K-1-FF-1.2", "verdict": "keep", "reason": "unsure"},
        {"id": "K-1-FF-1.3", "verdict": "keep", "reason": "unsure"}]});
    let o = judge_cmd(&fx, &["checkpoint", "finding"], "K-1", &tok, &body);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.human("Accept the second, it is fine.");
    fx.must(&[
        "checkpoint", "finding", "K-1", "--accept", "K-1-FF-1.2", "--reason", REASON,
        "--follow-up", "R-1", "--quote", "Accept the second, it is fine",
    ]);
    let st = events::replay(&fx.project()).unwrap();
    assert_eq!(st.accepted.iter().filter(|a| a.by == "judge").count(), 1);
    propose_rule(&fx, "P-1", &["K-1:f1.1", "K-1:f1.2", "K-1:f1.3"]);
    // The rules page: the human's accept has its lines after the line, the judge's has none.
    let judged = rules_page_block(&fx, "P-1", "K-1:f1.1");
    assert_eq!(judged.len(), 1, "{judged:?}");
    let human = rules_page_block(&fx, "P-1", "K-1:f1.2");
    assert_eq!(human.len(), 3, "{human:?}");
    assert_eq!(human[1..], why::lines(REASON, "R-1")[..], "{human:?}");
    assert_eq!(rules_page_block(&fx, "P-1", "K-1:f1.3").len(), 1);
    // The same in the rule proposer's brief.
    let md = open_proposer_brief(&fx);
    let judged = item_block(&md, "- K-1:f1.1 ");
    assert_eq!(judged.len(), 1, "{judged:?}");
    assert!(judged[0].contains("ended as accepted"), "{judged:?}");
    let human = item_block(&md, "- K-1:f1.2 ");
    assert!(human[0].contains("ended as accepted"), "{human:?}");
    assert_eq!(human[1..], shown(REASON, "R-1")[..], "{human:?}");
    assert_eq!(item_block(&md, "- K-1:f1.3 ").len(), 1, "{md}");
}

#[test]
fn accepts_made_before_the_change_read_as_before_in_the_rules_page_the_briefs_and_the_decision_list() {
    // A checkpoint review finding settled with no reason, as an old log holds it.
    let fx = four_findings();
    fx.human("Accept r1.3 please.");
    let p = fx.project();
    let turn = events::replay(&p).unwrap().turns.last().unwrap().seq;
    events::append(
        &p,
        "checkpoint.finding.settle",
        json!({"checkpoint": "K-1", "ids": [{"round": 1, "index": 3}], "fate": "accepted",
               "reason": "", "turn": turn, "quote": "Accept r1.3 please", "read_as": ["r1.3"]}),
    )
    .unwrap();
    assert!(fates(&fx)[2].starts_with("accepted"), "{:?}", fates(&fx));
    propose_rule(&fx, "P-1", &["K-1:r1.3"]);
    assert_eq!(rules_page_block(&fx, "P-1", "K-1:r1.3").len(), 1);
    let md = open_proposer_brief(&fx);
    let b = item_block(&md, "- K-1:r1.3 ");
    assert_eq!(b.len(), 1, "{b:?}");
    assert!(b[0].contains("accepted by the human"), "{b:?}");
    // An accept of a unit's finding with no reason: the brief and the decision list add nothing.
    let fx = parked_unit();
    fx.human("I accept F-1 as it is.");
    let p = fx.project();
    let turn = events::replay(&p).unwrap().turns.last().unwrap().seq;
    events::append(
        &p,
        "unit.finding.accept",
        json!({"unit": "U-1", "findings": [{"id": "F-1", "severity": "high"}], "records_only": [],
               "settled_all": false, "turn": turn, "quote": "I accept F-1 as it is", "read_as": ["F-1"]}),
    )
    .unwrap();
    let mut rec = p.get_record("F-1").unwrap().unwrap();
    rec["outcome"] = json!("accepted");
    p.write_record(&rec).unwrap();
    let md = path_text(&fx.must(&["brief", "U-1", "--role", "builder"]));
    let b = item_block(&md, "- F-1 ");
    assert_eq!(b.len(), 1, "{b:?}");
    assert!(b[0].ends_with("(accepted)"), "{b:?}");
    let audit = fx.must(&["audit"]).stdout;
    assert!(audit.contains("U-1: accepted"), "{audit}");
    for key in ["accept_why.line.reason", "accept_why.line.follow_up"] {
        let word = bf::strings::raw(key).unwrap();
        assert!(!audit.contains(word.split('{').next().unwrap()), "{audit}");
    }
    // A finding of a fix review accepted with no reason: the page and the brief add nothing.
    let fx = Fx::new();
    let k = fix_in_review(&fx);
    let o = fx.bf_stdin(
        &k,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!([low("name"), low("comment")]).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.human("Accept the first, it is fine.");
    let p = fx.project();
    bf::accept::settle_fix(&p, "K-1", &["K-1-FF-1.1".to_string()], "Accept the first, it is fine", "")
        .unwrap();
    propose_rule(&fx, "P-1", &["K-1:f1.1"]);
    assert_eq!(rules_page_block(&fx, "P-1", "K-1:f1.1").len(), 1);
    let md = open_proposer_brief(&fx);
    let b = item_block(&md, "- K-1:f1.1 ");
    assert_eq!(b.len(), 1, "{b:?}");
    assert!(b[0].contains("ended as accepted"), "{b:?}");
}

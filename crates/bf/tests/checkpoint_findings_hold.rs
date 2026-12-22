// R-88, D-62: a finding of a checkpoint review stays open until a fix opened for that very finding has passed
// its review or the human settles it, and a checkpoint never closes while one of its fixes is open.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

fn plan(fx: &Fx) {
    plan_with(fx, "depends_on=[\"U-1\"]\n");
}

/// The plan, with `u2_tail` the last line of U-2 (it waits for U-1, or for nothing).
fn plan_with(fx: &Fx, u2_tail: &str) {
    let u2 = format!("id=\"U-2\"\nkind=\"unit\"\ntitle=\"u2\"\ndelivers=[\"R-2\"]\nfiles=[\"src/b.txt\"]\ncheckpoint=\"K-2\"\n{u2_tail}");
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A\"\nacceptance=[\"src/a.txt exists\"]\n"),
        ("requirement", "id=\"R-2\"\nkind=\"requirement\"\ntitle=\"B\"\nacceptance=[\"src/b.txt exists\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("unit", u2.as_str()),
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

fn start(fx: &Fx) {
    fx.must(&[
        "checks",
        "propose",
        "checkpoint-review=on", "idea-review=off:the test does not exercise it", "requirements-review=off:the test does not exercise it", "architecture-review=off:the test does not exercise it", "plan-review=off:the test does not exercise it",
        "--scope",
        "default",
    ]);
    fx.human("Yes, set the checkpoint review that way.");
    fx.must(&[
        "checks",
        "set",
        "--quote",
        "set the checkpoint review that way",
    ]);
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

/// The plan and the run started with U-1 landed, built once by those calls and copied per test (D-140).
fn started_state(fx: &Fx) {
    plan(fx);
    start(fx);
}

const STARTED: &str = "checkpoint_findings_hold::started";

/// The same state as `Fx::new`, `plan` and `start`, copied.
fn started() -> Fx {
    Fx::state_copy(STARTED, started_state)
}

fn brief(fx: &Fx) -> Out {
    fx.bf(&["brief", "K-1", "--role", "reviewer", "--json"])
}

fn report(fx: &Fx, body: Value) -> Out {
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

fn areas() -> Value {
    json!([{"area": "the close rule", "how": "read"}])
}

fn high() -> Value {
    json!({"title": "the answer is wrong", "severity": "high", "where": "src/a.txt:1", "action": "make it right"})
}

fn directives(fx: &Fx) -> Vec<String> {
    fx.must(&["next", "--json"]).json()["directives"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["action"] != "publish-map").map(|d| d["action"].as_str().unwrap_or("").to_string())
        .collect()
}

fn fates(fx: &Fx, round: u64) -> Vec<String> {
    let st = fx.must(&["status", "--json"]).json();
    let r = st["checkpoint_reviews"][0]["rounds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["round"].as_u64() == Some(round))
        .unwrap()
        .clone();
    r["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["fate"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_finding_filed_again_is_open_on_its_own_and_the_close_is_refused() {
    let fx = started();
    brief(&fx);
    let o = report(&fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), "changed by the fix\n").unwrap();
    git(&k, &["add", "-A"]);
    git(&k, &["commit", "-q", "-m", "fix"]);
    fx.must_in(
        &k,
        &["report", "K-1", "--role", "builder", "--result", "built"],
    );
    fx.must_in(
        &k,
        &["report", "K-1", "--role", "reviewer", "--result", "built"],
    );
    assert!(
        fates(&fx, 1)[0].starts_with("answered by"),
        "{:?}",
        fates(&fx, 1)
    );
    brief(&fx);
    // The review confirms r1.1 fixed and files the same finding again: that one is a new finding.
    let o = report(
        &fx,
        json!({"areas": areas(), "findings": [high()], "confirmed": ["r1.1"]}),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let f = fates(&fx, 2);
    eprintln!("round 2 fate: {f:?}");
    assert_eq!(
        f,
        vec!["open".to_string()],
        "the finding filed again is open, not fixed"
    );
    assert!(fates(&fx, 1)[0].starts_with("fixed by"));
    let c = fx.bf(&["checkpoint", "close", "K-1"]);
    eprintln!("close: {}", c.stderr);
    assert_eq!(c.code, 2, "{}", c.all());
    assert!(c.stderr.contains("a fix of it is open"), "{}", c.stderr);
    assert!(c.stderr.contains("K-1-fix-2"), "{}", c.stderr);
    assert!(c.stderr.contains("bf next"), "{}", c.stderr);
}

#[test]
fn the_close_is_refused_while_a_fix_the_human_picked_is_open() {
    let fx = started();
    brief(&fx);
    fx.must_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let mut low = high();
    low["severity"] = json!("low");
    let o = report(&fx, json!({"areas": areas(), "findings": [low]}));
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "finding", "K-1", "--fix-findings", "r1.1"]);
    let c = fx.bf(&["checkpoint", "close", "K-1"]);
    eprintln!("close: {}", c.stderr);
    assert_eq!(c.code, 2, "{}", c.all());
    assert!(c.stderr.contains("a fix of it is open"), "{}", c.stderr);
    assert!(c.stderr.contains("K-1-fix-1"), "{}", c.stderr);
    assert!(c.stderr.contains("bf next"), "{}", c.stderr);
    let st = fx.must(&["status", "--json"]).json();
    assert!(
        !st["checkpoint_fix"]["open"].is_null(),
        "the fix is still open"
    );
}

#[test]
fn a_fix_aborted_leaves_its_finding_open_and_the_human_decides() {
    // Built through the full `bf` calls, so that the path of building the state stays covered.
    let fx = Fx::new();
    plan(&fx);
    start(&fx);
    brief(&fx);
    report(&fx, json!({"areas": areas(), "findings": [high()]}));
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    assert_eq!(fates(&fx, 1), vec!["open".to_string()]);
    let d = directives(&fx);
    eprintln!("next: {d:?}");
    assert!(d.contains(&"decide-checkpoint-fix".to_string()), "{d:?}");
    assert!(!d.contains(&"review-checkpoint".to_string()), "{d:?}");
    // No review starts while the human is asked, so none can let the checkpoint close.
    let b = brief(&fx);
    assert_eq!(b.code, 2, "{}", b.all());
    let c = fx.bf(&["checkpoint", "close", "K-1"]);
    eprintln!("close: {}", c.stderr);
    assert_eq!(c.code, 2, "{}", c.all());
    assert!(c.stderr.contains("checkpoint review"), "{}", c.stderr);
    // The human declines the finding in their own words, and the close goes through.
    fx.human("Decline it: the answer is right for our use.");
    fx.must(&[
        "checkpoint",
        "finding",
        "K-1",
        "--decline",
        "r1.1",
        "--reason",
        "the answer is right for our use",
        "--quote",
        "Decline it: the answer is right for our use.",
    ]);
    assert!(
        fates(&fx, 1)[0].starts_with("declined"),
        "{:?}",
        fates(&fx, 1)
    );
    fx.must_in(
        &fx.work("K-1"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let c = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_eq!(c.code, 0, "{}", c.all());
}

#[test]
fn the_repeat_review_brief_after_a_passed_fix_carries_the_fixed_sentence_on_open_findings() {
    let fx = started();
    brief(&fx);
    report(&fx, json!({"areas": areas(), "findings": [high()]}));
    fx.pass_checkpoint_fix("changed by the fix\n");
    brief(&fx);
    let text = fs::read_to_string(fx.project().briefs_dir().join("K-1-reviewer.md")).unwrap();
    assert!(
        text.contains("stays open and holds the close until a fix opened for it passes its review or the human settles it"),
        "{text}"
    );
    assert!(text.contains("fails when it runs no test"), "{text}");
}

#[test]
fn after_a_release_an_aborted_fix_leaves_the_released_finding_open_and_the_human_decides() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 2");
    plan(&fx);
    start(&fx);
    brief(&fx);
    let o = report(&fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    fx.pass_checkpoint_fix("changed by the fix\n");
    brief(&fx);
    let mut medium = high();
    medium["title"] = json!("the second answer is wrong");
    medium["severity"] = json!("medium");
    let o = report(
        &fx,
        json!({"areas": areas(), "findings": [medium], "confirmed": ["r1.1"]}),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let d = directives(&fx);
    assert!(d.contains(&"decide-checkpoint-review".to_string()), "{d:?}");
    fx.human("Release it, go on with the fix.");
    fx.must(&[
        "checkpoint",
        "review",
        "K-1",
        "--release",
        "--quote",
        "Release it",
    ]);
    let d = directives(&fx);
    assert!(d.contains(&"fix-checkpoint".to_string()), "{d:?}");
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    // The first finding was fixed before the second review; the second is open again after the abort.
    assert!(
        fates(&fx, 1)[0].starts_with("fixed by"),
        "{:?}",
        fates(&fx, 1)
    );
    assert_eq!(fates(&fx, 2), vec!["open".to_string()]);
    let d = directives(&fx);
    eprintln!("next: {d:?}");
    assert!(d.contains(&"decide-checkpoint-fix".to_string()), "{d:?}");
    assert!(!d.contains(&"review-checkpoint".to_string()), "{d:?}");
    // No review starts while the human is asked, so none can let the checkpoint close.
    assert_eq!(brief(&fx).code, 2);
    let c = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_eq!(c.code, 2, "{}", c.all());
}

fn next_directive(fx: &Fx, action: &str) -> Option<Value> {
    fx.must(&["next", "--json"]).json()["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["action"] == action)
        .cloned()
}

// R-91, D-65, TH-41: only the human's words take a parked checkpoint out of parking.
#[test]
fn a_parked_checkpoint_refuses_the_pick_to_fix_with_and_without_words() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 1");
    plan(&fx);
    start(&fx);
    brief(&fx);
    let o = report(&fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(directives(&fx).contains(&"decide-checkpoint-review".to_string()));
    let a = fx.bf(&["checkpoint", "finding", "K-1", "--fix-findings", "r1.1"]);
    eprintln!("without words: {}", a.stderr);
    assert_eq!(a.code, 2, "{}", a.all());
    assert!(a.stderr.contains("--release"), "{}", a.stderr);
    fx.human("Fix it please.");
    let b = fx.bf(&[
        "checkpoint",
        "finding",
        "K-1",
        "--fix-findings",
        "r1.1",
        "--quote",
        "Fix it please.",
    ]);
    eprintln!("with words: {}", b.stderr);
    assert_eq!(b.code, 2, "{}", b.all());
    assert!(b.stderr.contains("--release"), "{}", b.stderr);
    assert!(directives(&fx).contains(&"decide-checkpoint-review".to_string()));
    let c = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_eq!(c.code, 2, "{}", c.all());
}

#[test]
fn a_high_finding_is_picked_to_be_fixed_only_in_the_humans_words_taken_once() {
    let fx = started();
    brief(&fx);
    report(&fx, json!({"areas": areas(), "findings": [high()]}));
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    let d = next_directive(&fx, "decide-checkpoint-fix").expect("the human is asked");
    assert!(
        d["commands"][0].as_str().unwrap().contains("--quote"),
        "{d}"
    );
    assert!(d["note"].as_str().unwrap().contains("aborted"), "{d}");
    let a = fx.bf(&["checkpoint", "finding", "K-1", "--fix-findings", "r1.1"]);
    eprintln!("without words: {}", a.stderr);
    assert_eq!(a.code, 2, "{}", a.all());
    assert!(a.stderr.contains("--quote"), "{}", a.stderr);
    fx.human("Yes, open the fix again.");
    let q = [
        "checkpoint",
        "finding",
        "K-1",
        "--fix-findings",
        "r1.1",
        "--quote",
        "open the fix again",
    ];
    fx.must(&q);
    assert!(directives(&fx).contains(&"fix-checkpoint".to_string()));
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    let again = fx.bf(&q);
    eprintln!("same words again: {}", again.stderr);
    assert_eq!(again.code, 2, "{}", again.all());
    assert!(again.stderr.contains("already used"), "{}", again.stderr);
}

#[test]
fn after_an_abort_and_a_sync_the_human_is_asked_and_the_close_names_the_finding() {
    let fx = started();
    brief(&fx);
    report(&fx, json!({"areas": areas(), "findings": [high()]}));
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    fs::create_dir_all(fx.root.join("docs")).unwrap();
    fs::write(fx.root.join("docs/note.txt"), "work on main\n").unwrap();
    git(&fx.root, &["add", "docs/note.txt"]);
    git(&fx.root, &["commit", "-q", "-m", "work on main"]);
    fx.human("Yes, bring main in now.");
    fx.must(&["checkpoint", "sync", "K-1", "--local", "--quote", "bring main in"]);
    let d = directives(&fx);
    eprintln!("next: {d:?}");
    assert!(d.contains(&"decide-checkpoint-fix".to_string()), "{d:?}");
    assert!(!d.contains(&"review-checkpoint".to_string()), "{d:?}");
    let c = fx.bf(&["checkpoint", "close", "K-1"]);
    eprintln!("close: {}", c.stderr);
    assert_eq!(c.code, 2, "{}", c.all());
    assert!(c.stderr.contains("r1.1"), "{}", c.stderr);
    assert!(c.stderr.contains("high"), "{}", c.stderr);
    assert!(c.stderr.contains("the answer is wrong"), "{}", c.stderr);
    assert!(c.stderr.contains("bf next"), "{}", c.stderr);
    assert!(
        !c.stderr.contains("has not run on this content"),
        "{}",
        c.stderr
    );
}

#[test]
fn the_reviewers_brief_gives_the_nextest_example_probe_command() {
    let fx = started();
    brief(&fx);
    let text = fs::read_to_string(fx.project().briefs_dir().join("K-1-reviewer.md")).unwrap();
    assert!(text.contains("cargo nextest run -E test(=p1)"), "{text}");
    assert!(!text.contains("cargo test p1"), "{text}");
    assert!(text.contains("fails when it selects no test"), "{text}");
}

// R-70: the order of a fix, its checkpoint's landings and its close, on the copied state. No fix opens for
// a checkpoint whose unit has not landed (K-2), nor for one whose close is already recorded (K-1), and
// each refusal names that order, not the checks.
#[test]
fn no_fix_opens_before_every_unit_has_landed_or_after_the_close() {
    let fx = started();
    let o = fx.refused(&["checkpoint", "fix", "K-2", "--open"]);
    eprintln!("open K-2: {}", o.stderr);
    assert!(o.stderr.contains("its units have not all landed"), "{}", o.stderr);
    // K-1 is reviewed clean, its check passes and it closes.
    brief(&fx);
    fx.must_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let o = report(&fx, json!({"areas": areas(), "findings": []}));
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "close", "K-1"]);
    let o = fx.refused(&["checkpoint", "fix", "K-1", "--open"]);
    eprintln!("open K-1 after its close: {}", o.stderr);
    assert!(o.stderr.contains("or it is closed"), "{}", o.stderr);
    let st = fx.must(&["status", "--json"]).json();
    assert!(st["checkpoint_fix"]["open"].is_null(), "{}", st["checkpoint_fix"]);
}

// R-92, D-66, TH-42: a decision on a finding or on parking takes only a human message written after the
// event that put it to the human.
const BEFORE_ONE: &str = "Carry on with the build, thanks.";
const BEFORE_TWO: &str = "Looks good to me, keep going.";

/// Two sentences written before the plan; round 1 files a high finding and its fix is aborted.
fn aborted_state(fx: &Fx) {
    fx.human(BEFORE_ONE);
    fx.human(BEFORE_TWO);
    plan(fx);
    start(fx);
    brief(fx);
    let o = report(fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
}

/// `aborted_state` built through the full `bf` calls in the test: kept by one test so that the path of
/// building it stays covered.
fn aborted_after_old_words_built() -> Fx {
    let fx = Fx::new();
    aborted_state(&fx);
    fx
}

/// `aborted_state` as it is stored for copying. The reviewer's brief of round 1 names the review's working
/// copy in the build folder, which the copy removes; the engine only writes that brief and never reads it,
/// and `bf brief K-1 --role reviewer` would open a new round, so the stored state leaves the old brief out.
/// No test of the copied state reads it, and `copies_behave_as_their_sources` compares the copy with the
/// state built with the brief.
fn aborted_state_stored(fx: &Fx) {
    aborted_state(fx);
    fs::remove_file(fx.project().briefs_dir().join("K-1-reviewer.md")).unwrap();
}

const ABORTED: &str = "checkpoint_findings_hold::aborted";

/// The same state as `aborted_after_old_words_built`, built once and copied (D-140).
fn aborted_after_old_words() -> Fx {
    Fx::state_copy(ABORTED, aborted_state_stored)
}

/// The states of this file, each built once by those calls and copied per test (D-140).
const STATES: [(&str, Build); 2] = [(STARTED, started_state), (ABORTED, aborted_state_stored)];

/// `fixture_state_copy::required_sandbox_is_met_for_state_copy`: each state of this file meets the
/// sandbox under `BF_TEST_SANDBOX_REQUIRE=1`.
pub(crate) fn require_sandbox_for_states() {
    for (name, build) in STATES {
        require_sandbox_from_env(&Fx::state_copy(name, build));
    }
}

/// `fixture_state_copy`: a copy of each state of this file passes the canary (in `state_copy`) and fixes
/// or reopens as the same state built through the full `bf` calls in the test does.
pub(crate) fn copies_behave_as_their_sources() {
    // The started state fixes: a high finding, its fix passes, and the finding is answered by it.
    let fix = |fx: &Fx| -> Vec<String> {
        brief(fx);
        let o = report(fx, json!({"areas": areas(), "findings": [high()]}));
        assert_eq!(o.code, 0, "{}", o.all());
        fx.pass_checkpoint_fix("changed by the fix\n");
        fates(fx, 1)
    };
    let src = Fx::new();
    started_state(&src);
    let src_fates = fix(&src);
    let fx = started();
    let copy_fates = fix(&fx);
    assert!(copy_fates[0].starts_with("answered by"), "{copy_fates:?}");
    assert_eq!(copy_fates, src_fates);
    assert_eq!(
        fs::read_to_string(fx.work("K-1").join("src/a.txt")).unwrap(),
        fs::read_to_string(src.work("K-1").join("src/a.txt")).unwrap()
    );
    fx.must(&["log", "--verify"]);
    // The aborted state reopens: the human's new words open the fix again.
    let reopen = |fx: &Fx| -> Vec<String> {
        fx.human("Yes, open the fix again.");
        fx.must(&pick_args("fix", "open the fix again"));
        directives(fx)
    };
    let src = aborted_after_old_words_built();
    let src_ds = reopen(&src);
    let fx = aborted_after_old_words();
    let ds = reopen(&fx);
    assert!(ds.contains(&"fix-checkpoint".to_string()), "{ds:?}");
    assert_eq!(ds, src_ds);
    fx.must(&["log", "--verify"]);
}

fn pick_args<'a>(how: &'a str, quote: &'a str) -> Vec<&'a str> {
    let mut v = vec!["checkpoint", "finding", "K-1"];
    match how {
        "fix" => v.extend(["--fix-findings", "r1.1"]),
        "accept" => v.extend(["--reason", "the human gave this reason for the accept", "--accept", "r1.1"]),
        _ => v.extend(["--decline", "r1.1", "--reason", "it is how it is meant to be"]),
    }
    v.extend(["--quote", quote]);
    v
}

#[test]
fn words_written_before_the_finding_was_put_to_the_human_decide_nothing() {
    for how in ["fix", "accept", "decline"] {
        let fx = aborted_after_old_words();
        for old in [BEFORE_ONE, BEFORE_TWO] {
            let o = fx.bf(&pick_args(how, old));
            eprintln!("{how} with old words: {}", o.stderr);
            assert_eq!(o.code, 2, "{how}: {}", o.all());
            assert!(o.stderr.contains("written before"), "{how}: {}", o.stderr);
            assert!(o.stderr.contains("new message"), "{how}: {}", o.stderr);
        }
        assert!(directives(&fx).contains(&"decide-checkpoint-fix".to_string()));
        // A message written after the abort decides.
        fx.human("Yes, that is my decision on it.");
        let o = fx.bf(&pick_args(how, "that is my decision on it"));
        assert_eq!(o.code, 0, "{how}: {}", o.all());
        if how == "fix" {
            println!("the pick prints: {}", o.stdout.trim());
            assert!(o.stdout.contains("a fix opened for r1.1"), "{}", o.stdout);
        }
    }
}

#[test]
fn a_release_takes_only_words_written_after_the_report_that_parked_the_checkpoint() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 1");
    fx.human(BEFORE_ONE);
    plan(&fx);
    start(&fx);
    brief(&fx);
    let o = report(&fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(directives(&fx).contains(&"decide-checkpoint-review".to_string()));
    let o = fx.bf(&[
        "checkpoint",
        "review",
        "K-1",
        "--release",
        "--quote",
        BEFORE_ONE,
    ]);
    eprintln!("release with old words: {}", o.stderr);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("written before"), "{}", o.stderr);
    assert!(o.stderr.contains("new message"), "{}", o.stderr);
    fx.human("Release it, go on with the fix.");
    fx.must(&[
        "checkpoint",
        "review",
        "K-1",
        "--release",
        "--quote",
        "Release it",
    ]);
    assert!(directives(&fx).contains(&"fix-checkpoint".to_string()));
}

#[test]
fn a_settle_event_that_cites_old_words_is_ignored_on_replay() {
    let fx = aborted_after_old_words_built();
    let p = fx.project();
    let st = bf::events::replay_log(&bf::events::load_log(&p).unwrap());
    let old = st.turns.iter().find(|t| t.text == BEFORE_TWO).unwrap().seq;
    bf::events::append(
        &p,
        "checkpoint.finding.settle",
        json!({"checkpoint": "K-1", "ids": [{"round": 1, "index": 1}], "fate": "accepted",
               "reason": "", "turn": old, "quote": BEFORE_TWO}),
    )
    .unwrap();
    let s = fx.must(&["status", "--json"]).json();
    eprintln!("ignored: {}", s["ignored_events"]);
    assert_eq!(s["ignored_events"].as_array().unwrap().len(), 1, "{s}");
    fx.must(&["log", "--verify"]);
    assert!(directives(&fx).contains(&"decide-checkpoint-fix".to_string()));
    assert_eq!(fates(&fx, 1), vec!["open".to_string()]);
}

#[test]
fn no_review_starts_while_the_human_is_asked_what_becomes_of_an_open_finding() {
    let fx = aborted_after_old_words();
    let before = directives(&fx);
    let o = fx.bf(&["brief", "K-1", "--role", "reviewer"]);
    eprintln!("brief while the human is asked: {}", o.stderr);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("decide-checkpoint-fix"), "{}", o.stderr);
    assert!(o.stderr.contains("--fix-findings"), "{}", o.stderr);
    assert!(o.stderr.contains("--accept"), "{}", o.stderr);
    assert!(o.stderr.contains("--decline"), "{}", o.stderr);
    assert!(o.stderr.contains("bf next"), "{}", o.stderr);
    assert_eq!(directives(&fx), before);
    let st = fx.must(&["status", "--json"]).json();
    assert_eq!(
        st["checkpoint_reviews"][0]["rounds"].as_array().unwrap().len(),
        1,
        "no round opened: {st}"
    );
}

#[test]
fn the_usage_and_the_close_name_the_words_and_the_open_finding() {
    let fx = aborted_after_old_words();
    let o = fx.bf(&["checkpoint", "finding", "K-1"]);
    eprintln!("usage: {}", o.stderr);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("--fix-findings r1.2,r1.3 --quote"), "{}", o.stderr);
    assert!(o.stderr.contains("critical, high or medium"), "{}", o.stderr);
    let c = fx.bf(&["checkpoint", "close", "K-1"]);
    eprintln!("close: {}", c.stderr);
    assert_eq!(c.code, 2, "{}", c.all());
    let because = c.stderr.lines().find(|l| l.starts_with("because:")).unwrap_or("");
    assert!(because.contains("r1.1"), "{}", c.stderr);
    assert!(!because.contains("ID(s) have no proof"), "{}", c.stderr);
    // With no message after the abort the refusal lists its first step once.
    let o = fx.bf(&pick_args("fix", "an unwritten sentence"));
    eprintln!("no such words: {}", o.stderr);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(o.stderr.matches("Ask the human in chat").count(), 1, "{}", o.stderr);
}

// R-96, D-70, TH-46: while a fix opened for a finding is at work the human is not asked about it, so words
// written during the fix end nothing; a parked fix bounds the words by its park.
const DURING: &str = "Looks fine so far, keep going.";

fn fix_at_work() -> Fx {
    let fx = started();
    brief(&fx);
    let o = report(&fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(directives(&fx).contains(&"fix-checkpoint".to_string()));
    fx
}

fn settle_args<'a>(how: &'a str, quote: &'a str) -> Vec<&'a str> {
    let mut v = vec!["checkpoint", "finding", "K-1"];
    if how == "accept" {
        v.extend(["--reason", "the human gave this reason for the accept", "--accept", "r1.1"]);
    } else {
        v.extend(["--decline", "r1.1", "--reason", "it is how it is meant to be"]);
    }
    v.extend(["--quote", quote]);
    v
}

// R-57: words written while the fix runs, after it opened, accept or decline its finding; no abort is needed.
#[test]
fn words_written_while_the_fix_runs_accept_or_decline_its_finding() {
    for how in ["accept", "decline"] {
        let fx = fix_at_work();
        fx.human(DURING);
        let o = fx.bf(&settle_args(how, DURING));
        eprintln!("{how} while the fix runs: {}", o.stderr);
        assert_eq!(o.code, 0, "{how}: {}", o.all());
        assert!(fates(&fx, 1)[0].starts_with(if how == "accept" { "accepted" } else { "declined" }));
        assert!(!directives(&fx).contains(&"fix-checkpoint".to_string()), "{how}: the fix is over");
    }
}

#[test]
fn a_parked_fix_takes_only_words_written_after_it_parked_for_its_findings() {
    for how in ["accept", "decline"] {
        let fx = fix_at_work();
        fx.human(DURING);
        let o = fx.bf_in(
            &fx.work("K-1"),
            &["report", "K-1", "--role", "builder", "--result", "blocked", "--note", "stuck"],
        );
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(directives(&fx).contains(&"decide-checkpoint-fix".to_string()));
        let o = fx.bf(&settle_args(how, DURING));
        eprintln!("{how} on words written before the park: {}", o.stderr);
        assert_eq!(o.code, 2, "{how}: {}", o.all());
        assert!(o.stderr.contains("written before"), "{how}: {}", o.stderr);
        fx.human("Yes, that is my decision on it.");
        let o = fx.bf(&settle_args(how, "that is my decision on it"));
        println!("{how} after the park: {}", o.stdout.trim());
        assert_eq!(o.code, 0, "{how}: {}", o.all());
    }
}

#[test]
fn a_settle_event_appended_while_the_fix_runs_is_ignored_on_replay() {
    let fx = fix_at_work();
    fx.human(DURING);
    let p = fx.project();
    let st = bf::events::replay_log(&bf::events::load_log(&p).unwrap());
    let t = st.turns.iter().find(|t| t.text == DURING).unwrap().seq;
    bf::events::append(
        &p,
        "checkpoint.finding.settle",
        json!({"checkpoint": "K-1", "ids": [{"round": 1, "index": 1}], "fate": "accepted",
               "reason": "", "turn": t, "quote": DURING}),
    )
    .unwrap();
    let s = fx.must(&["status", "--json"]).json();
    eprintln!("ignored: {}", s["ignored_events"]);
    assert_eq!(s["ignored_events"].as_array().unwrap().len(), 1, "{s}");
    fx.must(&["log", "--verify"]);
    assert_eq!(fates(&fx, 1), vec!["open".to_string()]);
    assert!(directives(&fx).contains(&"fix-checkpoint".to_string()));
}

fn low() -> Value {
    json!({"title": "a small thing", "severity": "low", "where": "src/a.txt:1", "action": "tidy"})
}

fn round_events(fx: &Fx, round: u32, content: &str, findings: Vec<Value>) {
    let p = fx.project();
    bf::events::append(
        &p,
        "checkpoint.review.open",
        json!({"checkpoint": "K-1", "round": round, "content": content, "heads": [], "covered": "the whole checkpoint, cold"}),
    )
    .unwrap();
    bf::events::append(
        &p,
        "checkpoint.review.done",
        json!({"checkpoint": "K-1", "round": round, "content": content,
               "result": if findings.is_empty() { "clean" } else { "findings" },
               "findings": findings, "areas": areas(), "probes": [], "note": ""}),
    )
    .unwrap();
}

fn content_of_round_one(fx: &Fx) -> String {
    bf::ckreview::rounds(&fx.project(), "K-1").unwrap()[0].content.clone()
}

#[test]
fn an_older_open_high_finding_holds_a_later_clean_review_of_the_same_content() {
    let fx = aborted_after_old_words();
    let content = content_of_round_one(&fx);
    round_events(&fx, 2, &content, vec![]);
    fx.must_in(
        &fx.work("K-1"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let d = directives(&fx);
    eprintln!("next: {d:?}");
    assert!(d.contains(&"decide-checkpoint-fix".to_string()), "{d:?}");
    let c = fx.bf(&["checkpoint", "close", "K-1"]);
    eprintln!("close: {}", c.stderr);
    assert_eq!(c.code, 2, "{}", c.all());
    let because = c.stderr.lines().find(|l| l.starts_with("because:")).unwrap_or("");
    assert!(because.contains("r1.1"), "{}", c.stderr);
}

#[test]
fn a_release_sends_the_open_findings_of_every_round_to_the_fix() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 2");
    plan(&fx);
    start(&fx);
    brief(&fx);
    let o = report(&fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    let content = content_of_round_one(&fx);
    let mut second = high();
    second["title"] = json!("the second answer is wrong");
    round_events(&fx, 2, &content, vec![second]);
    assert!(directives(&fx).contains(&"decide-checkpoint-review".to_string()));
    fx.human("Release it, go on with the fix.");
    let o = fx.bf(&["checkpoint", "review", "K-1", "--release", "--quote", "Release it"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let d = next_directive(&fx, "fix-checkpoint").expect("the findings go to a fix");
    let titles: Vec<String> = d["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["title"].as_str().unwrap().to_string())
        .collect();
    eprintln!("the fix holds: {titles:?}");
    assert_eq!(titles.len(), 2, "{d}");
    assert!(titles.contains(&"the answer is wrong".to_string()), "{d}");
    assert!(titles.contains(&"the second answer is wrong".to_string()), "{d}");
}

#[test]
fn a_fix_open_event_that_cites_words_written_before_its_bound_is_ignored_on_replay() {
    let fx = aborted_after_old_words();
    let p = fx.project();
    let st = bf::events::replay_log(&bf::events::load_log(&p).unwrap());
    let old = st.turns.iter().find(|t| t.text == BEFORE_TWO).unwrap().seq;
    bf::events::append(
        &p,
        "checkpoint.fix.open",
        json!({"checkpoint": "K-1", "source": "review", "findings": [high()],
               "finding_ids": [{"round": 1, "index": 1}], "before": [],
               "human": {"turn": old, "quote": BEFORE_TWO}}),
    )
    .unwrap();
    let s = fx.must(&["status", "--json"]).json();
    eprintln!("ignored: {}", s["ignored_events"]);
    assert_eq!(s["ignored_events"].as_array().unwrap().len(), 1, "{s}");
    fx.must(&["log", "--verify"]);
    assert!(directives(&fx).contains(&"decide-checkpoint-fix".to_string()));
}

#[test]
fn a_review_release_event_that_cites_words_written_before_the_report_is_ignored_on_replay() {
    let fx = Fx::new();
    fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 1");
    fx.human(BEFORE_ONE);
    plan(&fx);
    start(&fx);
    brief(&fx);
    let o = report(&fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    let p = fx.project();
    let st = bf::events::replay_log(&bf::events::load_log(&p).unwrap());
    let old = st.turns.iter().find(|t| t.text == BEFORE_ONE).unwrap().seq;
    bf::events::append(
        &p,
        "checkpoint.review.release",
        json!({"checkpoint": "K-1", "after_round": 1, "turn": old, "quote": BEFORE_ONE}),
    )
    .unwrap();
    let s = fx.must(&["status", "--json"]).json();
    eprintln!("ignored: {}", s["ignored_events"]);
    assert_eq!(s["ignored_events"].as_array().unwrap().len(), 1, "{s}");
    fx.must(&["log", "--verify"]);
    assert!(directives(&fx).contains(&"decide-checkpoint-review".to_string()));
}

#[test]
fn a_repeat_review_brief_gives_the_outcome_open_for_a_low_finding_left_open() {
    let fx = started();
    brief(&fx);
    fx.must_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let o = report(&fx, json!({"areas": areas(), "findings": [low()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    // The content changes, so a repeat review starts while the low finding is still open.
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), "changed after the first review\n").unwrap();
    git(&k, &["add", "-A"]);
    git(&k, &["commit", "-q", "-m", "change"]);
    let o = brief(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    let text = fs::read_to_string(fx.project().briefs_dir().join("K-1-reviewer.md")).unwrap();
    let line = text.lines().find(|l| l.contains("a small thing")).unwrap_or("");
    eprintln!("brief line: {line}");
    assert!(line.contains("Outcome: open"), "{text}");
}

// R-30, D-13, D-25, S-18: one message of the human settles several named findings at once.
fn med(title: &str, line: u32) -> Value {
    json!({"title": title, "severity": "high", "where": format!("src/a.txt:{line}"), "action": "make it right"})
}

fn log_events(fx: &Fx, kind: &str) -> Vec<Value> {
    fs::read_to_string(fx.root.join("factory/log/events.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["kind"] == kind)
        .collect()
}

/// Round 1 files three high findings and the fix opened for them is aborted: the human decides each.
fn three_findings_state(fx: &Fx) {
    plan(fx);
    start(fx);
    brief(fx);
    let o = report(
        fx,
        json!({"areas": areas(), "findings": [med("one", 1), med("two", 2), med("three", 3)]}),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    // The reviewer's brief names the review's working copy, which a copy of the state does not keep.
    fs::remove_file(fx.project().briefs_dir().join("K-1-reviewer.md")).unwrap();
}

fn three_findings() -> Fx {
    Fx::state_copy("checkpoint_findings_hold::three", three_findings_state)
}

fn message_args(quote: &str) -> Vec<&str> {
    vec![
        "checkpoint",
        "finding",
        "--message",
        "--accept",
        "K-1/r1.1",
        "--decline",
        "K-1/r1.2",
        "--reason",
        "it is how it is meant to be",
        "--fix-findings",
        "K-1/r1.3",
        "--quote",
        quote,
    ]
}

const MESSAGE: &str = "Accept r1.1, decline r1.2 and fix r1.3 please.";

#[test]
fn one_message_accepts_declines_and_sends_to_a_fix_three_findings_and_is_used_once() {
    let fx = three_findings();
    fx.human(MESSAGE);
    let o = fx.bf(&message_args("Accept r1.1, decline r1.2 and fix r1.3 please"));
    assert_eq!(o.code, 0, "{}", o.all());
    for want in [
        "K-1/r1.1",
        "K-1/r1.2",
        "K-1/r1.3",
        "accepted",
        "declined: it is how it is meant to be",
        "sent to a fix",
        "Accept r1.1, decline r1.2 and fix r1.3 please",
    ] {
        assert!(o.stdout.contains(want), "{want}: {}", o.stdout);
    }
    let f = fates(&fx, 1);
    assert!(f[0].starts_with("accepted"), "{f:?}");
    assert!(f[1].starts_with("declined"), "{f:?}");
    assert_eq!(f[2], "open", "{f:?}");
    assert!(directives(&fx).contains(&"fix-checkpoint".to_string()));
    // The replay took every event of the one message.
    let s = fx.must(&["status", "--json"]).json();
    assert_eq!(s["ignored_events"].as_array().unwrap().len(), 0, "{s}");
    fx.must(&["log", "--verify"]);
    // The message is used once: not for a finding it settled, a gate, a release or a single decision.
    let again = fx.bf(&[
        "checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "K-1/r1.1", "--quote", "Accept r1.1",
    ]);
    assert_eq!(again.code, 2, "{}", again.all());
    for args in [
        vec!["checkpoint", "finding", "K-1", "--reason", "the human gave this reason for the accept", "--accept", "r1.3", "--quote", "fix r1.3 please"],
        vec!["checkpoint", "review", "K-1", "--release", "--quote", "fix r1.3 please"],
        vec!["gate", "approve", "plan", "--quote", "fix r1.3 please"],
    ] {
        let o = fx.bf(&args);
        assert_ne!(o.code, 0, "{args:?}: {}", o.all());
    }
    // The audit view shows each finding with what became of it and the quoted words.
    let a = fx.must(&["audit"]);
    for want in ["K-1/r1.1", "K-1/r1.2", "K-1/r1.3", "declined", "sent to a fix", "Accept r1.1, decline r1.2"] {
        assert!(a.stdout.contains(want), "{want}: {}", a.stdout);
    }
    // A findings row lists the findings alone, and the ids the words were read as say their review.
    assert!(!a.stdout.contains(", K-1\n") && !a.stdout.contains(", K-1:"), "{}", a.stdout);
    let read: Vec<&str> = a.stdout.lines().filter(|l| l.contains("read as:")).collect();
    assert!(!read.is_empty() && read.iter().all(|l| l.contains("K-1/r1.")), "{}", a.stdout);
}

#[test]
fn a_command_that_names_a_finding_it_may_not_settle_settles_none_of_them() {
    let fx = three_findings();
    fx.human(MESSAGE);
    let q = "Accept r1.1, decline r1.2 and fix r1.3 please";
    // A finding the review never filed, one of another intent, one named twice and a decline with no reason.
    for (extra, args) in [
        ("unknown", vec!["--reason", "the human gave this reason for the accept", "--accept", "K-1/r1.1,K-1/r1.9"]),
        ("another intent", vec!["--reason", "the human gave this reason for the accept", "--accept", "K-1/r1.1,other-intent:K-1/r1.2"]),
        ("twice", vec!["--accept", "K-1/r1.1", "--decline", "K-1/r1.1", "--reason", "x"]),
        ("no reason", vec!["--accept", "K-1/r1.1", "--decline", "K-1/r1.2"]),
        ("no such checkpoint", vec!["--reason", "the human gave this reason for the accept", "--accept", "K-1/r1.1,K-9/r1.1"]),
    ] {
        let mut v = vec!["checkpoint", "finding", "--message"];
        v.extend(args);
        v.extend(["--quote", q]);
        let o = fx.bf(&v);
        assert_eq!(o.code, 2, "{extra}: {}", o.all());
        assert_eq!(fates(&fx, 1), vec!["open", "open", "open"], "{extra}");
    }
    // Words written before the engine asked about the findings settle none.
    let o = fx.bf(&message_args("Carry on with the build, thanks"));
    assert_ne!(o.code, 0, "{}", o.all());
    assert_eq!(fates(&fx, 1), vec!["open", "open", "open"]);
    // A finding settled already is refused whole, with its sibling left open.
    fx.must(&["checkpoint", "finding", "K-1", "--reason", "the human gave this reason for the accept", "--accept", "r1.1", "--quote", "Accept r1.1"]);
    fx.human("Now decline r1.2 and accept r1.1 again.");
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--accept", "K-1/r1.1", "--decline", "K-1/r1.2",
        "--reason", "no", "--quote", "decline r1.2 and accept r1.1 again",
    ]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(fates(&fx, 1)[1] == "open", "{:?}", fates(&fx, 1));
}

#[test]
fn words_that_name_no_ids_keep_the_ids_the_command_read_them_as() {
    let fx = three_findings();
    fx.human("Accept the first one and the last one.");
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "K-1/r1.1,K-1/r1.3", "--quote",
        "Accept the first one and the last one",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("The words were read as: K-1/r1.1, K-1/r1.3"), "{}", o.stdout);
    let e = log_events(&fx, "checkpoint.finding.settle");
    // Each id the words are read as says its review (D-25), so another checkpoint's finding of the same
    // number is never confused with it.
    assert_eq!(e[0]["read_as"], json!(["K-1/r1.1", "K-1/r1.3"]), "{e:?}");
    // Words that name another finding than the command settles are refused.
    fx.human("Accept r1.2 only.");
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--accept", "K-1/r1.2", "--decline", "K-1/r1.1", "--reason", "x",
        "--quote", "Accept r1.2 only",
    ]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn while_a_fix_is_open_one_message_accepts_one_finding_and_declines_another_and_sends_none_to_a_fix() {
    let fx = started();
    brief(&fx);
    let o = report(
        &fx,
        json!({"areas": areas(), "findings": [med("one", 1), med("two", 2), med("three", 3)]}),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(directives(&fx).contains(&"fix-checkpoint".to_string()));
    fx.human(MESSAGE);
    // Sending a further finding to a fix is refused while the fix of the checkpoint is open.
    let o = fx.bf(&message_args("Accept r1.1, decline r1.2 and fix r1.3 please"));
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(fates(&fx, 1), vec!["open", "open", "open"]);
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--accept", "K-1/r1.1", "--decline", "K-1/r1.2", "--reason",
        "it is how it is meant to be", "--quote", "Accept r1.1, decline r1.2",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("left the fix of K-1"), "{}", o.stdout);
    // Each finding that left the fix is named once, and the checkpoint's line is printed once.
    assert_eq!(o.stdout.matches("left the fix of K-1").count(), 1, "{}", o.stdout);
    assert_eq!(o.stdout.matches("K-1/r1.1, K-1/r1.2 left").count(), 1, "{}", o.stdout);
    let f = fates(&fx, 1);
    assert!(f[0].starts_with("accepted") && f[1].starts_with("declined") && f[2] == "open", "{f:?}");
    assert!(directives(&fx).contains(&"fix-checkpoint".to_string()), "the fix goes on with r1.3");
    let s = fx.must(&["status", "--json"]).json();
    assert_eq!(s["ignored_events"].as_array().unwrap().len(), 0, "{s}");
}

// The findings of a design review and of an amendment's review, settled by one message (R-30).
mod design {
    use super::*;
    use bf::checks::review;
    use bf::events;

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

    pub fn setup() -> Fx {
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

    /// What the hooks do for an outcome on a review check: the rules, the sealed receipt and the event.
    pub fn attach(fx: &Fx, check: &str, amendment: Option<&str>, kind: Option<&str>) {
        let p = fx.project();
        let st = events::replay(&p).unwrap();
        let rec = p.get_record(check).unwrap().unwrap();
        let a = review::on_attach(&p, &st, &rec, "failed", None, amendment, kind)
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

    pub fn finding(id: &str, gate_or_amend: &str, sev: &str) -> String {
        let which = if gate_or_amend.starts_with("A-") {
            format!("amendment=\"{gate_or_amend}\"")
        } else {
            format!("gate=\"{gate_or_amend}\"")
        };
        format!("id=\"{id}\"\nkind=\"finding\"\ntitle=\"Title of {id}\"\n{which}\nseverity=\"{sev}\"\naction=\"Change it\"\n")
    }

    pub fn put_finding(fx: &Fx, id: &str, subject: &str, sev: &str) {
        put_ok(fx, "finding", &finding(id, subject, sev));
    }

    fn outcome(fx: &Fx, id: &str) -> String {
        fx.must(&["record", "get", id, "--json"]).json()["outcome"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }

    #[test]
    fn one_message_accepts_findings_of_a_design_review_and_a_message_used_for_a_gate_settles_none() {
        let fx = setup();
        put_finding(&fx, "F-1", "idea", "high");
        put_finding(&fx, "F-2", "idea", "medium");
        put_finding(&fx, "F-3", "idea", "low");
        attach(&fx, "X-11", None, None);
        fx.human("I accept F-1 and F-2 of the idea review.");
        // A decline of a design review's finding is not offered: nothing is settled.
        let o = fx.bf(&[
            "checkpoint", "finding", "--message", "--accept", "F-1", "--decline", "F-2", "--reason", "no",
            "--quote", "accept F-1 and F-2",
        ]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert_ne!(outcome(&fx, "F-1"), "accepted");
        let o = fx.bf(&[
            "checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "F-1,F-2", "--quote", "accept F-1 and F-2", "--json",
        ]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert_eq!(outcome(&fx, "F-1"), "accepted");
        assert_eq!(outcome(&fx, "F-2"), "accepted");
        assert_ne!(outcome(&fx, "F-3"), "accepted");
        let log = events::load_log(&fx.project()).unwrap().events;
        let e = log.iter().find(|e| e["kind"] == review::ACCEPT_EVENT).expect("the accept event");
        assert_eq!(e["ids"], json!(["F-1", "F-2"]), "{e}");
        assert_eq!(e["quote"], "accept F-1 and F-2");
        let st = events::replay(&fx.project()).unwrap();
        assert!(st.ignored.is_empty(), "{:?}", st.ignored);
        // The message is not used again, for the third finding or for a gate.
        let o = fx.bf(&[
            "checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "F-3", "--quote", "accept F-1 and F-2",
        ]);
        assert_eq!(o.code, 2, "{}", o.all());
        let o = fx.bf(&["gate", "approve", "idea", "--quote", "accept F-1 and F-2"]);
        assert_ne!(o.code, 0, "{}", o.all());
        assert_ne!(outcome(&fx, "F-3"), "accepted");
        let a = fx.must(&["audit"]);
        assert!(a.stdout.contains("accepted"), "{}", a.stdout);
        assert!(a.stdout.contains("accept F-1 and F-2"), "{}", a.stdout);
    }

    #[test]
    fn one_message_accepts_findings_of_an_amendments_review_and_of_a_design_review_together() {
        let fx = setup();
        put_ok(
            &fx,
            "component",
            "id=\"C-9\"\nkind=\"component\"\ntitle=\"Farewell wording\"\nlinks=[\"R-2\"]\n",
        );
        for (id, stage) in [("D-91", "ui"), ("D-92", "plan")] {
            put_ok(
                &fx,
                "decision",
                &format!("id=\"{id}\"\nkind=\"decision\"\ntitle=\"The {stage} stage is not affected\"\nmaker=\"agent\"\nstage=\"{stage}\"\n"),
            );
        }
        let opened = fx.must(&["amend", "open", "R-2", "C-9", "D-91", "D-92", "--json"]).json();
        let keep: Vec<String> = opened["impact_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect();
        let f = fx.root.join("narrow.json");
        fs::write(&f, json!({"amend": "A-1", "keep": keep, "waive": []}).to_string()).unwrap();
        fx.must(&["amend", "narrow", "--file", f.to_str().unwrap()]);
        put_finding(&fx, "F-1", "A-1", "high");
        put_finding(&fx, "F-2", "A-1", "low");
        put_finding(&fx, "F-3", "idea", "high");
        attach(&fx, "X-15", Some("A-1"), Some("amendment"));
        attach(&fx, "X-11", None, None);
        fx.human("I accept F-1, F-2 and F-3.");
        let o = fx.bf(&[
            "checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "F-1,F-2,F-3", "--quote", "accept F-1, F-2 and F-3",
        ]);
        assert_eq!(o.code, 0, "{}", o.all());
        for id in ["F-1", "F-2", "F-3"] {
            assert_eq!(outcome(&fx, id), "accepted", "{id}");
        }
        let st = events::replay(&fx.project()).unwrap();
        assert!(st.ignored.is_empty(), "{:?}", st.ignored);
        fx.must(&["log", "--verify"]);
    }
}

// R-38: an amendment names the findings it answers, and a review judges them on the new content.
fn narrow_all(fx: &Fx, opened: &Value) {
    let keep: Vec<String> = opened["impact_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    let f = fx.root.join("narrow.json");
    fs::write(&f, json!({"amend": "A-1", "keep": keep, "waive": []}).to_string()).unwrap();
    fx.must(&["amend", "narrow", "--file", f.to_str().unwrap()]);
}

/// Round 1 files a high finding, two fixes opened for it are aborted, and an amendment that answers it is
/// approved: the case of the other run.
fn amended_state(fx: &Fx) -> Value {
    brief(fx);
    let o = report(fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    fx.human("Yes, open the fix for it.");
    fx.must(&pick_args("fix", "open the fix for it"));
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    // A finding that is not open is refused by name, and nothing is opened.
    let o = fx.bf(&["amend", "open", "--repair", "X-1", "--answers", "K-1/r1.9"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("K-1/r1.9"), "{}", o.stderr);
    let opened = fx
        .must(&["amend", "open", "--repair", "X-1", "--answers", "K-1/r1.1", "--json"])
        .json();
    assert_eq!(opened["answers"], json!(["K-1/r1.1"]), "{opened}");
    let f = fx.root.join("x1.toml");
    fs::write(
        &f,
        "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -s src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n",
    )
    .unwrap();
    fx.must(&["record", "put", "check", "--file", f.to_str().unwrap(), "--replace"]);
    narrow_all(fx, &opened);
    fx.human("Yes, approve the new command.");
    fx.must(&["amend", "approve", "A-1", "--quote", "approve the new command"]);
    opened
}

#[test]
fn an_amendment_that_answers_a_finding_closes_it_on_the_next_review_with_no_message_after_its_approval() {
    let fx = started();
    amended_state(&fx);
    // The amendment page shows the finding it answers, and the finding waits for the review to judge it.
    let st = fx.must(&["status", "--json"]).json();
    assert_eq!(st["amendments"][0]["answers"], json!(["K-1/r1.1"]), "{st}");
    let page = fx.must(&["view", "run", "--json"]);
    assert!(page.stdout.contains("Answers the findings: K-1/r1.1"), "{}", page.stdout);
    assert!(fates(&fx, 1)[0].starts_with("answered by A-1"), "{:?}", fates(&fx, 1));
    let close = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_eq!(close.code, 2, "the close waits for the review: {}", close.all());
    // The review judges it on the content now.
    let o = brief(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    let text = fs::read_to_string(fx.project().briefs_dir().join("K-1-reviewer.md")).unwrap();
    assert!(text.contains("r1.1"), "{text}");
    fx.must_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let o = report(&fx, json!({"areas": areas(), "findings": [], "confirmed": ["r1.1"]}));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(fates(&fx, 1)[0].starts_with("fixed"), "{:?}", fates(&fx, 1));
    // No message of the human was written after the approval of the amendment.
    let log = fs::read_to_string(fx.root.join("factory/log/events.jsonl")).unwrap();
    let evs: Vec<Value> = log.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let approve = evs.iter().position(|e| e["kind"] == "amend.approve").unwrap();
    assert!(evs[approve..].iter().all(|e| e["kind"] != "human.turn"));
    let o = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_finding_the_review_judges_not_answered_stays_open_and_goes_the_way_of_any_open_finding() {
    let fx = started();
    amended_state(&fx);
    brief(&fx);
    fx.must_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    let o = report(
        &fx,
        json!({"areas": areas(), "findings": [],
               "still_open": [{"id": "r1.1", "why": "the wrong answer is still there"}]}),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fates(&fx, 1), vec!["open".to_string()]);
    let close = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_eq!(close.code, 2, "{}", close.all());
}

#[test]
fn the_findings_an_amendment_answers_wait_until_the_units_it_re_opened_have_landed() {
    let fx = started();
    brief(&fx);
    let o = report(&fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    let opened = fx
        .must(&["amend", "open", "--repair", "U-1", "--answers", "K-1/r1.1", "--json"])
        .json();
    let f = fx.root.join("u1.toml");
    fs::write(
        &f,
        "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u changed\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\", \"src/c.txt\"]\ncheckpoint=\"K-1\"\nfull_suite=\"the fixture has one test\"\n",
    )
    .unwrap();
    fx.must(&["record", "put", "unit", "--file", f.to_str().unwrap(), "--replace"]);
    narrow_all(&fx, &opened);
    fx.human("Yes, approve the new files.");
    fx.must(&["amend", "approve", "A-1", "--quote", "approve the new files"]);
    let st = fx.must(&["status", "--json"]).json();
    let unit = st["units"][0]["state"].as_str().unwrap().to_string();
    eprintln!("U-1 after the approval: {unit}");
    assert_ne!(unit, "landed", "{st}");
    // The finding is not answered while U-1 has not landed again.
    assert_eq!(fates(&fx, 1), vec!["open".to_string()]);
    let wc = PathBuf::from(
        fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
            .as_str()
            .unwrap(),
    );
    fs::write(wc.join("src/c.txt"), "more\n").unwrap();
    fx.must_in(
        &wc,
        &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt"],
    );
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    assert_eq!(fates(&fx, 1), vec!["open".to_string()]);
    fx.must(&["unit", "land", "U-1"]);
    let f = fates(&fx, 1);
    assert!(f[0].starts_with("answered by U-1 (A-1)"), "{f:?}");
}

#[test]
fn one_message_accepts_several_findings_of_a_fixs_review() {
    let fx = started();
    brief(&fx);
    let o = report(
        &fx,
        json!({"areas": areas(), "findings": [med("one", 1), med("two", 2)]}),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // The fix is built and its review files two low findings: they wait for the human as f1.1 and f1.2.
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), "fixed\n").unwrap();
    git(&k, &["add", "-A"]);
    git(&k, &["commit", "-q", "-m", "the fix"]);
    fx.must_in(&k, &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
    fx.must_in(&k, &["report", "K-1", "--role", "builder", "--result", "built"]);
    let lows = json!([
        {"title": "name", "severity": "low", "where": "src/a.txt", "action": "tidy"},
        {"title": "comment", "severity": "low", "where": "src/a.txt", "action": "tidy"}
    ]);
    let o = fx.bf_stdin(
        &k,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &lows.to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(directives(&fx).contains(&"decide-low-findings".to_string()), "{:?}", directives(&fx));
    fx.human("Accept f1.1 and f1.2, they are fine.");
    // A fix's finding is accepted, never declined, and a finding of its checkpoint is not named with it
    // while the fix is open: nothing is settled by a refused command.
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--accept", "K-1/f1.1", "--decline", "K-1/f1.2", "--reason", "no",
        "--quote", "Accept f1.1 and f1.2",
    ]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "K-1/f1.1,K-1/f1.2", "--quote", "Accept f1.1 and f1.2",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("K-1/f1.1") && o.stdout.contains("K-1/f1.2"), "{}", o.stdout);
    let e = log_events(&fx, "checkpoint.fix.finding.settle");
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!(e[0]["quote"], "Accept f1.1 and f1.2");
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.ignored.is_empty(), "{:?}", st.ignored);
}

// Findings of two checkpoints with the same numbers: each id says its review (R-30, D-25).
fn report_k(fx: &Fx, k: &str, body: Value) -> Out {
    fx.bf_stdin(
        &fx.root,
        &["report", k, "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &body.to_string(),
    )
}

fn fates_of(fx: &Fx, k: &str) -> Vec<String> {
    let st = fx.must(&["status", "--json"]).json();
    let c = st["checkpoint_reviews"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["checkpoint"] == k)
        .unwrap_or_else(|| panic!("no review of {k}: {st}"))
        .clone();
    c["rounds"].as_array().unwrap().iter().find(|r| r["round"].as_u64() == Some(1)).unwrap()["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["fate"].as_str().unwrap().to_string())
        .collect()
}

/// K-1 files two low findings and closes; K-2 gets one medium finding, and only the fix of K-2 is aborted.
fn two_checkpoints_state(fx: &Fx) {
    plan_with(fx, "");
    start(fx);
    // K-1 files two low findings, which hold no close: it closes, and K-2 builds on it.
    brief(fx);
    fx.must_in(&fx.work("K-1-review"), &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
    let lows = json!([
        {"title": "one", "severity": "low", "where": "src/a.txt:1", "action": "tidy"},
        {"title": "two", "severity": "low", "where": "src/a.txt:2", "action": "tidy"}
    ]);
    let o = report(fx, json!({"areas": areas(), "findings": lows}));
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "close", "K-1"]);
    let wc = PathBuf::from(
        fx.must(&["unit", "start", "U-2", "--json"]).json()["working_copy"].as_str().unwrap(),
    );
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/b.txt"), "from the second unit\n").unwrap();
    fx.must_in(&wc, &["evidence", "run", "X-5", "--unit", "U-2", "--", "test", "-f", "src/b.txt"]);
    fx.must(&["report", "U-2", "--result", "built"]);
    fx.must(&["report", "U-2", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-2"]);
    let o = fx.bf(&["brief", "K-2", "--role", "reviewer", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must_in(&fx.work("K-2-review"), &["evidence", "run", "X-4", "--", "test", "-f", "src/b.txt"]);
    let o = report_k(fx, "K-2", json!({"areas": areas(), "findings": [med("uno", 1)]}));
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "fix", "K-2", "--abort"]);
    for k in ["K-1", "K-2"] {
        let _ = fs::remove_file(fx.project().briefs_dir().join(format!("{k}-reviewer.md")));
    }
}

fn two_checkpoints() -> Fx {
    Fx::state_copy("checkpoint_findings_hold::two", two_checkpoints_state)
}

#[test]
fn one_message_settles_three_findings_of_two_checkpoints() {
    let fx = two_checkpoints();
    fx.human("Accept K-1/r1.1, decline K-1/r1.2 and accept K-2/r1.1.");
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--accept", "K-1/r1.1,K-2/r1.1", "--decline", "K-1/r1.2",
        "--reason", "it is meant so", "--quote", "Accept K-1/r1.1, decline K-1/r1.2 and accept K-2/r1.1",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    for want in ["K-1/r1.1", "K-1/r1.2", "K-2/r1.1", "declined: it is meant so"] {
        assert!(o.stdout.contains(want), "{want}: {}", o.stdout);
    }
    let f = fates_of(&fx, "K-1");
    assert!(f[0].starts_with("accepted") && f[1].starts_with("declined"), "{f:?}");
    assert!(fates_of(&fx, "K-2")[0].starts_with("accepted"));
    let s = fx.must(&["status", "--json"]).json();
    assert_eq!(s["ignored_events"].as_array().unwrap().len(), 0, "{s}");
    fx.must(&["log", "--verify"]);
    // The message is used once.
    let again = fx.bf(&["checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "K-2/r1.1", "--quote", "accept K-2/r1.1"]);
    assert_eq!(again.code, 2, "{}", again.all());
}

#[test]
fn words_that_name_a_finding_of_another_checkpoint_with_the_same_number_settle_nothing() {
    let fx = two_checkpoints();
    fx.human("Accept K-2 r1.1 only.");
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "K-1/r1.1", "--quote", "Accept K-2 r1.1 only",
    ]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(fates_of(&fx, "K-1"), vec!["open", "open"]);
    assert_eq!(fates_of(&fx, "K-2"), vec!["open"]);
    // The same words settle the finding they name, and the event stores the id that says its review.
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "K-2/r1.1", "--quote", "Accept K-2 r1.1 only",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(fates_of(&fx, "K-2")[0].starts_with("accepted"));
    assert_eq!(fates_of(&fx, "K-1"), vec!["open", "open"]);
    let e = log_events(&fx, "checkpoint.finding.settle");
    assert_eq!(e[0]["read_as"], json!(["K-2/r1.1"]), "{e:?}");
}

#[test]
fn a_refusal_of_the_last_step_leaves_every_finding_of_the_message_open() {
    let fx = three_findings();
    fx.human(MESSAGE);
    // The pick to a fix is the last step, and it refuses on a working copy with changes: nothing settles.
    fs::write(fx.work("K-1").join("src/dirty.txt"), "not committed\n").unwrap();
    let o = fx.bf(&message_args("Accept r1.1, decline r1.2 and fix r1.3 please"));
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(fates(&fx, 1), vec!["open", "open", "open"]);
    assert!(log_events(&fx, "checkpoint.finding.settle").is_empty());
    fx.must(&["log", "--verify"]);
}

#[test]
fn one_message_settles_a_finding_of_a_checkpoint_review_and_one_of_an_amendments_review() {
    let fx = Fx::state_copy("checkpoint_findings_hold::amend_review", |fx| {
        plan(fx);
        let o = fx.put(
            "check",
            "id=\"X-15\"\nkind=\"check\"\ntitle=\"amendment-review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"amendment-review\"\n",
        );
        assert_eq!(o.code, 0, "{}", o.all());
        fx.commit_all("amendment review");
        start(fx);
        brief(fx);
        let o = report(fx, json!({"areas": areas(), "findings": [med("one", 1), med("two", 2)]}));
        assert_eq!(o.code, 0, "{}", o.all());
        fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
        let opened = fx.must(&["amend", "open", "--repair", "X-1", "--json"]).json();
        narrow_all(fx, &opened);
        design::put_finding(fx, "F-1", "A-1", "high");
        design::attach(fx, "X-15", Some("A-1"), Some("amendment"));
        let _ = fs::remove_file(fx.project().briefs_dir().join("K-1-reviewer.md"));
    });
    fx.human("Accept K-1/r1.1 and F-1, and decline K-1/r1.2.");
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--accept", "K-1/r1.1,F-1", "--decline", "K-1/r1.2", "--reason", "meant so",
        "--quote", "Accept K-1/r1.1 and F-1, and decline K-1/r1.2",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    for want in ["K-1/r1.1", "F-1", "K-1/r1.2"] {
        assert!(o.stdout.contains(want), "{want}: {}", o.stdout);
    }
    let f = fates(&fx, 1);
    assert!(f[0].starts_with("accepted") && f[1].starts_with("declined"), "{f:?}");
    let rec = fx.must(&["record", "get", "F-1", "--json"]).json();
    assert_eq!(rec["outcome"], "accepted", "{rec}");
    let s = fx.must(&["status", "--json"]).json();
    assert_eq!(s["ignored_events"].as_array().unwrap().len(), 0, "{s}");
    // A command that names a finding of another intent is refused.
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "other-intent:F-1", "--quote", "Accept F-1",
    ]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn two_aborted_fixes_an_approved_amendment_and_re_landed_units_close_the_checkpoint_with_no_message() {
    let fx = started();
    brief(&fx);
    let o = report(&fx, json!({"areas": areas(), "findings": [high()]}));
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    fx.human("Yes, open the fix for it.");
    fx.must(&pick_args("fix", "open the fix for it"));
    fx.must(&["checkpoint", "fix", "K-1", "--abort"]);
    let opened = fx
        .must(&["amend", "open", "--repair", "U-1", "--answers", "K-1/r1.1", "--json"])
        .json();
    let f = fx.root.join("u1.toml");
    fs::write(
        &f,
        "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u changed\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\", \"src/c.txt\"]\ncheckpoint=\"K-1\"\nfull_suite=\"the fixture has one test\"\n",
    )
    .unwrap();
    fx.must(&["record", "put", "unit", "--file", f.to_str().unwrap(), "--replace"]);
    narrow_all(&fx, &opened);
    fx.human("Yes, approve the new files.");
    fx.must(&["amend", "approve", "A-1", "--quote", "approve the new files"]);
    // The unit is built again and lands again.
    let wc = PathBuf::from(
        fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"].as_str().unwrap(),
    );
    fs::write(wc.join("src/c.txt"), "more\n").unwrap();
    fx.must_in(&wc, &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt"]);
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
    assert!(fates(&fx, 1)[0].starts_with("answered by U-1 (A-1)"), "{:?}", fates(&fx, 1));
    // The next review judges it, and the checkpoint closes.
    let o = brief(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must_in(&fx.work("K-1-review"), &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
    let o = report(&fx, json!({"areas": areas(), "findings": [], "confirmed": ["r1.1"]}));
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(fates(&fx, 1)[0].starts_with("fixed"), "{:?}", fates(&fx, 1));
    let o = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = fs::read_to_string(fx.root.join("factory/log/events.jsonl")).unwrap();
    let evs: Vec<Value> = log.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let approve = evs.iter().position(|e| e["kind"] == "amend.approve").unwrap();
    assert!(evs[approve..].iter().all(|e| e["kind"] != "human.turn"));
    // The answer of the amendment is no fix of the checkpoint.
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.ck_fixes.iter().all(|d| d.id != "A-1"), "{}", st.ck_fixes.len());
    assert!(st.ck_answers.iter().any(|d| d.id == "A-1"));
}

#[test]
fn one_message_accepts_a_finding_of_a_fixs_review_and_sends_another_to_the_waiting_fix() {
    let fx = started();
    brief(&fx);
    let o = report(&fx, json!({"areas": areas(), "findings": [med("one", 1), med("two", 2)]}));
    assert_eq!(o.code, 0, "{}", o.all());
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), "fixed\n").unwrap();
    git(&k, &["add", "-A"]);
    git(&k, &["commit", "-q", "-m", "the fix"]);
    fx.must_in(&k, &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
    fx.must_in(&k, &["report", "K-1", "--role", "builder", "--result", "built"]);
    let lows = json!([
        {"title": "name", "severity": "low", "where": "src/a.txt", "action": "tidy"},
        {"title": "comment", "severity": "low", "where": "src/a.txt", "action": "tidy"}
    ]);
    let o = fx.bf_stdin(
        &k,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &lows.to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx.human("Accept f1.1 and send f1.2 to the fix.");
    let o = fx.bf(&[
        "checkpoint", "finding", "--message", "--reason", "the human gave this reason for the accept", "--accept", "K-1/f1.1", "--fix-findings", "K-1/f1.2", "--quote",
        "Accept f1.1 and send f1.2 to the fix",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("K-1/f1.1") && o.stdout.contains("K-1/f1.2"), "{}", o.stdout);
    assert!(o.stdout.contains("sent to a fix"), "{}", o.stdout);
    let st = bf::events::replay(&fx.project()).unwrap();
    assert!(st.ignored.is_empty(), "{:?}", st.ignored);
    fx.must(&["log", "--verify"]);
}

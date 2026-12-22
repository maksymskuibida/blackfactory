// D-110: the human accepts a failed or unreachable check of a checkpoint in their own words; a check marked
// unreachable is offered to the verifier again; the note of `decide-unit` holds no raw refusal word.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

const OLD0: &str = "Some early words, before the plan.";
const OLD: &str = "Looks good to me, keep going.";
const NEW: &str = "Fine, I have thought about it: accept it.";
const PASS: &str = "test -f src/a.txt";

fn plan(fx: &Fx, x2: &str) {
    plan_with(fx, x2, false);
}

// With `two`, K-1 holds a second command check, X-6, next to X-2.
fn plan_with(fx: &Fx, x2: &str, two: bool) {
    let k1_checks = if two { "[\"X-2\",\"X-6\"]" } else { "[\"X-2\"]" };
    if two {
        let x6 = format!("id=\"X-6\"\nkind=\"check\"\ntitle=\"c6\"\nhow=\"command\"\ncommand=\"{PASS}\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n");
        let r = fx.put("check", &x6);
        assert_eq!(r.code, 0, "{}{}", r.stdout, r.stderr);
    }
    let x2 = format!("id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"{x2}\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n");
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n".into()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".into()),
        ("check", x2),
        ("checkpoint", format!("id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks={k1_checks}\n")),
        ("requirement", "id=\"R-2\"\nkind=\"requirement\"\ntitle=\"B\"\nacceptance=[\"src/b.txt exists\"]\n".into()),
        ("unit", "id=\"U-2\"\nkind=\"unit\"\ntitle=\"u2\"\ndelivers=[\"R-2\"]\nfiles=[\"src/b.txt\"]\ncheckpoint=\"K-2\"\ndepends_on=[\"U-1\"]\n".into()),
        ("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"c4\"\nhow=\"command\"\ncommand=\"test -f src/b.txt\"\nproves=[\"R-2\"]\nscope=\"checkpoint\"\n".into()),
        ("check", "id=\"X-5\"\nkind=\"check\"\ntitle=\"c5\"\nhow=\"command\"\ncommand=\"test -f src/b.txt\"\nproves=[\"R-2\"]\nscope=\"unit\"\nunit=\"U-2\"\n".into()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-2\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".into()),
        ("checkpoint", "id=\"K-2\"\nkind=\"checkpoint\"\nstop_why=\"Fixture.\"\ntitle=\"k2\"\nafter=[\"U-2\"]\nproves=[\"R-2\"]\nchecks=[\"X-4\",\"X-3\"]\n".into()),
    ] {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
}

fn start(fx: &Fx, review: &str) {
    fx.must(&["checks", "propose", review, "idea-review=off:the test does not exercise it", "requirements-review=off:the test does not exercise it", "architecture-review=off:the test does not exercise it", "plan-review=off:the test does not exercise it", "--scope", "default"]);
    fx.human("Yes, set the checkpoint review that way.");
    fx.must(&["checks", "set", "--quote", "set the checkpoint review that way"]);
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

fn setup(x2: &str) -> Fx {
    let fx = Fx::new();
    fx.human(OLD0);
    plan(&fx, x2);
    start(&fx, "checkpoint-review=off:the test does not exercise it");
    fx
}


fn commit_fix(fx: &Fx, text: &str) {
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), text).unwrap();
    git(&k, &["add", "-A"]);
    git(&k, &["commit", "-q", "-m", "fix"]);
}

fn mark(fx: &Fx, how: &str) {
    let o = fx.bf_stdin(&fx.work("K-1"), &["evidence", how, "X-2", "--reason", "the service is down"], "");
    assert_eq!(o.code, 0, "{}", o.all());
}

fn next(fx: &Fx) -> Vec<Value> {
    fx.must(&["next", "--json"]).json()["directives"].as_array().unwrap().clone()
}

fn actions(fx: &Fx) -> Vec<String> {
    next(fx).iter().filter(|d| d["action"] != "publish-map").map(|d| d["action"].as_str().unwrap_or("").to_string()).collect()
}

fn accept(fx: &Fx, ids: &str, quote: &str) -> Out {
    fx.bf(&["checkpoint", "check", "K-1", "--accept", ids, "--quote", quote])
}

fn ignored(fx: &Fx) -> Vec<String> {
    let s = fx.must(&["status", "--json"]).json();
    s["ignored_events"].as_array().unwrap().iter().map(|v| v.as_str().unwrap_or("").to_string()).collect()
}

fn log_events(fx: &Fx) -> Vec<Value> {
    fs::read_to_string(fx.project().log_path()).unwrap().lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect()
}

fn kinds(fx: &Fx) -> Vec<String> {
    log_events(fx).iter().map(|e| e["kind"].as_str().unwrap_or("").to_string()).collect()
}

fn marked(how: &str) -> Fx {
    let fx = setup(PASS);
    mark(&fx, how);
    let a = actions(&fx);
    assert!(a.contains(&"decide-check".to_string()), "{a:?}");
    fx
}

#[test]
fn the_accept_is_refused_on_words_written_before_the_directive() {
    let fx = setup(PASS);
    fx.human(OLD);
    mark(&fx, "unreachable");
    assert!(actions(&fx).contains(&"decide-check".to_string()));
    let o = accept(&fx, "X-2", OLD);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("written before"), "{}", o.all());
    assert!(!kinds(&fx).contains(&"checkpoint.check.accept".to_string()));
}

#[test]
fn the_accept_is_refused_from_a_working_copy() {
    let fx = marked("unreachable");
    fx.human(NEW);
    let o = fx.bf_in(&fx.work("K-1"), &["checkpoint", "check", "K-1", "--accept", "X-2", "--quote", NEW]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(!kinds(&fx).contains(&"checkpoint.check.accept".to_string()));
}

#[test]
fn the_accept_is_refused_while_the_human_absent_flag_is_on() {
    let fx = marked("unreachable");
    let payload = json!({"session_id": "s1", "cwd": fx.root.to_string_lossy(), "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit", "prompt": "/factory:human-absent"});
    fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(fx.must(&["absent", "status", "--json"]).json()["on"], true);
    fx.human(NEW);
    let o = accept(&fx, "X-2", NEW);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("absent"), "{}", o.all());
    assert!(!kinds(&fx).contains(&"checkpoint.check.accept".to_string()));
}

#[test]
fn the_accept_is_refused_for_a_check_with_no_mark_and_for_a_closed_checkpoint() {
    let fx = setup(PASS);
    fx.human(NEW);
    let o = accept(&fx, "X-2", NEW);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("no failed or unreachable mark"), "{}", o.all());
    let o = fx.bf_stdin(&fx.work("K-1"), &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "close", "K-1"]);
    fx.human("Fine, accept it after the close, I say.");
    let o = accept(&fx, "X-2", "accept it after the close");
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("closed"), "{}", o.all());
}

#[test]
fn after_an_accept_the_checkpoint_is_not_held_and_closes_with_the_words_in_its_event() {
    {
        let how = "unreachable";
        let fx = marked(how);
        let units_before = fx.must(&["status", "--json"]).json()["units"].clone();
        fx.human(NEW);
        let o = accept(&fx, "X-2", NEW);
        assert_eq!(o.code, 0, "{}", o.all());
        let acts = actions(&fx);
        assert!(!acts.contains(&"decide-check".to_string()), "{acts:?}");
        assert!(!kinds(&fx).iter().any(|k| k.starts_with("amend.")), "{:?}", kinds(&fx));
        assert_eq!(fx.must(&["status", "--json"]).json()["units"], units_before);
        assert!(acts.contains(&"close-checkpoint".to_string()), "{acts:?}");
        let c = fx.must(&["checkpoint", "close", "K-1"]);
        assert!(c.stdout.contains("accepted by the human") && c.stdout.contains(NEW), "{}", c.all());
        let ev = log_events(&fx).into_iter().find(|e| e["kind"] == "checkpoint.close").unwrap();
        let a = &ev["accepted_checks"][0];
        assert_eq!(a["check"], "X-2");
        assert_eq!(a["mark"], how_mark(how));
        assert_eq!(a["quote"], NEW);
        assert!(ignored(&fx).is_empty(), "{:?}", ignored(&fx));
        assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
    }
}

fn how_mark(how: &str) -> &'static str {
    if how == "fail" { "fail" } else { "unreachable" }
}

#[test]
fn a_new_commit_on_the_checkpoint_ends_the_accept() {
    let fx = marked("unreachable");
    fx.human(NEW);
    assert_eq!(accept(&fx, "X-2", NEW).code, 0);
    commit_fix(&fx, "from the unit, changed\n");
    let o = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_ne!(o.code, 0, "{}", o.all());
    mark(&fx, "unreachable");
    assert!(actions(&fx).contains(&"decide-check".to_string()));
}

#[test]
fn with_only_unreachable_marks_next_holds_both_directives_and_the_verifiers_has_load_and_cores() {
    let fx = marked("unreachable");
    let ds = next(&fx);
    let d = ds.iter().find(|d| d["action"] == "decide-check").expect("decide-check");
    assert!(d["note"].as_str().unwrap().contains("bf checkpoint check K-1 --accept"), "{d}");
    let v = ds.iter().find(|d| d["action"] == "run-checkpoint-checks").expect("the verifier's directive");
    assert_eq!(v["role"], "verifier");
    assert_eq!(v["checks"], json!(["X-2"]));
    assert!(v["load"].is_number() && v["cores"].as_u64().unwrap() > 0, "{v}");
}

#[test]
fn the_decide_unit_note_prints_a_reason_for_each_refusal_word() {
    for w in ["retry", "retry_spent", "extension", "other"] {
        let t = bf::strings::t(&format!("check_accept.refusal.{w}"), &[]);
        assert!(!t.is_empty(), "{w}");
        assert!(!t.contains('_'), "{t}");
    }
}

#[test]
fn a_failed_mark_with_a_fix_at_work_is_not_accepted_until_the_fix_is_parked() {
    let fx = setup(PASS);
    mark(&fx, "fail");
    assert!(actions(&fx).contains(&"fix-checkpoint".to_string()));
    fx.human(NEW);
    let o = accept(&fx, "X-2", NEW);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("held first"), "{}", o.all());
    assert!(!kinds(&fx).contains(&"checkpoint.check.accept".to_string()));
}

fn f(sev: &str, title: &str) -> Value {
    json!({"title": title, "severity": sev, "where": "src/a.txt:1", "action": "make it right"})
}

// The real path of a failed mark: a fix is at work (opened by a high finding of the review), the failed mark
// is made while it works, the human sends the fix back, and only then does `bf next` give `decide-check`.
// Words written while the fix was at work decide nothing; words written after `decide-check` do.
#[test]
fn a_failed_mark_is_accepted_on_words_written_after_decide_check_was_given() {
    let fx = Fx::new();
    fx.human(OLD0);
    plan(&fx, PASS);
    start(&fx, "checkpoint-review=on");
    fx.bf(&["brief", "K-1", "--role", "reviewer", "--json"]);
    let body = json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": [f("high", "the answer is wrong")]});
    let o = fx.bf_stdin(&fx.root, &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"], &body.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(actions(&fx).contains(&"fix-checkpoint".to_string()));
    mark(&fx, "fail");
    fx.human(OLD);
    let o = accept(&fx, "X-2", OLD);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("held first"), "{}", o.all());
    let o = fx.bf(&["checkpoint", "fix", "K-1", "--abort"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(actions(&fx), vec!["decide-check"]);
    let o = accept(&fx, "X-2", OLD);
    assert_ne!(o.code, 0, "words written while the fix was at work: {}", o.all());
    assert!(o.stderr.contains("written before"), "{}", o.all());
    fx.human(NEW);
    let o = accept(&fx, "X-2", NEW);
    assert_eq!(o.code, 0, "{}", o.all());
    // The high finding still holds the close until the human settles it.
    fx.human("Fine, I accept the finding as it stands.");
    let o = fx.bf(&["checkpoint", "finding", "K-1", "--reason", "the human gave this reason for the accept", "--accept", "r1.1", "--quote", "I accept the finding as it stands"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let c = fx.bf(&["checkpoint", "close", "K-1"]);
    assert_eq!(c.code, 0, "{}", c.all());
    assert!(c.stdout.contains("marked fail") && c.stdout.contains(NEW), "{}", c.all());
    let ev = log_events(&fx).into_iter().find(|e| e["kind"] == "checkpoint.close").unwrap();
    let a = &ev["accepted_checks"][0];
    assert_eq!((a["check"].as_str(), a["mark"].as_str(), a["quote"].as_str()), (Some("X-2"), Some("fail"), Some(NEW)));
    assert!(ignored(&fx).is_empty(), "{:?}", ignored(&fx));
}

// A failed mark is accepted only once `decide-check` can be given: with no `bf next` at all, or after a
// check's fix was aborted (an abort of a check's fix declines nothing, so `bf next` reopens it), it is refused.
#[test]
fn a_failed_mark_is_refused_before_decide_check_was_given() {
    let fx = setup(PASS);
    mark(&fx, "fail");
    fx.human(NEW);
    let o = accept(&fx, "X-2", NEW);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("turned down or is parked"), "{}", o.all());
    assert!(actions(&fx).contains(&"fix-checkpoint".to_string()));
    let o = fx.bf(&["checkpoint", "fix", "K-1", "--abort"]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.human("Fine, go ahead and accept the failed check, I say.");
    let o = accept(&fx, "X-2", "accept the failed check");
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("turned down or is parked"), "{}", o.all());
    assert!(!kinds(&fx).contains(&"checkpoint.check.accept".to_string()));
}

#[test]
fn an_unreachable_mark_with_no_fix_is_still_accepted() {
    let fx = marked("unreachable");
    fx.human(NEW);
    let o = accept(&fx, "X-2", NEW);
    assert_eq!(o.code, 0, "{}", o.all());
}

// A failed mark next to an unreachable mark: `bf next` opens no fix (a check that could not run goes to the
// human), so it gives `decide-check` for both and the failed mark is accepted on the words written after.
#[test]
fn a_failed_mark_next_to_an_unreachable_mark_is_accepted_on_words_after_decide_check() {
    let fx = Fx::new();
    fx.human(OLD0);
    plan_with(&fx, PASS, true);
    start(&fx, "checkpoint-review=off:the test does not exercise it");
    mark(&fx, "fail");
    let o = fx.bf_stdin(&fx.work("K-1"), &["evidence", "unreachable", "X-6", "--reason", "the service is down"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    let a = actions(&fx);
    assert!(a.contains(&"decide-check".to_string()) && !a.contains(&"fix-checkpoint".to_string()), "{a:?}");
    fx.human(NEW);
    let o = accept(&fx, "X-2,X-6", NEW);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(ignored(&fx).is_empty(), "{:?}", ignored(&fx));
}

// F-532: words written after the failed mark and before the unreachable mark were written when the engine
// would still have opened a fix; they do not count once the hold is mixed.
#[test]
fn words_written_before_the_hold_turned_mixed_do_not_count() {
    let fx = Fx::new();
    fx.human(OLD0);
    plan_with(&fx, PASS, true);
    start(&fx, "checkpoint-review=off:the test does not exercise it");
    mark(&fx, "fail");
    fx.human(OLD);
    let o = fx.bf_stdin(&fx.work("K-1"), &["evidence", "unreachable", "X-6", "--reason", "the service is down"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    let o = accept(&fx, "X-2,X-6", OLD);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(!kinds(&fx).contains(&"checkpoint.check.accept".to_string()));
    assert!(actions(&fx).contains(&"decide-check".to_string()));
    fx.human(NEW);
    let o = accept(&fx, "X-2,X-6", NEW);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(ignored(&fx).is_empty(), "{:?}", ignored(&fx));
}

// F-531: `maybe_open` opens no fix while a fix of another checkpoint is parked, yet `bf next` gives
// `decide-check` for a failed mark of this one; the predicate both read says the mark is offered.
#[test]
fn a_failed_mark_is_offered_while_a_fix_of_another_checkpoint_is_parked() {
    let mut st = bf::events::State::default();
    assert!(!bf::events::failed_mark_offered(&st, "K-2", "c1"));
    st.ck_fix = Some(bf::events::CkFixOpen { checkpoint: "K-1".into(), phase: "fix".into(), ..Default::default() });
    assert!(!bf::events::failed_mark_offered(&st, "K-2", "c1"));
    st.ck_fix.as_mut().unwrap().phase = "parked".into();
    assert!(bf::events::failed_mark_offered(&st, "K-2", "c1"));
    st.ck_fix.as_mut().unwrap().phase = "low".into();
    assert!(bf::events::failed_mark_offered(&st, "K-2", "c1"));
    // A hold whose failed marks no fix opens for (a switched-off check, an unreachable mark beside).
    st.ck_fix = None;
    st.ck_holds.insert("K-2".into(), bf::events::CkHold { cause: "marked".into(), no_fix: true, ..Default::default() });
    assert!(bf::events::failed_mark_offered(&st, "K-2", "c1"));
}

// FU-74: the human calls a failed command check flaky in their own words.
fn flaky(fx: &Fx, ids: &str, words: &str) -> Out {
    fx.human(words);
    fx.bf(&["checkpoint", "check", "K-1", "--flaky", ids, "--quote", words])
}

/// A project whose X-2 passes only once the flag file exists; the file is outside the working copy.
fn flag_setup() -> (Fx, PathBuf) {
    let fx = Fx::new();
    let flag = fx.root.join("flag.txt");
    fx.human(OLD0);
    plan(&fx, &format!("test -f {}", flag.display()));
    start(&fx, "checkpoint-review=off:the test does not exercise it");
    (fx, flag)
}

fn run_x2(fx: &Fx, flag: &std::path::Path, attempt: Option<&str>) -> Out {
    let f = flag.to_string_lossy().to_string();
    let mut a = vec!["evidence", "run", "X-2"];
    if let Some(n) = attempt {
        a.extend(["--attempt", n, "--reason", "run again"]);
    }
    a.extend(["--", "test", "-f", &f]);
    fx.bf_in(&fx.work("K-1"), &a)
}

#[test]
fn a_pass_after_a_failure_counts_once_the_human_calls_the_failure_flaky() {
    let (fx, flag) = flag_setup();
    assert_ne!(run_x2(&fx, &flag, None).code, 0);
    fs::write(&flag, "now\n").unwrap();
    assert_eq!(run_x2(&fx, &flag, Some("2")).code, 0);
    // A pass after a failure waits for a judgement.
    assert_ne!(fx.bf(&["checkpoint", "close", "K-1"]).code, 0);
    let o = flaky(&fx, "X-2", "It is flaky, the first run only lacked the file.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("judged flaky"), "{}", o.stdout);
    let c = fx.must(&["checkpoint", "close", "K-1"]);
    assert!(
        c.stdout.contains("failure judged flaky by the human: X-2")
            && c.stdout.contains("the first run only lacked the file"),
        "{}",
        c.stdout
    );
    assert!(kinds(&fx).contains(&"checkpoint.check.flaky".to_string()));
    assert!(ignored(&fx).is_empty(), "{:?}", ignored(&fx));
    fx.must(&["log", "--verify"]);
}

#[test]
fn a_failure_with_no_pass_yet_is_run_again_after_the_human_calls_it_flaky() {
    let (fx, flag) = flag_setup();
    assert_ne!(run_x2(&fx, &flag, None).code, 0);
    let o = flaky(&fx, "X-2", "That failure is flaky, run it again.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("no passing run at this content yet"), "{}", o.stdout);
    fs::write(&flag, "now\n").unwrap();
    assert_eq!(run_x2(&fx, &flag, Some("2")).code, 0);
    fx.must(&["checkpoint", "close", "K-1"]);
}

#[test]
fn a_flaky_judgement_needs_a_failure_a_command_check_and_new_words() {
    let (fx, flag) = flag_setup();
    // No run yet, so no failure at this content.
    let o = flaky(&fx, "X-2", "Call it flaky.");
    assert!(o.stderr.contains("no failed run"), "{}", o.stderr);
    assert_ne!(run_x2(&fx, &flag, None).code, 0);
    let o = flaky(&fx, "X-9", "Call X-9 flaky.");
    assert!(o.stderr.contains("not a check that K-1 lists"), "{}", o.stderr);
    // No message of the human holds the words.
    let o = fx.refused(&["checkpoint", "check", "K-1", "--flaky", "X-2", "--quote", "Nobody said this."]);
    assert_ne!(o.code, 0);
    assert_eq!(flaky(&fx, "X-2", "It is flaky.").code, 0);
    // The same message judges once.
    let o = fx.refused(&["checkpoint", "check", "K-1", "--flaky", "X-2", "--quote", "It is flaky."]);
    assert_ne!(o.code, 0);
}

#[test]
fn a_part_proven_only_by_a_skipped_check_closes_and_is_not_missing_in_the_ledger() {
    let fx = setup(PASS);
    fx.human("Skip the file check.");
    let o = fx.bf(&["checkpoint", "check", "K-1", "--skip", "X-2", "--quote", "Skip the file check."]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["checkpoint", "close", "K-1"]);
    let l = fx.bf(&["ledger", "check", "--json"]);
    // R-2 belongs to the checkpoint that is not closed; R-1, proven only by the skipped check, is not a gap.
    let gaps = l.all();
    assert!(gaps.contains("R-2") && !gaps.contains("R-1"), "{gaps}");
}

#[test]
fn a_failure_marked_by_the_verifier_can_be_called_flaky() {
    let fx = setup(PASS);
    mark(&fx, "fail");
    // The engine's own fix for the mark may be at work; the human's word is still taken and recorded.
    let o = flaky(&fx, "X-2", "That failure was flaky, try again.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(kinds(&fx).contains(&"checkpoint.check.flaky".to_string()));
    assert!(ignored(&fx).is_empty(), "{:?}", ignored(&fx));
}

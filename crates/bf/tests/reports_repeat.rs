//! `bf report` is safe to repeat (R-34, TH-13): a report cut off leaves nothing or its whole result, the same
//! report sent again completes it or says it is taken, and another report needs a token that is not spent.

mod common;
#[path = "support/cpu_time.rs"]
mod cpu_time;
use common::*;
use std::fs;

const FINDING: &str = r#"[{"title":"Spelling of the greeting","severity":"medium","where":"src/hello.txt:1","action":"Fix the spelling"}]"#;

fn started() -> Fx {
    let fx = Fx::tiny_run();
    fx.set_policy("tokens = false", "tokens = true");
    fx.must(&["unit", "start", "U-1"]);
    fx
}

fn state(fx: &Fx) -> String {
    let st = fx.must(&["status", "--json"]).json();
    st["units"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == "U-1")
        .unwrap()["state"]
        .as_str()
        .unwrap()
        .to_string()
}

fn built(fx: &Fx, token: &str, env: &[(&str, &str)]) -> Out {
    fx.bf_env(
        &fx.root,
        &["report", "U-1", "--result", "built", "--token", token, "--json"],
        "",
        env,
    )
}

fn findings(fx: &Fx, token: &str, env: &[(&str, &str)]) -> Out {
    fx.bf_env(
        &fx.root,
        &[
            "report", "U-1", "--result", "findings", "--role", "reviewer", "--token", token,
            "--findings", "-", "--json",
        ],
        FINDING,
        env,
    )
}

fn filed(fx: &Fx) -> usize {
    fs::read_dir(fx.root.join("factory/records"))
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("F-")
        })
        .count()
}

fn events(fx: &Fx) -> usize {
    fs::read_to_string(fx.project().log_path())
        .unwrap()
        .lines()
        .count()
}

#[test]
fn reports_repeat_the_same_report_twice_is_taken_the_second_time() {
    let fx = started();
    let t = fx.take_token("U-1", "builder");
    let o = built(&fx, &t, &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.json().get("taken").is_none());
    let n = events(&fx);
    let o = built(&fx, &t, &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["taken"], true, "{}", o.all());
    assert_eq!(o.json()["state"], "review");
    assert_eq!(events(&fx), n, "a report taken twice writes nothing the second time");
}

#[test]
fn reports_repeat_another_result_with_a_spent_token_is_refused() {
    let fx = started();
    let t = fx.take_token("U-1", "builder");
    assert_eq!(built(&fx, &t, &[]).code, 0);
    let o = fx.bf(&["report", "U-1", "--result", "blocked", "--token", &t]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(state(&fx), "review");
}

#[test]
fn reports_repeat_a_refused_report_changes_nothing() {
    let fx = started();
    let n = events(&fx);
    let o = built(&fx, "wrong", &[]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(events(&fx), n);
    assert_eq!(state(&fx), "running");
}

#[test]
fn reports_repeat_a_builder_report_cut_after_each_step_is_whole_or_unchanged() {
    for at in ["report-after-findings", "report-after-event", "report-after-token"] {
        let fx = started();
        let t = fx.take_token("U-1", "builder");
        let cut = built(&fx, &t, &[("BF_CRASH_AT", at)]);
        assert_eq!(cut.code, 137, "{at}: {}", cut.all());
        let s = state(&fx);
        assert!(s == "running" || s == "review", "{at}: {s}");
        // The same report again, with the same token, is never refused as a spent token.
        let again = built(&fx, &t, &[]);
        assert_eq!(again.code, 0, "{at}: {}", again.all());
        assert_eq!(state(&fx), "review", "{at}");
        let brief = fx.project().briefs_dir().join("U-1-reviewer.md");
        assert!(brief.exists(), "{at}");
        // The token was spent: a third try says taken, and the reviewer has a token of its own.
        let third = built(&fx, &t, &[]);
        assert_eq!(third.json()["taken"], true, "{at}: {}", third.all());
        fx.take_token("U-1", "reviewer");
    }
}

#[test]
fn reports_repeat_a_reviewers_findings_cut_off_leave_one_set_of_findings() {
    for at in ["report-after-findings", "report-after-event", "report-after-token"] {
        let fx = started();
        let t = fx.take_token("U-1", "builder");
        assert_eq!(built(&fx, &t, &[]).code, 0);
        let r = fx.take_token("U-1", "reviewer");
        let cut = findings(&fx, &r, &[("BF_CRASH_AT", at)]);
        assert_eq!(cut.code, 137, "{at}: {}", cut.all());
        let s = state(&fx);
        assert!(s == "review" || s == "fixing", "{at}: {s}");
        let again = findings(&fx, &r, &[]);
        assert_eq!(again.code, 0, "{at}: {}", again.all());
        assert_eq!(state(&fx), "fixing", "{at}");
        assert_eq!(filed(&fx), 1, "{at}: the findings were filed twice");
        let text = fs::read_to_string(fx.project().briefs_dir().join("U-1-builder.md")).unwrap();
        assert!(text.contains("Spelling of the greeting"), "{at}: {text}");
    }
}

#[test]
fn reports_repeat_other_findings_are_a_new_report() {
    let fx = started();
    let t = fx.take_token("U-1", "builder");
    assert_eq!(built(&fx, &t, &[]).code, 0);
    let r = fx.take_token("U-1", "reviewer");
    assert_eq!(findings(&fx, &r, &[]).code, 0);
    let other = fx.bf_env(
        &fx.root,
        &[
            "report", "U-1", "--result", "findings", "--role", "reviewer", "--token", &r,
            "--findings", "-", "--json",
        ],
        r#"[{"title":"Another","severity":"low","where":"a:1","action":"x"}]"#,
        &[],
    );
    assert_eq!(other.code, 2, "{}", other.all());
}

#[test]
fn reports_repeat_the_report_in_flight_is_named_by_status_and_next() {
    let fx = started();
    let p = fx.project();
    let held = bf::lock::taking(&p, "U-1").unwrap().unwrap();
    bf::lock::taking_check(&p, "U-1", "attached:lint");
    let st = fx.must(&["status", "--json"]).json();
    assert_eq!(st["report_taken"][0]["id"], "U-1", "{st}");
    assert_eq!(st["report_taken"][0]["check"], "attached:lint");
    let n = fx.must(&["next", "--json"]).json();
    assert!(
        n["directives"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["unit"] != "U-1"),
        "{n}"
    );
    drop(held);
    let n = fx.must(&["next", "--json"]).json();
    assert!(n["directives"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["unit"] == "U-1"));
}

/// T-9: a report that runs no check answers within the engine's limit for a command that changes state
/// (T-1: median 150 ms and p99 500 ms as the design targets; the failing thresholds are those of
/// `tests/timing.rs`, five times that, because the machine may be busy). Several fresh runs are measured.
#[test]
fn timing_report_with_no_check_answers_in_good_time() {
    let mut ms = Vec::new();
    for _ in 0..7 {
        let fx = started();
        let t = fx.take_token("U-1", "builder");
        let (o, took) = cpu_time::measure(|| built(&fx, &t, &[]));
        ms.push(cpu_time::ms(took));
        assert_eq!(o.code, 0, "{}", o.all());
    }
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = ms[ms.len() / 2];
    let p99 = ms[ms.len() - 1];
    println!("T-9 report: median {median:.0} ms, p99 {p99:.0} ms (target 150 / 500)");
    cpu_time::budget("T-9 report: median", median, 750.0);
    cpu_time::budget("T-9 report: p99", p99, 2500.0);
}

fn open_findings(fx: &Fx) -> usize {
    fs::read_dir(fx.root.join("factory/records"))
        .unwrap()
        .filter_map(|e| fs::read_to_string(e.unwrap().path()).ok())
        .filter(|t| t.contains("kind = \"finding\"") && t.contains("outcome = \"open\""))
        .count()
}

/// A late repeat of an old report, after the next round has opened, spends nothing and fixes nothing.
#[test]
fn reports_repeat_a_late_repeat_after_the_next_round_changes_nothing() {
    let fx = started();
    let t1 = fx.take_token("U-1", "builder");
    assert_eq!(built(&fx, &t1, &[]).code, 0);
    let r1 = fx.take_token("U-1", "reviewer");
    assert_eq!(findings(&fx, &r1, &[]).code, 0);
    let t2 = fx.take_token("U-1", "builder");
    let fixed = |t: &str| {
        fx.bf_env(
            &fx.root,
            &["report", "U-1", "--result", "fixed", "--token", t, "--json"],
            "",
            &[],
        )
    };
    assert_eq!(fixed(&t2).code, 0);
    let r2 = fx.take_token("U-1", "reviewer");
    assert_eq!(findings(&fx, &r2, &[]).code, 0);
    assert_eq!(state(&fx), "fixing");
    let t3 = fx.take_token("U-1", "builder");
    let open = open_findings(&fx);
    assert!(open >= 1);
    let n = events(&fx);
    // The old report again, before the builder edits anything.
    let o = fixed(&t2);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(events(&fx), n);
    assert_eq!(open_findings(&fx), open, "no finding was marked fixed");
    assert_eq!(fx.take_token("U-1", "builder"), t3, "the new token is not spent");
    assert_eq!(state(&fx), "fixing");
}

/// A late repeat of a builder's `fixed` report settles only what that report settled: a finding filed by hand
/// during the review that followed stays open (TH-13).
#[test]
fn reports_repeat_a_late_fixed_repeat_leaves_findings_filed_during_review_open() {
    let fx = started();
    let t1 = fx.take_token("U-1", "builder");
    assert_eq!(built(&fx, &t1, &[]).code, 0);
    let r1 = fx.take_token("U-1", "reviewer");
    assert_eq!(findings(&fx, &r1, &[]).code, 0);
    let t2 = fx.take_token("U-1", "builder");
    let fixed = |t: &str| {
        fx.bf_env(
            &fx.root,
            &["report", "U-1", "--result", "fixed", "--token", t, "--json"],
            "",
            &[],
        )
    };
    assert_eq!(fixed(&t2).code, 0);
    assert_eq!(state(&fx), "review");
    assert_eq!(open_findings(&fx), 0);
    let put = fx.put(
        "finding",
        "id=\"F-9\"\nkind=\"finding\"\ntitle=\"t\"\nunit=\"U-1\"\nseverity=\"high\"\naction=\"Change it\"\noutcome=\"open\"\n",
    );
    assert_eq!(put.code, 0, "{}{}", put.stdout, put.stderr);
    assert_eq!(open_findings(&fx), 1);
    let again = fixed(&t2);
    assert_eq!(again.code, 0, "{}", again.all());
    assert_eq!(again.json()["taken"], true, "{}", again.all());
    assert_eq!(open_findings(&fx), 1, "the finding of the review was marked fixed");
    assert_eq!(state(&fx), "review");
}

/// Two identical reports at once: one is taken and the other finds it taken; the findings are filed once.
#[test]
fn reports_repeat_two_identical_reports_at_once_file_the_findings_once() {
    let fx = started();
    let t = fx.take_token("U-1", "builder");
    assert_eq!(built(&fx, &t, &[]).code, 0);
    let r = fx.take_token("U-1", "reviewer");
    let (a, b) = std::thread::scope(|s| {
        let x = s.spawn(|| findings(&fx, &r, &[]));
        let y = s.spawn(|| findings(&fx, &r, &[]));
        (x.join().unwrap(), y.join().unwrap())
    });
    assert_eq!(a.code, 0, "{}", a.all());
    assert_eq!(b.code, 0, "{}", b.all());
    assert_eq!(filed(&fx), 1, "the findings were filed twice");
    let reports = fs::read_to_string(fx.project().log_path())
        .unwrap()
        .lines()
        .filter(|l| l.contains("\"unit.report\"") && l.contains("\"findings\":[\"F"))
        .count();
    assert_eq!(reports, 1);
    let taken = [&a, &b].iter().filter(|o| o.json().get("taken").is_some()).count();
    assert_eq!(taken, 1);
}

/// A refused report deletes nothing: the findings a cut report left stay until a report is judged fit.
#[test]
fn reports_repeat_a_refused_report_leaves_the_orphans_of_a_cut_one() {
    let fx = started();
    let t = fx.take_token("U-1", "builder");
    assert_eq!(built(&fx, &t, &[]).code, 0);
    let r = fx.take_token("U-1", "reviewer");
    let cut = findings(&fx, &r, &[("BF_CRASH_AT", "report-after-findings")]);
    assert_eq!(cut.code, 137, "{}", cut.all());
    assert_eq!(filed(&fx), 1);
    let refused = findings(&fx, "wrong-token", &[]);
    assert_eq!(refused.code, 2, "{}", refused.all());
    assert_eq!(filed(&fx), 1, "a refused report deleted a record");
}

/// F-704: the note of the running check is written only while a report holds its mark.
#[test]
fn reports_repeat_the_taking_note_is_not_written_outside_a_report() {
    let fx = started();
    let p = fx.project();
    drop(bf::lock::taking(&p, "U-1").unwrap().unwrap());
    bf::lock::taking_check(&p, "U-1", "attached:lint");
    assert!(!p.dot_bf().join("report-U-1.check").exists());
    let held = bf::lock::taking(&p, "U-1").unwrap().unwrap();
    bf::lock::taking_check(&p, "U-1", "attached:lint");
    assert!(p.dot_bf().join("report-U-1.check").exists());
    drop(held);
    assert!(!p.dot_bf().join("report-U-1.check").exists());
}

mod fix {
    use super::*;
    use common::fixfx::*;

    fn phase(fx: &Fx) -> String {
        bf::events::replay(&fx.project())
            .unwrap()
            .ck_fix
            .map(|f| f.phase)
            .unwrap_or_default()
    }

    fn count(fx: &Fx, kind: &str) -> usize {
        bf::events::load_log(&fx.project())
            .unwrap()
            .events
            .iter()
            .filter(|e| e["kind"] == kind)
            .count()
    }

    /// The checkpoint's events: the runner's receipts are the checks' own, the report writes these last.
    fn ck_events(fx: &Fx) -> usize {
        bf::events::load_log(&fx.project())
            .unwrap()
            .events
            .iter()
            .filter(|e| e["kind"].as_str().unwrap_or("").starts_with("checkpoint."))
            .count()
    }

    /// R-35 (the owner's decision: a fix reruns only the checkpoint's own checks): the builder's brief lists
    /// the checkpoint's checks with their commands and not the units' checks; a fix that fails the
    /// checkpoint's check is refused naming it; a fix that fails only a unit's lint goes to review, and no
    /// unit check runs.
    #[test]
    fn reports_repeat_a_fix_runs_only_the_checkpoints_checks() {
        let fx = landed();
        let k = open_fix(&fx);
        let brief = fs::read_to_string(fx.must(&["brief", "K-1", "--role", "builder"]).stdout.trim()).unwrap();
        assert!(brief.contains("X-2") && brief.contains("grep -q fixed src/a.txt"), "{brief}");
        assert!(!brief.contains("attached:lint") && !brief.contains(LINT), "{brief}");
        let t = fix_token(&fx, "builder");
        // A change that does not satisfy the checkpoint's check is refused, naming it.
        fs::write(k.join("src/a.txt"), "still wrong\n").unwrap();
        git(&k, &["add", "-A"]);
        git(&k, &["commit", "-q", "-m", "no fix"]);
        let o = fix_report(&fx, &k, "built", "builder", &t, &[]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains("X-2"), "{}", o.stderr);
        assert_eq!(phase(&fx), "fix");
        // A fix that adds a file the unit's lint would refuse is not refused for it: the lint is not run.
        let lint_before = receipts(&fx, "attached:lint");
        change(&k, true);
        let o = fix_report(&fx, &k, "built", "builder", &t, &[]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert_eq!(o.json()["phase"], "review");
        assert_eq!(receipts(&fx, "attached:lint"), lint_before, "a unit's check ran");
        assert!(!o.stderr.contains("attached:lint"), "{}", o.stderr);
        assert_eq!(phase(&fx), "review");
    }

    /// A receipt of the checkpoint's command on the same content is reused, and the skip is logged (R-32, R-71).
    #[test]
    fn reports_repeat_a_fix_reuses_the_receipt_of_a_checkpoint_check() {
        let fx = landed();
        let k = open_fix(&fx);
        let t = fix_token(&fx, "builder");
        change(&k, false);
        fx.must_in(&k, &["evidence", "run", "X-2", "--", "grep", "-q", "fixed", "src/a.txt"]);
        let before = receipts(&fx, "X-2");
        let o = fix_report(&fx, &k, "built", "builder", &t, &[]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert_eq!(o.json()["phase"], "review");
        assert_eq!(receipts(&fx, "X-2"), before, "the same command on the same content ran again");
        let reused = bf::evidence::load_receipts(&fx.project())
            .unwrap()
            .into_iter()
            .filter(|r| r.check() == "X-2" && r.passes())
            .map(|r| r.id().to_string())
            .next_back()
            .unwrap();
        let skips: Vec<_> = bf::events::load_log(&fx.project())
            .unwrap()
            .events
            .into_iter()
            .filter(|e| e["kind"] == "checkpoint.check.skip" && e["check"] == "X-2")
            .collect();
        assert_eq!(skips.len(), 1, "{skips:?}");
        assert_eq!(skips[0]["receipt"], reused, "{skips:?}");
        assert_eq!(skips[0]["checkpoint"], "K-1", "{skips:?}");
        assert_eq!(phase(&fx), "review");
    }

    /// The checks of a fix are the checkpoint's own command checks, in the order it lists them, and no unit's.
    #[test]
    fn reports_repeat_the_checks_of_a_fix_are_the_checkpoints_own() {
        let fx = landed();
        let p = fx.project();
        let pl = bf::plan::load(&p).unwrap();
        let list = bf::run::fix_checkpoint_checks(&p, &pl, "K-1").unwrap();
        let ids: Vec<&str> = list.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(ids, ["X-2"], "{list:?}");
        assert_eq!(list[0].2, "grep -q fixed src/a.txt");
    }

    /// A refused report starts no check: the token is judged before the first check runs (T-9).
    #[test]
    fn reports_repeat_a_fix_report_refused_on_its_token_starts_no_check() {
        let fx = landed();
        let k = open_fix(&fx);
        change(&k, false);
        let before = bf::evidence::load_receipts(&fx.project()).unwrap().len();
        let o = fix_report(&fx, &k, "built", "builder", "wrong-token", &[]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert_eq!(bf::evidence::load_receipts(&fx.project()).unwrap().len(), before, "a check started");
        assert!(!o.stderr.contains("running check"), "{}", o.stderr);
        assert_eq!(phase(&fx), "fix");
    }

    /// R-34 for the fix: cut after the checks or after the events, the state is whole or unchanged, and the
    /// same report sent again is taken or says it was.
    #[test]
    fn reports_repeat_a_fix_report_cut_at_each_step_is_whole_or_unchanged() {
        for at in ["fix-report-after-checks", "fix-report-after-event"] {
            let fx = landed();
            let k = open_fix(&fx);
            change(&k, false);
            let t = fix_token(&fx, "builder");
            let n = ck_events(&fx);
            let cut = fix_report(&fx, &k, "built", "builder", &t, &[("BF_CRASH_AT", at)]);
            assert_eq!(cut.code, 137, "{at}: {}", cut.all());
            if at == "fix-report-after-checks" {
                assert_eq!(ck_events(&fx), n, "{at}: events written before the last append");
                assert_eq!(phase(&fx), "fix");
            } else {
                assert_eq!(phase(&fx), "review", "{at}");
                assert_eq!(count(&fx, "checkpoint.fix.built"), 1);
            }
            let again = fix_report(&fx, &k, "built", "builder", &t, &[]);
            assert_eq!(again.code, 0, "{at}: {}", again.all());
            assert_eq!(phase(&fx), "review", "{at}");
            assert!(fx.project().briefs_dir().join("K-1-reviewer.md").exists(), "{at}");
            let third = fix_report(&fx, &k, "built", "builder", &t, &[]);
            assert_eq!(third.code, 0, "{at}: {}", third.all());
            assert_eq!(third.json()["taken"], true, "{at}: {}", third.all());
            assert_eq!(count(&fx, "checkpoint.fix.built"), 1, "{at}");
            fix_token(&fx, "reviewer");
            // Another result with the same token is a new report, and it needs a token not spent.
            let other = fix_report(&fx, &k, "blocked", "builder", &t, &[]);
            assert_eq!(other.code, 2, "{at}: {}", other.all());
        }
    }

    /// F-708: the reviewer's clean report cut between its event and the checks that end the fix, sent again,
    /// finishes the fix instead of only saying it was taken.
    #[test]
    fn reports_repeat_a_fix_reviewers_clean_report_cut_before_the_checks_finishes_on_repeat() {
        let fx = landed();
        let k = open_fix(&fx);
        change(&k, false);
        let t = fix_token(&fx, "builder");
        assert_eq!(fix_report(&fx, &k, "built", "builder", &t, &[]).code, 0);
        let r = fix_token(&fx, "reviewer");
        let cut = fix_report(&fx, &k, "built", "reviewer", &r, &[("BF_CRASH_AT", "fix-report-before-go-on")]);
        assert_eq!(cut.code, 137, "{}", cut.all());
        assert_eq!(count(&fx, "checkpoint.fix.reviewed"), 1);
        assert_eq!(phase(&fx), "review", "the cut left the fix in review");
        let again = fix_report(&fx, &k, "built", "reviewer", &r, &[]);
        assert_eq!(again.code, 0, "{}", again.all());
        assert_eq!(again.json()["taken"], true, "{}", again.all());
        assert_eq!(count(&fx, "checkpoint.fix.reviewed"), 1);
        assert_ne!(phase(&fx), "review", "the repeat ran the checks that end the fix: {}", again.all());
    }

    /// The fix review's findings: cut after the event, the same report is taken; other findings are refused.
    #[test]
    fn reports_repeat_a_fix_reviewers_findings_cut_off_are_taken_once() {
        let fx = landed();
        let k = open_fix(&fx);
        change(&k, false);
        let t = fix_token(&fx, "builder");
        assert_eq!(fix_report(&fx, &k, "built", "builder", &t, &[]).code, 0);
        let r = fix_token(&fx, "reviewer");
        let send = |body: &str, env: &[(&str, &str)]| {
            fx.bf_env(
                &k,
                &["report", "K-1", "--role", "reviewer", "--result", "findings", "--token", &r,
                  "--findings", "-", "--json"],
                body,
                env,
            )
        };
        let cut = send(FINDING, &[("BF_CRASH_AT", "fix-report-after-event")]);
        assert_eq!(cut.code, 137, "{}", cut.all());
        assert_eq!(count(&fx, "checkpoint.fix.reviewed"), 1);
        let again = send(FINDING, &[]);
        assert_eq!(again.code, 0, "{}", again.all());
        assert_eq!(again.json()["taken"], true, "{}", again.all());
        assert_eq!(count(&fx, "checkpoint.fix.reviewed"), 1);
        let other = send(r#"[{"title":"Another","severity":"low","where":"a:1","action":"x"}]"#, &[]);
        assert_eq!(other.code, 2, "{}", other.all());
    }
}

/// R-34 and TH-13 for the checkpoint review report, and R-50 for the reviewer of a plain checkpoint review.
mod review {
    use super::*;
    use serde_json::{json, Value};
    use std::path::PathBuf;

    fn project(fx: &Fx) {
        for (k, t) in [
            ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n"),
            ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n"),
            ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
            ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
            ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
            ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\",\"X-3\"]\n"),
        ] {
            let r = fx.put(k, t);
            assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
        }
        fx.commit_all("records");
        fx.must(&[
            "checks", "propose", "checkpoint-review=on",
            "idea-review=off:the test does not exercise it",
            "requirements-review=off:the test does not exercise it",
            "architecture-review=off:the test does not exercise it",
            "plan-review=off:the test does not exercise it",
            "--scope", "default",
        ]);
        fx.human("Yes, the checkpoint review is on.");
        fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
        fx.must(&["gate", "open", "plan"]);
        fx.human("I approve the plan.");
        fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
        fx.must(&["run", "start"]);
        fx.answer_plan_questions();
        let wc = PathBuf::from(
            fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"].as_str().unwrap(),
        );
        fs::create_dir_all(wc.join("src")).unwrap();
        fs::write(wc.join("src/a.txt"), "from the unit\n").unwrap();
        fx.must_in(&wc, &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt"]);
        fx.must(&["report", "U-1", "--result", "built"]);
        fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
        fx.must(&["unit", "land", "U-1"]);
        fx.set_policy("tokens = false", "tokens = true");
    }

    fn token(fx: &Fx) -> String {
        let n = fx.must(&["next", "--json"]).json();
        n["directives"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["checkpoint"] == "K-1" && d["role"] == "reviewer")
            .unwrap_or_else(|| panic!("no reviewer directive: {n}"))["token"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn send(fx: &Fx, tok: &str, list: Value, env: &[(&str, &str)]) -> Out {
        let body = json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": list});
        fx.bf_env(
            &fx.root,
            &["report", "K-1", "--role", "reviewer", "--result", "findings", "--token", tok, "--findings", "-", "--json"],
            &body.to_string(),
            env,
        )
    }

    fn count(fx: &Fx, kind: &str) -> usize {
        bf::events::load_log(&fx.project()).unwrap().events.iter().filter(|e| e["kind"] == kind).count()
    }

    fn high() -> Value {
        json!([{"title": "Wrong", "severity": "high", "where": "src/a.txt:1", "action": "Change it"}])
    }

    #[test]
    fn reports_repeat_a_checkpoint_review_report_needs_the_brief_the_engine_wrote() {
        let fx = Fx::new();
        project(&fx);
        fx.must(&["brief", "K-1", "--role", "reviewer"]);
        let t = token(&fx);
        let brief = fx.project().briefs_dir().join("K-1-reviewer.md");
        // The test deletes the file the engine wrote at the brief's path; a file at that path is no proof
        // of the brief, only the engine's own event is, so the report is refused naming `bf brief`.
        fs::remove_file(&brief).unwrap();
        for list in [json!([]), high()] {
            let o = send(&fx, &t, list, &[]);
            assert_eq!(o.code, 2, "{}", o.all());
            assert!(o.all().contains("bf brief K-1 --role reviewer"), "{}", o.all());
            assert_eq!(count(&fx, "checkpoint.review.done"), 0);
        }
        // The piece of the round is named in the brief's own event, and a round that is not open has none.
        let log = bf::events::load_log(&fx.project()).unwrap();
        let ev = log.events.iter().rev().find(|e| e["kind"] == "brief.written" && e["subject"] == "K-1").unwrap();
        assert!(ev["piece"].as_str().unwrap().starts_with("review-"), "{ev}");
    }

    #[test]
    fn reports_repeat_a_checkpoint_review_cut_after_each_step_is_whole_on_repeat() {
        for (at, list) in [
            ("ckreview-report-after-event", json!([])),
            ("ckreview-report-after-receipt", json!([])),
            ("ckreview-report-after-event", high()),
            ("ckreview-report-after-fix", high()),
        ] {
            let fx = Fx::new();
            project(&fx);
            fx.must(&["brief", "K-1", "--role", "reviewer"]);
            let t = token(&fx);
            let run_check = fx.must_in(&fx.work("K-1"), &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"]);
            let _ = run_check;
            let cut = send(&fx, &t, list.clone(), &[("BF_CRASH_AT", at)]);
            assert_eq!(cut.code, 137, "{at}: {}", cut.all());
            assert_eq!(count(&fx, "checkpoint.review.done"), 1, "{at}");
            let again = send(&fx, &t, list.clone(), &[]);
            assert_eq!(again.code, 0, "{at}: {}", again.all());
            assert_eq!(again.json()["taken"], true, "{at}: {}", again.all());
            assert_eq!(count(&fx, "checkpoint.review.done"), 1, "{at}");
            if list == high() {
                assert_eq!(count(&fx, "checkpoint.fix.open"), 1, "{at}: the fix opens once");
            } else {
                assert_eq!(count(&fx, "evidence.attach"), 1, "{at}: one review receipt");
            }
            let third = send(&fx, &t, list.clone(), &[]);
            assert_eq!(third.code, 0, "{at}: {}", third.all());
            assert_eq!(third.json()["taken"], true);
            assert_eq!(count(&fx, "checkpoint.fix.open"), if list == high() { 1 } else { 0 }, "{at}");
            // Other findings with the same token are a new report, and the token is spent.
            let other = send(&fx, &t, json!([{"title": "Other", "severity": "low", "where": "a:1", "action": "x"}]), &[]);
            assert_eq!(other.code, 2, "{at}: {}", other.all());
        }
    }
}

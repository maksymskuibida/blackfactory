//! A parked checkpoint fix opened for checks the verifier marked failed is released by the human in their own
//! words: the marks it exists to repair do not hold its release. A mark of a check the fix was not opened for
//! still does.

mod common;
use common::*;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

/// One unit, one checkpoint with two command checks: X-2 and X-3.
fn plan(fx: &Fx) {
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"x\"\nacceptance=[\"y\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"grep -q fixed src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n".to_string()),
    ] {
        let r = fx.put(k, &t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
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
            "evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt",
        ],
    );
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
}

fn directives(fx: &Fx) -> Vec<Value> {
    let n = fx.must(&["next", "--json"]).json();
    n["directives"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["action"] != "publish-map")
        .cloned()
        .collect()
}

fn one_directive(fx: &Fx, action: &str) -> Value {
    let ds = directives(fx);
    assert_eq!(ds.len(), 1, "{ds:?}");
    assert_eq!(ds[0]["action"], action, "{ds:?}");
    ds[0].clone()
}

/// The verifier marks X-2 failed, the fix opens, its builder parks it with a blocked report.
fn parked_fix(fx: &Fx) -> PathBuf {
    let k = fx.work("K-1");
    fx.must_in(
        &k,
        &["evidence", "fail", "X-2", "--reason", "the answer is not fixed"],
    );
    let d = one_directive(fx, "fix-checkpoint");
    assert_eq!(d["failing_checks"][0], "X-2", "{d}");
    let o = fx.bf_in(
        &k,
        &[
            "report", "K-1", "--role", "builder", "--result", "blocked", "--note",
            "the brief names no file to change",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    k
}

#[test]
fn the_human_releases_a_parked_fix_of_a_marked_check_and_it_goes_back_to_work() {
    let fx = Fx::new();
    plan(&fx);
    let _k = parked_fix(&fx);
    let d = one_directive(&fx, "decide-checkpoint-fix");
    let cmd = d["release_command"].as_str().unwrap();
    assert!(cmd.starts_with("bf checkpoint fix K-1 --release --quote"), "{d}");
    fx.human("Yes, try the fix again with the brief as it is.");
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--release",
        "--quote",
        "try the fix again",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.all().contains("marked failed"), "{}", o.all());
    // The fix is back with its builder, for the same check.
    let d = one_directive(&fx, "fix-checkpoint");
    assert_eq!(d["failing_checks"][0], "X-2", "{d}");
    // The log replays to the same state: the release counts, nothing is ignored.
    let st = fx.must(&["status", "--json"]).json();
    assert_eq!(st["checkpoint_fix"]["open"]["phase"], "fix", "{st}");
    let v = fx.bf(&["log", "--verify"]);
    assert_eq!(v.code, 0, "{}", v.all());
    assert!(!v.all().contains("fix release was written while"), "{}", v.all());
}

#[test]
fn words_written_before_the_park_still_do_not_release_it() {
    let fx = Fx::new();
    plan(&fx);
    fx.human("Try the fix again whenever it stops.");
    let _k = parked_fix(&fx);
    let o = fx.bf(&[
        "checkpoint",
        "fix",
        "K-1",
        "--release",
        "--quote",
        "Try the fix again whenever it stops.",
    ]);
    assert_ne!(o.code, 0, "{}", o.all());
    one_directive(&fx, "decide-checkpoint-fix");
}

//! Edits nobody committed in a checkpoint's working copy: the reviewer's refusal names them, `bf next` and
//! `bf doctor` name the command that discards them, and `bf repair copy <K>` logs every file with its hash
//! before it puts the copy back to its last commit, moving no branch.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// One unit landed into one checkpoint whose review is on, with the review round open.
fn project(fx: &Fx) {
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-3\"]\n"),
    ] {
        let r = fx.put(k, t);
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
            "evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt",
        ],
    );
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
    // The reviewer's brief opens the round on the content the checkpoint holds now.
    fx.must(&["brief", "K-1", "--role", "reviewer"]);
}

fn clean_report(fx: &Fx) -> Out {
    let body = json!({"areas": [{"area": "the file", "how": "read"}], "findings": [], "confirmed": []});
    fx.bf_stdin(
        &fx.root,
        &[
            "report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-",
        ],
        &body.to_string(),
    )
}

/// Stray edits in the checkpoint's working copy: a committed file changed, one removed, one added.
fn stray_edits(fx: &Fx) -> PathBuf {
    let k = fx.work("K-1");
    fs::write(k.join("src/a.txt"), "changed by someone\n").unwrap();
    fs::create_dir_all(k.join("gen/out")).unwrap();
    fs::write(k.join("gen/out/new.txt"), "a stray file\n").unwrap();
    k
}

fn repair_events(fx: &Fx) -> Vec<Value> {
    bf::events::load_log(&fx.project())
        .unwrap()
        .events
        .into_iter()
        .filter(|e| e["kind"] == "checkpoint.copy.repaired")
        .collect()
}

#[test]
fn the_refused_review_names_the_stray_files_and_the_command() {
    let fx = Fx::new();
    project(&fx);
    stray_edits(&fx);
    let o = clean_report(&fx);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("src/a.txt (changed)") && o.stderr.contains("gen/out/new.txt (added)"),
        "{}",
        o.stderr
    );
    assert!(o.stderr.contains("bf repair copy K-1"), "{}", o.stderr);
}

#[test]
fn next_and_doctor_name_the_command() {
    let fx = Fx::new();
    project(&fx);
    stray_edits(&fx);
    let n = fx.must(&["next", "--json"]).json();
    let d = n["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["action"] == "repair-copy")
        .cloned()
        .unwrap_or_else(|| panic!("a repair directive: {n}"));
    assert_eq!(d["role"], "conductor", "{d}");
    assert_eq!(d["command"], "bf repair copy K-1", "{d}");
    assert_eq!(d["files"].as_array().unwrap().len(), 2, "{d}");
    let doc = fx.bf(&["doctor"]);
    assert!(
        doc.all().contains("bf repair copy K-1") && doc.all().contains("src/a.txt (changed)"),
        "{}",
        doc.all()
    );
}

#[test]
fn repair_logs_every_file_then_discards_and_moves_no_branch() {
    let fx = Fx::new();
    project(&fx);
    let k = stray_edits(&fx);
    // A removed committed file is a stray edit too.
    fs::remove_file(k.join("src/a.txt")).unwrap();
    let head = git(&k, &["rev-parse", "HEAD"]);
    // A dry run lists and writes nothing.
    let dry = fx.must(&["repair", "copy", "K-1", "--dry-run", "--json"]).json();
    assert_eq!(dry["files"].as_array().unwrap().len(), 2, "{dry}");
    assert!(repair_events(&fx).is_empty());
    assert!(k.join("gen/out/new.txt").is_file());

    let done = fx.must(&["repair", "copy", "K-1", "--json"]).json();
    let files = done["files"].as_array().unwrap();
    assert_eq!(files.len(), 2, "{done}");
    let evs = repair_events(&fx);
    assert_eq!(evs.len(), 1);
    let logged = evs[0]["files"].as_array().unwrap();
    for (path, change) in [("src/a.txt", "removed"), ("gen/out/new.txt", "added")] {
        let f = logged
            .iter()
            .find(|f| f["path"] == path)
            .unwrap_or_else(|| panic!("{path} in {logged:?}"));
        assert_eq!(f["change"], change, "{f}");
        assert_eq!(f["hash"].as_str().unwrap().len(), 40, "{f}");
    }
    // The committed content is back, the stray file and its folders are gone, the branch did not move.
    assert_eq!(
        fs::read_to_string(k.join("src/a.txt")).unwrap(),
        "from the unit\n"
    );
    assert!(!k.join("gen").exists());
    assert_eq!(git(&k, &["status", "--porcelain"]).trim(), "");
    assert_eq!(git(&k, &["rev-parse", "HEAD"]), head);
    // The round's content is whole again, so the reviewer's clean report is taken.
    let o = clean_report(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    // Nothing left: the command says so and logs nothing more.
    let again = fx.must(&["repair", "copy", "K-1"]);
    assert!(again.stdout.contains("nothing to discard"), "{}", again.all());
    assert_eq!(repair_events(&fx).len(), 1);
}

#[test]
fn many_stray_files_are_named_up_to_ten_and_counted() {
    let fx = Fx::new();
    project(&fx);
    let k = fx.work("K-1");
    for i in 0..13 {
        fs::write(k.join(format!("s{i:02}.txt")), "x\n").unwrap();
    }
    let o = clean_report(&fx);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("s09.txt (added)"), "{}", o.stderr);
    assert!(!o.stderr.contains("s10.txt"), "{}", o.stderr);
    assert!(o.stderr.contains("and 3 more"), "{}", o.stderr);
}

#[test]
fn repair_is_refused_from_a_working_copy_and_for_an_unknown_checkpoint() {
    let fx = Fx::new();
    project(&fx);
    let k = stray_edits(&fx);
    let o = fx.bf_in(&k, &["repair", "copy", "K-1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(k.join("gen/out/new.txt").is_file());
    assert!(repair_events(&fx).is_empty());
    let o = fx.refused(&["repair", "copy", "K-9"]);
    assert!(o.stderr.contains("no checkpoint K-9"), "{}", o.stderr);
    let o = fx.refused(&["repair", "mend", "K-1"]);
    assert!(o.stderr.contains("one subcommand"), "{}", o.stderr);
}

#[test]
fn the_logged_hash_reads_back_the_discarded_content() {
    let fx = Fx::new();
    project(&fx);
    let k = stray_edits(&fx);
    fx.must(&["repair", "copy", "K-1"]);
    let logged = repair_events(&fx)[0]["files"].clone();
    let f = logged
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "gen/out/new.txt")
        .cloned()
        .unwrap();
    assert_eq!(
        git(&k, &["cat-file", "-p", f["hash"].as_str().unwrap()]).trim(),
        "a stray file"
    );
}

#[test]
fn repair_waits_out_a_landing_turn_and_next_stays_silent_meanwhile() {
    let fx = Fx::new();
    project(&fx);
    let k = stray_edits(&fx);
    let p = fx.project();
    let turn = bf::lock::turn(&p, "K-1").unwrap().expect("the turn lock is free");
    let o = fx.refused(&["repair", "copy", "K-1"]);
    assert!(o.stderr.contains("a landing of K-1 runs"), "{}", o.stderr);
    let n = fx.must(&["next", "--json"]).json();
    assert!(
        !n["directives"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["action"] == "repair-copy"),
        "{n}"
    );
    drop(turn);
    assert!(repair_events(&fx).is_empty());
    assert!(k.join("gen/out/new.txt").is_file());
    fx.must(&["repair", "copy", "K-1"]);
    assert_eq!(repair_events(&fx).len(), 1);
}

#[test]
fn a_nested_repository_is_refused_before_anything_is_logged() {
    let fx = Fx::new();
    project(&fx);
    let k = stray_edits(&fx);
    let nested = k.join("vendored");
    fs::create_dir_all(&nested).unwrap();
    git(&nested, &["init", "-q"]);
    fs::write(nested.join("x.txt"), "x\n").unwrap();
    let o = fx.refused(&["repair", "copy", "K-1"]);
    assert!(o.stderr.contains("vendored"), "{}", o.stderr);
    assert!(repair_events(&fx).is_empty());
    assert!(k.join("gen/out/new.txt").is_file());
}

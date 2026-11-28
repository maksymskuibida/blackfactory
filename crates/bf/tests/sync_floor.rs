//! A sync puts old receipts out of count by their content hash alone, never by a receipt floor.

mod common;
use common::*;
use std::fs;
use std::path::PathBuf;

/// One unit and one checkpoint, both held to `test -f src/a.txt`.
fn plan(fx: &Fx) {
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"x\"\nacceptance=[\"y\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n"),
    ] {
        let r = fx.put(k, t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
}

fn setup(fx: &Fx) {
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
    fx.must_in(
        &fx.work("K-1"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    assert_eq!(fx.bf(&["evidence", "verify", "--checkpoint", "K-1"]).code, 0);
}

fn main_commit(fx: &Fx, file: &str, text: &str) {
    let root = fx.root.clone();
    fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
    fs::write(root.join(file), text).unwrap();
    git(&root, &["add", file]);
    git(&root, &["commit", "-q", "-m", "work on main"]);
}

fn sync(fx: &Fx, words: &str) {
    fx.human(&format!("Yes, {words}."));
    let o = fx
        .must(&["checkpoint", "sync", "K-1", "--local", "--quote", words, "--json"])
        .json();
    assert_eq!(o["synced"], true, "{o}");
}

#[test]
fn a_sync_that_leaves_the_content_unchanged_keeps_the_checkpoints_receipt_in_count() {
    let fx = Fx::new();
    plan(&fx);
    setup(&fx);
    // Main gets the same file with the same content the checkpoint already holds.
    main_commit(&fx, "src/a.txt", "from the unit\n");
    sync(&fx, "take main into the checkpoint");
    assert!(fx
        .must(&["log", "--json"])
        .stdout
        .contains("checkpoint.sync"));
    let v = fx.bf(&["evidence", "verify", "--checkpoint", "K-1"]);
    assert_eq!(v.code, 0, "the receipt at unchanged content still counts: {}", v.all());
}

#[test]
fn a_sync_that_changes_the_content_puts_the_old_receipt_out_of_count_by_its_hash() {
    let fx = Fx::new();
    plan(&fx);
    setup(&fx);
    main_commit(&fx, "docs/extra.txt", "written on main\n");
    sync(&fx, "take main into the checkpoint");
    let v = fx.bf(&["evidence", "verify", "--checkpoint", "K-1"]);
    assert_ne!(v.code, 0, "the old receipt is for other content: {}", v.all());
    fx.must_in(
        &fx.work("K-1"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
    assert_eq!(fx.bf(&["evidence", "verify", "--checkpoint", "K-1"]).code, 0);
}

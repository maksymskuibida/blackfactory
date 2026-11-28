//! The engine writes a unit's briefs at the state change that needs them, and refuses a reviewer's report
//! on a unit in review while the reviewer's brief file is missing.

mod common;
use common::*;
use std::fs;
use std::path::PathBuf;

fn brief_path(fx: &Fx, role: &str) -> PathBuf {
    fx.project().briefs_dir().join(format!("U-1-{role}.md"))
}

fn started() -> Fx {
    let fx = Fx::tiny_run();
    fx.must(&["unit", "start", "U-1"]);
    fx
}

const FINDING: &str = r#"[{"title":"Spelling of the greeting","severity":"medium","where":"src/hello.txt:1","action":"Fix the spelling"}]"#;

fn report_findings(fx: &Fx) -> Out {
    fx.bf_stdin(
        &fx.root,
        &[
            "report",
            "U-1",
            "--result",
            "findings",
            "--role",
            "reviewer",
            "--findings",
            "-",
            "--json",
        ],
        FINDING,
    )
}

#[test]
fn the_builders_brief_exists_after_the_unit_starts() {
    let fx = started();
    let text = fs::read_to_string(brief_path(&fx, "builder")).unwrap();
    assert!(text.contains("Greeting"), "{text}");
    // Starting it again leaves a brief in place after it was lost.
    fs::remove_file(brief_path(&fx, "builder")).unwrap();
    fx.must(&["unit", "start", "U-1"]);
    assert!(brief_path(&fx, "builder").exists());
}

#[test]
fn the_reviewers_brief_exists_after_the_builder_reports_built() {
    let fx = started();
    assert!(!brief_path(&fx, "reviewer").exists());
    fx.must(&["report", "U-1", "--result", "built"]);
    let text = fs::read_to_string(brief_path(&fx, "reviewer")).unwrap();
    assert!(text.contains("Greeting"), "{text}");
}

#[test]
fn the_builders_brief_is_written_again_with_the_finding() {
    let fx = started();
    fx.must(&["report", "U-1", "--result", "built"]);
    fs::remove_file(brief_path(&fx, "builder")).unwrap();
    let o = report_findings(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["state"], "fixing");
    let text = fs::read_to_string(brief_path(&fx, "builder")).unwrap();
    assert!(text.contains("Spelling of the greeting"), "{text}");
}

#[test]
fn the_reviewers_brief_is_written_again_after_the_fix() {
    let fx = started();
    fx.must(&["report", "U-1", "--result", "built"]);
    report_findings(&fx);
    fs::remove_file(brief_path(&fx, "reviewer")).unwrap();
    fx.must(&["report", "U-1", "--result", "fixed"]);
    let text = fs::read_to_string(brief_path(&fx, "reviewer")).unwrap();
    assert!(text.contains("Spelling of the greeting"), "{text}");
}

#[test]
fn a_report_without_the_reviewers_brief_is_refused_until_it_is_written() {
    let fx = started();
    fx.must(&["report", "U-1", "--result", "built"]);
    fs::remove_file(brief_path(&fx, "reviewer")).unwrap();
    let clean = ["report", "U-1", "--result", "built", "--role", "reviewer"];
    let o = fx.bf(&clean);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("bf brief U-1 --role reviewer"),
        "{}",
        o.stderr
    );
    assert_four_parts(&o.stderr);
    let o = report_findings(&fx);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!fx.root.join("factory/records/F-1.toml").exists());
    let st = fx.must(&["status", "--json"]).json();
    let u = st["units"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == "U-1")
        .unwrap()
        .clone();
    assert_eq!(u["state"], "review", "{u}");
    fx.must(&["brief", "U-1", "--role", "reviewer"]);
    let o = fx.bf(&clean);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_brief_that_cannot_be_written_is_said_and_no_older_one_is_left() {
    let fx = started();
    fx.must(&["report", "U-1", "--result", "built"]);
    let o = report_findings(&fx);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(brief_path(&fx, "reviewer").exists());
    // A receipt that cannot be read makes the reviewer's brief fail.
    let bad = fx.project().receipts_dir().join("rc-99999.toml");
    fs::create_dir_all(&bad).unwrap();
    let o = fx.bf(&["report", "U-1", "--result", "fixed"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stderr.contains("could not be written")
            && o.stderr.contains("bf brief U-1 --role reviewer"),
        "{}",
        o.all()
    );
    assert!(!brief_path(&fx, "reviewer").exists());
    fs::remove_dir(&bad).unwrap();
    let st = fx.must(&["status", "--json"]).json();
    let u = st["units"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == "U-1")
        .unwrap()
        .clone();
    assert_eq!(u["state"], "review", "{u}");
}

#[test]
fn a_file_put_at_the_briefs_path_by_another_hand_does_not_count() {
    let fx = started();
    fx.must(&["report", "U-1", "--result", "built"]);
    report_findings(&fx);
    // The reviewer's brief of the second round cannot be written; a hand puts a file there.
    let bad = fx.project().receipts_dir().join("rc-99999.toml");
    fs::create_dir_all(&bad).unwrap();
    fx.must(&["report", "U-1", "--result", "fixed"]);
    fs::remove_dir(&bad).unwrap();
    fs::write(brief_path(&fx, "reviewer"), "# Brief: U-1 as reviewer\n").unwrap();
    let o = fx.bf(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("bf brief U-1 --role reviewer"), "{}", o.stderr);
    fx.must(&["brief", "U-1", "--role", "reviewer"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
}

mod ck {
    use super::*;
    use common::fixfx::*;
    use std::path::Path;

    const CK_FINDING: &str = r#"[{"title":"Spelling","severity":"medium","where":"src/a.txt:1","action":"Fix it"}]"#;

    fn k_brief(fx: &Fx) -> PathBuf {
        fx.project().briefs_dir().join("K-1-reviewer.md")
    }

    fn reviewer(fx: &Fx, k: &Path, result: &str, body: &str) -> Out {
        let t = fix_token(fx, "reviewer");
        let mut a = vec!["report", "K-1", "--role", "reviewer", "--result", result, "--token", &t];
        if !body.is_empty() {
            a.extend(["--findings", "-"]);
        }
        fx.bf_stdin(k, &a, body)
    }

    fn refused_naming_brief(o: &Out) {
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains("bf brief K-1 --role reviewer"), "{}", o.stderr);
    }

    /// R-50 for the reviewer of a checkpoint fix: refused while the engine has not written the brief of the
    /// piece now open (none yet, or only the earlier round's), and a file put at the path does not count.
    #[test]
    fn a_fix_reviewers_report_is_refused_until_the_engine_wrote_its_brief() {
        let fx = landed();
        let k = open_fix(&fx);
        change(&k, false);
        // The report is cut after its event: the engine never wrote the reviewer's brief.
        let t = fix_token(&fx, "builder");
        let cut = fix_report(&fx, &k, "built", "builder", &t, &[("BF_CRASH_AT", "fix-report-after-event")]);
        assert_eq!(cut.code, 137, "{}", cut.all());
        assert!(!k_brief(&fx).exists());
        fs::write(k_brief(&fx), "# Brief: K-1 as reviewer\n").unwrap();
        refused_naming_brief(&reviewer(&fx, &k, "built", ""));
        refused_naming_brief(&reviewer(&fx, &k, "findings", CK_FINDING));
        fx.must(&["brief", "K-1", "--role", "reviewer"]);
        let o = reviewer(&fx, &k, "findings", CK_FINDING);
        assert_eq!(o.code, 0, "{}", o.all());
        // Second round: the brief of the new piece is missing though the first round's event stands.
        fs::write(k.join("src/a.txt"), "fixed again\n").unwrap();
        git(&k, &["add", "-A"]);
        git(&k, &["commit", "-q", "-m", "fix again"]);
        let t = fix_token(&fx, "builder");
        let cut = fix_report(&fx, &k, "built", "builder", &t, &[("BF_CRASH_AT", "fix-report-after-event")]);
        assert_eq!(cut.code, 137, "{}", cut.all());
        refused_naming_brief(&reviewer(&fx, &k, "built", ""));
        refused_naming_brief(&reviewer(&fx, &k, "findings", CK_FINDING));
    }
}

mod sync_ck {
    use super::*;
    use serde_json::Value;
    use std::path::Path;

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

    fn directive(fx: &Fx, action: &str) -> Value {
        let n = fx.must(&["next", "--json"]).json();
        let ds = n["directives"].as_array().unwrap();
        assert_eq!(ds[0]["action"], action, "{n}");
        ds[0].clone()
    }

    fn report(fx: &Fx, k: &Path, role: &str, result: &str, token: &str, body: &str, env: &[(&str, &str)]) -> Out {
        let mut a = vec!["report", "K-1", "--role", role, "--result", result, "--token", token];
        if !body.is_empty() {
            a.extend(["--findings", "-"]);
        }
        fx.bf_env(k, &a, body, env)
    }

    /// R-50 for the reviewer of a sync: refused while the engine has not written the brief, a file put at the
    /// path by another hand does not count, and the brief is written when the engine is asked.
    #[test]
    fn a_sync_reviewers_report_is_refused_until_the_engine_wrote_its_brief() {
        let fx = Fx::new();
        plan(&fx);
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
        fs::create_dir_all(fx.root.join("src")).unwrap();
        fs::write(fx.root.join("src/a.txt"), "from main\n").unwrap();
        git(&fx.root, &["add", "src/a.txt"]);
        git(&fx.root, &["commit", "-q", "-m", "work on main"]);
        fx.set_policy("tokens = false", "tokens = true");
        fx.human("Yes, bring main into the checkpoint, and let the agents sort out conflicts.");
        let o = fx.must(&["checkpoint", "sync", "K-1", "--local", "--quote", "bring main into the checkpoint", "--json"]).json();
        assert_eq!(o["sync_open"], true, "{o}");
        let k = fx.work("K-1");
        let d = directive(&fx, "resolve-sync");
        let token = d["token"].as_str().unwrap().to_string();
        fs::write(k.join("src/a.txt"), "from the unit\nfrom main\n").unwrap();
        git(&k, &["add", "src/a.txt"]);
        git(&k, &["commit", "-q", "--no-edit"]);
        let cut = report(&fx, &k, "builder", "built", &token, "", &[("BF_CRASH_AT", "sync-report-after-event")]);
        assert_eq!(cut.code, 137, "{}", cut.all());
        let brief = fx.project().briefs_dir().join("K-1-reviewer.md");
        let _ = fs::remove_file(&brief);
        fs::write(&brief, "# Brief: K-1 as reviewer\n").unwrap();
        let d = directive(&fx, "review-sync");
        let rt = d["token"].as_str().unwrap().to_string();
        for (result, body) in [
            ("built", ""),
            ("findings", r#"[{"title":"Spelling","severity":"medium","where":"src/a.txt:1","action":"Fix it"}]"#),
        ] {
            let o = report(&fx, &k, "reviewer", result, &rt, body, &[]);
            assert_eq!(o.code, 2, "{result}: {}", o.all());
            assert!(o.stderr.contains("bf brief K-1 --role reviewer"), "{}", o.stderr);
        }
        fx.must(&["brief", "K-1", "--role", "reviewer"]);
        let o = report(&fx, &k, "reviewer", "built", &rt, "", &[]);
        assert_eq!(o.code, 0, "{}", o.all());
    }
}

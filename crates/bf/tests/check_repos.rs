//! A command check record's `repos` field: where the check runs in a checkpoint whose units change
//! several repositories. Not set, it runs in the copy of each repository the checkpoint changes; a list
//! runs it in the named copies; `"checkpoint"` runs it once in the checkpoint's folder above the copies.

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};

fn put_all(fx: &Fx, recs: &[(&str, String)]) {
    for (k, t) in recs {
        let o = fx.put(k, t);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    fx.commit_all("records");
}

fn approve_plan(fx: &Fx) {
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
}

fn build(fx: &Fx, unit: &str, file: &str, check: &str) {
    let wc = PathBuf::from(
        fx.must(&["unit", "start", unit, "--json"]).json()["working_copy"]
            .as_str()
            .unwrap(),
    );
    fs::create_dir_all(wc.join(Path::new(file).parent().unwrap())).unwrap();
    fs::write(wc.join(file), format!("{unit}\n")).unwrap();
    fx.must_in(
        &wc,
        &["evidence", "run", check, "--unit", unit, "--", "test", "-f", file],
    );
    fx.must(&["report", unit, "--result", "built"]);
    fx.must(&["report", unit, "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", unit]);
}

/// The two-repository records: U-1 writes `src/a.txt` in `app`, U-2 writes `src/b.txt` in `api`, and K-1
/// lists the checkpoint checks given as (id, command, the `repos` line or nothing).
fn records(close: &[(&str, &str, &str)]) -> Vec<(&'static str, String)> {
    let mut v = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"Both\"\nacceptance=[\"both exist\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"App side\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\nrepo=\"app\"\ncheckpoint=\"K-1\"\n".to_string()),
        ("unit", "id=\"U-2\"\nkind=\"unit\"\ntitle=\"Api side\"\ndelivers=[\"R-1\"]\nfiles=[\"src/b.txt\"]\nrepo=\"api\"\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"a\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"b\"\nhow=\"command\"\ncommand=\"test -f src/b.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-2\"\n".to_string()),
    ];
    for (id, cmd, repos) in close {
        v.push((
            "check",
            format!("id=\"{id}\"\nkind=\"check\"\ntitle=\"close\"\nhow=\"command\"\ncommand=\"{cmd}\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n{repos}"),
        ));
    }
    let ids: Vec<String> = close.iter().map(|c| format!("\"{}\"", c.0)).collect();
    v.push((
        "checkpoint",
        format!("id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"Both\"\nafter=[\"U-1\",\"U-2\"]\nproves=[\"R-1\"]\nchecks=[{}]\n", ids.join(",")),
    ));
    v
}

/// A two-repository workspace with both units landed in K-1.
fn built(close: &[(&str, &str, &str)]) -> Fx {
    let fx = Fx::workspace(&["app", "api"]);
    put_all(&fx, &records(close));
    approve_plan(&fx);
    fx.must(&["plan", "check"]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    build(&fx, "U-1", "src/a.txt", "X-1");
    build(&fx, "U-2", "src/b.txt", "X-2");
    let kdir = fx.work("K-1");
    assert!(kdir.join("app/src/a.txt").exists() && kdir.join("api/src/b.txt").exists());
    fx
}

/// `bf evidence run <check> --json -- <cmd>` in the checkpoint's folder: the exit code and the receipt.
fn run_close(fx: &Fx, check: &str, cmd: &[&str]) -> (i32, serde_json::Value) {
    let mut a = vec!["evidence", "run", check, "--json", "--"];
    a.extend_from_slice(cmd);
    let o = fx.bf_in(&fx.work("K-1"), &a);
    let v = serde_json::from_str(o.stdout.trim())
        .unwrap_or_else(|_| panic!("no receipt printed:\n{}", o.all()));
    (o.code, v)
}

fn folders(v: &serde_json::Value) -> Vec<String> {
    v["folders"]
        .as_array()
        .unwrap_or_else(|| panic!("no folders in {v}"))
        .iter()
        .map(|f| f.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_check_with_no_repos_runs_in_each_changed_repository_and_needs_every_run_to_pass() {
    // `ls src` passes in each repository's copy and fails in the checkpoint's folder, which holds app/ and api/.
    let fx = built(&[("X-3", "ls src", ""), ("X-4", "test -f src/a.txt", "")]);
    let (code, v) = run_close(&fx, "X-3", &["ls", "src"]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["exit"], 0, "{v}");
    let f = folders(&v);
    assert_eq!(f.len(), 2, "{v}");
    assert!(f.iter().any(|x| x.ends_with("K-1/app")) && f.iter().any(|x| x.ends_with("K-1/api")), "{v}");
    assert_eq!(v["runs"].as_array().map(|r| r.len()), Some(2), "{v}");
    // Each folder run has its own receipt, with the folder recorded.
    for id in v["runs"].as_array().unwrap() {
        let id = id.as_str().unwrap();
        let rc = fs::read_to_string(fx.project().receipts_dir().join(format!("{id}.toml"))).unwrap();
        assert!(rc.contains("K-1/app") || rc.contains("K-1/api"), "{rc}");
    }
    // `src/a.txt` exists only in app: the run in api fails, so the check fails.
    let (code, v) = run_close(&fx, "X-4", &["test", "-f", "src/a.txt"]);
    assert_ne!(code, 0, "{v}");
    assert_ne!(v["exit"], 0, "{v}");
    assert_eq!(folders(&v).len(), 2, "{v}");
    let out = fx.bf(&["evidence", "verify", "--checkpoint", "K-1"]);
    assert_ne!(out.code, 0, "{}", out.all());
}

#[test]
fn a_check_runs_only_in_the_repositories_it_names() {
    // `src/b.txt` exists only in api, so the check passes when it runs there and nowhere else.
    let fx = built(&[("X-3", "test -f src/b.txt", "repos=[\"api\"]\n")]);
    let (code, v) = run_close(&fx, "X-3", &["test", "-f", "src/b.txt"]);
    assert_eq!(code, 0, "{v}");
    let f = folders(&v);
    assert_eq!(f.len(), 1, "{v}");
    assert!(f[0].ends_with("K-1/api"), "{v}");
}

#[test]
fn a_check_with_repos_checkpoint_runs_once_in_the_checkpoints_folder() {
    let fx = built(&[(
        "X-3",
        "ls app/src/a.txt api/src/b.txt",
        "repos=\"checkpoint\"\n",
    )]);
    let (code, v) = run_close(&fx, "X-3", &["ls", "app/src/a.txt", "api/src/b.txt"]);
    assert_eq!(code, 0, "{v}");
    assert!(v.get("runs").is_none() && v.get("folders").is_none(), "{v}");
    assert!(v["folder"].as_str().unwrap().ends_with("K-1"), "{v}");
    let out = fx.bf(&["evidence", "verify", "--checkpoint", "K-1"]);
    assert_eq!(out.code, 0, "{}", out.all());
}

#[test]
fn a_repository_name_that_is_not_the_checkpoints_is_a_plan_problem() {
    let fx = Fx::workspace(&["app", "api"]);
    put_all(&fx, &records(&[("X-3", "ls src", "repos=[\"web\"]\n")]));
    let o = fx.refused(&["plan", "check"]);
    assert!(
        o.stderr.contains("X-3 names repository `web`")
            && o.stderr.contains("not among the repositories of K-1"),
        "{}",
        o.stderr
    );
    // A form the engine does not know is refused when the record is put.
    let o = fx.put("check", "id=\"X-9\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"true\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nrepos=\"everywhere\"\n");
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("`repos`"), "{}", o.all());
}

#[test]
fn the_close_suite_rule_matches_a_plain_suite_by_command_and_repository() {
    let fx = Fx::workspace(&["app", "api"]);
    fx.set_policy("list = []", "list = [{ name = \"suite\", command = \"ls src\" }]");
    let mut recs = records(&[("X-3", "ls src", "")]);
    // U-1 runs its own tests in the suite's place, so the suite must run at the close in `app`.
    recs[1].1.push_str("tests=\"true\"\n");
    put_all(&fx, &recs);
    let dir = fx.project().records_dir();
    let problems = |cmd: &str, repos: &str| {
        fs::write(
            dir.join("X-3.toml"),
            format!("id=\"X-3\"\nkind=\"check\"\ntitle=\"close\"\nhow=\"command\"\ncommand=\"{cmd}\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n{repos}"),
        )
        .unwrap();
        fx.bf(&["plan", "check"]).all()
    };
    let missing = "lists no check that runs the suite (ls src) in repository `app`";
    // The plain suite command with the default `repos` runs in every changed repository, `app` among them.
    let text = problems("ls src", "");
    assert!(!text.contains("lists no check that runs the suite"), "{text}");
    // Named for the other repository only, or run once in the checkpoint's folder, it does not run in `app`.
    let text = problems("ls src", "repos=[\"api\"]\n");
    assert!(text.contains(missing), "{text}");
    let text = problems("ls src", "repos=\"checkpoint\"\n");
    assert!(text.contains(missing), "{text}");
    // No close check runs the suite's command at all.
    let text = problems("test -d src", "");
    assert!(text.contains(missing), "{text}");
}

/// A checkpoint fix runs the checkpoint's own checks in the repository copy each check names (a check
/// that names `app` runs in `K-1/app` and never in `K-1/api`, where a plain command would fail), and
/// the fix goes to review once the check passes there.
#[test]
fn a_checkpoint_fix_runs_a_repository_check_in_that_repositorys_copy() {
    // `src/a.txt` holds `fixed` only after the fix, and exists only in `app`.
    let cmd = "grep -q fixed src/a.txt";
    let fx = built(&[("X-3", cmd, "repos=[\"app\"]\n")]);
    let kdir = fx.work("K-1");
    // The check fails in `app`'s copy: a fix opens.
    let (code, v) = run_close(&fx, "X-3", &["grep", "-q", "fixed", "src/a.txt"]);
    assert_ne!(code, 0, "{v}");
    assert_eq!(folders(&v).len(), 1, "{v}");
    let n = fx.must(&["next", "--json"]).json();
    assert!(n.to_string().contains("fix-checkpoint"), "{n}");
    // The fix is made in `app`'s copy and committed there.
    let app = kdir.join("app");
    fs::write(app.join("src/a.txt"), "fixed\n").unwrap();
    git(&app, &["add", "-A"]);
    git(&app, &["commit", "-q", "-m", "fix"]);
    let o = fx.bf_in(
        &kdir,
        &["report", "K-1", "--role", "builder", "--result", "built", "--json"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["phase"], "review", "{}", o.all());
    // The report ran the check in `app`'s copy, with a passing receipt, and nowhere else.
    let runs: Vec<String> = bf::evidence::load_receipts(&fx.project())
        .unwrap()
        .into_iter()
        .filter(|r| r.check() == "X-3" && r.passes())
        .map(|r| r.v.to_string())
        .collect();
    assert!(runs.iter().any(|r| r.contains("K-1/app")), "{runs:?}");
    assert!(!runs.iter().any(|r| r.contains("K-1/api")), "{runs:?}");
}

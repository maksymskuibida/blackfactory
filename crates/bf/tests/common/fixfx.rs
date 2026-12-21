#![allow(dead_code)]
//! A checkpoint whose unit landed, with a lint every unit must pass, ready for a fix (R-34, R-35, R-50). A fix reruns only the checkpoint's check, not the lint.

use super::*;

pub const LINT: &str = "test ! -f src/bad.txt";

/// The plan, the run and the landed unit; role tokens on and a lint in the project's list.
pub fn landed() -> Fx {
    let fx = Fx::new();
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
    fx.set_policy("tokens = false", "tokens = true");
    fx.set_policy(
        "list = []",
        &format!("list = [{{ name = \"lint\", command = \"{LINT}\" }}]"),
    );
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    fx.must(&["run", "start"]);
    fx.must(&["checks", "wave", "propose", "none"]);
    fx.human("No wave checks for this run.");
    fx.must(&["checks", "wave", "set", "--quote", "No wave checks"]);
    fx.must(&["checks", "unit", "propose", "project"]);
    fx.human("Use the project's list.");
    fx.must(&["checks", "unit", "set", "--quote", "Use the project's list"]);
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
    lint_in(&fx, &wc, Some("U-1"));
    let t = fx.take_token("U-1", "builder");
    fx.must(&["report", "U-1", "--result", "built", "--token", &t]);
    let t = fx.take_token("U-1", "reviewer");
    fx.must(&[
        "report", "U-1", "--result", "built", "--role", "reviewer", "--token", &t,
    ]);
    fx.must(&["unit", "land", "U-1"]);
    fx
}

/// The lint through the engine, in `dir`.
pub fn lint_in(fx: &Fx, dir: &Path, unit: Option<&str>) -> Out {
    let mut a = vec![
        "evidence",
        "run",
        "attached:lint",
        "--unit",
        unit.unwrap_or("U-1"),
    ];
    a.extend(["--", "test", "!", "-f", "src/bad.txt"]);
    fx.must_in(dir, &a)
}

/// The checkpoint's check fails in its working copy and a fix opens; returns the working copy.
pub fn open_fix(fx: &Fx) -> PathBuf {
    let k = fx.work("K-1");
    let o = fx.bf_in(
        &k,
        &[
            "evidence",
            "run",
            "X-2",
            "--",
            "grep",
            "-q",
            "fixed",
            "src/a.txt",
        ],
    );
    let n = fx.must(&["next", "--json"]).json();
    assert!(n.to_string().contains("fix-checkpoint"), "{}\n{n}", o.all());
    k
}

/// The builder's change, committed: `src/a.txt` now says `fixed`, and `src/bad.txt` exists when asked.
pub fn change(k: &Path, with_bad: bool) {
    fs::write(k.join("src/a.txt"), "fixed\n").unwrap();
    if with_bad {
        fs::write(k.join("src/bad.txt"), "bad\n").unwrap();
    } else {
        let _ = fs::remove_file(k.join("src/bad.txt"));
    }
    git(k, &["add", "-A"]);
    git(k, &["commit", "-q", "-m", "fix"]);
}

pub fn fix_report(
    fx: &Fx,
    k: &Path,
    result: &str,
    role: &str,
    token: &str,
    env: &[(&str, &str)],
) -> Out {
    fx.bf_env(
        k,
        &[
            "report", "K-1", "--role", role, "--result", result, "--token", token, "--json",
        ],
        "",
        env,
    )
}

pub fn fix_token(fx: &Fx, role: &str) -> String {
    let n = fx.must(&["next", "--json"]).json();
    n["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["checkpoint"] == "K-1" && d["role"] == role)
        .unwrap_or_else(|| panic!("no {role} directive for K-1: {n}"))["token"]
        .as_str()
        .unwrap()
        .to_string()
}

pub fn receipts(fx: &Fx, check: &str) -> usize {
    bf::evidence::load_receipts(&fx.project())
        .unwrap()
        .into_iter()
        .filter(|r| r.check() == check)
        .count()
}

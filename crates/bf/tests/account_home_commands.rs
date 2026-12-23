//! A command asks the account database for the home folder once.

use crate::common;
use common::*;
use std::fs;
use std::path::Path;
use std::process::Command;

/// What the test build writes of its calls to the account database.
struct Stats {
    lookups: u64,
}

/// Run `bf` as its own process with the variables set on the command alone (never on this shared
/// test process) and read the stats the test build writes. `seam` is `BF_TEST_ACCOUNT_HOME`.
fn run_stats(
    dir: &Path,
    args: &[&str],
    seam: Option<&Path>,
    extra: &[(&str, &Path)],
) -> (std::process::Output, Stats) {
    let tmp = tempfile::tempdir().unwrap();
    let stats = tmp.path().join("stats.json");
    let mut c = Command::new(bin());
    c.args(args)
        .current_dir(dir)
        .env("BF_TEST_ACCOUNT_STATS", &stats)
        .env("HOME", tmp.path())
        .env_remove("BF_TEST_ACCOUNT_HOME")
        .env_remove("BF_STATE_HOME")
        .env_remove("XDG_STATE_HOME");
    if let Some(h) = seam {
        c.env("BF_TEST_ACCOUNT_HOME", h);
    }
    for (k, v) in extra {
        c.env(k, v);
    }
    let o = c.output().unwrap();
    let text = fs::read_to_string(&stats).unwrap_or_else(|e| {
        panic!(
            "no stats for {args:?} ({e}): {}",
            String::from_utf8_lossy(&o.stderr)
        )
    });
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let st = Stats {
        lookups: v["lookups"].as_u64().unwrap(),
    };
    (o, st)
}

/// Each command makes exactly one call to the account database, whatever its path: a version, a
/// refusal outside a project, a command inside a project and `bf doctor` (T-16, C-3).
#[test]
fn account_home_is_asked_once_for_each_command() {
    let fx = Fx::new();
    let outside = tempfile::tempdir().unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let state = fx.state_base.clone();
    let cases: [(&Path, &[&str]); 5] = [
        (outside.path(), &["--version"]),
        (outside.path(), &["--version", "--json"]),
        (outside.path(), &["status"]),
        (&fx.root, &["status"]),
        (&fx.root, &["doctor", "--json"]),
    ];
    for (dir, args) in cases {
        let (o, st) = run_stats(
            dir,
            args,
            Some(fixture.path()),
            &[("BF_STATE_HOME", &state)],
        );
        assert_eq!(
            st.lookups,
            1,
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    // A refusal is among them: `bf status` outside a project is refused.
    let (o, _) = run_stats(outside.path(), &["status"], Some(fixture.path()), &[]);
    assert!(!o.status.success());
}

/// The doctor of a test build names the state folder it checked: `.local/state/blackfactory` under
/// the home the test reads itself from the account database, and the line of the seam for the
/// human.
#[test]
fn a_test_build_doctor_names_the_state_folder_it_checked() {
    let fx = Fx::new();
    let fixture = tempfile::tempdir().unwrap();
    let env = [("BF_TEST_ACCOUNT_HOME", fixture.path().to_str().unwrap())];
    let o = fx.bf_env(&fx.root, &["doctor", "--json"], "", &env);
    let v = o.json();
    let real = bf::session::home::database_home().unwrap();
    assert_eq!(
        v["test_seam_checked_state_folder"],
        serde_json::json!(real
            .join(".local/state/blackfactory")
            .to_string_lossy()
            .into_owned()),
        "{}",
        o.all()
    );
    let o = fx.bf_env(&fx.root, &["doctor"], "", &env);
    let line = bf::strings::t("cli.doctor.test_seam_build", &[]);
    assert!(!line.is_empty());
    assert!(o.stdout.trim_end().ends_with(&line), "{}", o.all());
    // The engine's own checks are still printed, and the fixture home is not named.
    assert!(o.stdout.lines().count() > 1, "{}", o.all());
    assert!(!o.stdout.contains(&*fixture.path().to_string_lossy()));
}


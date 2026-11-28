//! U-8 (C-1, R-11, D-48, D-54, TH-10): the one door for every path of the engine.

mod common;
use common::*;
use std::fs;
use std::path::PathBuf;

use bf::store::layout::{self, check_intent, check_repo_name, check_session_id, check_space};

fn src_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rs_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn layout_paths_no_join_of_factory_or_dot_bf_outside_the_store() {
    let mut files = vec![];
    rs_files(&src_dir(), &mut files);
    let mut bad = vec![];
    for f in files {
        let rel = f
            .strip_prefix(src_dir())
            .unwrap()
            .to_string_lossy()
            .to_string();
        if rel == "store.rs" || rel.starts_with("store/") {
            continue;
        }
        let text = fs::read_to_string(&f).unwrap();
        for (n, l) in text.lines().enumerate() {
            let code = l.trim_start();
            if code.starts_with("//") {
                continue;
            }
            let builds = code.contains("join(")
                || code.contains("format!(")
                || code.contains("PathBuf::from(");
            let names_folder = ["\"factory\"", "\"factory/", "\".bf\"", "\".bf/"]
                .iter()
                .any(|w| code.contains(w));
            // A file of an intent reached through the workspace's flat folder names the wrong folder.
            let flat_join = [
                "idea.md",
                "checks.json",
                "wave.json",
                "records",
                "receipts",
                "evidence",
            ]
            .iter()
            .any(|f| {
                code.contains(&format!("factory().join(\"{f}\")"))
                    || code.contains(&format!("\"factory/{f}"))
            });
            if flat_join
                && !code.contains("rel ==")
                && !code.contains("`factory/")
            {
                bad.push(format!("{rel}:{}: {}", n + 1, l.trim()));
            }
            if builds && names_folder {
                bad.push(format!("{rel}:{}: {}", n + 1, l.trim()));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "joins outside the store:\n{}",
        bad.join("\n")
    );
}

#[test]
fn layout_paths_names_with_dots_slash_or_length_are_refused() {
    for bad in [
        "..",
        "a/b",
        "../x",
        &"a".repeat(41),
        "",
        "Upper",
        "1abc",
        "a-1",
        "ab-9x",
        "x y",
    ] {
        assert!(check_space(bad).is_err(), "space {bad}");
        assert!(check_intent("docs", bad).is_err(), "intent {bad}");
    }
    for ok in ["docs", "new-site", "abc-1", &"a".repeat(40)] {
        assert!(check_space(ok).is_ok(), "{ok}");
        assert!(check_intent("docs", ok).is_ok(), "{ok}");
    }
    assert!(check_session_id("..").is_err());
    assert!(check_session_id("a/b").is_err());
    assert!(check_session_id(&"a".repeat(65)).is_err());
    assert!(check_session_id(&"a".repeat(64)).is_ok());
    assert!(check_session_id("ab-12-CD").is_ok());
    for bad in ["..", "a/b", "", &"r".repeat(65)] {
        assert!(check_repo_name(bad).is_err(), "repo {bad}");
    }
    assert!(check_repo_name("code").is_ok());
}

#[test]
fn layout_paths_reserved_names_are_refused() {
    assert!(check_space("log").is_err());
    assert!(check_space("seen").is_err());
    assert!(check_intent("default", "first").is_err());
    assert!(check_intent("other", "first").is_ok());
    assert_eq!(layout::RESERVED_SPACES, ["log", "seen"]);
    assert_eq!(layout::RESERVED_DEFAULT_INTENTS, ["first"]);
}

#[test]
fn layout_paths_two_intents_get_roots_of_their_own() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    assert!(!a.layout.is_flat());
    assert_eq!(
        a.records_dir(),
        w.root.join("factory/spaces/default/intents/alpha/records")
    );
    assert_ne!(a.log_path(), b.log_path());
    assert_ne!(a.work_dir(), b.work_dir());
    assert_ne!(a.briefs_dir(), b.briefs_dir());
    assert_ne!(a.head_path(), b.head_path());
    assert_eq!(a.work_dir(), w.root.join(".bf/work/default/alpha"));
    assert_eq!(a.work_root(), b.work_root());
    assert!(a.work_dir().starts_with(a.work_root()));
}

#[test]
fn layout_paths_two_intents_start_the_same_unit_each_with_a_branch_and_a_working_copy_of_its_own() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let ra = bf::run::unit_start(&a, "U-1").unwrap();
    let rb = bf::run::unit_start(&b, "U-1").unwrap();
    assert_ne!(ra["branch"], rb["branch"]);
    assert_ne!(ra["working_copy"], rb["working_copy"]);
    assert_ne!(ra["base"], rb["base"]);
    for (p, r) in [(&a, &ra), (&b, &rb)] {
        assert_eq!(r["branch"], p.unit_branch("U-1").as_str());
        assert_eq!(r["base"], p.checkpoint_branch("K-1").as_str());
        let wc = PathBuf::from(r["working_copy"].as_str().unwrap());
        assert!(wc.join(".git").exists());
        assert_eq!(wc, p.work_dir().join("U-1"));
        assert!(p.work_dir().join("K-1").join(".git").exists());
        let branches = git(
            &w.root,
            &["branch", "--list", r["branch"].as_str().unwrap()],
        );
        assert!(!branches.trim().is_empty());
    }
    // Starting one intent's unit again touches nothing of the other's.
    let again = bf::run::unit_start(&a, "U-1").unwrap();
    assert_eq!(again["working_copy"], ra["working_copy"]);
    assert!(PathBuf::from(rb["working_copy"].as_str().unwrap())
        .join(".git")
        .exists());
}

#[test]
fn layout_paths_a_local_branch_of_the_checkpoint_that_the_intent_did_not_make_is_refused() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let cpb = a.checkpoint_branch("K-1");
    git(&w.root, &["branch", &cpb, "main"]);
    let e = bf::run::unit_start(&a, "U-1").unwrap_err();
    assert!(e.to_string().contains(&cpb), "{e}");
    assert!(!a.work_dir().join("K-1").exists());
    assert!(!a.work_dir().join("U-1").exists());
}

#[test]
fn layout_paths_a_checkpoint_held_before_its_branch_exists_does_not_make_a_foreign_branch_ours() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let cpb = a.checkpoint_branch("K-1");
    git(&w.root, &["branch", &cpb, "main"]);
    bf::events::append(&a, "checkpoint.hold", serde_json::json!({"checkpoint": "K-1"})).unwrap();
    let e = bf::run::unit_start(&a, "U-1").unwrap_err();
    assert!(e.to_string().contains(&cpb), "{e}");
    assert!(!a.work_dir().join("K-1").exists());
    assert!(!a.work_dir().join("U-1").exists());
}

#[test]
fn layout_paths_a_remote_branch_of_the_checkpoint_that_the_intent_did_not_make_is_refused() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let cpb = a.checkpoint_branch("K-1");
    let head = git(&w.root, &["rev-parse", "main"]);
    git(
        &w.root,
        &[
            "update-ref",
            &format!("refs/remotes/origin/{cpb}"),
            head.trim(),
        ],
    );
    let e = bf::run::unit_start(&a, "U-1").unwrap_err();
    assert!(e.to_string().contains(&cpb), "{e}");
    assert!(!a.work_dir().join("K-1").exists());
    assert!(!a.work_dir().join("U-1").exists());
}

#[test]
fn layout_paths_a_branch_of_the_unit_that_the_intent_did_not_make_is_refused_local_and_remote() {
    for remote in [false, true] {
        let w = TwoIntents::new();
        let a = w.project("default", "alpha");
        let ub = a.unit_branch("U-1");
        let head = git(&w.root, &["rev-parse", "main"]);
        if remote {
            git(
                &w.root,
                &[
                    "update-ref",
                    &format!("refs/remotes/origin/{ub}"),
                    head.trim(),
                ],
            );
        } else {
            git(&w.root, &["branch", &ub, "main"]);
        }
        let e = bf::run::unit_start(&a, "U-1").unwrap_err();
        assert!(e.to_string().contains(&ub), "remote {remote}: {e}");
        assert!(!a.work_dir().join("U-1").exists());
    }
}

#[test]
fn layout_paths_a_foreign_branch_is_refused_and_ours_is_not() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let br = a.unit_branch("U-9");
    assert!(layout::refuse_foreign_branch(&w.root, &br, false).is_ok());
    git(&w.root, &["branch", &br]);
    let e = layout::refuse_foreign_branch(&w.root, &br, false).unwrap_err();
    assert!(e.to_string().contains(&br));
    assert!(layout::refuse_foreign_branch(&w.root, &br, true).is_ok());
    // A failure of git is an error, never "not taken".
    let nowhere = w.root.join("no-such-folder");
    assert!(layout::branch_taken(&nowhere, &br).is_err());
}

#[test]
fn layout_paths_a_workspace_with_no_flat_intent_and_none_chosen_builds_no_intent_path() {
    let w = TwoIntents::new();
    assert!(bf::store::Project::discover(&w.root).is_err());
    let l = layout::Layout::new(w.root.clone());
    assert!(!l.has_intent());
    let chosen = bf::store::Project::discover_in(&w.root, "default", "alpha").unwrap();
    assert!(chosen.layout.has_intent());
    // Nothing in the folder of intents is taken for an intent unless its name follows the rule.
    fs::create_dir_all(w.root.join("factory/spaces/default/intents/records")).unwrap();
    fs::create_dir_all(w.root.join("factory/spaces/default/intents/Bad Name")).unwrap();
    let names: Vec<String> = layout::intents_of(&w.root)
        .into_iter()
        .map(|(_, i)| i)
        .collect();
    assert!(!names.contains(&"Bad Name".to_string()));
}

#[test]
fn layout_paths_the_flat_first_intent_keeps_today_paths() {
    let fx = Fx::new();
    let p = fx.project();
    assert!(p.layout.is_flat());
    assert_eq!(p.intent(), "first");
    assert_eq!(p.space(), "default");
    assert_eq!(p.records_dir(), fx.root.join("factory/records"));
    assert_eq!(p.log_path(), fx.root.join("factory/log/events.jsonl"));
    assert_eq!(p.work_dir(), fx.root.join(".bf/work"));
    assert_eq!(p.briefs_dir(), fx.root.join(".bf/briefs"));
    assert_eq!(p.unit_branch("U-1"), "bf/U-1");
    assert_eq!(p.checkpoint_branch("K-1"), "bf/K-1");
    assert_eq!(p.head_path(), p.state_dir().join("head.json"));
}

#[test]
fn layout_paths_missing_reads_as_empty_and_creates_nothing() {
    let w = TwoIntents::new();
    let gone = w.root.join("factory/spaces/nothing/rules");
    assert!(layout::list_names(&gone).unwrap().is_empty());
    assert_eq!(layout::read_or_empty(&gone.join("x.md")).unwrap(), "");
    assert!(layout::read_known(&gone.join("x.md"), false)
        .unwrap()
        .is_none());
    assert!(layout::read_known(&gone.join("x.md"), true).is_err());
    assert!(!w.root.join("factory/spaces/nothing").exists());
}

#[test]
fn layout_paths_state_base_never_reads_home() {
    let w = TwoIntents::new();
    let p = w.project("default", "alpha");
    // `state_base` is the test's own override; the resolver itself reads only the two variables and
    // the account's home, which the source test of U-7 holds.
    assert!(p.state_dir().starts_with(&w.state_base));
    let text = fs::read_to_string(src_dir().join("store/layout.rs")).unwrap();
    assert!(!text.contains("\"HOME\""));
}

#[test]
fn layout_paths_the_report_mark_of_one_intent_is_not_seen_by_another_with_the_same_number() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let next_b = bf::run::next(&b).unwrap();
    let ids = |v: &serde_json::Value| -> Vec<String> {
        v["directives"]
            .as_array()
            .map(|d| {
                d.iter()
                    .filter_map(|x| x["unit"].as_str().or(x["checkpoint"].as_str()))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let before = ids(&next_b);
    assert!(!before.is_empty(), "{next_b}");
    // Hold the taking mark of every unit and checkpoint of intent alpha.
    let _held: Vec<_> = before
        .iter()
        .map(|id| bf::lock::taking(&a, id).unwrap().expect("taken"))
        .collect();
    for id in &before {
        assert!(bf::lock::taking_open(&a, id).is_some());
        assert!(bf::lock::taking_open(&b, id).is_none(), "{id}");
    }
    let after = bf::run::next(&b).unwrap();
    assert_eq!(ids(&after), before);
    let st = bf::run::status(&b).unwrap();
    assert!(
        st["report_taken"].as_array().map(|x| x.is_empty()).unwrap_or(true),
        "{st}"
    );
    // The unit report lock is of the intent too: both can be held at once.
    let _la = bf::lock::unit_report(&a, "U-1").unwrap();
    let _lb = bf::lock::unit_report(&b, "U-1").unwrap();
}

#[test]
fn layout_paths_a_start_cut_between_the_checkpoint_branch_and_its_working_copy_goes_on() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let cut = w.bf_env(
        &["--space", "default", "--intent", "alpha", "unit", "start", "U-1"],
        &[("BF_CRASH_AT", "checkpoint-branch-before-worktree")],
    );
    assert_eq!(cut.code, 137, "{}", cut.all());
    let cpb = a.checkpoint_branch("K-1");
    assert!(layout::branch_taken(&w.root, &cpb).unwrap());
    assert!(!a.work_dir().join("K-1").join(".git").exists());
    let r = bf::run::unit_start(&a, "U-1").unwrap();
    assert_eq!(r["base"], cpb.as_str());
    assert!(a.work_dir().join("K-1").join(".git").exists());
}

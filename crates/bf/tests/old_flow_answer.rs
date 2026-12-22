//! The engine has one flow. A word of the old flow answers one sentence, from one place, in the engine as it is
//! shipped; a test build runs the old flow only while `BF_TEST_OLD_FLOW` is not `0`, and the release build has
//! no way to turn it on.

mod common;
use common::*;
use std::fs;
use std::path::Path;
use std::process::Command;

/// A call of each word of the old flow, with the sub-words that make it a call.
const OLD_CALLS: &[&[&str]] = &[
    &["unit", "start", "U-1"],
    &["unit", "land", "U-1"],
    &["unit"],
    &["checkpoint", "close"],
    &["amend", "open"],
    &["plan", "check"],
    &["review", "token", "design"],
    &["brief"],
    &["report", "U-1"],
    &["run", "start"],
    &["checks", "list"],
    &["legal", "list"],
    &["preset", "list"],
    &["uiux", "coverage"],
    &["mockup", "check"],
    &["map", "stale"],
    &["stuck"],
    &["repair", "copy", "K-1"],
    &["hand-in"],
    &["cost"],
    &["knowledge", "show"],
    &["rules", "list"],
    &["ask"],
    &["answer"],
    &["questions"],
    &["record", "list"],
    &["id", "new"],
    &["clean"],
    &["test-mode", "grant"],
    &["gate", "status"],
    &["gate", "reject", "x"],
    &["ledger", "check"],
    &["ledger", "impact"],
    &["roles", "token"],
    &["roles", "list"],
];

/// Every file under a folder with its size, to show that a call changed nothing.
fn tree(dir: &Path) -> Vec<(String, u64)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, u64)>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else if let Ok(md) = e.metadata() {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
                out.push((rel, md.len()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn sentence() -> String {
    bf::strings::t("flow.old_command.because", &[])
}

#[test]
fn every_word_of_the_old_flow_answers_one_sentence_and_changes_nothing() {
    let fx = Fx::tiny_project().new_flow();
    let before = tree(&fx.root);
    for call in OLD_CALLS {
        let o = fx.bf(call);
        let err = o.stderr.clone();
        assert_eq!(o.code, 2, "{call:?}: {err}");
        assert!(err.contains(&sentence()), "{call:?}: {err}");
        assert!(err.contains(call[0]), "{call:?}: {err}");
        assert_four_parts(&err);
    }
    assert_eq!(tree(&fx.root), before, "an old word changed the project");
}

#[test]
fn the_old_flow_still_serves_its_words_while_the_test_build_has_it_on() {
    let fx = Fx::tiny_project();
    let o = fx.bf(&["ledger", "check"]);
    assert!(!o.stderr.clone().contains(&sentence()), "{}", o.stderr.clone());
}

#[test]
fn the_sentence_is_said_in_one_place() {
    let mut found = Vec::new();
    fn walk(dir: &Path, found: &mut Vec<String>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, found);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = fs::read_to_string(&p).unwrap();
                if text.contains("flow.old_command") {
                    found.push(p.to_string_lossy().into_owned());
                }
            }
        }
    }
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].ends_with("cli/table.rs"), "{found:?}");
}

#[test]
fn the_help_of_the_one_flow_names_the_new_words_and_none_of_the_old_flow() {
    let fx = Fx::tiny_project().new_flow();
    let o = fx.bf(&["help"]);
    assert_eq!(o.code, 0);
    let text = o.stdout.clone();
    for w in [
        "word", "gate open", "verdict", "decision add", "verify start", "cleanup", "hooks add", "oldrun",
    ] {
        assert!(text.contains(w), "the help does not name `{w}`: {text}");
    }
    for w in ["unit start", "checkpoint", "amend", "plan check", "test-mode", "review token"] {
        assert!(!text.contains(w), "the help names `{w}`: {text}");
    }
}

#[test]
fn an_approval_with_the_simulated_flag_counts_for_nothing() {
    let fx = Fx::tiny_project().new_flow();
    let before = tree(&fx.root);
    let o = fx.bf(&["gate", "approve", "design", "--simulated"]);
    assert_ne!(o.code, 0, "{}", o.stdout.clone());
    assert_eq!(tree(&fx.root), before);
}

/// The release artifact answers every old word with the sentence and has no way into the old flow: the
/// variable that turns it on is not in the binary, and a set variable changes nothing. The CI job sets
/// `BF_RELEASE_ARTIFACT`; with no `CI` variable the test says so and stops.
#[test]
fn the_release_artifact_has_no_old_flow() {
    let Some(path) = std::env::var_os("BF_RELEASE_ARTIFACT") else {
        assert!(
            std::env::var_os("CI").is_none(),
            "CI gave no BF_RELEASE_ARTIFACT: the release test would check nothing"
        );
        eprintln!("no BF_RELEASE_ARTIFACT and no CI: no release artifact to test");
        return;
    };
    let home = tempfile::tempdir().unwrap();
    let bytes = fs::read(&path).unwrap();
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    assert!(!has(b"BF_TEST_OLD_FLOW"), "the release binary names the variable of the seam");
    for call in OLD_CALLS {
        // The variable is set to one, and the old flow stays off.
        let o = Command::new(&path)
            .args(*call)
            .current_dir(home.path())
            .env("BF_TEST_ACCOUNT_HOME", home.path())
            .env("BF_TEST_OLD_FLOW", "1")
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&o.stderr).to_string();
        assert_eq!(o.status.code(), Some(2), "{call:?}: {err}");
        assert!(err.contains(&sentence()), "{call:?}: {err}");
    }
}

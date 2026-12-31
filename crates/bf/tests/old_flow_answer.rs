//! The engine has one flow. A word of the old flow answers one sentence, from one place.

use crate::common;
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
    &["evidence", "run", "X-1", "--", "ls"],
    &["knowledge", "show"],
    &["rules", "list"],
    &["ask"],
    &["answer"],
    &["questions"],
    &["record", "get", "R-1"],
    &["record", "put", "requirement"],
    &["id", "new"],
    &["clean"],
    &["test-mode", "grant"],
    &["gate", "status"],
    &["gate", "reject", "x"],
    &["ledger", "check"],
    &["ledger", "impact"],
    &["roles", "token"],
    &["roles", "list"],
    &["roles", "claim"],
    &["view", "index"],
    &["render", "index"],
    // They moved a run of the old flow to a new intent.
    &["oldrun", "list"],
    &["oldrun", "start", "default/old", "--to", "x"],
    &["oldrun", "done", "default/old"],
    &["oldrun"],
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

/// The sentence as said for a call: it names the command's first two words.
fn sentence(call: &[&str]) -> String {
    let words: Vec<&str> = call.iter().copied().filter(|w| !w.starts_with('-')).take(2).collect();
    bf::strings::t("flow.old_command", &[("command", &words.join(" "))])
}

#[test]
fn every_word_of_the_old_flow_answers_one_sentence_and_changes_nothing() {
    let fx = Fx::new();
    let before = tree(&fx.root);
    for call in OLD_CALLS {
        let o = fx.bf(call);
        let err = o.stderr.clone();
        assert_eq!(o.code, 2, "{call:?}: {err}");
        assert_eq!(err.trim_end(), sentence(call), "{call:?}: one plain line and nothing else");
    }
    assert_eq!(tree(&fx.root), before, "an old word changed the project");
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
    let fx = Fx::new();
    let o = fx.bf(&["help"]);
    assert_eq!(o.code, 0);
    let text = o.stdout.clone();
    for w in [
        "word", "gate open", "verdict", "decision add", "verify start", "cleanup", "hooks add",
    ] {
        assert!(text.contains(w), "the help does not name `{w}`: {text}");
    }
    for w in ["unit start", "checkpoint", "amend", "plan check", "test-mode", "review token", "oldrun"] {
        assert!(!text.contains(w), "the help names `{w}`: {text}");
    }
}

#[test]
fn help_after_a_command_prints_the_forms_of_that_command_and_runs_nothing() {
    let fx = Fx::new();
    let help = |args: &[&str]| {
        let o = fx.bf(args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        o.stdout
    };
    let one = help(&["intent", "new", "--help"]);
    assert!(one.starts_with("bf intent new NAME --quote"), "{one}");
    assert!(!one.contains("bf intent list") && !one.contains("Gates:"), "{one}");
    assert_eq!(help(&["intent", "new", "alpha", "--quote", "x", "--help"]), one);
    assert_eq!(help(&["help", "intent", "new"]), one);
    let all = help(&["intent", "--help"]);
    assert!(all.contains(one.trim_end()) && all.contains("bf intent list"), "{all}");
    assert_eq!(help(&["--help"]), help(&["help"]));
    assert!(!help(&["intent", "list"]).contains("alpha"));
    // A word that is served only with a sub-command has its help all the same, and a word that is gone has none.
    for word in ["gate", "ledger", "policy"] {
        for ask in ["--help", "-h"] {
            let text = help(&[word, ask]);
            assert!(text.starts_with(&format!("bf {word}")), "{word} {ask}: {text}");
        }
    }
    assert_eq!(fx.bf(&["gate"]).code, 2);
    assert_eq!(fx.bf(&["unit", "--help"]).code, 2);
}

/// A gate that is open, linked and waits for the human, tried with `--simulated` by the program `exe`: with no
/// words, with words nobody wrote, and in a line that also says it is a run. No approval lands in the log.
fn no_simulated_approval(exe: &Path) {
    let fx = Fx::light_intent();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(
        p.records_dir().join("design.md"),
        "# Design\n\n## Requirements\n\n- N-1 | promise | The page loads in a second.\n",
    )
    .unwrap();
    for args in [
        &["gate", "open", "plan", "--kind", "design"][..],
        &["page", "set", "gate-plan", "https://example.com/pages/plan"],
    ] {
        let o = fx.bf(args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
    }
    let lines = || bf::events::load_log(&fx.project()).unwrap().events.len();
    let before = lines();
    for args in [
        &["gate", "approve", "plan", "--simulated"][..],
        &["gate", "approve", "plan", "--simulated", "--quote", "I approve the page"],
        &["gate", "approve", "plan", "--simulated", "--run", "run-1"],
        &["word", "--gate", "plan", "--simulated"],
    ] {
        let o = hermetic(Command::new(exe))
            .args(args)
            .current_dir(&fx.root)
            .env("BF_STATE_HOME", &fx.state_base)
            .output()
            .unwrap();
        assert!(!o.status.success(), "{args:?} ended well");
        assert_eq!(lines(), before, "{args:?} wrote to the log");
    }
    // The gate was ready for a word: the human's own approves it.
    assert_eq!(fx.human("Yes, I approve the page.").code, 0);
    let o = fx.bf(&["gate", "approve", "plan", "--quote", "I approve the page"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn an_approval_with_the_simulated_flag_counts_for_nothing() {
    no_simulated_approval(Path::new(bin()));
}

#[test]
fn the_release_artifact_takes_no_simulated_approval() {
    let Some(path) = std::env::var_os("BF_RELEASE_ARTIFACT") else {
        assert!(
            std::env::var_os("CI").is_none(),
            "CI gave no BF_RELEASE_ARTIFACT: the release test would check nothing"
        );
        eprintln!("no BF_RELEASE_ARTIFACT and no CI: no release artifact to test");
        return;
    };
    no_simulated_approval(Path::new(&path));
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
        assert_eq!(err.trim_end(), sentence(call), "{call:?}");
    }
}

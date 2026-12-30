//! An install changes `.claude/`, which in a project folder is part of what a verification saw. The installer says
//! so before it changes anything, while a final gate waits for its yes or a verification is under way.

use crate::common;
use crate::verify_final::{approve, records, verified, who};
use bf::flowcmd::gate;
use bf::flowcmd::word::{self, WordIn};
use bf::statecache::Cx;
use bf::verify::start::start;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const DESIGN: &str = "# Design\n\n## Requirements\n\n- N-1 | promise | The page loads in a second.\n";
const PASS: &str = "- N-1 | pass | It loads.\n  steps: Opened it.\n";

/// A stand-in for the release binary: it says that it is no test build, and is the engine for everything else.
pub fn release_like(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let file = dir.join("bf");
    let script = format!(
        "#!/bin/sh\nif [ \"$1 $2\" = '--version --json' ]; then exec '{}'; fi\nexec '{}' \"$@\"\n",
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/standin_bf_release.sh")
            .display(),
        bin()
    );
    fs::write(&file, script).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    file
}

/// Install into the fixture and give all that was said, both streams in the order they were written.
fn install(fx: &Fx) -> String {
    let tools = tempfile::tempdir().unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/install.sh");
    let mut c = hermetic(Command::new("bash"));
    c.arg("-c")
        .arg("exec bash \"$0\" \"$1\" 2>&1")
        .arg(script)
        .arg(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env("BF_INSTALL_BIN", release_like(tools.path()))
        .stdin(Stdio::null());
    let o = c.output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(o.status.success(), "{said}");
    said
}

/// A project with an approved design and a passing verification.
pub fn ready() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, PASS);
    fx
}

/// Neither warning was said.
fn silent(said: &str) {
    assert!(!said.contains("warning: the final gate"), "{said}");
    assert!(!said.contains("warning: the verification"), "{said}");
}

/// The warning stands before the first line of a change.
fn before_any_change(said: &str, warning: &str) {
    let at = said.find(warning).unwrap_or_else(|| panic!("{said}"));
    let first = said.find("created    ").unwrap_or_else(|| panic!("{said}"));
    assert!(at < first, "{said}");
}

#[test]
fn an_open_final_gate_is_named_before_anything_is_changed_and_again_at_the_end() {
    let fx = ready();
    gate::open(&mut Cx::new(&fx.project()), "done", "final", None).unwrap();
    let said = install(&fx);
    before_any_change(&said, "warning: the final gate done is open");
    // A gate that a later commit made stale looks the same from here, and an install of the same version
    // changes nothing: the words hold in both cases.
    assert!(said.contains("this install can change .claude/"), "{said}");
    assert!(said.contains("To keep the gate, if it still counts, put .claude/ back"), "{said}");
    let warning = "warning: the final gate done is open";
    assert_eq!(said.matches(warning).count(), 2, "{said}");
    let last = said.rfind(warning).unwrap();
    assert!(said.rfind("created    ").unwrap() < last, "{said}");
    assert!(said.contains("commit, verify again and open the gate again"), "{said}");
}

/// The first of the two ways the warning names.
#[test]
fn a_gate_still_counts_after_the_folder_is_put_back() {
    let fx = ready();
    gate::open(&mut Cx::new(&fx.project()), "done", "final", None).unwrap();
    bf::run::page_set(&fx.project(), "gate-done", "https://example.com/pages/done").unwrap();
    install(&fx);
    // Nothing of .claude/ was committed here, so to put it back is to remove it.
    git(&fx.root, &["clean", "-fdq", ".claude"]);
    assert_eq!(git(&fx.root, &["status", "--porcelain", ".claude"]), "");
    let quote = "Yes, I approve the gate done as it stands.";
    assert_eq!(fx.human(quote).code, 0);
    let word = WordIn {
        quote: quote.into(),
        gate: Some(("done".into(), vec![])),
        ..Default::default()
    };
    word::record(&mut Cx::new(&fx.project()), &word).unwrap();
    let status = fx.must(&["status", "--json"]).json();
    assert_eq!(status["final_approved"], true, "{status}");
}

#[test]
fn a_verification_under_way_is_named_before_anything_is_changed() {
    let fx = ready();
    start(&mut Cx::new(&fx.project()), &who("asker"), &[]).unwrap();
    let said = install(&fx);
    before_any_change(&said, "warning: the verification V-2 is under way");
    assert_eq!(said.matches("the verification V-2 is under way").count(), 2, "{said}");
    assert!(said.contains("To keep the verification, if it still counts"), "{said}");
}

#[test]
fn nothing_is_said_when_no_yes_or_verification_is_waited_for() {
    // No gate was opened, an approved final gate, and a verification that was recorded.
    let fx = ready();
    let said = install(&fx);
    silent(&said);
    let fx = ready();
    approve(&fx, &fx.project(), "done", "final");
    let said = install(&fx);
    silent(&said);
}

#[test]
fn nothing_is_said_when_git_ignores_the_folder_that_is_installed() {
    let fx = ready();
    gate::open(&mut Cx::new(&fx.project()), "done", "final", None).unwrap();
    fs::write(fx.root.join(".git/info/exclude"), ".claude/\n").unwrap();
    let said = install(&fx);
    silent(&said);
}

#[test]
fn an_archived_intent_is_passed_over() {
    let fx = ready();
    gate::open(&mut Cx::new(&fx.project()), "done", "final", None).unwrap();
    let words = "Archive first, it is done.";
    assert_eq!(fx.human(words).code, 0);
    fx.must(&["intent", "archive", "first", "--quote", words]);
    let said = install(&fx);
    silent(&said);
}

#[test]
fn settings_that_git_ignores_alone_leave_the_warning() {
    let fx = ready();
    gate::open(&mut Cx::new(&fx.project()), "done", "final", None).unwrap();
    fs::write(fx.root.join(".git/info/exclude"), ".claude/settings.json\n").unwrap();
    let said = install(&fx);
    before_any_change(&said, "warning: the final gate done is open");
}

#[test]
fn committed_agent_files_alone_leave_the_warning() {
    let fx = ready();
    gate::open(&mut Cx::new(&fx.project()), "done", "final", None).unwrap();
    fs::write(fx.root.join(".git/info/exclude"), ".claude/settings.json\n.claude/skills/\n").unwrap();
    let said = install(&fx);
    before_any_change(&said, "warning: the final gate done is open");
}

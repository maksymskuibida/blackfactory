//! Receipts and evidence that are not what they were when the engine wrote them: the final gate's page, the recording of
//! a verification and `bf log --verify --all` say so, and nothing else changes.

use crate::common;
use crate::verify_final::{approve, records, who};
use bf::flowcmd::gate;
use bf::statecache::Cx;
use bf::verify::record::{record, Handed, Recorded};
use bf::verify::start::start;
use common::*;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const DESIGN: &str = "# Design\n\n## Requirements\n\n- N-1 | promise | The page loads in a second.\n";
const RESULTS: &str = "# Results\n\n## Promises\n\n- N-1 | pass | It loads.\n  steps: I opened it.\n";

/// An intent with an approved design, three failed runs as receipts, and a kept file.
fn fixture() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    fx.commit_all("the design");
    approve(&fx, &p, "design", "design");
    registered(&p, "false", &["false"]);
    fx.must(&["duty", "add", "tests", "--for", "everyone", "--proof", "check", "--why", "They pass", "--check", "false"]);
    for _ in 0..3 {
        fx.must(&["duty", "run", "tests"]);
    }
    fx.must(&["duty", "add", "shot", "--for", "everyone", "--proof", "evidence", "--why", "It is seen"]);
    fs::write(fx.root.join("shot.txt"), "seen\n").unwrap();
    fx.must(&["duty", "prove", "shot", "--file", "shot.txt"]);
    fx.commit_all("the state");
    fx
}

fn receipt(fx: &Fx, n: u32) -> PathBuf {
    fx.project().receipts_dir().join(format!("rc-{n:05}.toml"))
}

fn evidence(fx: &Fx) -> PathBuf {
    let dir = fx.project().layout.intent_git().join("evidence");
    fs::read_dir(dir).unwrap().flatten().next().unwrap().path()
}

/// What `bf log --verify --all` says of the intent, and how it ends.
fn verified_all(fx: &Fx) -> (i32, String) {
    let o = fx.bf(&["log", "--verify", "--all", "--json"]);
    let rows: Value = o.items();
    let own = rows.as_array().unwrap().iter().find(|r| r["place"] != "workspace").unwrap();
    assert_eq!(own["chain_ok"], true, "{own}");
    let said = own["kept"].as_array().unwrap().iter().map(|s| s.as_str().unwrap());
    let said = said.collect::<Vec<_>>().join("\n");
    // The words for a person hold the same.
    let words = fx.bf(&["log", "--verify", "--all"]);
    assert_eq!(words.code, o.code);
    assert!(said.lines().all(|l| words.stdout.contains(l)), "{}", words.all());
    (o.code, said)
}

fn recorded(fx: &Fx) -> Recorded {
    let p = fx.project();
    let s = start(&mut Cx::new(&p), &who("asker"), &[]).unwrap();
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, RESULTS).unwrap();
    let dirs = [fx.root.display().to_string()];
    let handed = Handed {
        token: &s.token,
        file: &file,
        dirs: &dirs,
    };
    record(&mut Cx::new(&p), &who("verifier"), &handed).unwrap()
}

/// Everything that the data of the page holds.
fn final_page(fx: &Fx) -> String {
    let p = fx.project();
    gate::open(&mut Cx::new(&p), "final", "final", None).unwrap();
    let mut text = String::new();
    let mut folders = vec![p.layout.intent_git().join("data")];
    while let Some(dir) = folders.pop() {
        for e in fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()) {
            match e.is_dir() {
                true => folders.push(e),
                false => text.push_str(&fs::read_to_string(e).unwrap_or_default()),
            }
        }
    }
    text
}

#[test]
fn what_is_as_it_was_is_not_spoken_of() {
    let fx = fixture();
    assert_eq!(verified_all(&fx), (0, String::new()));
    assert_eq!(recorded(&fx).kept, Vec::<String>::new());
    let page = final_page(&fx);
    assert!(!page.contains("these receipts") && !page.contains("this evidence"), "{page}");
}

#[test]
fn each_damage_is_named_with_what_it_is() {
    type Harm = fn(&Fx);
    let cases: [(Harm, &str, &str); 15] = [
        (|fx| fs::remove_file(receipt(fx, 2)).unwrap(), "are missing", "rc-00002"),
        (|fx| fs::write(receipt(fx, 2), "x [").unwrap(), "cannot be read", "rc-00002"),
        // A receipt under another name is no receipt.
        (|fx| fs::copy(receipt(fx, 1), receipt(fx, 3)).map(|_| ()).unwrap(), "cannot be read", "rc-00003"),
        (|fx| fs::write(receipt(fx, 2), [0xff, 0xfe, 0x00]).unwrap(), "cannot be read", "rc-00002"),
        (|fx| fs::remove_file(receipt(fx, 2)).and_then(|()| fs::create_dir(receipt(fx, 2))).unwrap(), "cannot be read", "rc-00002"),
        // The last of its row, and all there were: git knows of them.
        (|fx| fs::remove_file(receipt(fx, 3)).unwrap(), "are missing", ": rc-00003."),
        (|fx| (1..4).for_each(|n| fs::remove_file(receipt(fx, n)).unwrap()), "are missing", ": rc-00001, rc-00002, rc-00003."),
        (|fx| fs::remove_dir_all(fx.project().receipts_dir()).unwrap(), "are missing", ": rc-00001, rc-00002, rc-00003."),
        (|fx| linked(&receipt(fx, 1)), "a link stands in their place", "rc-00001"),
        (|fx| linked(&evidence(fx)), "were changed afterwards", "shot.txt"),
        (|fx| linked(&fx.project().layout.intent_git().join("evidence")), "in the place of their folder", "/evidence."),
        (another_intents, "belong to another intent", "rc-00001"),
        (passed, "their seal does not hold", "rc-00001"),
        (|fx| fs::remove_file(evidence(fx)).unwrap(), "kept as evidence are gone", "shot.txt"),
        (|fx| fs::write(evidence(fx), "other\n").unwrap(), "were changed afterwards", "shot.txt"),
    ];
    for (harm, said, name) in cases {
        let fx = fixture();
        harm(&fx);
        let (code, all) = verified_all(&fx);
        assert_eq!(code, 2, "{said}: {all}");
        assert_eq!(all.lines().count(), 1, "{said}: {all}");
        assert!(all.contains(said) && all.contains(name), "{said}: {all}");
        // It is said, and it stops nothing.
        fx.commit_all("as it is");
        let done = recorded(&fx);
        assert!(done.passing, "{done:?}");
        assert_eq!(done.kept, std::slice::from_ref(&all));
        assert!(final_page(&fx).contains(&all), "{all}");
        // On the page the warning stands in words and in the open, and the names in the fold under it.
        let data = fs::read_to_string(gate::data_path(&fx.project(), "final")).unwrap();
        let data: Value = serde_json::from_str(&data).unwrap();
        let which = data["which"].as_array().unwrap().iter().find(|w| w["of"] == "records").unwrap();
        let words = which["under"].as_str().unwrap();
        assert!(which["lines"] == all.as_str() && words.contains(said) && !words.contains(name), "{which}");
        let intro = data["intro"].as_str().unwrap();
        assert!(intro.lines().any(|l| l == words) && !intro.contains(&all), "{intro}");
        assert_eq!(data["final"]["which"], data["which"]);
    }
}

/// A failed run that is made to look like one that passed.
fn passed(fx: &Fx) {
    let file = receipt(fx, 1);
    let was = fs::read_to_string(&file).unwrap();
    assert!(was.contains("exit = 1"), "{was}");
    fs::write(file, was.replace("exit = 1", "exit = 0")).unwrap();
}

/// A link to the same text elsewhere.
fn linked(file: &Path) {
    let copy = file.with_extension("copy");
    fs::rename(file, &copy).unwrap();
    std::os::unix::fs::symlink(copy.file_name().unwrap(), file).unwrap();
}

/// The good receipt of another intent, over the failed one of this.
fn another_intents(fx: &Fx) {
    fx.human("I want beta.");
    fx.must(&["intent", "new", "beta", "--quote", "I want beta."]);
    registered(&fx.project().with_intent("default", "beta").unwrap(), "true", &["true"]);
    fx.must(&["duty", "add", "lint", "--for", "everyone", "--proof", "check", "--why", "Clean", "--check", "true", "--intent", "beta"]);
    fx.must(&["duty", "run", "lint", "--intent", "beta"]);
    let theirs = fx.root.join("factory/spaces/default/intents/beta/receipts/rc-00001.toml");
    fs::copy(theirs, receipt(fx, 1)).unwrap();
}

/// The last receipt of the row leaves no gap. When no commit and no line of the log names it, that is a known limit.
#[test]
fn the_last_of_the_row_that_nothing_names_leaves_no_trace_here() {
    let fx = fixture();
    fx.must(&["duty", "run", "tests"]);
    fs::remove_file(receipt(&fx, 4)).unwrap();
    assert_eq!(verified_all(&fx), (0, String::new()));
}

/// The receipt that a verification counted is named in the line that records it, before any commit holds it.
#[test]
fn a_receipt_that_a_verification_rests_on_is_missed() {
    let fx = fixture();
    let p = fx.project();
    let s = start(&mut Cx::new(&p), &who("asker"), &[]).unwrap();
    registered(&p, "loads", &["true"]);
    fx.must(&["verify", "run", "--token", &s.token, "loads"]);
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, RESULTS.replace("steps: I opened it.", "receipts: rc-00004")).unwrap();
    let dirs = [fx.root.display().to_string()];
    let handed = Handed {
        token: &s.token,
        file: &file,
        dirs: &dirs,
    };
    let done = record(&mut Cx::new(&p), &who("verifier"), &handed).unwrap();
    assert!(done.passing && done.kept.is_empty(), "{done:?}");
    fs::remove_file(receipt(&fx, 4)).unwrap();
    let (code, all) = verified_all(&fx);
    assert!(code == 2 && all.contains("are missing") && all.contains(": rc-00004."), "{all}");
    assert!(final_page(&fx).contains(&all), "{all}");
}

/// One file with a high number is said by the ends of the gap before it, and at once.
#[test]
fn a_long_gap_is_named_by_its_ends() {
    let fx = fixture();
    let stray = fx.project().receipts_dir().join("rc-4000000000.toml");
    fs::write(stray, "x").unwrap();
    let begun = std::time::Instant::now();
    let (_, all) = verified_all(&fx);
    assert!(all.contains("are missing, and nobody can tell what they said: rc-00004 to rc-3999999999."), "{all}");
    assert!(begun.elapsed().as_secs() < 30);
}

#[test]
fn what_the_human_let_go_is_said_and_is_no_fault() {
    let fx = fixture();
    let _away = with_remote(&fx);
    fs::remove_file(receipt(&fx, 2)).unwrap();
    assert_eq!(fx.bf(&["sync"]).code, 2);
    fx.human("first/rc-00002 can go.");
    let args = ["sync", "--let-go", "first/rc-00002", "--quote", "first/rc-00002 can go."];
    let session = ("BF_SESSION", "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab");
    let o = fx.bf_env(&fx.root, &args, "", &[session]);
    assert_eq!(o.code, 0, "{}", o.all());
    let (code, all) = verified_all(&fx);
    assert_eq!(code, 0, "{all}");
    assert!(all.contains("On the human's word") && all.contains("first/rc-00002 (it held a failed run of `tests`"), "{all}");
    assert_eq!(recorded(&fx).kept, std::slice::from_ref(&all));
    assert!(final_page(&fx).contains("first/rc-00002 (it held a failed run"));
    // The next run takes the number again, once a gap is the last of its row. The word says nothing of that receipt.
    fs::remove_file(receipt(&fx, 3)).unwrap();
    assert_eq!(fx.bf(&["sync"]).code, 2);
    fx.human("first/rc-00003 can go.");
    let args = ["sync", "--let-go", "first/rc-00003", "--quote", "first/rc-00003 can go."];
    assert_eq!(fx.bf_env(&fx.root, &args, "", &[session]).code, 0);
    assert_eq!(verified_all(&fx).0, 0);
    fx.must(&["duty", "run", "tests"]);
    fx.must(&["duty", "run", "tests"]);
    fx.must(&["sync"]);
    for n in [2, 3] {
        fs::remove_file(receipt(&fx, n)).unwrap();
    }
    let (code, said) = verified_all(&fx);
    assert!(code == 2 && said.contains("are missing") && said.contains("rc-00002, rc-00003"), "{said}");
    assert!(!said.contains("On the human's word"), "{said}");
    // Back again, it says itself what it said.
    for n in [2, 3] {
        let at = path_in_git(&fx, &receipt(&fx, n));
        git(&fx.root, &["checkout", "-q", "HEAD", "--", &at]);
    }
    assert_eq!(verified_all(&fx), (0, String::new()));
}

/// A remote that has all that is here.
fn with_remote(fx: &Fx) -> tempfile::TempDir {
    let away = tempfile::tempdir().unwrap();
    git(away.path(), &["init", "--bare", "-q", "bare.git"]);
    git(&fx.root, &["branch", "-M", "main"]);
    let bare = away.path().join("bare.git");
    git(&fx.root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&fx.root, &["push", "-q", "-u", "origin", "main"]);
    away
}

/// A commit that was never sent changed the text, and the word is about the text that was sent.
#[test]
fn a_receipt_that_was_let_go_after_a_change_of_it_is_no_fault() {
    let fx = fixture();
    let _away = with_remote(&fx);
    let at = path_in_git(&fx, &receipt(&fx, 1));
    fs::write(receipt(&fx, 1), "x [").unwrap();
    git(&fx.root, &["commit", "-q", "-m", "changed", "--", &at]);
    fs::remove_file(receipt(&fx, 1)).unwrap();
    assert_eq!(fx.bf(&["sync"]).code, 2);
    fx.human("first/rc-00001 can go.");
    let args = ["sync", "--let-go", "first/rc-00001", "--quote", "first/rc-00001 can go."];
    let session = ("BF_SESSION", "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab");
    let o = fx.bf_env(&fx.root, &args, "", &[session]);
    assert_eq!(o.code, 0, "{}", o.all());
    let (code, all) = verified_all(&fx);
    assert!(code == 0 && all.contains("On the human's word"), "{all}");
    assert!(all.contains("first/rc-00001 (it held a failed run of `tests`"), "{all}");
    // Another text under the same name is not the one that the word was about.
    fs::write(receipt(&fx, 1), "y [").unwrap();
    git(&fx.root, &["add", "--", &at]);
    git(&fx.root, &["commit", "-q", "-m", "another"]);
    fs::remove_file(receipt(&fx, 1)).unwrap();
    let (code, all) = verified_all(&fx);
    assert!(code == 2 && all.contains("rc-00001") && !all.contains("On the human's word"), "{all}");
}

fn path_in_git(fx: &Fx, file: &Path) -> String {
    file.strip_prefix(&fx.root).unwrap().to_string_lossy().to_string()
}

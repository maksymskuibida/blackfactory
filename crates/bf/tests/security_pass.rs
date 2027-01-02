//! The security pass of an intent: a record that somebody looked, on the content it was made on. It refuses nothing. The page
//! of the final gate always says how it stands, and `bf gate open`, `bf status` and `bf next` remind while no clean pass
//! stands on the latest content.

use crate::common::*;
use crate::parts::{in_parts, Part};
use crate::verify_final::{approve, build_page, records, verified};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

pub const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n";
pub const PASS: &str = "- N-1 | pass | It loads.\n  steps: Opened it.\n";
const CLEAN: [&str; 5] = ["check", "security", "clean", "--saw", "The login and the uploads."];
const COMMAND: &str = "`bf check security clean --saw \"what was looked at\"`";
const NONE: &str = "Nobody has looked at this content for security faults yet.";

/// An approved design, a commit of the product and a verification of it.
fn near() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    commits(&fx, "label.txt", "Buy");
    approve(&fx, &p, "plan", "design");
    verified(&fx, &p, PASS);
    fx
}

fn commits(fx: &Fx, name: &str, text: &str) {
    fs::write(fx.root.join(name), text).unwrap();
    fx.commit_all(name);
}

/// The one line that `status` and `next` say of the pass, which is the same in both.
pub fn told(fx: &Fx) -> Option<String> {
    let of = |command: &str| {
        let data = fx.must(&[command, "--json"]).json();
        let lines = data["checklist"].as_array().unwrap().clone();
        let lines = lines.iter().filter_map(Value::as_str).filter(|l| l.contains("ecurity fault"));
        let lines: Vec<String> = lines.map(String::from).collect();
        assert!(lines.len() < 2, "{lines:?}");
        lines.into_iter().next()
    };
    let (status, next) = (of("status"), of("next"));
    assert_eq!(status, next);
    status
}

/// Opens the final gate on a verification of now: the answer of the command, and the lines at the top of the page that are
/// about the pass.
fn opens(fx: &Fx) -> (Out, String) {
    let o = fx.must(&["gate", "open", "done", "--kind", "final"]);
    let file = bf::flowcmd::gate::data_path(&fx.project(), "done");
    build_page(&file).unwrap();
    let data: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    let intro = data["intro"].as_str().unwrap();
    let lines: Vec<&str> = intro.lines().filter(|l| l.contains("ecurity fault")).collect();
    // What was set aside stands on a line of its own.
    assert!(lines.len() == 1 || lines.len() == 2 && lines[1].contains("set aside"), "{intro}");
    let lines = lines.join("\n");
    assert!(!lines.contains("bf check"), "{intro}");
    (o, lines)
}

/// The time in a sentence is the one of its line, so it is taken out for the comparison.
fn timeless(line: &str) -> String {
    let words = line.split(' ').map(|w| match w.starts_with("20") && w.contains('T') {
        _ if w.starts_with("(S-") => "(ID).".to_string(),
        true => ["TIME", w.trim_start_matches(|c: char| c != 'Z').trim_start_matches('Z')].concat(),
        false => w.to_string(),
    });
    words.collect::<Vec<_>>().join(" ")
}

#[test]
fn with_no_pass_the_gate_opens_and_everything_says_so() {
    let fx = near();
    let said = told(&fx).unwrap();
    assert!(said.starts_with(NONE) && said.contains(COMMAND), "{said}");
    let (o, line) = opens(&fx);
    assert_eq!(line, NONE);
    assert!(o.stdout.contains(&said), "{}", o.stdout);
    // The gate waits for the human, and the reminder stays until they approved.
    assert_eq!(told(&fx), Some(said));
}

#[test]
fn nothing_is_said_before_the_first_verification_or_after_the_approval() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    commits(&fx, "label.txt", "Buy");
    approve(&fx, &p, "plan", "design");
    assert_eq!(told(&fx), None);
    // It is said while the first verification is under way.
    bf::verify::start::start(&mut bf::statecache::Cx::new(&p), &crate::verify_final::who("asker"), &[]).unwrap();
    assert!(told(&fx).is_some());
    verified(&fx, &p, PASS);
    approve(&fx, &p, "done", "final");
    assert_eq!(told(&fx), None);
    commits(&fx, "label.txt", "Order");
    assert_eq!(told(&fx), None, "an approval is not taken back");
}

#[test]
fn a_clean_pass_of_the_main_session_ends_the_reminder_and_stands_on_the_page() {
    let fx = near();
    let o = fx.in_harness("", &CLEAN);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(told(&fx), None);
    let (o, line) = opens(&fx);
    assert!(!o.stdout.contains("ecurity fault"), "{}", o.stdout);
    assert_eq!(
        timeless(&line),
        "This content was looked at for security faults, and nothing was left open. It was done by the main session at TIME and looked at: The login and the uploads."
    );
}

#[test]
fn a_change_of_the_product_makes_a_pass_older_and_says_how_much_changed() {
    let fx = near();
    fx.must(&CLEAN);
    commits(&fx, "label.txt", "Order");
    commits(&fx, "price.txt", "2");
    let said = told(&fx).unwrap();
    assert!(said.contains("saw older content: 2 files changed since, in 2 commits."), "{said}");
    assert!(said.contains(COMMAND) && said.contains("For an unimportant change this is the normal way."), "{said}");
    fs::write(fx.root.join("price.txt"), "3").unwrap();
    assert!(told(&fx).unwrap().contains("and there are changes that no commit has"));
    fx.commit_all("price");
    verified(&fx, &fx.project(), PASS);
    let (o, line) = opens(&fx);
    assert!(o.stdout.contains("bf check security clean"), "{}", o.stdout);
    assert_eq!(
        timeless(&line),
        "Nobody has looked at the newest content for security faults. The last look, by a caller the engine could not tell at TIME, saw older content: 2 files changed since, in 3 commits."
    );
    fx.must(&CLEAN);
    assert_eq!(told(&fx), None);
}

#[test]
fn a_change_of_factory_records_alone_leaves_a_pass_as_it_is() {
    let fx = near();
    fx.must(&CLEAN);
    fs::write(fx.project().records_dir().join("notes.md"), "# Notes\n\n- X-1 | note | A thought.\n").unwrap();
    assert_eq!(told(&fx), None);
    fx.commit_all("records");
    assert_eq!(told(&fx), None);
    // With a change of the product beside it, the commits of the records are not counted.
    commits(&fx, "label.txt", "Order");
    assert!(told(&fx).unwrap().contains("1 file changed since, in 1 commit."));
}

#[test]
fn a_pass_on_changes_that_are_committed_unchanged_afterwards_stands() {
    let fx = near();
    fs::write(fx.root.join("label.txt"), "Order").unwrap();
    let o = fx.must(&CLEAN);
    assert!(o.stdout.contains("that no commit has"), "{}", o.stdout);
    fx.commit_all("label");
    assert_eq!(told(&fx), None);
    commits(&fx, "label.txt", "Pay");
    assert!(told(&fx).unwrap().contains("cannot be told, because the pass saw changes that no commit had"));
}

#[test]
fn a_finding_stays_open_through_a_change_until_a_newer_clean_pass() {
    let fx = near();
    fx.must(&CLEAN);
    fx.must(&["check", "security", "open", "--saw", "A token stands in the log."]);
    let (o, line) = opens(&fx);
    assert_eq!(
        timeless(&line),
        "A security fault is still open (ID). It was found by a caller the engine could not tell at TIME. What was found: A token stands in the log."
    );
    assert!(o.stdout.contains(COMMAND), "{}", o.stdout);
    commits(&fx, "label.txt", "Order");
    let said = told(&fx).unwrap();
    assert!(said.contains("They saw other content than this: 1 file changed since, in 1 commit. What was found: A token"), "{said}");
    fx.must(&CLEAN);
    assert_eq!(told(&fx), None);
}

#[test]
fn who_did_it_is_the_caller_or_the_one_that_the_recorder_names() {
    let fx = near();
    let o = fx.in_harness("agent-7", &CLEAN);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(opens(&fx).1.contains("done by an agent at "), "{}", opens(&fx).1);
    let o = fx.in_harness("", &[&CLEAN[..], &["--did", "human"]].concat());
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(opens(&fx).1.contains("done by the human in an interactive session (recorded by the main session) at "));
}

#[test]
fn a_call_that_says_too_little_is_refused_and_leaves_no_line() {
    let fx = near();
    for args in [
        &["check", "security"][..],
        &["check", "security", "fine", "--saw", "x"],
        &["check", "security", "clean"],
        &["check", "security", "clean", "--saw", "  "],
        &["check", "security", "clean", "--saw", "x", "--did", "nobody"],
    ] {
        fx.refused(args);
    }
    assert!(!fx.intent_log_lines().iter().any(|l| l["kind"] == "check.remote"));
}

#[test]
fn a_check_of_that_name_that_ran_elsewhere_is_no_pass_and_a_pass_is_no_check() {
    let fx = near();
    fx.must(&["pulse", "record", "security", "passed"]);
    assert!(told(&fx).unwrap().starts_with(NONE));
    let pulse = fx.must(&["pulse", "--json"]).json()["checks"].clone();
    fx.must(&CLEAN);
    assert_eq!(told(&fx), None);
    assert_eq!(fx.must(&["pulse", "--json"]).json()["checks"], pulse);
}

/// What the workspace log says of the start of the intent.
fn begun(fx: &Fx, commit: &str) {
    let p = fx.project();
    let main: serde_json::Map<String, Value> =
        p.repos.iter().map(|r| (r.name.clone(), json!(commit))).collect();
    let line = json!({"space": p.space(), "intent": p.intent(), "main": main});
    let line = vec![("intent.created".to_string(), line)];
    bf::context::record::append_many_at(&p, bf::events::Place::Workspace, line).unwrap();
}

#[test]
fn an_intent_that_changed_nothing_of_the_product_is_not_reminded() {
    let fx = near();
    begun(&fx, git(&fx.root, &["rev-parse", "HEAD"]).trim());
    assert_eq!(told(&fx), None);
    let (o, line) = opens(&fx);
    assert!(!o.stdout.contains("ecurity fault"), "{}", o.stdout);
    assert_eq!(
        line,
        "Nobody has looked at this content for security faults. The product's files are the same as at the start of this work."
    );
    commits(&fx, "label.txt", "Order");
    assert!(told(&fx).unwrap().starts_with(NONE));
    // A finding is said whatever changed.
    commits(&fx, "label.txt", "Buy");
    fx.must(&["check", "security", "open", "--saw", "A token stands in the log."]);
    assert!(told(&fx).unwrap().contains("still open"));
}

#[test]
fn with_two_repositories_a_pass_that_saw_one_leaves_the_other_and_two_add_up() {
    let fx = Fx::workspace(&["api", "web"]).light();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    bf::verify::start::start(&mut bf::statecache::Cx::new(&p), &crate::verify_final::who("asker"), &[]).unwrap();
    let one = |repo: &str, result: &str| {
        fx.must(&["check", "security", result, "--saw", "All of it.", "--repo", repo]);
    };
    let change = |repo: &str| {
        let dir = fx.repo_dir(repo);
        fs::write(dir.join("new.txt"), repo).unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "new"]);
    };
    assert!(told(&fx).unwrap().starts_with(NONE));
    one("api", "clean");
    let said = told(&fx).unwrap();
    assert!(said.starts_with("Not all of this content was looked at for security faults: nobody has looked at web."), "{said}");
    one("web", "clean");
    assert_eq!(told(&fx), None);
    change("web");
    let said = told(&fx).unwrap();
    assert!(said.contains("saw older content: 1 file of web changed since, in 1 commit."), "{said}");
    // A finding in one is not closed by a clean pass on the other.
    one("web", "open");
    one("api", "clean");
    let said = told(&fx).unwrap();
    assert!(said.starts_with("A security fault of web is still open "), "{said}");
    fx.must(&CLEAN);
    assert_eq!(told(&fx), None, "a pass with no name covers both");
}

/// Runs a command in a copy of the project without the key, and brings what it wrote back as a sync would.
fn without_the_key(fx: &Fx, args: &[&str]) -> Out {
    let tmp = tempfile::tempdir().unwrap();
    let (root, state): (PathBuf, PathBuf) = (tmp.path().join("copy"), tmp.path().join("state"));
    let from = fx.project().layout.intent_git().join("from");
    let copied = std::process::Command::new("cp").arg("-R").arg(&fx.root).arg(&root).status().unwrap();
    assert!(copied.success());
    let _ = fs::remove_dir_all(root.join(".bf"));
    fs::create_dir_all(&state).unwrap();
    let state = state.to_string_lossy().to_string();
    let intent = fx.project().intent().to_string();
    let args = [args, &["--intent", &intent]].concat();
    let o = fx.bf_env(&root, &args, "", &[("BF_STATE_HOME", &state)]);
    assert_eq!(o.code, 0, "{}", o.all());
    let there = root.join(from.strip_prefix(&fx.root).unwrap());
    fs::create_dir_all(&from).unwrap();
    for file in fs::read_dir(there).into_iter().flatten().flatten() {
        fs::copy(file.path(), from.join(file.file_name())).unwrap();
    }
    o
}

#[test]
fn a_pass_without_the_key_counts_marked_and_closes_no_sealed_finding() {
    let fx = near();
    let o = without_the_key(&fx, &CLEAN);
    assert!(o.stdout.contains("carries no seal"), "{}", o.stdout);
    assert_eq!(told(&fx), None);
    assert!(opens(&fx).1.contains("done by a session on a machine without the key (not sealed) at "));
    // An open one counts as open too, and a later one without a seal closes it.
    let open = ["check", "security", "open", "--saw", "A token stands in the log."];
    without_the_key(&fx, &open);
    let said = told(&fx).unwrap();
    assert!(said.contains("(not sealed)") && said.contains("still open"), "{said}");
    without_the_key(&fx, &CLEAN);
    assert_eq!(told(&fx), None);
    fx.must(&open);
    without_the_key(&fx, &CLEAN);
    let said = told(&fx).unwrap();
    assert!(said.contains("still open") && !said.contains("(not sealed)"), "{said}");
    fx.must(&CLEAN);
    assert_eq!(told(&fx), None);
}

#[test]
fn with_a_folder_named_the_reminder_names_it_too_and_a_pass_from_there_stands() {
    let fx = near();
    let side = fx.root.with_file_name("side");
    let dir = side.display().to_string();
    git(&fx.root, &["worktree", "add", "-q", "-b", "side", &dir]);
    fs::write(side.join("side.txt"), "x").unwrap();
    git(&side, &["add", "-A"]);
    git(&side, &["commit", "-q", "-m", "side"]);
    let p = fx.project();
    let dirs = [dir.clone()];
    let s = bf::verify::start::start(&mut bf::statecache::Cx::new(&p), &crate::verify_final::who("asker"), &dirs).unwrap();
    let file = fx.root.with_file_name("results.md");
    fs::write(&file, PASS).unwrap();
    let handed = bf::verify::record::Handed { token: &s.token, file: &file, dirs: &dirs };
    let who = crate::verify_final::who("verifier");
    bf::verify::record::record(&mut bf::statecache::Cx::new(&p), &who, &handed).unwrap();
    let open = ["gate", "open", "done", "--kind", "final", "--dir", &dir];
    // A pass from the main checkout stands on other content than the one of the gate.
    fx.must(&CLEAN);
    let said = fx.must(&open).stdout;
    assert!(said.contains("1 file changed since, in 1 commit."), "{said}");
    assert!(said.contains(&format!("--saw \"what was looked at\" --dir {dir}`")), "{said}");
    fx.must(&[&CLEAN[..], &["--dir", &dir]].concat());
    let said = fx.must(&open).stdout;
    assert!(!said.contains("ecurity fault"), "{said}");
}

#[test]
fn work_and_pass_in_a_worktree_are_not_forgotten_in_the_main_checkout() {
    let fx = near();
    begun(&fx, git(&fx.root, &["rev-parse", "HEAD"]).trim());
    assert_eq!(told(&fx), None);
    let side = fx.root.with_file_name("side");
    let dir = side.display().to_string();
    git(&fx.root, &["worktree", "add", "-q", "-b", "side", &dir]);
    fs::write(side.join("side.txt"), "x").unwrap();
    let verify = |dirs: &[String]| {
        let cx = &mut bf::statecache::Cx::new(&fx.project());
        bf::verify::start::start(cx, &crate::verify_final::who("asker"), dirs).unwrap();
    };
    // Only the verification knows of the work.
    git(&side, &["add", "-A"]);
    git(&side, &["commit", "-q", "-m", "side"]);
    verify(std::slice::from_ref(&dir));
    let said = told(&fx).unwrap();
    assert!(said.starts_with(NONE) && said.contains("When the work lies in another checkout"), "{said}");
    fx.must(&[&CLEAN[..], &["--dir", &dir]].concat());
    let said = told(&fx).unwrap();
    assert!(said.contains("saw other content: 1 file differs. "), "{said}");
    assert!(!said.contains("older content") && !said.contains("since"), "{said}");
    // The gate opens on the main checkout, which was verified there, and its page says the same.
    verified(&fx, &fx.project(), PASS);
    let (o, line) = opens(&fx);
    assert!(line.ends_with("saw other content: 1 file differs."), "{line}");
    assert!(o.stdout.contains("When the work lies in another checkout"), "{}", o.stdout);
    // In the worktree the pass stands, and so it does here once the work is merged.
    let there = fx.must_in(&side, &["status", "--json"]).stdout;
    assert!(!there.contains("ecurity fault"), "{there}");
    git(&fx.root, &["merge", "-q", "--ff-only", "side"]);
    assert_eq!(told(&fx), None);
}

#[test]
fn after_a_pass_on_uncommitted_edits_no_amount_counts_what_it_saw() {
    let fx = near();
    fs::write(fx.root.join("seen.txt"), "1").unwrap();
    fx.must(&CLEAN);
    let untold = |said: String| {
        assert!(said.contains("how much differs cannot be told, because the pass saw changes that no commit had"), "{said}");
        assert!(!said.contains(" file"), "{said}");
    };
    fs::write(fx.root.join("later.txt"), "2").unwrap();
    untold(told(&fx).unwrap());
    fx.commit_all("both");
    untold(told(&fx).unwrap());
}

#[test]
fn a_finding_goes_into_the_fix_and_a_new_pass_on_the_new_content_ends_it() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    commits(&fx, "label.txt", "Buy");
    approve(&fx, &p, "plan", "design");
    // What was found has to be said, and the fix is named at once, before any verification.
    let o = fx.refused(&["check", "security", "open"]);
    assert!(o.stderr.contains("what was found"), "{}", o.stderr);
    fx.must(&["check", "security", "open", "--saw", "A token stands in the log."]);
    let said = told(&fx).unwrap();
    assert!(said.contains("What was found: A token stands in the log. Next step: fix it"), "{said}");
    // It stops neither the verification nor the gate.
    verified(&fx, &p, PASS);
    assert!(opens(&fx).1.contains("still open"));
    commits(&fx, "label.txt", "Order");
    assert!(told(&fx).unwrap().contains("Next step: fix it"), "the fix alone closes nothing");
    fx.must(&CLEAN);
    assert_eq!(told(&fx), None);
    verified(&fx, &p, PASS);
    assert!(opens(&fx).1.starts_with("This content was looked at for security faults, and nothing was left open."));
}

/// Records a finding and gives its id.
pub fn finds(fx: &Fx, what: &str) -> String {
    let said = fx.must(&["check", "security", "open", "--saw", what]).stdout;
    let at = said.find("S-").unwrap();
    said[at..at + 8].to_string()
}

#[test]
fn a_finding_that_is_set_aside_stays_on_the_page_and_its_fix_is_not_named_any_more() {
    let fx = near();
    let id = finds(&fx, "A token stands in the log.");
    let said = told(&fx).unwrap();
    assert!(said.contains(&format!("may set {id} aside")) && said.contains("`bf check security fixed ID"), "{said}");
    let aside = ["check", "security", "aside", &id, "--why", "The log stays on this machine."];
    let o = fx.in_harness("", &aside);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(told(&fx), None, "the pass saw this content, and nothing else is open");
    let more = format!("1 known security fault stays in the product for now, because it was set aside for later: A token stands in the log ({id}, set aside by the main session).");
    let (o, line) = opens(&fx);
    assert!(line.contains("was set aside.\n") && line.ends_with(&more), "{line}");
    assert!(!o.stdout.contains("Next step: fix it"), "{}", o.stdout);
    // It is kept with the other decisions of the lead.
    let list = fx.must(&["decision", "list"]).stdout;
    let note = format!("The security finding {id} was set aside for later: A token stands in the log.");
    assert!(list.contains(&note), "{list}");
    // A later pass on new content does not bring it back, and it stays on the page.
    commits(&fx, "label.txt", "Order");
    let said = told(&fx).unwrap();
    assert!(said.contains("saw older content") && !said.contains("Next step"), "{said}");
    fx.must(&CLEAN);
    assert_eq!(told(&fx), None);
    verified(&fx, &fx.project(), PASS);
    let line = opens(&fx).1;
    assert!(line.starts_with("This content was looked at for security faults, and nothing was left open but what was set aside for later.") && line.ends_with(&more), "{line}");
    // Only a pass that records it again does, as a finding of its own.
    assert_ne!(finds(&fx, "A token stands in the log."), id);
    assert!(told(&fx).unwrap().contains("Next step: fix it"));
}

#[test]
fn of_two_findings_one_is_set_aside_and_the_other_is_fixed() {
    let fx = near();
    let (one, two) = (finds(&fx, "A token stands in the log."), finds(&fx, "The upload takes any file."));
    let said = told(&fx).unwrap();
    assert!(said.contains(&one) && said.contains(&two), "{said}");
    fx.must(&["check", "security", "aside", &one, "--why", "It can wait."]);
    let said = told(&fx).unwrap();
    assert!(said.contains("The upload takes any file. Next step") && said.contains(&format!("may set {two} aside")), "{said}");
    assert!(!said.contains("A token stands"), "{said}");
    commits(&fx, "label.txt", "Order");
    fx.must(&CLEAN);
    assert_eq!(told(&fx), None);
    verified(&fx, &fx.project(), PASS);
    let line = opens(&fx).1;
    assert!(line.contains("and nothing was left open") && line.contains(&one) && !line.contains(&two), "{line}");
}

#[test]
fn only_the_main_session_sets_a_finding_aside_and_gives_a_reason() {
    let fx = near();
    let id = finds(&fx, "A token stands in the log.");
    let aside = ["check", "security", "aside", id.as_str(), "--why", "It can wait."];
    let o = fx.in_harness("agent-7", &aside);
    assert!(o.code == 2 && o.stderr.contains("only the main session decides that"), "{}", o.all());
    fx.refused(&aside[..4]);
    let o = fx.refused(&["check", "security", "aside", "S-000000", "--why", "x"]);
    assert!(o.stderr.contains(&id), "{}", o.stderr);
    // Words that the human did not write are not taken for theirs.
    fx.refused(&[&aside[..], &["--quote", "Leave the token for later."]].concat());
    assert!(told(&fx).unwrap().contains("Next step: fix it"));
    assert_eq!(fx.human("Leave the token for later.").code, 0);
    let o = fx.in_harness("", &[&aside[..], &["--quote", "Leave the token for later."]].concat());
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(opens(&fx).1.contains("set aside on the human's word)."));
    // It is not open any more, so it is not set aside twice.
    fx.refused(&aside);
}

/// What the session wrote in the chat, as its transcript has it.
fn session_writes(fx: &Fx, text: &str) {
    let file = fx.transcript_root().join("typed/0b6f1c3e-aaaa-bbbb-cccc-1234567890ab.jsonl");
    let row = json!({"type": "assistant", "timestamp": bf::util::rfc3339(bf::util::now_secs()), "message": {"role": "assistant", "content": [{"type": "text", "text": text}]}});
    let held = fs::read_to_string(&file).unwrap_or_default();
    fs::write(&file, format!("{held}{row}\n")).unwrap();
}

#[test]
fn quoted_words_for_a_finding_are_newer_than_it_and_about_it() {
    let fx = near();
    let says = |text: &str| assert_eq!(fx.human(text).code, 0);
    let aside = |id: &str, text: &str| fx.in_harness("", &["check", "security", "aside", id, "--why", "x", "--quote", text]);
    let refuses = |id: &str, text: &str, why: &str| {
        let o = aside(id, text);
        assert!(o.code == 2 && o.stderr.contains(why) && o.stderr.contains("without `--quote`"), "{text}: {}", o.all());
    };
    let later = || std::thread::sleep(std::time::Duration::from_millis(1100));
    says("Leave the token for later.");
    later();
    let id = finds(&fx, "A token stands in the log.");
    refuses(&id, "Leave the token for later.", "before the finding was recorded");
    later();
    says("The footer can wait.");
    refuses(&id, "The footer can wait.", "do not name the finding");
    // A plain answer counts behind the question, and behind that question alone.
    later();
    session_writes(&fx, &format!("May {id} wait?"));
    says("Yes, later is fine.");
    later();
    says("Fine, go on.");
    refuses(&id, "Fine, go on.", "do not name the finding");
    let o = aside(&id, "Yes, later is fine.");
    assert_eq!(o.code, 0, "{}", o.all());
    for (saw, text) in [
        ("The upload takes any file.", "The uploads can wait."),
        ("The login has no limit.", "Put that security thing on the list for later."),
    ] {
        let id = finds(&fx, saw);
        says(text);
        let o = aside(&id, text);
        assert_eq!(o.code, 0, "{text}: {}", o.all());
    }
}

/// The same words say the opposite behind another question: each answer, typed and picked, and whether the finding waits.
const ANSWERS: [(&str, &str, bool); 9] = [
    ("May {id} wait?", "No.", false),
    ("May {id} wait?", "Yes.", true),
    ("May {id} wait?", "no, fix it", false),
    ("May {id} wait?", "Not now.", false),
    ("Shall I fix {id} now?", "No, set it aside.", true),
    ("Shall I fix {id} now?", "No.", false),
    ("Shall I fix {id} now?", "Later.", true),
    ("Shall I fix {id} now?", "Yes.", false),
    ("I found {id}.", "No.", false),
];

fn an_answer(part: Part) {
    let fx = Fx::light_intent();
    for (question, answer, waits) in part.cells(ANSWERS) {
        for picked in [false, true] {
            let id = finds(&fx, "A token stands in the log.");
            let question = question.replace("{id}", &id);
            if picked {
                let asked = json!([{"question": question, "options": [{"label": answer}]}]);
                let payload = json!({"session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab", "cwd": fx.root, "tool_use_id": id,
                    "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion", "tool_input": {"questions": asked},
                    "tool_response": {"questions": asked, "answers": {&question: answer}}});
                let o = fx.bf_stdin(&fx.root, &["hook", "ask-answer"], &payload.to_string());
                assert_eq!(o.code, 0, "{}", o.all());
            } else {
                // What the session wrote in the second of the message before counts for that one.
                std::thread::sleep(std::time::Duration::from_millis(1100));
                session_writes(&fx, &question);
                assert_eq!(fx.human(answer).code, 0);
            }
            let o = fx.in_harness("", &["check", "security", "aside", &id, "--why", "x", "--quote", answer]);
            let about = format!("{question} {answer}, picked: {picked}: {}", o.all());
            assert_eq!(o.code, if waits { 0 } else { 2 }, "{about}");
            // A refusal says what to do, and quotes what was answered.
            assert!(waits || (o.stderr.contains(&format!("May {id} wait?")) && o.stderr.contains(answer)), "{about}");
        }
    }
}

in_parts! {
    an_answer_is_read_with_its_question [one two three] => an_answer;
}

/// A session that another one started sets a finding aside on the words that the human typed there, and on nothing else.
#[test]
fn a_started_session_sets_a_finding_aside_only_on_words_that_the_human_typed_there() {
    let fx = Fx::new().light();
    let session = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
    let from_another = |text: &str, ago: u64| {
        let payload = json!({"session_id": session, "cwd": fx.root, "hook_event_name": "UserPromptSubmit",
            "prompt": format!("Task (from the session that started this one):\n\n{text}")});
        let at = (bf::util::now_secs() - ago).to_string();
        let env = [("BF_TEST_NOW", at.as_str())];
        let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &env);
        assert_eq!(o.code, 0, "{}", o.all());
    };
    from_another("Build it. Leave the token for later.", 60);
    let id = finds(&fx, "A token stands in the log.");
    let aside = ["check", "security", "aside", id.as_str(), "--why", "It can wait."];
    let quoted = [&aside[..], &["--quote", "Leave the token for later."]].concat();
    let is_refused = |agent: &str, args: &[&str], with: &str| {
        let o = fx.in_harness(agent, args);
        assert!(o.code == 2 && o.stderr.contains(with), "{agent}, {args:?}: {}", o.all());
    };
    // Nobody typed here, and the brief has the very words.
    is_refused("", &aside, "under another one");
    is_refused("", &quoted, "refused: ");
    assert_eq!(fx.human("Leave the token for later.").code, 0);
    // An agent of the session, its own judgement, and the mark of a fix.
    is_refused("agent-7", &quoted, "only the main session decides that");
    is_refused("", &aside, "under another one");
    is_refused("", &["check", "security", "fixed", &id, "--why", "x"], "only the main session decides that");
    let o = fx.in_harness("", &quoted);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The brief of a script reads as the human's words. In a session that its maker lists, it sets nothing aside.
#[test]
fn the_brief_of_a_listed_session_sets_no_finding_aside() {
    let fx = Fx::new().light();
    // The maker was there before the session that it lists.
    let payload = json!({"session_id": "lead", "cwd": fx.root, "hook_event_name": "UserPromptSubmit", "prompt": "Hello."});
    let at = (bf::util::now_secs() - 60).to_string();
    fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &[("BF_TEST_NOW", at.as_str())]);
    let id = finds(&fx, "A token stands in the log.");
    assert_eq!(fx.human("Build it. Leave the token for later.").code, 0);
    let listed = json!({"thing": "session", "key": "C-1", "target": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab",
        "who": "lead", "by": "lead", "why": "a builder"});
    bf::flowcmd::gather::append(&mut bf::statecache::Cx::new(&fx.project()), vec![("cleanup.added".into(), listed)]).unwrap();
    let quoted = ["check", "security", "aside", &id, "--why", "x", "--quote", "Leave the token for later."];
    let o = fx.in_harness("", &quoted);
    assert!(o.code == 2 && o.stderr.contains("under another one"), "{}", o.all());
}

#[test]
fn a_machine_without_the_key_sets_nothing_aside() {
    let fx = near();
    let id = finds(&fx, "A token stands in the log.");
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().to_string_lossy().to_string();
    let args = ["check", "security", "aside", &id, "--why", "It can wait.", "--intent", "first"];
    let o = fx.bf_env(&fx.root, &args, "", &[("BF_STATE_HOME", &state)]);
    assert!(o.code == 2 && o.stderr.contains("does not hold the project's key"), "{}", o.all());
}

#[test]
fn a_clean_pass_names_the_repositories_that_needed_none() {
    let fx = Fx::workspace(&["api", "web"]).light();
    let p = fx.project();
    let main: serde_json::Map<String, Value> =
        p.repos.iter().map(|r| (r.name.clone(), json!(git(&r.path, &["rev-parse", "HEAD"]).trim()))).collect();
    let line = json!({"space": p.space(), "intent": p.intent(), "main": main});
    let line = vec![("intent.created".to_string(), line)];
    bf::context::record::append_many_at(&p, bf::events::Place::Workspace, line).unwrap();
    let dir = fx.repo_dir("api");
    fs::write(dir.join("new.txt"), "x").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "new"]);
    fx.must(&[&CLEAN[..], &["--repo", "api"]].concat());
    let places = bf::verify::content::places_of(&p, &[]).unwrap();
    let now = bf::verify::content::folder_content(&places).unwrap();
    let cx = &mut bf::statecache::Cx::new(&p);
    let log = cx.log_lines().unwrap();
    let said = bf::facts::security::said(cx, &log, &now, &places);
    assert_eq!(said.reminder(&[]), None);
    let line = said.lines();
    assert!(line.starts_with("This content of api was looked at for security faults, and nothing was left open."), "{line}");
    assert!(line.ends_with("The files of web are the same as at the start of this work."), "{line}");
}

#[test]
fn a_finding_marked_as_fixed_leaves_the_page_and_stays_among_the_decisions() {
    let fx = near();
    let (one, two) = (finds(&fx, "A token stands in the log."), finds(&fx, "The upload takes any file."));
    fx.must(&["check", "security", "aside", &one, "--why", "It can wait."]);
    // One that was set aside.
    let o = fx.in_harness("", &["check", "security", "fixed", &one, "--why", "The log drops it."]);
    assert_eq!(o.code, 0, "{}", o.all());
    let line = opens(&fx).1;
    assert!(line.contains(&two) && !line.contains(&one) && !line.contains("set aside"), "{line}");
    let list = fx.must(&["decision", "list"]).stdout;
    let note = format!("The security finding {one} was marked as fixed by the main session: A token stands in the log.");
    assert!(list.contains(&note) && list.contains("The log drops it."), "{list}");
    let data = fx.must(&["decision", "list", "--json"]).json();
    assert_eq!(data["notes"][1]["why"], "The log drops it.", "{data}");
    let log = fx.intent_log_lines();
    let kept = log.iter().find(|l| l["security_fixed"]["finding"] == one.as_str()).unwrap();
    assert_eq!((&kept["kind"], &kept["why"]), (&json!("decision.added"), &json!("The log drops it.")));
    // An open one, after a change: it is not named any more, and the new content still asks for a look.
    commits(&fx, "label.txt", "Order");
    fx.must(&["check", "security", "fixed", &two, "--why", "It checks the kind."]);
    let said = told(&fx).unwrap();
    assert!(said.contains("saw older content") && !said.contains("Next step") && !said.contains(&two), "{said}");
    fx.must(&CLEAN);
    assert_eq!(told(&fx), None);
    verified(&fx, &fx.project(), PASS);
    let line = opens(&fx).1;
    assert!(line.starts_with("This content was looked at for security faults, and nothing was left open.") && !line.contains("S-"), "{line}");
}

#[test]
fn a_finding_fixed_outside_the_files_asks_for_no_second_look() {
    let fx = near();
    let id = finds(&fx, "The key of the server is old.");
    fx.must(&["check", "security", "fixed", &id, "--why", "The key was replaced."]);
    assert_eq!(told(&fx), None);
    let line = opens(&fx).1;
    assert!(line.ends_with(", and what was found was marked as fixed."), "{line}");
    assert!(!line.contains(&id), "{line}");
    // Nobody named the caller, and the list says so.
    let list = fx.must(&["decision", "list"]).stdout;
    assert!(list.contains("was marked as fixed by a caller the engine could not tell:"), "{list}");
}

#[test]
fn only_the_main_session_marks_a_finding_as_fixed_and_only_one_that_is_not_done() {
    let fx = near();
    let id = finds(&fx, "A token stands in the log.");
    let fixed = ["check", "security", "fixed", id.as_str(), "--why", "The log drops it."];
    let o = fx.in_harness("agent-7", &fixed);
    assert!(o.code == 2 && o.stderr.contains("only the main session decides that"), "{}", o.all());
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().to_string_lossy().to_string();
    let there = [&fixed[..], &["--intent", "first"]].concat();
    let o = fx.bf_env(&fx.root, &there, "", &[("BF_STATE_HOME", &state)]);
    assert!(o.code == 2 && o.stderr.contains("does not hold the project's key"), "{}", o.all());
    fx.refused(&fixed[..4]);
    let o = fx.refused(&[&fixed[..], &["--quote", "It is fixed."]].concat());
    assert!(o.stderr.contains("it has no such flag"), "{}", o.stderr);
    let o = fx.refused(&["check", "security", "fixed", "S-000000", "--why", "x"]);
    assert!(o.stderr.contains(&id), "{}", o.stderr);
    assert!(told(&fx).unwrap().contains("Next step: fix it"));
    fx.must(&fixed);
    fx.refused(&fixed);
    fx.refused(&["check", "security", "aside", &id, "--why", "x"]);
    // A finding that a clean pass closed is done too.
    let id = finds(&fx, "Another one.");
    fx.must(&CLEAN);
    fx.refused(&["check", "security", "fixed", &id, "--why", "x"]);
}

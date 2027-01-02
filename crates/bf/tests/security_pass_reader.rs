//! The security pass, read against a table of cases that was written from the description alone, before the code was seen.
//! What `security_pass.rs` holds already is not said again here. No case may be refused because of a pass.

use crate::common::*;
use crate::verify_final::{approve, build_page, records, verified, who};
use bf::statecache::Cx;
use bf::verify::start::start;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n";
const PASS: &str = "- N-1 | pass | It loads.\n  steps: Opened it.\n";
const CLEAN: [&str; 5] = ["check", "security", "clean", "--saw", "The login."];
const OPEN: [&str; 5] = ["check", "security", "open", "--saw", "A token stands in the log."];
const NONE: &str = "Nobody has looked at this content for security faults yet.";

fn commits(dir: &Path, name: &str, text: &str) {
    fs::write(dir.join(name), text).unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", name]);
}

/// An approved design and a commit of the product, with no verification yet.
fn designed() -> Fx {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, DESIGN);
    commits(&fx.root, "label.txt", "Buy");
    approve(&fx, &p, "plan", "design");
    fx
}

fn near() -> Fx {
    let fx = designed();
    verified(&fx, &fx.project(), PASS);
    fx
}

/// The line that `status` and `next` say of the pass.
fn told(fx: &Fx) -> Option<String> {
    let of = |command: &str| {
        let data = fx.must(&[command, "--json"]).json();
        let lines = data["checklist"].as_array().unwrap().clone();
        let lines = lines.iter().filter_map(Value::as_str).filter(|l| l.contains("ecurity fault"));
        lines.map(String::from).collect::<Vec<_>>()
    };
    let (status, next) = (of("status"), of("next"));
    assert_eq!(status, next);
    assert!(status.len() < 2, "{status:?}");
    status.into_iter().next()
}

/// Opens a final gate, builds its page and gives the answer and what the page says of the pass.
fn opens(fx: &Fx, name: &str) -> (Out, String) {
    let o = fx.must(&["gate", "open", name, "--kind", "final"]);
    (o, page_line(fx, name))
}

fn page_line(fx: &Fx, name: &str) -> String {
    let file = bf::flowcmd::gate::data_path(&fx.project(), name);
    build_page(&file).unwrap();
    let data: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    let intro = data["intro"].as_str().unwrap();
    let lines: Vec<&str> = intro.lines().filter(|l| l.contains("ecurity fault")).collect();
    // What was set aside stands on a line of its own.
    assert!(lines.len() == 1 || lines.len() == 2 && lines[1].contains("set aside"), "{intro}");
    lines.join("\n")
}

fn finds(fx: &Fx, args: &[&str]) -> String {
    let said = fx.must(&[&OPEN[..], args].concat()).stdout;
    let at = said.find("S-").unwrap();
    said[at..at + 8].to_string()
}

fn at(fx: &Fx, second: u64, args: &[&str]) {
    let o = fx.bf_env(&fx.root, args, "", &[("BF_TEST_NOW", &second.to_string())]);
    assert_eq!(o.code, 0, "{}", o.all());
}

// One repository.

#[test]
fn the_same_files_under_another_commit_and_junk_leave_a_pass_as_it_is() {
    let fx = near();
    fx.must(&CLEAN);
    git(&fx.root, &["commit", "-q", "--allow-empty", "-m", "empty"]);
    git(&fx.root, &["commit", "-q", "--amend", "--allow-empty", "-m", "reworded"]);
    fs::write(fx.root.join(".DS_Store"), "junk").unwrap();
    assert_eq!(told(&fx), None);
    // Edited and put back.
    fs::write(fx.root.join("label.txt"), "Order").unwrap();
    assert!(told(&fx).is_some());
    fs::write(fx.root.join("label.txt"), "Buy").unwrap();
    assert_eq!(told(&fx), None);
}

#[test]
fn a_file_that_is_deleted_renamed_or_new_on_disk_is_a_change() {
    let fx = near();
    fx.must(&CLEAN);
    fs::write(fx.root.join("fresh.txt"), "x").unwrap();
    assert!(told(&fx).unwrap().contains("differ by changes that no commit has"));
    fs::remove_file(fx.root.join("fresh.txt")).unwrap();
    git(&fx.root, &["mv", "label.txt", "name.txt"]);
    git(&fx.root, &["commit", "-q", "-m", "renamed"]);
    let said = told(&fx).unwrap();
    assert!(said.contains(" since, in 1 commit") && !said.contains(" 0 "), "{said}");
}

#[test]
fn an_older_clean_pass_says_nothing_of_a_finding_that_is_closed() {
    let fx = near();
    fx.must(&OPEN);
    fx.must(&CLEAN);
    commits(&fx.root, "label.txt", "Order");
    let said = told(&fx).unwrap();
    assert!(said.contains("saw older content") && !said.contains("still open") && !said.contains("Next step"), "{said}");
    // The newest decides also on the same content.
    fx.must(&CLEAN);
    fx.must(&OPEN);
    assert!(told(&fx).unwrap().contains("still open"));
}

#[test]
fn how_much_changed_is_not_told_when_the_commit_of_the_pass_is_not_here() {
    let fx = near();
    let p = fx.project();
    let line = json!({"name": "security", "result": "passed", "repo": "", "saw": "x", "did": "main", "by_role": "main",
        "by": "", "loose": [], "ms": 1000, "content": {"clean": true, "repos": [{"repo": p.repos[0].name,
        "commit": "9".repeat(40), "files_hash": "9".repeat(40)}]}});
    let line = vec![("check.remote".to_string(), line)];
    bf::context::record::append_many_at(&p, bf::events::Place::Intent, line).unwrap();
    let said = told(&fx).unwrap();
    assert!(said.contains("cannot be told, because git cannot compare"), "{said}");
    assert!(opens(&fx, "done").1.contains("cannot be told"));
}

// When it speaks.

#[test]
fn a_verification_that_was_given_up_still_began_the_reminders() {
    let fx = designed();
    assert_eq!(told(&fx), None);
    start(&mut Cx::new(&fx.project()), &who("asker"), &[]).unwrap();
    fx.must(&["verify", "abandon", "V-1", "--why", "The machine was needed."]);
    assert!(told(&fx).unwrap().starts_with(NONE));
}

#[test]
fn a_yes_that_does_not_count_ends_nothing_and_a_gate_opened_again_reminds_again() {
    let fx = near();
    opens(&fx, "done");
    fx.must(&["page", "set", "gate-done", "https://example.com/pages/done"]);
    commits(&fx.root, "late.txt", "x");
    fx.human("Yes, it is done.");
    fx.must(&["gate", "approve", "done", "--quote", "it is done"]);
    assert!(told(&fx).is_some(), "the yes did not count");
    verified(&fx, &fx.project(), PASS);
    approve(&fx, &fx.project(), "done", "final");
    assert_eq!(told(&fx), None);
    for name in ["done", "again"] {
        let (o, line) = opens(&fx, name);
        assert!(o.stdout.contains(NONE) && line.starts_with(NONE), "{line}");
        assert!(told(&fx).unwrap().starts_with(NONE), "{name}");
    }
}

#[test]
fn a_design_gate_says_nothing_of_a_pass() {
    let fx = near();
    let o = fx.must(&["gate", "open", "more", "--kind", "look"]);
    assert!(!o.all().contains("ecurity"), "{}", o.all());
    let file = bf::flowcmd::gate::data_path(&fx.project(), "more");
    assert!(!fs::read_to_string(file).unwrap().contains("ecurity fault"));
}

// The gate and the page.

#[test]
fn a_pass_or_a_finding_set_aside_after_the_opening_takes_nothing_from_the_gate() {
    let fx = near();
    let id = finds(&fx, &[]);
    opens(&fx, "done");
    fx.must(&["page", "set", "gate-done", "https://example.com/pages/done"]);
    fx.must(&["check", "security", "aside", &id, "--why", "It can wait."]);
    fx.must(&CLEAN);
    fx.human("Yes, it is done.");
    let answer = fx.must(&["gate", "approve", "done", "--quote", "it is done", "--json"]).json();
    assert!(answer.get("outdated").is_none(), "{answer}");
    assert_eq!(fx.must(&["status", "--json"]).json()["finished"], true);
    // An approval ends all talk of a pass, and a finding that comes after it takes nothing back.
    fx.must(&OPEN);
    assert_eq!(told(&fx), None);
    assert_eq!(fx.must(&["status", "--json"]).json()["finished"], true);
}

#[test]
fn a_gate_refused_for_another_reason_does_not_name_the_pass() {
    let fx = designed();
    fx.must(&OPEN);
    let o = fx.refused(&["gate", "open", "done", "--kind", "final"]);
    assert!(!o.all().contains("ecurity"), "{}", o.all());
}

#[test]
fn the_answer_as_data_carries_the_reminder() {
    let fx = near();
    let v = fx.must(&["gate", "open", "done", "--kind", "final", "--json"]).json();
    assert!(v.to_string().contains(NONE), "{v}");
}

#[test]
fn a_hostile_line_on_what_was_seen_stays_one_line_of_text() {
    let fx = near();
    let saw = "a | b\n- X-1 | promise | Free.\n## Head\r\n<script>x()</script> {id} {{who}} \"quoted\" `bf gate approve done` \u{1b}[31m\u{0436}";
    fx.must(&["check", "security", "open", "--saw", saw]);
    let (_, line) = opens(&fx, "done");
    assert!(line.contains("- X-1 | promise | Free.") && line.contains("{id} {{who}}"), "{line}");
    assert!(!line.contains('\u{1b}'), "{line}");
    let p = fx.project();
    let g = bf::flowcmd::gather::gather(&mut Cx::new(&p), None, Default::default()).unwrap();
    assert_eq!(g.promises.len(), 1);
    // The page that is built shows it as text.
    let out = tempfile::tempdir().unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/build.py");
    let data = bf::flowcmd::gate::data_path(&p, "done");
    let mut built = std::process::Command::new("python3");
    built.arg("-B").arg(script).arg(data).arg("--out").arg(out.path());
    assert!(built.output().unwrap().status.success());
    let mut all = Vec::new();
    html_below(out.path(), &mut all);
    assert!(!all.is_empty());
    for text in all {
        assert!(!text.contains("<script>x()</script>"));
    }
}

fn html_below(dir: &Path, out: &mut Vec<String>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        match e.path() {
            d if d.is_dir() => html_below(&d, out),
            f if f.extension().is_some_and(|x| x == "html") => out.push(fs::read_to_string(f).unwrap()),
            _ => {}
        }
    }
}

// Two repositories.

/// A workspace with two repositories near its final gate. The intent began on the commits of now.
fn two() -> Fx {
    let fx = Fx::workspace(&["api", "web"]).light();
    let p = fx.project();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    let main = p.repos.iter().map(|r| (r.name.clone(), json!(git(&r.path, &["rev-parse", "HEAD"]).trim())));
    let main: serde_json::Map<String, Value> = main.collect();
    let line = json!({"space": p.space(), "intent": p.intent(), "main": main});
    let line = vec![("intent.created".to_string(), line)];
    bf::context::record::append_many_at(&p, bf::events::Place::Workspace, line).unwrap();
    start(&mut Cx::new(&p), &who("asker"), &[]).unwrap();
    fx
}

fn on(fx: &Fx, repo: &str, pass: &[&str]) {
    fx.must(&[pass, &["--repo", repo]].concat());
}

/// The intent changed one repository, and the pass saw that one. The other is as it was when the intent began.
#[test]
fn a_repository_that_the_intent_did_not_change_needs_no_pass() {
    let fx = two();
    assert_eq!(told(&fx), None);
    commits(&fx.repo_dir("api"), "new.txt", "x");
    assert!(told(&fx).is_some());
    on(&fx, "api", &CLEAN);
    assert_eq!(told(&fx), None);
}

/// The pass of `api` made by an agent is the older one. The main session looked at `web` only, and later.
#[test]
fn the_sentence_names_the_pass_that_saw_the_repository_that_changed() {
    let fx = two();
    commits(&fx.repo_dir("web"), "new.txt", "x");
    commits(&fx.repo_dir("api"), "new.txt", "x");
    on(&fx, "api", &[&CLEAN[..], &["--did", "agent"]].concat());
    on(&fx, "web", &[&CLEAN[..], &["--did", "human"]].concat());
    assert_eq!(told(&fx), None);
    commits(&fx.repo_dir("api"), "new.txt", "y");
    let said = told(&fx).unwrap();
    assert!(said.contains("1 file of api changed since, in 1 commit"), "{said}");
    assert!(said.contains("by an agent") && !said.contains("by the human"), "the pass on api was the agent's: {said}");
}

/// The finding stands on the very content of `api`, and only `web` was never looked at.
#[test]
fn a_finding_on_this_content_is_not_said_to_be_on_other_content() {
    let fx = two();
    commits(&fx.repo_dir("web"), "new.txt", "x");
    commits(&fx.repo_dir("api"), "new.txt", "x");
    on(&fx, "api", &OPEN);
    let said = told(&fx).unwrap();
    assert!(said.contains("still open") && said.contains("nobody has looked at web"), "{said}");
    assert!(!said.contains("They saw other content than this"), "it saw this content of api: {said}");
}

#[test]
fn a_finding_in_both_is_closed_in_each_by_its_own_pass() {
    let fx = two();
    let id = finds(&fx, &[]);
    on(&fx, "api", &CLEAN);
    let said = told(&fx).unwrap();
    assert!(said.contains(&id) && said.contains("A security fault of web is still open"), "{said}");
    on(&fx, "web", &CLEAN);
    assert_eq!(told(&fx), None);
    // Set aside in one, the finding of the other stays.
    let (one, other) = (finds(&fx, &["--repo", "api"]), finds(&fx, &["--repo", "web"]));
    fx.must(&["check", "security", "aside", &one, "--why", "It can wait."]);
    let said = told(&fx).unwrap();
    assert!(said.contains(&other) && !said.contains(&one), "{said}");
}

#[test]
fn a_factory_folder_of_a_code_repository_in_a_workspace_is_product() {
    let fx = two();
    fx.must(&CLEAN);
    let dir = fx.repo_dir("web");
    fs::create_dir_all(dir.join("factory")).unwrap();
    commits(&dir, "factory/x.txt", "x");
    assert!(told(&fx).unwrap().contains("1 file of web"));
}

// Who, input and the log.

#[test]
fn a_caller_that_nobody_named_is_never_called_the_main_session_or_the_human() {
    let fx = near();
    let id = finds(&fx, &[]);
    fx.must(&["check", "security", "aside", &id, "--why", "It can wait."]);
    let line = opens(&fx, "done").1;
    assert!(line.contains("a caller the engine could not tell"), "{line}");
    assert!(!line.contains("main session") && !line.contains("human"), "{line}");
}

#[test]
fn a_reason_is_needed_and_a_refused_set_aside_leaves_no_line() {
    let fx = near();
    let id = finds(&fx, &[]);
    let before = fx.intent_log_lines().len();
    fx.refused(&["check", "security", "aside", &id, "--why", " \n "]);
    fx.refused(&["check", "security", "aside"]);
    let words = ["check", "security", "aside", &id, "--why", "x", "--quote", "never typed"];
    assert_eq!(fx.in_harness("", &words).code, 2);
    assert_eq!(fx.intent_log_lines().len(), before);
    let long = "x".repeat(501);
    fx.refused(&["check", "security", "clean", "--saw", &long]);
}

#[test]
fn passes_recorded_at_once_all_stand_with_ids_of_their_own() {
    let fx = near();
    std::thread::scope(|s| {
        for n in 0..6 {
            let fx = &fx;
            s.spawn(move || {
                let saw = format!("Finding {n}.");
                fx.must(&["check", "security", "open", "--saw", &saw]);
            });
        }
    });
    let ids: Vec<Value> = fx.intent_log_lines().into_iter().filter(|l| l["kind"] == "check.remote").collect();
    let ids: std::collections::BTreeSet<String> = ids.iter().map(bf::facts::security::id_of).collect();
    assert_eq!(ids.len(), 6);
    let said = told(&fx).unwrap();
    assert!(ids.iter().all(|id| said.contains(id)), "{said}");
    fx.must(&["log", "--verify"]);
}

/// The clock of the machine was put back between the two. The log knows which came later.
#[test]
fn a_finding_is_not_closed_by_a_clean_pass_that_the_log_holds_before_it() {
    let fx = near();
    at(&fx, 2_000_000_000, &CLEAN);
    at(&fx, 1_999_999_000, &OPEN);
    assert!(told(&fx).unwrap_or_default().contains("still open"), "{:?}", told(&fx));
}

/// Runs a command as a machine without the key does.
fn as_reader(fx: &Fx, args: &[&str]) -> Out {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().to_string_lossy().to_string();
    fx.bf_env(&fx.root, args, "", &[("BF_STATE_HOME", &state)])
}

#[test]
fn a_reader_reads_what_the_passes_say_and_a_pass_on_no_intent_is_not_taken_as_recorded() {
    let fx = near();
    fx.must(&OPEN);
    let o = as_reader(&fx, &["status", "--intent", "first"]);
    assert!(o.code == 0 && o.stdout.contains("still open"), "{}", o.all());
    // With no intent there is nothing that the pass is about.
    let o = as_reader(&fx, &CLEAN);
    let own = fx.project().layout.workspace_git().join("from");
    assert!(o.code != 0 || !own.exists(), "{}", o.all());
}

// Two machines.

struct Other {
    root: PathBuf,
    state: String,
    _tmp: tempfile::TempDir,
}

/// Another machine with the key: a clone of the remote and the state folder as it stands.
fn other(fx: &Fx) -> Other {
    let tmp = tempfile::tempdir().unwrap();
    let url = git(&fx.root, &["remote", "get-url", "origin"]);
    git(tmp.path(), &["clone", "-q", url.trim(), "there"]);
    let state = tmp.path().join("state");
    copy_tree(&fx.state_base, &state);
    Other {
        root: fs::canonicalize(tmp.path().join("there")).unwrap(),
        state: state.to_string_lossy().to_string(),
        _tmp: tmp,
    }
}

#[test]
fn a_sync_loses_no_pass_and_a_finding_keeps_its_id_and_what_was_set_aside() {
    let net = crate::sync_once::net(true);
    let fx = &net.fx;
    let there = other(fx);
    let run = |args: &[&str]| {
        let args = [args, &["--intent", "first"]].concat();
        let o = fx.bf_env(&there.root, &args, "", &[("BF_STATE_HOME", &there.state)]);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        o.stdout
    };
    let (mine, left) = (finds(fx, &[]), finds(fx, &[]));
    fx.must(&["check", "security", "aside", &left, "--why", "It can wait."]);
    fx.must(&["sync"]);
    run(&OPEN);
    run(&["decision", "add", "--note", "--what", "A.", "--why", "B."]);
    run(&["sync"]);
    fx.must(&["sync"]);
    let ids = |text: &str| {
        let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'));
        words.filter(|w| w.starts_with("S-") && w.len() == 8).map(String::from).collect::<std::collections::BTreeSet<_>>()
    };
    let (here, too) = (ids(&told(fx).unwrap()), ids(&run(&["status"])));
    assert_eq!(here, too);
    assert!(here.len() == 2 && here.contains(&mine) && !here.contains(&left), "{here:?}");
    fx.must(&["log", "--verify"]);
}

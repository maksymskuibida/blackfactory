//! `bf verify start` and `bf verify record` of the one flow, called through the library: the facts are
//! gathered, the deciding function answers, and what it allows is written. Every "no" has a test, and a
//! failing verification is recorded.

use crate::common;
use bf::context::caller::Caller;
use bf::refusal::Fail;
use bf::statecache::Cx;
use bf::verify::record::{record, Handed, Recorded};
use bf::verify::start::{start, Started};
use bf::verify::tokens;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};

const DESIGN: &str = "# Design\n\napprove: rule\n\n## Requirements\n\n- N-1 | promise | The page loads in a second.\n- N-2 | promise | Nothing is shown in English.\n";

fn who(session: &str, agent: &str) -> Caller {
    Caller {
        session: session.into(),
        agent: agent.into(),
        agent_type: String::new(),
    }
}

fn setup() -> (Fx, bf::store::Project) {
    let fx = Fx::light_intent();
    let p = fx.project();
    let dir = p.records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), DESIGN).unwrap();
    (fx, p)
}

fn started(p: &bf::store::Project) -> Started {
    start(&mut Cx::new(p), &who("asker", ""), &[]).unwrap()
}

fn results_file(text: &str) -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("results.md");
    fs::write(&f, text).unwrap();
    (d, f)
}

const ALL_PASS: &str = "## Results\n- N-1 | pass | It loads.\n  steps: Opened it.\n- N-2 | pass | No English.\n  steps: Read every screen.\n";

fn try_record(
    p: &bf::store::Project,
    by: &Caller,
    token: &str,
    file: &Path,
    dir: &Path,
) -> Result<Recorded, Fail> {
    let dirs = vec![dir.display().to_string()];
    record(
        &mut Cx::new(p),
        by,
        &Handed {
            token,
            file,
            dirs: &dirs,
        },
    )
}

fn reasons_of(r: Result<Recorded, Fail>) -> String {
    match r {
        Err(Fail::Refused(r)) => format!("{} | {}", r.refused, r.because),
        other => panic!("a refusal was expected, got {other:?}"),
    }
}

fn kinds(p: &bf::store::Project) -> Vec<String> {
    bf::events::load_log(p)
        .unwrap()
        .events
        .iter()
        .map(|e| e["kind"].as_str().unwrap_or("").to_string())
        .collect()
}

fn count(p: &bf::store::Project, kind: &str) -> usize {
    kinds(p).iter().filter(|k| *k == kind).count()
}

#[test]
fn a_start_gives_the_brief_and_a_token_and_a_new_start_drops_the_old_token() {
    let (_fx, p) = setup();
    let one = started(&p);
    assert_eq!(one.n, 1);
    assert_eq!(one.promises, 2);
    assert!(one.brief.to_lowercase().contains("trust nothing"), "{}", one.brief);
    assert!(one.brief.contains("N-1") && one.brief.contains("N-2"));
    assert_eq!(tokens::n_of(&p, &one.token), Some(1));
    assert_eq!(count(&p, "verify.started"), 1);
    let two = started(&p);
    assert_eq!(two.n, 2);
    assert_eq!(tokens::n_of(&p, &one.token), None, "the older token is dropped");
    assert_eq!(tokens::n_of(&p, &two.token), Some(2));
}

#[test]
fn a_different_identity_records_a_passing_verification_with_steps() {
    let (fx, p) = setup();
    let s = started(&p);
    let (_d, file) = results_file(ALL_PASS);
    let done = try_record(&p, &who("verifier", ""), &s.token, &file, &fx.root).unwrap();
    assert!(done.passing && done.current, "{done:?}");
    assert!(done.failed.is_empty());
    assert_eq!(count(&p, "verify.recorded"), 1);
    assert_eq!(tokens::n_of(&p, &s.token), None, "the token is spent");
    let log = bf::events::load_log(&p).unwrap().events;
    let ev = log.iter().find(|e| e["kind"] == "verify.recorded").unwrap();
    assert_eq!(ev["holder"], "verifier");
    assert_eq!(ev["first_seen"], "unknown", "no session file said when it first met the engine");
    assert_eq!(ev["items"][0]["said"], "It loads.");
}

#[test]
fn a_pass_with_receipts_of_this_verification_counts() {
    let (fx, p) = setup();
    let s = started(&p);
    let (id, _) = receipt(&fx, &p, &s.token);
    let done = record_with(&fx, &p, &s.token, &id);
    assert!(done.passing, "{done:?}");
}

#[test]
fn the_asker_cannot_verify_its_own_request_and_the_token_stays() {
    let (fx, p) = setup();
    let s = started(&p);
    let (_d, file) = results_file(ALL_PASS);
    let said = reasons_of(try_record(&p, &who("asker", ""), &s.token, &file, &fx.root));
    assert!(said.to_lowercase().contains("asked"), "{said}");
    assert_eq!(count(&p, "verify.recorded"), 0);
    assert_eq!(tokens::n_of(&p, &s.token), Some(1));
}

#[test]
fn an_agent_of_the_askers_session_is_another_identity() {
    let (fx, p) = setup();
    let s = started(&p);
    let (_d, file) = results_file(ALL_PASS);
    let done = try_record(&p, &who("asker", "agent-7"), &s.token, &file, &fx.root).unwrap();
    assert!(done.passing);
}

#[test]
fn a_record_with_no_token_or_a_made_up_token_is_refused() {
    let (fx, p) = setup();
    let _s = started(&p);
    let (_d, file) = results_file(ALL_PASS);
    for token in ["", "made-up"] {
        let said = reasons_of(try_record(&p, &who("verifier", ""), token, &file, &fx.root));
        assert!(said.to_lowercase().contains("token"), "{said}");
    }
    assert_eq!(count(&p, "verify.recorded"), 0);
}

#[test]
fn a_spent_token_cannot_record_again() {
    let (fx, p) = setup();
    let s = started(&p);
    let (_d, file) = results_file(ALL_PASS);
    try_record(&p, &who("verifier", ""), &s.token, &file, &fx.root).unwrap();
    reasons_of(try_record(&p, &who("verifier", ""), &s.token, &file, &fx.root));
    assert_eq!(count(&p, "verify.recorded"), 1);
}

#[test]
fn a_dirty_folder_is_refused() {
    let (fx, p) = setup();
    let s = started(&p);
    fs::write(fx.root.join("stray.txt"), "not committed\n").unwrap();
    let (_d, file) = results_file(ALL_PASS);
    let said = reasons_of(try_record(&p, &who("verifier", ""), &s.token, &file, &fx.root));
    assert!(said.to_lowercase().contains("clean"), "{said}");
    assert_eq!(count(&p, "verify.recorded"), 0);
}

#[test]
fn a_folder_with_other_content_is_refused() {
    let (fx, p) = setup();
    let s = started(&p);
    fs::write(fx.root.join("later.txt"), "a later commit\n").unwrap();
    git(&fx.root, &["add", "later.txt"]);
    git(&fx.root, &["commit", "-q", "-m", "later"]);
    let (_d, file) = results_file(ALL_PASS);
    let said = reasons_of(try_record(&p, &who("verifier", ""), &s.token, &file, &fx.root));
    assert!(said.to_lowercase().contains("content"), "{said}");
    assert_eq!(count(&p, "verify.recorded"), 0);
}

#[test]
fn a_results_file_that_cannot_be_read_is_an_input_error_naming_the_file() {
    let (fx, p) = setup();
    let s = started(&p);
    let (_d, file) = results_file("## Results\n- N-1 | maybe | Not sure.\n");
    let e = try_record(&p, &who("verifier", ""), &s.token, &file, &fx.root).unwrap_err();
    let said = match e {
        Fail::Error(e) => e,
        other => panic!("{other:?}"),
    };
    assert!(said.contains("results.md") && said.contains("maybe"), "{said}");
    assert_eq!(count(&p, "verify.recorded"), 0);
}

#[test]
fn a_missing_item_a_failing_item_and_a_bad_receipt_are_recorded_as_a_verification_that_did_not_pass() {
    let (fx, p) = setup();
    let (_d, file) = results_file("- N-1 | pass | It loads.\n  steps: Opened it.\n");
    let s = started(&p);
    let missing = try_record(&p, &who("v1", ""), &s.token, &file, &fx.root).unwrap();
    assert!(!missing.passing);
    assert!(missing.failed.is_empty(), "the one item passed");
    assert_eq!(missing.why.len(), 1, "{:?}", missing.why);
    assert!(missing.why[0].contains("N-2") && missing.why[0].contains("no item"), "{:?}", missing.why);
    let s = started(&p);
    let (_d2, file) = results_file(
        "- N-1 | pass | It loads.\n  steps: Opened it.\n- N-2 | fail | English on the login screen.\n  steps: Read it.\n",
    );
    let failing = try_record(&p, &who("v2", ""), &s.token, &file, &fx.root).unwrap();
    assert!(!failing.passing);
    assert_eq!(failing.failed, vec!["N-2".to_string()]);
    assert!(failing.why[0].contains("English on the login screen."), "{:?}", failing.why);
    let s = started(&p);
    let (_d3, file) = results_file(
        "- N-1 | pass | It loads.\n  receipts: rc-99999\n- N-2 | pass | Fine.\n  steps: Read it.\n",
    );
    let bad = try_record(&p, &who("v3", ""), &s.token, &file, &fx.root).unwrap();
    assert!(!bad.passing);
    assert_eq!(bad.failed, vec!["N-1".to_string()]);
    assert!(bad.why[0].contains("rc-99999"), "{:?}", bad.why);
    let s = started(&p);
    let (_d4, file) = results_file(&format!("{ALL_PASS}- N-3 | pass | More.\n  steps: Read it.\n"));
    let extra = try_record(&p, &who("v4", ""), &s.token, &file, &fx.root).unwrap();
    assert!(!extra.passing && extra.why[0].contains("N-3"), "{:?}", extra.why);
    assert_eq!(count(&p, "verify.recorded"), 4, "each failing verification is recorded");
}

fn verified(fx: &Fx, p: &bf::store::Project, text: &str) -> Recorded {
    let s = started(p);
    let (_d, file) = results_file(text);
    try_record(p, &who("verifier", ""), &s.token, &file, &fx.root).unwrap()
}

#[test]
fn show_says_the_newest_verification_with_each_result_and_when_it_is_stale() {
    let (fx, p) = setup();
    let none = bf::verify::summary::current(&mut Cx::new(&p)).unwrap();
    assert!(none.is_none());
    assert_eq!(bf::verify::summary::json(None)["verification"], serde_json::Value::Null);
    verified(&fx, &p, ALL_PASS);
    let s = bf::verify::summary::current(&mut Cx::new(&p)).unwrap().unwrap();
    assert!(s.current && s.passing);
    assert_eq!(s.results.len(), 2);
    assert_eq!(s.results[0].said, "It loads.");
    let said = bf::verify::summary::text(Some(&s));
    assert!(said.contains("V-1") && said.contains("N-2") && said.contains("not known"), "{said}");
    fs::write(fx.root.join("more.txt"), "changed\n").unwrap();
    let stale = bf::verify::summary::current(&mut Cx::new(&p)).unwrap().unwrap();
    assert!(!stale.current);
}

/// A receipt of a run for the verification of the token, and its file.
fn receipt(fx: &Fx, p: &bf::store::Project, token: &str) -> (String, PathBuf) {
    registered(p, "load", &["true"]);
    let made = fx.must(&["verify", "run", "--json", "--token", token, "load"]).json();
    let id = made["id"].as_str().unwrap().to_string();
    let path = p.receipts_dir().join(format!("{id}.toml"));
    (id, path)
}

fn record_with(fx: &Fx, p: &bf::store::Project, token: &str, id: &str) -> Recorded {
    let (_d, file) = results_file(&format!(
        "- N-1 | pass | It loads.\n  receipts: {id}\n- N-2 | pass | Fine.\n  steps: Read it.\n"
    ));
    try_record(p, &who("verifier", ""), token, &file, &fx.root).unwrap()
}

#[test]
fn a_changed_receipt_does_not_count_as_proof() {
    let (fx, p) = setup();
    let s = started(&p);
    let (id, path) = receipt(&fx, &p, &s.token);
    let text = fs::read_to_string(&path).unwrap();
    let changed = text.replace("\"true\"", "\"false\"");
    assert_ne!(changed, text, "the receipt holds the command");
    fs::write(&path, changed).unwrap();
    let done = record_with(&fx, &p, &s.token, &id);
    assert!(!done.passing);
    assert_eq!(done.failed, vec!["N-1".to_string()]);
}

/// A receipt with a good seal that is like one of the open verification, but for one field.
fn receipt_but(fx: &Fx, p: &bf::store::Project, token: &str, field: &str, value: &str) -> String {
    let (id, path) = receipt(fx, p, token);
    let mut v: serde_json::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    v[field] = serde_json::json!(value);
    v.as_object_mut().unwrap().remove("seal");
    v["seal"] = serde_json::json!(bf::evidence::seal(&p.read_key().unwrap(), &v));
    fs::write(&path, toml::to_string(&v).unwrap()).unwrap();
    id
}

#[test]
fn a_receipt_of_other_content_or_of_no_checkout_of_the_engine_does_not_count() {
    for (field, value, why) in [
        ("content_hash", "0".repeat(40), "other files"),
        ("commit", String::new(), "did not run in the checkout"),
        ("commit", "1".repeat(40), "did not run in the checkout"),
    ] {
        let (fx, p) = setup();
        let s = started(&p);
        let id = receipt_but(&fx, &p, &s.token, field, &value);
        let done = record_with(&fx, &p, &s.token, &id);
        assert!(!done.passing);
        assert!(done.why[0].contains(why), "{field}: {:?}", done.why);
    }
}

#[test]
fn a_receipt_whose_content_or_commit_was_written_over_loses_its_seal() {
    for (field, now) in [("content_hash", "0".repeat(40)), ("commit", "1".repeat(40))] {
        let (fx, p) = setup();
        let s = started(&p);
        let (id, path) = receipt(&fx, &p, &s.token);
        let mut v: serde_json::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(!v[field].as_str().unwrap().is_empty());
        v[field] = serde_json::json!(now);
        fs::write(&path, toml::to_string(&v).unwrap()).unwrap();
        let forged = record_with(&fx, &p, &s.token, &id);
        assert!(!forged.passing);
        assert!(forged.why[0].contains("seal"), "{field}: {:?}", forged.why);
    }
}

#[test]
fn show_finds_a_verification_by_its_number_after_a_newer_one() {
    let (fx, p) = setup();
    verified(&fx, &p, "- N-1 | fail | Slow.\n  steps: Timed it.\n- N-2 | pass | Fine.\n  steps: Read it.\n");
    verified(&fx, &p, ALL_PASS);
    let open = started(&p);
    let show = |n: &str| bf::verify::summary::numbered(&mut Cx::new(&p), n);
    let one = show("V-1").unwrap();
    assert!(one.n == 1 && !one.passing && one.results[0].said == "Slow.");
    assert!(show("V-2").unwrap().passing);
    let said = |n: &str| match show(n) {
        Err(Fail::Error(e)) => e,
        other => panic!("{other:?}"),
    };
    assert_eq!(open.n, 3);
    assert!(said("V-3").contains("not recorded"), "{}", said("V-3"));
    assert!(said("V-9").contains("No verification"), "{}", said("V-9"));
    assert_eq!(bf::verify::summary::current(&mut Cx::new(&p)).unwrap().unwrap().n, 2);
}

#[test]
fn the_brief_says_how_each_promise_stands() {
    let (_fx, p) = setup();
    let s = started(&p);
    let not_yet = bf::strings::t("verify.brief.state_not_yet", &[("id", "N-1")]);
    let approved = bf::strings::t("verify.brief.state_approved", &[("id", "N-1")]);
    assert!(s.brief.contains(&not_yet) && !s.brief.contains(&approved), "{}", s.brief);
}

#[test]
fn anybody_with_the_token_may_run_a_check_and_the_receipt_names_nobody() {
    let (fx, p) = setup();
    let s = bf::verify::start::start(&mut Cx::new(&p), &who("lead", ""), &[]).unwrap();
    let env = [("CLAUDE_CODE_SESSION_ID", "lead")];
    registered(&p, "x", &["true"]);
    let args = ["verify", "run", "--token", &s.token, "x"];
    let said = serde_json::json!({"session_id": "lead", "cwd": fx.root, "hook_event_name": "PreToolUse",
        "tool_name": "Bash", "tool_input": {"command": format!("bf {}", args.join(" "))}});
    fx.bf_stdin(&fx.root, &["guard"], &said.to_string());
    let o = fx.bf_env(&fx.root, &args, "", &env);
    assert_eq!(o.code, 0, "the one who asked may run it too: {}", o.all());
    let rs = bf::evidence::load_receipts(&p).unwrap();
    assert!(rs[0].seal_ok && rs[0].v["ran_by"].as_str().unwrap_or("").is_empty());
    assert!(record_with(&fx, &p, &s.token, rs[0].id()).passing);
}

#[test]
fn the_no_to_a_token_says_whether_it_was_used_or_a_newer_start_took_it() {
    let (fx, p) = setup();
    let (_d, file) = results_file(ALL_PASS);
    let old = started(&p);
    let new = started(&p);
    let said = |token: &str| reasons_of(try_record(&p, &who("verifier", ""), token, &file, &fx.root));
    let old = said(&old.token);
    assert!(old.contains("V-1") && old.contains("newer verification"), "{old}");
    try_record(&p, &who("verifier", ""), &new.token, &file, &fx.root).unwrap();
    let used = said(&new.token);
    assert!(used.contains("V-2") && !used.contains("newer verification"), "{used}");
}

#[test]
fn giving_up_a_newer_verification_gives_the_one_before_it_back_to_its_verifier() {
    let (fx, p) = setup();
    let first = started(&p);
    let second = started(&p);
    registered(&p, "x", &["true"]);
    let run = ["verify", "run", "--token", &first.token, "x"];
    fx.refused(&run);
    fx.must(&["verify", "abandon", "V-2", "--why", "Started by mistake."]);
    fx.must(&run);
    let (_d, file) = results_file("- N-1 | fail | It does not load.\n  steps: Opened it.\n");
    let gone = try_record(&p, &who("verifier", ""), &second.token, &file, &fx.root);
    let gone = reasons_of(gone);
    assert!(gone.contains("given up") && !gone.contains("newer verification"), "{gone}");
    let done = try_record(&p, &who("verifier", ""), &first.token, &file, &fx.root).unwrap();
    assert_eq!((done.n, done.passing), (1, false), "a result that fails is recorded too");
    fx.refused(&run);
}

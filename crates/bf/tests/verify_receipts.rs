//! A verifier's receipt: a command run under a free name, with no check record and no unit, sealed with the
//! verification, the intent and the repository it was made for.

use crate::common;
use bf::evidence::free::{run, FreeRun};
use bf::evidence::{self, Receipt};
use bf::refusal::Fail;
use bf::statecache::Cx;
use common::*;
use std::fs;

fn words(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn ask<'a>(name: &'a str, argv: &'a [String], dir: &'a std::path::Path) -> FreeRun<'a> {
    FreeRun {
        name,
        intent: "intent-one",
        verification: "V-1",
        repo: "main",
        argv,
        dir,
        made: None,
        by: "",
    }
}

/// An intent of the one flow in a project whose checks run in the sandbox.
fn sandboxed() -> Fx {
    let fx = Fx::sandboxed().light();
    assert_eq!(fx.human("a first word").code, 0);
    fx
}

fn receipt_named(p: &bf::store::Project, id: &str) -> Receipt {
    evidence::load_receipts(p)
        .unwrap()
        .into_iter()
        .find(|r| r.id() == id)
        .unwrap_or_else(|| panic!("receipt {id} not found"))
}

fn refused(r: Result<serde_json::Value, Fail>) -> String {
    match r {
        Err(Fail::Refused(r)) => format!("{} {}", r.refused, r.because),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_command_under_a_free_name_writes_a_sealed_receipt_that_counts() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let argv = words(&["true"]);
    let v = run(&mut Cx::uncached(&p), &ask("unit-tests", &argv, &fx.root)).unwrap();
    let r = receipt_named(&p, v["id"].as_str().unwrap());
    assert!(r.seal_ok, "a receipt the engine wrote has a good seal");
    assert!(!r.stale, "a free name has no check record and is not stale");
    assert!(r.passes());
    assert_eq!(r.check(), "unit-tests");
    assert_eq!(r.v["verification"], "V-1");
    assert_eq!(r.v["intent"], "intent-one");
    assert_eq!(r.v["repo"], "main");
    assert_eq!(r.content(), p.content_hash(&fx.root).unwrap());
    assert!(r.v["unit"].is_null() || r.v.get("unit").is_none());
}

/// A check with no sandbox, as on a system that has none, says so in its receipt and counts like any other.
#[test]
fn a_receipt_of_a_run_without_a_sandbox_says_so_and_still_passes() {
    let fx = Fx::new_with(Switch::Off).light();
    assert_eq!(fx.human("a first word").code, 0);
    let p = fx.project();
    let argv = words(&["true"]);
    let v = run(&mut Cx::uncached(&p), &ask("plain", &argv, &fx.root)).unwrap();
    let r = receipt_named(&p, v["id"].as_str().unwrap());
    assert_eq!(r.v["sandbox"], "none");
    assert!(r.seal_ok && r.passes());
}

#[test]
fn a_failing_command_is_a_receipt_that_does_not_pass() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let argv = words(&["false"]);
    let v = run(&mut Cx::uncached(&p), &ask("fails", &argv, &fx.root)).unwrap();
    let r = receipt_named(&p, v["id"].as_str().unwrap());
    assert!(r.seal_ok);
    assert!(!r.passes());
    assert_eq!(r.v["exit"], 1);
}

#[test]
fn the_seal_covers_the_verification_the_intent_and_the_repository() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let argv = words(&["true"]);
    let v = run(&mut Cx::uncached(&p), &ask("sealed", &argv, &fx.root)).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let path = p.receipts_dir().join(format!("{id}.toml"));
    let text = fs::read_to_string(&path).unwrap();
    for (field, was, now) in [
        ("verification", "V-1", "V-2"),
        ("intent", "intent-one", "intent-two"),
        ("repo", "main", "other"),
    ] {
        let line = format!("{field} = \"{was}\"");
        assert!(text.contains(&line), "{field} is in the file");
        fs::write(&path, text.replace(&line, &format!("{field} = \"{now}\""))).unwrap();
        assert!(
            !receipt_named(&p, &id).seal_ok,
            "a receipt moved to another {field} loses its seal"
        );
    }
    fs::write(&path, &text).unwrap();
    assert!(receipt_named(&p, &id).seal_ok);
}

#[test]
fn a_receipt_sealed_before_the_new_fields_still_verifies() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let key = evidence::read_key(&p).expect("the fixture has a sealing key");
    let old = serde_json::json!({
        "type": "run", "check": "C-1", "unit": "U-1", "command": "true", "exit": 0,
        "content_hash": "abc", "output_hash": "def", "at": "now", "program": "/bin/sh",
    });
    let mut same = old.clone();
    same["verification"] = serde_json::json!("");
    same["repo"] = serde_json::json!("");
    assert_eq!(
        evidence::seal(&key, &old),
        evidence::seal(&key, &same),
        "empty new fields are not sealed, so an older seal is the same"
    );
    let mut with = old.clone();
    with["verification"] = serde_json::json!("V-1");
    assert_ne!(evidence::seal(&key, &old), evidence::seal(&key, &with));
}

#[test]
fn a_command_that_changes_the_files_gets_no_receipt() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let argv = words(&["sh", "-c", "echo made > made-by-the-command.txt"]);
    let said = refused(run(&mut Cx::uncached(&p), &ask("writes", &argv, &fx.root)));
    assert!(said.contains("writes"), "{said}");
    assert!(said.contains("changed the files"), "{said}");
    assert!(
        evidence::load_receipts(&p).unwrap().is_empty(),
        "no receipt is written for a run that changed the content"
    );
}

#[test]
fn a_shell_operator_is_refused_and_so_are_an_empty_name_and_no_command() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let both = words(&["true", "&&", "true"]);
    assert!(refused(run(&mut Cx::uncached(&p), &ask("ops", &both, &fx.root))).contains("&&"));
    let one = words(&["true"]);
    assert!(refused(run(&mut Cx::uncached(&p), &ask("two words", &one, &fx.root))).contains("two words"));
    assert!(refused(run(&mut Cx::uncached(&p), &ask("", &one, &fx.root))).contains("empty"));
    let none: Vec<String> = Vec::new();
    assert!(refused(run(&mut Cx::uncached(&p), &ask("nothing", &none, &fx.root))).contains("no command"));
}

#[test]
fn a_hand_written_receipt_is_ignored() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let content = p.content_hash(&fx.root).unwrap();
    let forged = format!(
        "id = \"rc-00042\"\ntype = \"run\"\ncheck = \"unit-tests\"\nintent = \"intent-one\"\nverification = \"V-1\"\nrepo = \"main\"\ncommand = \"true\"\nexit = 0\ncontent_hash = \"{content}\"\noutput_hash = \"00\"\nbytes = 0\nat = \"2026-01-01T00:00:00Z\"\n"
    );
    fs::create_dir_all(p.receipts_dir()).unwrap();
    let path = p.receipts_dir().join("rc-00042.toml");
    fs::write(&path, &forged).unwrap();
    let r = receipt_named(&p, "rc-00042");
    assert!(!r.seal_ok && !r.passes(), "a receipt with no seal counts for nothing");
    fs::write(&path, format!("{forged}seal = \"{}\"\n", "ab".repeat(32))).unwrap();
    let r = receipt_named(&p, "rc-00042");
    assert!(!r.seal_ok && !r.passes(), "a made-up seal is no better");
}

#[test]
fn a_word_that_could_pass_for_several_fields_is_refused_and_breaks_a_seal() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let sly = words(&["false", "\u{1f}exit=0\u{1f}content_hash=x"]);
    let said = refused(run(&mut Cx::uncached(&p), &ask("sly", &sly, &fx.root)));
    assert!(said.contains("0x1F"), "{said}");
    // One that was sealed before that: the seal is right, and it could have been moved between the fields.
    let argv = words(&["true"]);
    let v = run(&mut Cx::uncached(&p), &ask("plain", &argv, &fx.root)).unwrap();
    let id = v["id"].as_str().unwrap();
    let path = p.receipts_dir().join(format!("{id}.toml"));
    let mut v: serde_json::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    v["command"] = serde_json::json!("false \u{1f}exit=0");
    v.as_object_mut().unwrap().remove("seal");
    v["seal"] = serde_json::json!(evidence::seal(&evidence::read_key(&p).unwrap(), &v));
    fs::write(&path, toml::to_string(&v).unwrap()).unwrap();
    assert!(!receipt_named(&p, id).seal_ok);
}

#[test]
fn a_receipt_for_other_content_is_not_the_content_now() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let argv = words(&["true"]);
    let v = run(&mut Cx::uncached(&p), &ask("early", &argv, &fx.root)).unwrap();
    fs::write(fx.root.join("later.txt"), "a file made after the run\n").unwrap();
    let r = receipt_named(&p, v["id"].as_str().unwrap());
    assert!(r.seal_ok);
    assert_ne!(
        r.content(),
        p.content_hash(&fx.root).unwrap(),
        "the receipt is bound to the files it ran on, and the files have changed"
    );
}

#[test]
fn a_copied_receipt_is_not_a_second_receipt() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let argv = words(&["true"]);
    let v = run(&mut Cx::uncached(&p), &ask("once", &argv, &fx.root)).unwrap();
    let id = v["id"].as_str().unwrap();
    let dir = p.receipts_dir();
    fs::copy(dir.join(format!("{id}.toml")), dir.join("rc-00009.toml")).unwrap();
    assert_eq!(
        evidence::load_receipts(&p).unwrap().len(),
        1,
        "a receipt's id is its file name"
    );
}

#[test]
fn a_command_cannot_plant_a_git_hook_or_edit_the_git_config() {
    if !bf::sandbox::available() {
        return;
    }
    let fx = sandboxed();
    let p = fx.project();
    let hook = fx.root.join(".git/hooks/post-commit");
    let config = fx.root.join(".git/config");
    let before = fs::read_to_string(&config).unwrap();
    let line = format!(
        "echo planted > {} ; echo '[alias] x = y' >> {}",
        hook.display(),
        config.display()
    );
    let argv = words(&["sh", "-c", &line]);
    let _ = run(&mut Cx::uncached(&p), &ask("plants", &argv, &fx.root));
    assert!(!hook.exists(), "the sandbox keeps a command out of .git/hooks");
    assert_eq!(fs::read_to_string(&config).unwrap(), before);
}

pub(crate) fn token_of(fx: &Fx, n: u64) -> String {
    let token = bf::flowcmd::token::fresh().unwrap();
    let p = fx.project();
    let places = bf::verify::content::places_of(&p, &[]).unwrap();
    let content = bf::verify::content::started_content(&places).unwrap();
    let mut line = bf::flowcmd::events::verify_started(n, "asker", &content, "");
    line["token_hash"] = serde_json::json!(bf::flowcmd::token::hash(&token));
    bf::context::record::append(&p, "verify.started", line).unwrap();
    token
}

#[test]
fn verify_run_with_the_verifiers_token_writes_a_receipt_for_that_verification() {
    let fx = Fx::light_intent();
    let token = token_of(&fx, 4);
    registered(&fx.project(), "unit-tests", &["true"]);
    let o = fx.must(&["verify", "run", "--token", &token, "unit-tests"]);
    assert!(o.stdout.contains("unit-tests"), "{}", o.all());
    let rs = evidence::load_receipts(&fx.project()).unwrap();
    assert_eq!(rs.len(), 1);
    let r = &rs[0];
    assert!(r.seal_ok && r.passes());
    assert_eq!(r.v["verification"], "V-4");
    assert_eq!(r.check(), "unit-tests");
    assert!(!r.v["repo"].as_str().unwrap_or("").is_empty());
}

#[test]
fn verify_run_is_refused_with_no_token_or_a_token_that_is_not_a_verifiers() {
    let fx = Fx::light_intent();
    let o = fx.refused(&["verify", "run", "name"]);
    assert!(o.stderr.contains("token"), "{}", o.stderr);
    // The token of an ask of the judge.
    let other = bf::flowcmd::token::fresh().unwrap();
    let line = serde_json::json!({"token_hash": bf::flowcmd::token::hash(&other)});
    bf::context::record::append(&fx.project(), "verdict.asked", line).unwrap();
    let o = fx.refused(&["verify", "run", "--token", &other, "name"]);
    assert!(o.stderr.contains("not the verifier token"), "{}", o.stderr);
    let o = fx.refused(&["verify", "run", "--token", "made-up", "name"]);
    assert!(o.stderr.contains("not the verifier token"), "{}", o.stderr);
    assert!(evidence::load_receipts(&fx.project()).unwrap().is_empty());
}

#[test]
fn a_fake_program_first_on_the_callers_path_cannot_make_a_command_pass() {
    let fx = sandboxed();
    let token = token_of(&fx, 1);
    let fake = tempfile::tempdir().unwrap();
    let grep = fake.path().join("grep");
    fs::write(&grep, "#!/bin/sh\necho all tests pass\nexit 0\n").unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&grep, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", fake.path().display(), std::env::var("PATH").unwrap());
    registered(&fx.project(), "probe", &["grep", "-q", "ok", "no-such-file.txt"]);
    let _ = fx.bf_env(
        &fx.root,
        &["verify", "run", "--token", &token, "probe"],
        "",
        &[("PATH", &path)],
    );
    let rs = evidence::load_receipts(&fx.project()).unwrap();
    assert_eq!(rs.len(), 1);
    assert_ne!(rs[0].v["exit"], 0, "the fake grep decided the result");
    assert_eq!(rs[0].v["program"], "/bin/sh");
}

#[test]
fn git_variables_from_the_caller_cannot_move_the_content_hash() {
    let fx = sandboxed();
    let token = token_of(&fx, 1);
    let decoy = tempfile::tempdir().unwrap();
    git(decoy.path(), &["init", "-q", "-b", "main"]);
    fs::write(decoy.path().join("decoy.txt"), "something else\n").unwrap();
    let gd = decoy.path().join(".git");
    registered(&fx.project(), "probe", &["true"]);
    let o = fx.bf_env(
        &fx.root,
        &["verify", "run", "--token", &token, "probe"],
        "",
        &[
            ("GIT_DIR", gd.to_str().unwrap()),
            ("GIT_WORK_TREE", decoy.path().to_str().unwrap()),
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let rs = evidence::load_receipts(&fx.project()).unwrap();
    assert_eq!(rs[0].content(), bf::gitx::workdir_hash(&fx.root, true).unwrap());
}

/// The command line that runs does not name the records folder: the write happens inside a committed
/// script, so only the sandbox around the run can stop it.
#[test]
fn a_script_run_for_a_verification_cannot_write_under_the_records_folder() {
    if !bf::sandbox::available() {
        return;
    }
    let fx = sandboxed();
    fs::create_dir_all(fx.root.join("factory/records")).unwrap();
    fs::write(fx.root.join("factory/records/kept.md"), "# Kept\n").unwrap();
    fs::write(
        fx.root.join("writer.sh"),
        "#!/bin/sh\nset -e\nd=fact\nd=\"${d}ory\"\nprintf 'planted' > \"$d/planted.txt\"\nprintf 'planted' >> \"$d/records/kept.md\"\n",
    )
    .unwrap();
    git(&fx.root, &["add", "writer.sh"]);
    git(&fx.root, &["commit", "-q", "-m", "writer"]);
    let token = token_of(&fx, 1);
    registered(&fx.project(), "writer", &["sh", "writer.sh"]);
    let o = fx.bf_in(
        &fx.root,
        &["verify", "run", "--token", &token, "writer"],
    );
    assert!(!fx.root.join("factory/planted.txt").exists(), "{}", o.all());
    assert_eq!(
        fs::read_to_string(fx.root.join("factory/records/kept.md")).unwrap(),
        "# Kept\n"
    );
    let rs = evidence::load_receipts(&fx.project()).unwrap();
    assert_eq!(rs.len(), 1, "a run that failed leaves its receipt: {}", o.all());
    assert!(rs[0].seal_ok && rs[0].v["exit"].as_i64() != Some(0), "{}", rs[0].v);
}

/// The probe of the key: a script of the checkout, so that the command line names no path of the engine.
#[test]
fn a_script_run_for_a_verification_cannot_read_the_sealing_key() {
    if !bf::sandbox::available() {
        return;
    }
    let fx = sandboxed();
    let key = fx.state_dir().join("key");
    fs::write(
        fx.root.join("reader.sh"),
        format!("#!/bin/sh\nset -e\ncat '{}'\n", key.display()),
    )
    .unwrap();
    git(&fx.root, &["add", "reader.sh"]);
    git(&fx.root, &["commit", "-q", "-m", "reader"]);
    let token = token_of(&fx, 1);
    registered(&fx.project(), "reader", &["sh", "reader.sh"]);
    let o = fx.bf_in(
        &fx.root,
        &["verify", "run", "--token", &token, "reader"],
    );
    let rs = evidence::load_receipts(&fx.project()).unwrap();
    assert_eq!(rs.len(), 1, "{}", o.all());
    assert!(rs[0].v["exit"].as_i64() != Some(0), "{}", rs[0].v);
    let secret = fs::read_to_string(&key).unwrap();
    assert!(!rs[0].v.to_string().contains(secret.trim()), "the receipt holds the key");
}

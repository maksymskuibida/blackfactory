//! U-206 (C-49, F-729): the summary's form 2 and busy list; an old form is never trusted, `busy` is
//! trusted by seal, form, names and head, the state word by the whole test.

mod common;
use common::*;
use serde_json::json;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use bf::store::Project;
use bf::summary;

const SESSION: &str = "sess-form";

fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": SESSION,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let line = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn fixture() -> Fx {
    let fx = Fx::new();
    let words = "Start the alpha work.";
    say(&fx, words);
    let o = fx.bf_env(
        &fx.root,
        &["intent", "new", "alpha", "--quote", words],
        "",
        &[("BF_SESSION", SESSION)],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx
}

fn file_of(fx: &Fx) -> PathBuf {
    fx.root.join(".bf/intents/default/alpha/summary.json")
}

fn project(fx: &Fx) -> Project {
    let mut p = Project::discover_in(&fx.root, "default", "alpha").unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    p
}

fn on_disk(fx: &Fx) -> summary::Summary {
    serde_json::from_str(&fs::read_to_string(file_of(fx)).unwrap()).unwrap()
}

#[test]
fn summary_form_the_append_writes_form_2_with_busy() {
    let fx = fixture();
    let s = on_disk(&fx);
    assert_eq!(s.form, summary::FORM);
    assert_eq!(summary::FORM, 2);
    assert!(s.busy.is_empty());
    let v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(file_of(&fx)).unwrap()).unwrap();
    assert_eq!(v["form"], 2);
    assert!(v["busy"].is_array());
}

#[test]
fn summary_form_an_old_sealed_summary_at_the_head_is_untrusted() {
    let fx = fixture();
    let p = project(&fx);
    let key = p.read_key().unwrap();
    let mut s = on_disk(&fx);
    assert!(summary::trusted(&p, "default", "alpha").is_some());
    s.form = 0;
    s.busy = Vec::new();
    s.seal = s.seal_of(&key);
    fs::write(file_of(&fx), serde_json::to_string(&s).unwrap()).unwrap();
    assert!(summary::trusted(&p, "default", "alpha").is_none());
    assert!(summary::trusted_busy(&p, "default", "alpha").is_none());
    // A file with no form field at all reads as form 0 too.
    let mut v: serde_json::Value = serde_json::to_value(&s).unwrap();
    v.as_object_mut().unwrap().remove("form");
    v.as_object_mut().unwrap().remove("busy");
    fs::write(file_of(&fx), v.to_string()).unwrap();
    assert!(summary::trusted_busy(&p, "default", "alpha").is_none());
    // Reading it builds and writes form 2 again.
    let r = summary::read(&p, "default", "alpha").unwrap();
    assert_eq!(r.form, 2);
    assert!(summary::trusted(&p, "default", "alpha").is_some());
}

#[test]
fn summary_form_busy_is_trusted_by_seal_form_names_and_head() {
    let fx = fixture();
    let p = project(&fx);
    let key = p.read_key().unwrap();
    assert!(summary::trusted_busy(&p, "default", "alpha").is_some());
    // A forged busy list with a stale seal is refused.
    let mut s = on_disk(&fx);
    s.busy = vec!["unit U-1".into()];
    fs::write(file_of(&fx), serde_json::to_string(&s).unwrap()).unwrap();
    assert!(summary::trusted_busy(&p, "default", "alpha").is_none());
    // A sealed one is used as it lies.
    s.seal = s.seal_of(&key);
    fs::write(file_of(&fx), serde_json::to_string(&s).unwrap()).unwrap();
    let t = summary::trusted_busy(&p, "default", "alpha").unwrap();
    assert_eq!(t.busy, vec!["unit U-1".to_string()]);
    // Other names are refused.
    assert!(summary::trusted_busy(&p, "default", "beta").is_none());
}

#[test]
fn summary_form_the_state_word_is_untrusted_after_a_checkpoint_record_with_no_event() {
    let fx = fixture();
    let p = project(&fx);
    assert!(summary::trusted(&p, "default", "alpha").is_some());
    let dir = p.records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("K-9999.toml"),
        "kind = \"checkpoint\"\nid = \"K-9999\"\n",
    )
    .unwrap();
    assert!(summary::trusted(&p, "default", "alpha").is_none());
    assert!(summary::trusted_busy(&p, "default", "alpha").is_some());
}

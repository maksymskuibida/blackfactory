//! C-61, R-111: the large fixture builder. The counts of events, records and receipts, the size of the
//! workspace log, the layout of each form, and that a log is sealed with the engine's own hash and
//! built once per run.

#[path = "support/large_fixture.rs"]
mod support;

use serde_json::Value;
use std::fs;
use std::path::Path;
use support::*;

fn lines(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn count_files(dir: &Path, prefix: &str) -> usize {
    fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .count()
}

/// Every line of a log checks: its number, the hash of the line before and its own keyed hash, which
/// is the engine's `events::event_hash`; and the head names the last.
fn check_chain(log: &Path, head: &Path, seal: Option<&str>) -> usize {
    let events = lines(log);
    let mut prev = String::new();
    for (i, v) in events.iter().enumerate() {
        let mut m = v.as_object().unwrap().clone();
        assert_eq!(m["seq"].as_u64(), Some(i as u64 + 1));
        assert_eq!(m["prev"].as_str(), Some(prev.as_str()));
        assert_eq!(m.get("_in").and_then(|x| x.as_str()), seal);
        let h = m["h"].as_str().unwrap().to_string();
        m.remove("h");
        assert_eq!(bf::events::event_hash(KEY, &prev, &m), h, "line {}", i + 1);
        prev = h;
    }
    let head: Value = serde_json::from_str(&fs::read_to_string(head).unwrap()).unwrap();
    assert_eq!(head["count"].as_u64(), Some(events.len() as u64));
    assert_eq!(head["last_hash"].as_str(), Some(prev.as_str()));
    events.len()
}

#[test]
fn the_first_intent_has_the_size_of_the_live_one() {
    let (_t, w) = temp(Form::default());
    let log = w.first_log(Form::Moved);
    let events = check_chain(&log, &w.first_head(Form::Moved), Some("default/first"));
    assert_eq!(events, FIRST_EVENTS);
    let bytes = fs::metadata(&log).unwrap().len() as usize;
    assert!(
        (27_000_000..=28_600_000).contains(&bytes),
        "the first log is {bytes} bytes"
    );
    let d = w.first_dir(Form::Moved);
    assert_eq!(count_files(&d.join("records"), ""), FIRST_RECORDS);
    assert!(count_files(&d.join("records"), "R-") > 0);
    assert_eq!(count_files(&d.join("receipts"), ""), FIRST_RECEIPT_FILES);
    assert_eq!(count_files(&d.join("receipts"), "rc-"), FIRST_RECEIPTS);
}

#[test]
fn the_snapshots_are_of_real_size() {
    let (_t, w) = temp(Form::default());
    let events = lines(&w.first_log(Form::Moved));
    let size = |kind: &str| -> (usize, usize, usize) {
        let sizes: Vec<usize> = events
            .iter()
            .filter(|e| e["kind"] == kind)
            .map(|e| e.to_string().len())
            .collect();
        (
            sizes.len(),
            sizes.iter().sum(),
            sizes.iter().copied().max().unwrap_or(0),
        )
    };
    let (n, total, biggest) = size("gate.open");
    // Eight gates of the design rounds and the plan gate of the tail.
    assert_eq!(n, 9);
    assert!(biggest >= 128_000 && total > 2_000_000, "{total} {biggest}");
    let (n, total, _) = size("amend.narrow");
    assert_eq!(n, 75);
    assert!(total > 7_500_000, "{total}");
    let (n, total, _) = size("amend.approve");
    assert_eq!(n, 45);
    assert!(total > 3_500_000, "{total}");
}

#[test]
fn the_workspace_log_is_large_and_under_the_rotation_size() {
    let (_t, w) = temp(Form::default());
    let events = check_chain(&w.workspace_log(), &w.workspace_head(), Some("workspace"));
    assert_eq!(events, WORKSPACE_EVENTS);
    let bytes = fs::metadata(w.workspace_log()).unwrap().len() as usize;
    let mib = 1024 * 1024;
    assert!(
        (5 * mib + mib / 2..=6 * mib + mib / 2).contains(&bytes),
        "the workspace log is {bytes} bytes"
    );
    assert!(bytes < ROTATE_AT);
    let all = lines(&w.workspace_log());
    let of = |k: &str| all.iter().filter(|e| e["kind"] == k).count();
    assert_eq!(of("space.created"), 1);
    assert_eq!(of("intent.created"), 1);
    assert!(of("decision.made") > 1_000 && of("human.turn") > 10_000);
    assert!(all
        .iter()
        .filter(|e| e["kind"] == "decision.made")
        .all(|e| e["quote"].is_string()));
    assert!(all
        .iter()
        .filter(|e| e["kind"] == "human.turn")
        .all(|e| e["intent"] == ""));
}

#[test]
fn the_default_form_is_the_first_intent_in_its_own_folder() {
    let (_t, w) = temp(Form::default());
    let f = w.root.join("factory");
    let d = f.join("spaces/default/intents/first");
    assert!(d.join("log/events.jsonl").is_file());
    assert!(d.join("records").is_dir() && d.join("receipts").is_dir());
    assert!(w
        .state_dir()
        .join("intents/default/first/head.json")
        .is_file());
    // Nothing of the flat form: neither a log nor records directly under `factory/`.
    assert!(!f.join("log").exists());
    assert!(!f.join("records").exists());
    assert!(!f.join("receipts").exists());
    assert!(!w.state_dir().join("head.json").exists());
    assert!(w.state_dir().join("key").is_file());
    assert!(f.join("config.toml").is_file() && f.join("workspace.toml").is_file());
    // The only intent folder.
    assert_eq!(count_files(&f.join("spaces/default/intents"), ""), 1);
}

#[test]
fn the_flat_form_is_the_layout_of_9d9d763() {
    let (_t, w) = temp(Form::Flat);
    let f = w.root.join("factory");
    assert!(f.join("log/events.jsonl").is_file());
    assert_eq!(count_files(&f.join("records"), ""), FIRST_RECORDS);
    assert_eq!(count_files(&f.join("receipts"), ""), FIRST_RECEIPT_FILES);
    assert!(w.state_dir().join("head.json").is_file());
    assert!(!f.join("spaces/default/intents/first").exists());
    // The workspace log keeps its place, and the flat lines hold no place name.
    assert!(f.join("spaces/log/events.jsonl").is_file());
    let events = check_chain(
        &f.join("log/events.jsonl"),
        &w.state_dir().join("head.json"),
        None,
    );
    assert_eq!(events, FIRST_EVENTS);
}

#[test]
fn the_twenty_form_has_twenty_intents() {
    let (_t, w) = temp(Form::Twenty);
    let dirs = w.root.join("factory/spaces/default/intents");
    assert_eq!(count_files(&dirs, ""), 20);
    assert!(dirs.join("first/log/events.jsonl").is_file());
    for i in 1..=EXTRA_INTENTS {
        let name = format!("topic-{i:02}");
        check_chain(
            &dirs.join(&name).join("log/events.jsonl"),
            &w.state_dir()
                .join(format!("intents/default/{name}/head.json")),
            Some(&format!("default/{name}")),
        );
        assert!(dirs.join(&name).join("records").is_dir());
    }
    let ws = lines(&w.workspace_log());
    assert_eq!(
        ws.iter().filter(|e| e["kind"] == "intent.created").count(),
        20
    );
    assert_eq!(ws.len(), WORKSPACE_EVENTS);
}

#[test]
fn the_template_is_built_once_and_a_copy_changes_no_template() {
    let (_a, a) = temp(Form::default());
    let tpl = template(Form::default());
    let log = tpl.join("workspace/factory/spaces/default/intents/first/log/events.jsonl");
    let stamp = |p: &Path| {
        let m = fs::metadata(p).unwrap();
        (m.modified().unwrap(), m.len())
    };
    let before = stamp(&log);
    // A second copy takes the template as it is, and a change of the first copy does not reach it.
    fs::write(a.first_log(Form::Moved), "changed\n").unwrap();
    let (_b, b) = temp(Form::default());
    assert_eq!(stamp(&log), before);
    assert_eq!(
        fs::metadata(b.first_log(Form::Moved)).unwrap().len(),
        before.1
    );
    assert!(tpl.starts_with(template_store()));
    assert!(template_store().starts_with(env!("CARGO_TARGET_TMPDIR")));
}

#[test]
fn write_to_writes_into_the_folder_it_is_given_and_makes_the_same_bytes() {
    let tmp = tempfile::TempDir::new().unwrap();
    let a = write_to(&tmp.path().join("one"), Form::Twenty);
    let b = write_to(&tmp.path().join("two"), Form::Twenty);
    assert!(a.root.starts_with(tmp.path()) && a.state_base.starts_with(tmp.path()));
    for rel in [
        "factory/spaces/log/events.jsonl",
        "factory/spaces/default/intents/topic-07/log/events.jsonl",
    ] {
        assert_eq!(
            fs::read(a.root.join(rel)).unwrap(),
            fs::read(b.root.join(rel)).unwrap(),
            "{rel}"
        );
    }
}

/// The engine opens the default form as the ordinary intent `first` (R-111 acceptance 8): `bf status`
/// on a copy succeeds, names the intent and reports no broken chain or head.
#[test]
fn the_engine_reads_the_default_form_as_the_intent_first() {
    let (_t, w) = temp(Form::default());
    let git = |args: &[&str]| {
        let o = std::process::Command::new("git")
            .args(args)
            .current_dir(&w.root)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    git(&["init", "-q", "-b", "main"]);
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_bf"))
        .arg("status")
        .current_dir(&w.root)
        .env("BF_STATE_HOME", &w.state_base)
        .env("HOME", w.root.join("home"))
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    // With no intent chosen, `bf status` lists the open intents: the first one is named `first`.
    assert!(
        text.lines()
            .any(|l| l.trim_start().starts_with("first") && l.contains("space default")),
        "{text}"
    );
    for bad in ["broken", "chain", "head does not"] {
        assert!(!text.to_lowercase().contains(bad), "{bad}: {text}");
    }
}

/// The counts of events, records and receipts are those of C-61 in every form, the end of the log
/// taking the place of filler events.
#[test]
fn the_counts_are_unchanged_in_every_form() {
    for form in [Form::Moved, Form::Large, Form::Flat] {
        let (_t, w) = temp(form);
        let d = w.first_dir(form);
        let seal = (form != Form::Flat).then(|| format!("default/{}", form.first_name()));
        let events = check_chain(&w.first_log(form), &w.first_head(form), seal.as_deref());
        assert_eq!(events, FIRST_EVENTS, "{form:?}");
        let bytes = fs::metadata(w.first_log(form)).unwrap().len() as usize;
        assert!((27_000_000..=28_600_000).contains(&bytes), "{form:?} {bytes}");
        assert_eq!(count_files(&d.join("records"), ""), FIRST_RECORDS, "{form:?}");
        assert_eq!(count_files(&d.join("records"), "U-1.toml"), 1);
        assert_eq!(count_files(&d.join("records"), "K-1.toml"), 1);
        assert_eq!(
            count_files(&d.join("receipts"), ""),
            FIRST_RECEIPT_FILES,
            "{form:?}"
        );
        assert_eq!(count_files(&d.join("receipts"), "rc-"), FIRST_RECEIPTS);
        let all = lines(&w.first_log(form));
        let kinds: Vec<&str> = all.iter().map(|e| e["kind"].as_str().unwrap()).collect();
        let tail = if form == Form::Large { 8 } else { 5 };
        assert_eq!(
            kinds[kinds.len() - tail..].contains(&"absent.set"),
            form == Form::Large
        );
        assert_eq!(kinds.iter().filter(|k| **k == "run.start").count(), 1);
        assert_eq!(kinds.iter().filter(|k| **k == "unit.start").count(), 1);
        assert_eq!(kinds.iter().filter(|k| **k == "gate.approve").count(), 1);
        assert_eq!(kinds.iter().filter(|k| **k == "gate.open").count(), 9);
        let ws = lines(&w.workspace_log());
        assert_eq!(ws.len(), WORKSPACE_EVENTS, "{form:?}");
    }
}

#[test]
fn the_large_form_is_an_ordinary_intent_named_large() {
    let (_t, w) = temp(Form::Large);
    let f = w.root.join("factory");
    let d = f.join("spaces/default/intents/large");
    assert!(d.join("log/events.jsonl").is_file());
    assert!(d.join("records").is_dir() && d.join("receipts").is_dir());
    assert!(w
        .state_dir()
        .join("intents/default/large/head.json")
        .is_file());
    // Not the flat form, and no intent named `first`.
    assert!(!f.join("log").exists() && !f.join("records").exists());
    assert!(!w.state_dir().join("head.json").exists());
    assert!(!f.join("spaces/default/intents/first").exists());
    assert_eq!(count_files(&f.join("spaces/default/intents"), ""), 1);
    let ws = lines(&w.workspace_log());
    let made: Vec<&Value> = ws
        .iter()
        .filter(|e| e["kind"] == "intent.created")
        .collect();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["intent"], "large");
}

fn engine(w: &Written, args: &[&str]) -> (bool, String) {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_bf"))
        .args(args)
        .current_dir(&w.root)
        .env("BF_STATE_HOME", &w.state_base)
        .env("HOME", w.root.join("home"))
        .output()
        .unwrap();
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// The engine of the content in hand answers `bf status` and `bf brief U-1` on a copy of the form
/// `large`, and the replayed state holds the flag on there and off in the other forms.
#[test]
fn the_engine_answers_status_and_a_brief_on_the_large_form() {
    let (_t, w) = temp(Form::Large);
    let o = std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&w.root)
        .output()
        .unwrap();
    assert!(o.status.success());
    let (ok, text) = engine(&w, &["status", "--intent", "large"]);
    assert!(ok, "{text}");
    let (ok, text) = engine(&w, &["brief", "U-1", "--role", "builder", "--intent", "large"]);
    assert!(ok, "{text}");
    // The engine prints the path of the brief it wrote.
    let path = text
        .split_whitespace()
        .find(|t| t.ends_with("U-1-builder.md"))
        .unwrap_or_else(|| panic!("no brief path: {text}"));
    assert!(Path::new(path).is_file(), "no brief file: {text}");
}

#[test]
fn the_flag_is_on_in_the_large_form_only() {
    // The form `first` is refused by the engines before the move of R-118, so its log is read as it is.
    let (_t, w) = temp(Form::Moved);
    let kinds: Vec<String> = lines(&w.first_log(Form::Moved))
        .iter()
        .map(|e| e["kind"].as_str().unwrap().to_string())
        .collect();
    assert!(!kinds.iter().any(|k| k.starts_with("absent.")));
    for (form, on) in [(Form::Large, true), (Form::Flat, false)] {
        let (_t, w) = temp(form);
        let o = std::process::Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&w.root)
            .output()
            .unwrap();
        assert!(o.status.success());
        std::env::set_var("BF_STATE_HOME", &w.state_base);
        std::env::set_var("HOME", w.root.join("home"));
        let p = if form == Form::Flat {
            bf::store::Project::discover(&w.root)
        } else {
            bf::store::Project::discover_in(&w.root, "default", form.first_name())
        }
        .unwrap_or_else(|e| panic!("{form:?}: {e:?}"));
        let st = bf::events::replay(&p).unwrap();
        assert_eq!(st.absent.on, on, "{form:?}");
        assert!(st.runs.iter().any(|r| r.id == "run-1" && !r.ended), "{form:?}");
        assert_eq!(st.unit_state("U-1"), "running", "{form:?}");
        assert!(
            st.gates.iter().any(|g| g.kind == "plan" && g.status == "approved"),
            "{form:?}"
        );
    }
}

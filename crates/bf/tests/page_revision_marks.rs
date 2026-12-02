//! C-2: changed words carry their revision number once per run, on every page that shows them. Each test takes a
//! sample from `views/samples/`, gives one row the engine's per-word change list for two words side by side in one
//! revision, draws the page in a headless Chrome with every fold open and checks the run is one mark with one number.
//! The amendment page has its own test of a run in `page_amendment.rs`. The plan gate marks no words: its rows carry no
//! record text, so a change there shows as the field changed only (`page_gate.rs`).

mod common;
use common::browser::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../views/samples/{name}.json"))
}

/// The revision the tests use, one no sample uses, so every mark of it is one the test made.
const REV: u64 = 5;

/// Write a variant of `name` where the row `row` of the section `section` changed the words at `at` in revision
/// `REV`, in the form the engine writes: one entry per word, with no field, so every text of the row reads it.
fn variant(dir: &tempfile::TempDir, name: &str, section: &str, row: &str, at: &[(usize, &str)]) -> PathBuf {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(sample(name)).unwrap()).unwrap();
    let rows = v["sections"].as_array_mut().unwrap().iter_mut().find(|s| s["id"] == section).unwrap()["rows"]
        .as_array_mut()
        .unwrap();
    let r = rows.iter_mut().find(|r| r["id"] == row).unwrap();
    let words: Vec<Value> =
        at.iter().map(|(i, w)| json!({ "kind": "added", "revision": REV, "index": i, "word": w })).collect();
    r["changes"] = Value::Array(words);
    let p = dir.path().join(format!("{name}.json"));
    std::fs::write(&p, serde_json::to_string(&v).unwrap()).unwrap();
    p
}

const OPEN_ALL: &str = "
const raf = () => new Promise(r => requestAnimationFrame(() => r()));
await raf(); await raf();
for (let pass = 0; pass < 3; pass++) {
  document.querySelectorAll('[aria-expanded=\"false\"]').forEach(b => b.click());
  await raf(); await raf();
}
const marks = [...document.querySelectorAll('mark.tx-w[data-rev=\"5\"]')];
return { marks: marks.map(m => ({ text: m.textContent, sups: m.querySelectorAll('sup').length, num: (m.querySelector('sup') || {}).textContent })),
         bad: [...document.querySelectorAll('.tx-only')].map(x => x.textContent).filter(t => /undefined|null/.test(t)) };
";

/// Two words side by side: one mark holding both, with one number, on the page `name`.
fn one_mark(name: &str, section: &str, row: &str, at: &[(usize, &str)], want: &str) {
    let dir = tempfile::tempdir().unwrap();
    let p = variant(&dir, name, section, row, at);
    for size in [Size::Desktop, Size::Phone] {
        let r = run_sample(&p, size, Scheme::Light, OPEN_ALL);
        assert!(r.errors.is_empty(), "{name}: script errors: {:?}", r.errors);
        let v = &r.result;
        let marks = v["marks"].as_array().unwrap();
        assert!(!marks.is_empty(), "{name}: the changed words are not marked: {v}");
        for m in marks {
            assert_eq!(m["text"], format!("{want}{REV}"), "{name}: the run is one mark: {v}");
            assert_eq!(m["sups"], 1, "{name}: one number per run: {v}");
        }
        assert_eq!(v["bad"], json!([]), "{name}: no change note without its number: {v}");
    }
}

#[test]
fn the_requirements_gate_marks_a_run_once() {
    one_mark("gate-revision", "requirements", "R-2", &[(1, "here"), (2, "changed")], "here changed");
}

#[test]
fn the_architecture_gate_marks_a_run_once() {
    one_mark("gate-architecture", "threats_security_legal", "L-1", &[(0, "Severity"), (1, "high")], "Severity: high");
}

#[test]
fn the_ui_gate_marks_a_run_once() {
    one_mark("ui-filled", "screen", "S-1", &[(1, "form"), (2, "where")], "form where");
}

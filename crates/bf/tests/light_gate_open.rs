//! `bf gate open`, `bf gate list` and `bf gate show` of the one flow, called through the library: the facts
//! are gathered from the log and the records, the deciding function answers, and what it allows is written.

use crate::common;
use bf::flowcmd::gate;
use bf::refusal::Fail;
use bf::statecache::Cx;
use common::*;
use std::fs;
use std::path::PathBuf;

const DESIGN: &str = "# Design\n\napprove: rule\n\n## Requirements\n\n- N-1 | promise | The page loads in a second.\n  more: on a phone\n- N-2 | rule | Nothing is shown in English.\n";

fn records(fx: &Fx, files: &[(&str, &str)]) -> bf::store::Project {
    let p = fx.project();
    let dir = p.records_dir();
    fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        fs::write(dir.join(name), text).unwrap();
    }
    p
}

fn refused(r: Result<gate::OpenedGate, Fail>) -> bf::refusal::Refusal {
    match r {
        Err(Fail::Refused(r)) => r,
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

#[test]
fn a_design_gate_opens_writes_its_page_data_and_records_one_event() {
    let fx = Fx::new();
    let p = records(&fx, &[("design.md", DESIGN)]);
    let before = kinds(&p).len();
    let o = gate::open(&mut Cx::new(&p), "plan", "design", None).unwrap();
    assert_eq!((o.name.as_str(), o.round, o.promises), ("plan", 1, 2));
    let md = fs::read_to_string(&o.data_md).unwrap();
    assert!(md.starts_with("# Gate plan"));
    assert!(md.contains("- N-1 | promise | The page loads in a second."));
    let json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&o.data_json).unwrap()).unwrap();
    assert_eq!(json["sections"][0]["name"], "Open list");
    assert_eq!(json["name"], o.page.as_str());
    assert!(o.page.starts_with("gate-plan-"), "{}", o.page);
    let after = kinds(&p);
    assert_eq!(after.len(), before + 1);
    assert_eq!(after.last().unwrap(), "gate.opened");
}

#[test]
fn the_gate_waits_for_its_page_and_then_for_the_human_and_reopening_counts_a_round() {
    let fx = Fx::new();
    let p = records(&fx, &[("design.md", DESIGN)]);
    gate::open(&mut Cx::new(&p), "plan", "design", None).unwrap();
    let rows = gate::list(&mut Cx::new(&p)).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].page_linked && !rows[0].approved);
    assert!(gate::row_text(&rows[0]).contains("waiting for its page link"));

    bf::run::page_set(&p, "gate-plan", "https://example.com/pages/plan").unwrap();
    let rows = gate::list(&mut Cx::new(&p)).unwrap();
    assert!(rows[0].page_linked);
    assert_eq!(rows[0].url.as_deref(), Some("https://example.com/pages/plan"));
    assert!(gate::row_text(&rows[0]).contains("waiting for the human's word"));

    // Opened again under the same name, the gate starts over: its page is not linked.
    let again = gate::open(&mut Cx::new(&p), "plan", "design", None).unwrap();
    assert_eq!(again.round, 2);
    let rows = gate::list(&mut Cx::new(&p)).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].round, 2);
    assert!(!rows[0].page_linked);
    let (row, snap) = gate::show(&mut Cx::new(&p), "plan").unwrap();
    assert_eq!(row.promises, 2);
    assert_eq!(snap.len(), 2);
    assert!(snap.iter().any(|s| s.id == "N-1" && s.text.contains("more: on a phone")));
}

#[test]
fn the_final_gate_is_refused_with_its_reasons_and_nothing_is_written() {
    let fx = Fx::new();
    let p = records(&fx, &[("design.md", DESIGN)]);
    let before = kinds(&p).len();
    let r = refused(gate::open(&mut Cx::new(&p), "ship", "final", None));
    assert!(r.because.contains("no design gate"), "{}", r.because);
    assert!(r.because.contains("no verification"), "{}", r.because);
    assert!(!r.do_this.is_empty() && !r.worked_when.is_empty());
    assert_eq!(kinds(&p).len(), before, "a refusal records nothing");
    assert!(!bf::flowcmd::gather::data_dir(&p).join("gate-ship.md").exists());
}

#[test]
fn a_bad_name_a_bad_kind_and_a_record_that_does_not_parse_are_input_errors_that_name_the_place() {
    let fx = Fx::new();
    let p = records(&fx, &[("design.md", DESIGN)]);
    let r = refused(gate::open(&mut Cx::new(&p), "a b", "design", None));
    assert!(r.refused.contains("a b"));
    let r = refused(gate::open(&mut Cx::new(&p), "plan", "sketch", None));
    assert!(r.refused.contains("sketch"));

    fs::write(p.records_dir().join("broken.md"), "# B\n\n\t- N-9 | promise | Tabbed.\n").unwrap();
    let r = refused(gate::open(&mut Cx::new(&p), "plan", "design", None));
    assert!(r.refused.contains("broken.md"), "{}", r.refused);
    assert!(r.because.contains("tab"), "{}", r.because);
}

#[test]
fn no_record_at_all_is_an_input_error_and_a_named_file_limits_what_is_read() {
    let fx = Fx::new();
    let p = fx.project();
    let none = refused(gate::open(&mut Cx::new(&p), "plan", "design", None));
    assert!(none.because.contains("no record file"), "{}", none.because);

    let p = records(&fx, &[("a.md", DESIGN), ("b.md", "# B\n\n- N-7 | promise | Seven.\n")]);
    let only: Vec<PathBuf> = vec![p.records_dir().join("b.md")];
    let o = gate::open(&mut Cx::new(&p), "part", "look", Some(&only)).unwrap();
    assert_eq!(o.promises, 1);
}

#[test]
fn a_show_of_a_gate_that_was_never_opened_says_so() {
    let fx = Fx::new();
    let p = records(&fx, &[("design.md", DESIGN)]);
    match gate::show(&mut Cx::new(&p), "nope") {
        Err(Fail::Refused(r)) => assert!(r.refused.contains("nope")),
        other => panic!("a refusal was expected, got {other:?}"),
    }
}

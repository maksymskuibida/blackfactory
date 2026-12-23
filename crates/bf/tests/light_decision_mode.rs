//! `bf decision add` and `bf judge mode` of the one flow, called through the library: the input is checked,
//! the deciding function answers for the mode, and what it allows is written to the log.

use crate::common;
use bf::flow::decide::{answer, decide, Answer, JudgeMode, Note, Open, Reason, Try};
use bf::flowcmd::decision::{self, NewDecision};
use bf::flowcmd::{gather, mode};
use bf::refusal::Fail;
use bf::statecache::Cx;
use common::*;
use std::fs;

fn important() -> NewDecision {
    NewDecision {
        important: true,
        what: "Use one table for both lists.".into(),
        why: "Two tables drifted apart.".into(),
        undo: "Split the table again.".into(),
        redo_cost: "An hour.".into(),
        who: "builder".into(),
    }
}

fn note() -> NewDecision {
    NewDecision {
        important: false,
        what: "Rename a helper.".into(),
        why: "The old name was misleading.".into(),
        ..NewDecision::default()
    }
}

fn refused<T: std::fmt::Debug>(r: Result<T, Fail>) -> bf::refusal::Refusal {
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

fn project(fx: &Fx) -> bf::store::Project {
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    p
}

#[test]
fn an_important_decision_without_its_undo_or_cost_is_refused_naming_the_part() {
    let fx = Fx::light_intent();
    let p = project(&fx);
    let before = kinds(&p).len();

    let mut d = important();
    d.undo = String::new();
    let r = refused(decision::add(&mut Cx::new(&p), d));
    assert!(r.because.contains("how to undo it"), "{}", r.because);

    let mut d = important();
    d.redo_cost = "  ".into();
    let r = refused(decision::add(&mut Cx::new(&p), d));
    assert!(r.because.contains("what a redo would cost"), "{}", r.because);
    assert!(!r.do_this.is_empty() && !r.worked_when.is_empty());

    for (what, why, part) in [("", "y", "what was decided"), ("w", "", "why it was decided")] {
        let d = NewDecision {
            what: what.into(),
            why: why.into(),
            ..note()
        };
        let r = refused(decision::add(&mut Cx::new(&p), d));
        assert!(r.because.contains(part), "{}", r.because);
    }
    assert_eq!(kinds(&p).len(), before, "a refused decision records nothing");
}

#[test]
fn a_note_is_accepted_with_only_what_and_why_and_ids_count_up() {
    let fx = Fx::light_intent();
    let p = project(&fx);
    let before = kinds(&p).len();
    let a = decision::add(&mut Cx::new(&p), note()).unwrap();
    let b = decision::add(&mut Cx::new(&p), important()).unwrap();
    let c = decision::add(&mut Cx::new(&p), note()).unwrap();
    assert_eq!((a.as_str(), b.as_str(), c.as_str()), ("D-1", "D-2", "D-3"));
    let after = kinds(&p);
    assert_eq!(after.len(), before + 3);
    assert!(after[before..].iter().all(|k| k == "decision.added"));
    assert!(decision::added_text(&b, true).contains("in front of the human"));
    assert!(decision::added_text(&a, false).contains("behind a fold"));
}

#[test]
fn an_important_decision_is_on_the_open_list_and_a_note_is_in_the_notes() {
    let fx = Fx::light_intent();
    let p = project(&fx);
    let imp = decision::add(&mut Cx::new(&p), important()).unwrap();
    let nt = decision::add(&mut Cx::new(&p), note()).unwrap();
    let g = gather::gather_log(&mut Cx::new(&p)).unwrap();
    let st = decide(&g.input());
    assert!(st.open_list.contains(&Open::Entry(imp.clone())), "{:?}", st.open_list);
    assert!(!st.open_list.contains(&Open::Entry(nt.clone())));
    assert!(st.notes.contains(&Note::Decision(nt)), "{:?}", st.notes);
    assert!(!st.notes.contains(&Note::Decision(imp.clone())));
    assert_eq!(g.log.entries[&imp].undo, "Split the table again.");
    assert_eq!(g.log.entries[&imp].cost, "An hour.");
}

#[test]
fn the_mode_goes_strict_and_a_set_back_to_normal_is_refused() {
    let fx = Fx::light_intent();
    let p = project(&fx);
    assert_eq!(mode::current(&mut Cx::new(&p)).unwrap(), JudgeMode::Normal);

    mode::set(&mut Cx::new(&p), JudgeMode::Strict).unwrap();
    assert_eq!(mode::current(&mut Cx::new(&p)).unwrap(), JudgeMode::Strict);
    assert!(kinds(&p).iter().any(|k| k == "mode.set"));
    // Making it stricter again always works.
    mode::set(&mut Cx::new(&p), JudgeMode::Strict).unwrap();

    let g = gather::gather_log(&mut Cx::new(&p)).unwrap();
    assert_eq!(
        answer(&g.input(), &Try::SetMode { to: JudgeMode::Normal }),
        Answer::No(vec![Reason::LoosenNeedsHumanWord])
    );

    let before = kinds(&p).len();
    let r = refused(mode::set(&mut Cx::new(&p), JudgeMode::Normal));
    assert!(r.refused.contains("normal"), "{}", r.refused);
    assert!(r.because.contains("human's word"), "{}", r.because);
    assert!(!r.do_this.is_empty() && !r.worked_when.is_empty());
    assert_eq!(kinds(&p).len(), before, "a refusal records nothing");
    assert_eq!(mode::current(&mut Cx::new(&p)).unwrap(), JudgeMode::Strict);
}

#[test]
fn the_text_of_the_mode_names_it() {
    assert!(mode::current_text(JudgeMode::Strict).contains("strict"));
    assert!(mode::set_text(JudgeMode::Normal).contains("normal"));
}

//! Proofs for the tool Kani, compiled only by it: `cargo kani -p bf --lib`.
//!
//! The last step of the final gate is proved here for any standing, so for a log of any length. What the standing
//! says about a log is checked by `bounded.rs` on every short log, because the maps and the texts that `decide`
//! works with are too heavy for the tool in logs long enough to open a final gate.

use super::answer::final_reasons;
use super::decide::*;
use std::collections::BTreeMap;

fn few(n: usize) -> Vec<String> {
    if n == 0 {
        vec![]
    } else {
        vec![String::new()]
    }
}

/// The final gate gets a yes exactly when a design gate is approved, no redo is asked, no change is open, no
/// verification is under way, the newest one is current and passing, and the checkout is clean.
#[kani::proof]
#[kani::unwind(3)]
fn final_gate_from_any_standing() {
    let (design, run, seen, current, passing, clean): (bool, bool, bool, bool, bool, bool) =
        kani::any();
    let (redo, open): (bool, bool) = kani::any();
    let change = OpenChange {
        id: String::new(),
        kind: ChangeKind::Edited,
        approved: None,
        now: None,
        listed: kani::any(),
        redo: kani::any(),
    };
    let st = Standing {
        design_approved: design,
        build_held: kani::any(),
        final_approved: kani::any(),
        final_gate: None,
        absent: kani::any(),
        mode: JudgeMode::Normal,
        loosen_allowed: kani::any(),
        half_moved: Vec::new(),
        worktrees_left: Vec::new(),
        gates: vec![],
        approved: BTreeMap::new(),
        needs_verdict: vec![],
        open_changes: if open { vec![change] } else { vec![] },
        shown_gone: vec![],
        kept_changes: vec![],
        approved_first: BTreeMap::new(),
        open_list: vec![],
        unshown: vec![],
        redo_asked: few(redo as usize),
        reminder: None,
        back: None,
        notes: vec![],
        verification: if seen {
            Some(VerifState {
                n: kani::any(),
                holder: String::new(),
                asker: String::new(),
                current,
                passing,
                of_nothing: kani::any(),
            })
        } else {
            None
        },
        under_way: if run { Some(kani::any()) } else { None },
        joined_away: vec![],
        abandoned: vec![],
        cleanup_left: vec![],
        cleanup_stays: vec![],
        finished: kani::any(),
    };
    let content = Content {
        repos: vec![],
        clean,
    };
    let input = Input {
        events: &[],
        promises: &[],
        content: &content,
        mode: JudgeMode::Normal,
    };
    let mut no = Vec::new();
    final_reasons(&input, &st, &mut no);
    assert_eq!(
        no.is_empty(),
        design && !redo && !open && !run && seen && current && passing && clean
    );
    kani::cover!(no.is_empty());
    std::mem::forget((st, no));
}

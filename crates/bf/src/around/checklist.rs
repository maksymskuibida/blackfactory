//! The checklist: what Claude may have forgotten, as typed lines in a fixed order. Every line comes from the
//! standing of the deciding function plus a few facts that other parts hold. Nothing here adds a rule and no
//! line is an order: the checklist only says what is true and open.

use crate::flow::decide::{ChangeKind, Open, Standing};
use crate::strings::t;

/// Facts the standing does not hold.
#[derive(Clone, Copy, Debug, Default)]
pub struct Extra {
    /// Worktrees that no cleanup entry names.
    pub nobodys: usize,
    /// An old run is neither migrated nor set aside.
    pub old_run: bool,
    /// The policy file differs from what the human last saw.
    pub policy_edited: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// The human is back: show the open list first.
    Reminder,
    NeedsVerdict(Vec<String>),
    /// An open change: its work stays on a branch that is not merged.
    OpenChange {
        id: String,
        kind: ChangeKind,
    },
    RedoAsked(String),
    NoVerification,
    VerificationStale,
    VerificationFailing,
    ListNotCovered(usize),
    GateWaits(String),
    GateNoLink(String),
    CleanupLeft(Vec<String>),
    Nobodys(usize),
    OldRun,
    PolicyEdited,
}

/// The lines, in this order: the reminder, edited promises without a verdict, open changes, redo asked, the
/// verification, the open list, the gates, cleanup, old run, policy. The verification is shown once the design
/// gate is approved and until the final gate is.
pub fn checklist(s: &Standing, x: &Extra) -> Vec<Line> {
    let mut out = Vec::new();
    if s.reminder.is_some() {
        out.push(Line::Reminder);
    }
    if !s.needs_verdict.is_empty() {
        out.push(Line::NeedsVerdict(s.needs_verdict.clone()));
    }
    for c in &s.open_changes {
        out.push(Line::OpenChange {
            id: c.id.clone(),
            kind: c.kind,
        });
    }
    for e in &s.redo_asked {
        out.push(Line::RedoAsked(e.clone()));
    }
    if s.design_approved && !s.final_approved {
        match &s.verification {
            None => out.push(Line::NoVerification),
            Some(v) if !v.current => out.push(Line::VerificationStale),
            Some(v) if !v.passing => out.push(Line::VerificationFailing),
            Some(_) => {}
        }
    }
    let entries = s
        .open_list
        .iter()
        .filter(|o| matches!(o, Open::Entry(_)))
        .count();
    if entries > 0 {
        out.push(Line::ListNotCovered(entries));
    }
    for g in &s.gates {
        if g.approved {
            continue;
        }
        if g.page_linked {
            out.push(Line::GateWaits(g.name.clone()));
        } else {
            out.push(Line::GateNoLink(g.name.clone()));
        }
    }
    if !s.cleanup_left.is_empty() {
        out.push(Line::CleanupLeft(s.cleanup_left.clone()));
    }
    if x.nobodys > 0 {
        out.push(Line::Nobodys(x.nobodys));
    }
    if x.old_run {
        out.push(Line::OldRun);
    }
    if x.policy_edited {
        out.push(Line::PolicyEdited);
    }
    out
}

/// One sentence for a line.
pub fn sentence(l: &Line) -> String {
    match l {
        Line::Reminder => t("around.check.reminder", &[]),
        Line::NeedsVerdict(ids) => t("around.check.verdict", &[("ids", &ids.join(", "))]),
        Line::OpenChange { id, .. } => t("around.check.change", &[("id", id)]),
        Line::RedoAsked(e) => t("around.check.redo", &[("entry", e)]),
        Line::NoVerification => t("around.check.verify.none", &[]),
        Line::VerificationStale => t("around.check.verify.stale", &[]),
        Line::VerificationFailing => t("around.check.verify.failing", &[]),
        Line::ListNotCovered(n) => t("around.check.list", &[("n", &n.to_string())]),
        Line::GateWaits(g) => t("around.check.gate.waits", &[("gate", g)]),
        Line::GateNoLink(g) => t("around.check.gate.nolink", &[("gate", g)]),
        Line::CleanupLeft(keys) => t("around.check.cleanup", &[("keys", &keys.join(", "))]),
        Line::Nobodys(n) => t("around.check.nobodys", &[("n", &n.to_string())]),
        Line::OldRun => t("around.check.oldrun", &[]),
        Line::PolicyEdited => t("around.check.policy", &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::decide::{
        decide, Act, Content, Ev, GateKind, Input, JudgeMode, RepoContent, VerifState,
    };

    fn content() -> Content {
        Content {
            repos: vec![RepoContent {
                repo: "r".into(),
                commit: "c".into(),
                files_hash: "h".into(),
            }],
            clean: true,
        }
    }

    fn stand(events: &[Ev]) -> Standing {
        decide(&Input {
            events,
            promises: &[],
            content: &content(),
            mode: JudgeMode::Normal,
        })
    }

    fn base() -> Standing {
        stand(&[])
    }

    #[test]
    fn an_empty_standing_has_an_empty_checklist() {
        assert!(checklist(&base(), &Extra::default()).is_empty());
    }

    #[test]
    fn a_gate_with_a_link_waits_and_one_without_is_missing_its_link() {
        let events = [
            Ev::GateOpened {
                gate: "design".into(),
                kind: GateKind::Design,
                snapshot: vec![],
                shown: vec![],
            },
            Ev::GateOpened {
                gate: "look".into(),
                kind: GateKind::Look,
                snapshot: vec![],
                shown: vec![],
            },
            Ev::PageLinked {
                gate: "design".into(),
            },
        ];
        let l = checklist(&stand(&events), &Extra::default());
        assert_eq!(
            l,
            vec![
                Line::GateWaits("design".into()),
                Line::GateNoLink("look".into())
            ]
        );
    }

    #[test]
    fn an_asked_redo_is_a_line_until_it_is_recorded_redone() {
        let mut events = vec![
            Ev::Decision {
                id: "D-1".into(),
                important: true,
            },
            Ev::Word {
                turn: 1,
                human: true,
                acts: vec![Act::Redo {
                    entries: vec!["D-1".into()],
                }],
            },
        ];
        let l = checklist(&stand(&events), &Extra::default());
        assert!(l.contains(&Line::RedoAsked("D-1".into())), "{l:?}");
        events.push(Ev::Redone {
            entry: "D-1".into(),
        });
        let l = checklist(&stand(&events), &Extra::default());
        assert!(!l.contains(&Line::RedoAsked("D-1".into())), "{l:?}");
        assert!(l.contains(&Line::ListNotCovered(1)), "{l:?}");
    }

    #[test]
    fn the_line_of_an_open_change_keeps_its_work_off_the_merged_branch() {
        let text = sentence(&Line::OpenChange {
            id: "P-1".into(),
            kind: ChangeKind::Edited,
        });
        assert!(text.contains("P-1"));
        assert!(text.contains("branch that is not merged"), "{text}");
    }

    #[test]
    fn the_verification_is_asked_for_only_between_the_design_gate_and_the_final_one() {
        let mut s = base();
        assert!(checklist(&s, &Extra::default()).is_empty());
        s.design_approved = true;
        assert_eq!(checklist(&s, &Extra::default()), vec![Line::NoVerification]);
        let v = |current, passing| VerifState {
            n: 1,
            holder: "h".into(),
            asker: "a".into(),
            current,
            passing,
        };
        s.verification = Some(v(false, true));
        assert_eq!(
            checklist(&s, &Extra::default()),
            vec![Line::VerificationStale]
        );
        s.verification = Some(v(true, false));
        assert_eq!(
            checklist(&s, &Extra::default()),
            vec![Line::VerificationFailing]
        );
        s.verification = Some(v(true, true));
        assert!(checklist(&s, &Extra::default()).is_empty());
        s.verification = None;
        s.final_approved = true;
        assert!(checklist(&s, &Extra::default()).is_empty());
    }

    #[test]
    fn what_other_parts_hold_comes_last_in_a_fixed_order() {
        let mut s = base();
        s.cleanup_left = vec!["C-1".into()];
        let l = checklist(
            &s,
            &Extra {
                nobodys: 2,
                old_run: true,
                policy_edited: true,
            },
        );
        assert_eq!(
            l,
            vec![
                Line::CleanupLeft(vec!["C-1".into()]),
                Line::Nobodys(2),
                Line::OldRun,
                Line::PolicyEdited
            ]
        );
    }

    #[test]
    fn every_line_has_a_sentence_from_the_strings() {
        let lines = [
            Line::Reminder,
            Line::NeedsVerdict(vec!["A".into(), "B".into()]),
            Line::OpenChange {
                id: "P".into(),
                kind: ChangeKind::Added,
            },
            Line::RedoAsked("E".into()),
            Line::NoVerification,
            Line::VerificationStale,
            Line::VerificationFailing,
            Line::ListNotCovered(3),
            Line::GateWaits("g".into()),
            Line::GateNoLink("g".into()),
            Line::CleanupLeft(vec!["C-1".into(), "C-2".into()]),
            Line::Nobodys(1),
            Line::OldRun,
            Line::PolicyEdited,
        ];
        for l in lines {
            let s = sentence(&l);
            assert!(!s.is_empty() && !s.contains('{'), "{l:?}: {s}");
            assert!(!s.contains('\u{2014}'), "{s}");
        }
        assert!(sentence(&Line::NeedsVerdict(vec!["A".into(), "B".into()])).contains("A, B"));
    }
}

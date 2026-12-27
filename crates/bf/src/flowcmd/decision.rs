//! `bf decision add` of the one flow: file a decision that was made without the human.
//!
//! An important decision goes in front of the human on the open list; a note goes behind a fold. The deciding
//! function sorts them from the event this command records. Here are only the input checks: a decision needs
//! its words, and an important one needs the way back and the cost of a redo too.

use super::events::{
    decision_added, entry_redone, CLEARED, DECISION_ADDED, ENTRY_REDONE, OLD_RUN, OUTSIDE_GIT,
};
use super::gather::{append, gather_any, Want};
use super::numbered;
use crate::flow::decide::decide;
use crate::log::kinds::flow::{SECURITY_ASIDE, SECURITY_FIXED};
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::strings::t;

/// A decision as the caller gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewDecision {
    pub important: bool,
    pub what: String,
    pub why: String,
    pub undo: String,
    pub redo_cost: String,
    pub who: String,
}

/// The first part the decision lacks, as the key of its name in the strings.
fn missing(d: &NewDecision) -> Option<&'static str> {
    let empty = |s: &str| s.trim().is_empty();
    if empty(&d.what) {
        Some("what")
    } else if empty(&d.why) {
        Some("why")
    } else if d.important && empty(&d.undo) {
        Some("undo")
    } else if d.important && empty(&d.redo_cost) {
        Some("redo_cost")
    } else {
        None
    }
}

/// Refuse a decision that leaves a part out.
pub fn complete(d: &NewDecision) -> R<()> {
    match missing(d) {
        Some(part) => {
            let words = t(&format!("flowcmd.decision.part.{part}"), &[]);
            Err(from_key("flowcmd.decision.missing", &[("part", &words)]))
        }
        None => Ok(()),
    }
}

/// Record the decision and return its id, the next free `D-<n>`.
pub fn add(cx: &mut Cx, d: NewDecision) -> R<String> {
    file(cx, d, None)
}

/// The same for the decision to set the run `run` of the old flow aside. The line names the run.
pub fn add_of_run(cx: &mut Cx, d: NewDecision, run: &str) -> R<String> {
    file(cx, d, Some((OLD_RUN, run.into())))
}

/// The same for the decision that a reader's "fail" of an item of a moved run does not stand. The line says which one in
/// the field `CLEARED`, so that the decision and its effect are one line.
pub fn add_clearing(cx: &mut Cx, d: NewDecision, cleared: serde_json::Value) -> R<String> {
    file(cx, d, Some((CLEARED, cleared)))
}

/// The same for approved files of an old run that git does not keep. The line names the run and the files.
pub fn add_outside(cx: &mut Cx, d: NewDecision, files: serde_json::Value) -> R<String> {
    file(cx, d, Some((OUTSIDE_GIT, files)))
}

/// The same for the decision to leave a finding of a security pass for later. The line names the finding.
pub fn add_aside(cx: &mut Cx, d: NewDecision, finding: serde_json::Value) -> R<String> {
    file(cx, d, Some((SECURITY_ASIDE, finding)))
}

/// The same for the decision that such a finding is fixed.
pub fn add_fixed(cx: &mut Cx, d: NewDecision, finding: serde_json::Value) -> R<String> {
    file(cx, d, Some((SECURITY_FIXED, finding)))
}

fn file(cx: &mut Cx, d: NewDecision, field: Option<(&str, serde_json::Value)>) -> R<String> {
    complete(&d)?;
    let mut payload = decision_added(
        "",
        d.important,
        d.what.trim(),
        d.why.trim(),
        d.undo.trim(),
        d.redo_cost.trim(),
        d.who.trim(),
    );
    if let Some((name, value)) = field {
        payload[name] = value;
    }
    numbered::append(cx, DECISION_ADDED, payload)
}

/// Record that an entry the human asked to redo is redone, so that it is open for the human again.
pub fn redone(cx: &mut Cx, entry: &str) -> R<()> {
    let g = gather_any(cx, Want::default())?;
    let st = decide(&g.input());
    if !st.redo_asked.iter().any(|e| e == entry) {
        return Err(from_key(
            "flowcmd.decision.redone_unknown",
            &[("id", entry)],
        ));
    }
    append(cx, vec![(ENTRY_REDONE.to_string(), entry_redone(entry))])?;
    Ok(())
}

/// The words `bf decision redone` prints.
pub fn redone_text(id: &str) -> String {
    t("flowcmd.decision.redone", &[("id", id)])
}

/// The words `bf decision add` prints.
pub fn added_text(id: &str, important: bool) -> String {
    let key = if important {
        "flowcmd.decision.added.important"
    } else {
        "flowcmd.decision.added.note"
    };
    t(key, &[("id", id)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> NewDecision {
        NewDecision {
            important: true,
            what: "w".into(),
            why: "y".into(),
            undo: "u".into(),
            redo_cost: "c".into(),
            who: "s".into(),
        }
    }

    #[test]
    fn an_important_decision_needs_all_four_words_and_a_note_only_two() {
        assert_eq!(missing(&full()), None);
        let mut d = full();
        d.undo = "  ".into();
        assert_eq!(missing(&d), Some("undo"));
        d = full();
        d.redo_cost.clear();
        assert_eq!(missing(&d), Some("redo_cost"));
        d.important = false;
        assert_eq!(missing(&d), None);
        d.why.clear();
        assert_eq!(missing(&d), Some("why"));
        d.what.clear();
        assert_eq!(missing(&d), Some("what"));
    }

    #[test]
    fn the_printed_words_tell_where_the_decision_goes() {
        let a = added_text("D-3", true);
        let b = added_text("D-4", false);
        assert!(
            a.contains("D-3") && a.contains("in front of the human"),
            "{a}"
        );
        assert!(b.contains("D-4") && b.contains("behind a fold"), "{b}");
    }

    #[test]
    fn every_part_has_a_name() {
        for part in ["what", "why", "undo", "redo_cost"] {
            assert!(!t(&format!("flowcmd.decision.part.{part}"), &[]).is_empty());
        }
    }
}

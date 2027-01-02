//! The words of a "no" of the deciding function. The function answers with typed reasons and no text; the
//! commands turn them into one refusal here, so the same reason reads the same wherever it comes up.

use crate::flow::decide::Reason;
use crate::refusal::{refuse_owned, Fail};
use crate::state::own_words;
use crate::strings::t;

/// The key of a reason in the strings and the ids its words name.
fn key_and_ids(r: &Reason) -> (&'static str, String) {
    let ids = |v: &[String]| v.join(", ");
    match r {
        Reason::NeedsVerdict(v) => ("needs_verdict", ids(v)),
        Reason::NoDesignGate => ("no_design_gate", String::new()),
        Reason::OpenChanges(v) => ("open_changes", ids(v)),
        Reason::NoVerification => ("no_verification", String::new()),
        Reason::VerificationUnderWay(n) => ("verification_under_way", format!("V-{n}")),
        Reason::VerificationNotCurrent => ("verification_not_current", String::new()),
        Reason::VerificationNotPassing => ("verification_not_passing", String::new()),
        Reason::NotCleanCheckout => ("not_clean_checkout", String::new()),
        Reason::NoToken => ("no_token", String::new()),
        Reason::SameIdentity => ("same_identity", String::new()),
        Reason::UnknownStart => ("unknown_start", String::new()),
        Reason::WrongContent => ("wrong_content", String::new()),
        Reason::LoosenNeedsHumanWord => ("loosen_needs_human_word", String::new()),
        Reason::RedoAsked(v) => ("redo_asked", own_words::entries(v)),
        Reason::AlreadyRecorded => ("already_recorded", String::new()),
        Reason::JoinedAway => ("joined_away", String::new()),
    }
}

/// What is the case, as one sentence, and what to do about it, as one sentence.
pub fn words(r: &Reason) -> (String, String) {
    let (key, ids) = key_and_ids(r);
    let places = [("ids", ids.as_str())];
    (
        t(&format!("flowcmd.reason.{key}.because"), &places),
        t(&format!("flowcmd.reason.{key}.step"), &places),
    )
}

/// One refusal for an act the function said no to: what was refused, every reason, every step once.
pub fn refusal(refused: String, worked_when: String, reasons: &[Reason]) -> Fail {
    let mut because: Vec<String> = Vec::new();
    let mut steps: Vec<String> = Vec::new();
    for r in reasons {
        let (b, s) = words(r);
        if !because.contains(&b) {
            because.push(b);
        }
        if !steps.contains(&s) {
            steps.push(s);
        }
    }
    refuse_owned(refused, because.join("; "), steps, worked_when)
}

pub(crate) fn give_refusal(reasons: &[Reason]) -> Fail {
    refusal(
        t("flowcmd.verdict.give.refused", &[]),
        t("flowcmd.verdict.give.worked_when", &[]),
        reasons,
    )
}

/// Why a try was refused, in one text.
pub(crate) fn reason_of(e: &Fail) -> String {
    match e {
        Fail::Refused(r) => r.because.clone(),
        other => other.to_string(),
    }
}

/// The refusal with the step that a new try needs: the token is gone.
pub(crate) fn with_new_ask(e: Fail) -> Fail {
    match e {
        Fail::Refused(mut r) => {
            r.do_this.push(t("flowcmd.verdict.give.new_ask", &[]));
            Fail::Refused(r)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_reason() -> Vec<Reason> {
        let ids = vec!["N-1".to_string(), "N-2".to_string()];
        vec![
            Reason::NeedsVerdict(ids.clone()),
            Reason::NoDesignGate,
            Reason::OpenChanges(ids.clone()),
            Reason::NoVerification,
            Reason::VerificationUnderWay(2),
            Reason::VerificationNotCurrent,
            Reason::VerificationNotPassing,
            Reason::NotCleanCheckout,
            Reason::NoToken,
            Reason::SameIdentity,
            Reason::UnknownStart,
            Reason::WrongContent,
            Reason::LoosenNeedsHumanWord,
            Reason::RedoAsked(ids),
            Reason::AlreadyRecorded,
            Reason::JoinedAway,
        ]
    }

    #[test]
    fn every_reason_has_a_sentence_and_a_step_and_names_its_ids() {
        for r in every_reason() {
            let (because, step) = words(&r);
            assert!(!because.is_empty(), "{r:?}");
            assert!(!step.is_empty(), "{r:?}");
            assert!(!because.contains('{'), "{r:?}: {because}");
            if let Reason::NeedsVerdict(v) | Reason::OpenChanges(v) | Reason::RedoAsked(v) = &r {
                for id in v {
                    assert!(because.contains(id.as_str()), "{r:?}: {because}");
                }
            }
        }
    }

    #[test]
    fn one_refusal_carries_every_reason_and_each_step_once() {
        let f = refusal(
            "open a gate".into(),
            "it opens".into(),
            &[
                Reason::NoDesignGate,
                Reason::NotCleanCheckout,
                Reason::NotCleanCheckout,
            ],
        );
        let crate::refusal::Fail::Refused(r) = f else {
            panic!("a refusal");
        };
        assert_eq!(r.refused, "open a gate");
        assert!(r.because.contains("no design gate"));
        assert!(r.because.contains("clean checkout"));
        assert_eq!(r.do_this.len(), 2);
    }
}

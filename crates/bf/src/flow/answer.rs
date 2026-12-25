//! Whether an act that a command is about to take may be taken now, or the reasons it may not.

use super::decide::decide;
use super::event::{Content, EntryId, Ev, GateKind, Id, Input, JudgeMode, Who};
use super::standing::Standing;

/// What a command is about to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Try {
    OpenGate(GateKind),
    StartVerify {
        asker: Who,
    },
    RecordVerify {
        n: u64,
        holder: Who,
        holds_token: bool,
        /// The content of the folder the caller records from.
        folder: Content,
    },
    AbandonVerify {
        n: u64,
    },
    SetMode {
        to: JudgeMode,
    },
}

/// Why an act gets a no. Each names what the command shows the human.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Edited promises with no verdict for the pair of texts.
    NeedsVerdict(Vec<Id>),
    /// No design gate of the intent was approved before.
    NoDesignGate,
    /// Changes the human's word has not covered.
    OpenChanges(Vec<Id>),
    NoVerification,
    /// The verification that was started last is neither recorded nor abandoned.
    VerificationUnderWay(u64),
    /// The newest verification is not on the content and the promises now.
    VerificationNotCurrent,
    /// The newest verification did not pass every promise with sealed receipts.
    VerificationNotPassing,
    /// The folder is not a clean checkout of the content.
    NotCleanCheckout,
    /// The caller does not hold the verifier token.
    NoToken,
    /// The caller is the identity that asked for the verification.
    SameIdentity,
    /// No verification of that number was started, or it was abandoned.
    UnknownStart,
    /// The folder is not the content the verification was started for.
    WrongContent,
    /// Making the judge less strict needs the human's word.
    LoosenNeedsHumanWord,
    /// The human asked to redo these entries and they are not recorded redone.
    RedoAsked(Vec<EntryId>),
    /// The verifier token of that verification was used already.
    AlreadyRecorded,
    /// A sync joined that verification with another one of the other machine, so it does not count.
    JoinedAway,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No(Vec<Reason>),
}

impl Answer {
    pub fn is_yes(&self) -> bool {
        matches!(self, Answer::Yes)
    }
}

/// Whether the act may be taken now, or the reasons it may not.
pub fn answer(input: &Input, attempt: &Try) -> Answer {
    let st = decide(input);
    let mut no = Vec::new();
    match attempt {
        Try::OpenGate(kind) => {
            if !st.needs_verdict.is_empty() {
                no.push(Reason::NeedsVerdict(st.needs_verdict.clone()));
            }
            if *kind == GateKind::Final {
                final_reasons(input, &st, &mut no);
            }
        }
        Try::StartVerify { asker: _ } => {
            if !st.needs_verdict.is_empty() {
                no.push(Reason::NeedsVerdict(st.needs_verdict.clone()));
            }
        }
        Try::RecordVerify {
            n,
            holder,
            holds_token,
            folder,
        } => {
            let record = (*n, holder.as_str(), *holds_token);
            record_reasons(input, &st, record, folder, &mut no);
        }
        Try::AbandonVerify { n } => {
            let started = input
                .events
                .iter()
                .any(|e| matches!(e, Ev::VerifyStarted { n: m, .. } if m == n));
            if !started || st.abandoned.iter().any(|(m, _)| m == n) {
                no.push(Reason::UnknownStart);
            } else {
                // It takes effect only for one that is not recorded: the fold is asked with the event added.
                let mut events = input.events.to_vec();
                events.push(Ev::VerifyAbandoned {
                    n: *n,
                    why: String::new(),
                });
                let then = decide(&Input {
                    events: &events,
                    ..*input
                });
                if then.abandoned.len() == st.abandoned.len() {
                    no.push(Reason::AlreadyRecorded);
                }
            }
        }
        Try::SetMode { to } => {
            let looser = st.mode == JudgeMode::Strict && *to == JudgeMode::Normal;
            if looser && !st.loosen_allowed {
                no.push(Reason::LoosenNeedsHumanWord);
            }
        }
    }
    if no.is_empty() {
        Answer::Yes
    } else {
        Answer::No(no)
    }
}

/// The reasons a verification may not be recorded: its number, who records it and whether they hold the token, from a
/// folder.
fn record_reasons(
    input: &Input,
    st: &Standing,
    (n, holder, holds_token): (u64, &str, bool),
    folder: &Content,
    no: &mut Vec<Reason>,
) {
    let start = input.events.iter().find_map(|e| match e {
        Ev::VerifyStarted {
            n: m,
            asker,
            content,
            ..
        } if *m == n => Some((asker, content)),
        _ => None,
    });
    match start.filter(|_| !st.abandoned.iter().any(|(m, _)| *m == n)) {
        None => no.push(Reason::UnknownStart),
        Some((asker, content)) => {
            // As in the fold: a record counts only after the start, from the token holder.
            let started_at = input
                .events
                .iter()
                .position(|e| matches!(e, Ev::VerifyStarted { n: m, .. } if *m == n))
                .unwrap_or(usize::MAX);
            let used = input.events.iter().enumerate().any(|(at, e)| {
                at > started_at
                    && matches!(e, Ev::VerifyRecorded { n: m, holds_token: true, holder, content: c, .. }
                        if *m == n && holder != asker && c.same_as(content))
            });
            if st.joined_away.contains(&n) {
                no.push(Reason::JoinedAway);
            } else if used {
                no.push(Reason::AlreadyRecorded);
            }
            if !holds_token {
                no.push(Reason::NoToken);
            }
            if holder == asker {
                no.push(Reason::SameIdentity);
            }
            if !folder.same_as(content) {
                no.push(Reason::WrongContent);
            }
            if !folder.clean {
                no.push(Reason::NotCleanCheckout);
            }
        }
    }
}

/// The reasons the final gate may not open, beyond a missing verdict.
pub(super) fn final_reasons(input: &Input, st: &Standing, no: &mut Vec<Reason>) {
    if !st.design_approved {
        no.push(Reason::NoDesignGate);
    }
    if !st.redo_asked.is_empty() {
        no.push(Reason::RedoAsked(st.redo_asked.clone()));
    }
    if !st.open_changes.is_empty() {
        no.push(Reason::OpenChanges(
            st.open_changes.iter().map(|c| c.id.clone()).collect(),
        ));
    }
    match (st.under_way, &st.verification) {
        (Some(n), _) => no.push(Reason::VerificationUnderWay(n)),
        (None, None) => no.push(Reason::NoVerification),
        (None, Some(v)) => {
            if !v.current {
                no.push(Reason::VerificationNotCurrent);
            }
            if !v.passing {
                no.push(Reason::VerificationNotPassing);
            }
        }
    }
    if !input.content.clean {
        no.push(Reason::NotCleanCheckout);
    }
}

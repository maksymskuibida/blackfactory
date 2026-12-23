//! The one list of the kinds of sealed lines that more than their own log rests on: the lines of the state folder,
//! of the rule files, of a joined log and of the lead's tools, and the older ones a quick copy is made from.
//!
//! A quick copy is a file of the state folder that repeats what the lines say, so that a hook reads no log. The
//! rebuild of a lost state folder writes all of them (`rebuild`), and lines that came from elsewhere write those of
//! their kinds (`takein`). A kind that has none says why with `Copy::None`: its reader asks the log.

use super::*;
use crate::flowcmd::events::{
    VERDICT_ASKED, VERDICT_REFUSED, VERIFY_ABANDONED, VERIFY_RECORDED, VERIFY_STARTED,
};
use crate::oldrun::reading;

/// The numbers of an old run that moved here: `run`, and `above`, for each letter the highest number that an old id has. What the
/// engine counts from then on goes above it.
pub const NUMBERS_START: &str = "numbers.start";

/// Which quick copy the lines of a kind are repeated in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Copy {
    /// None: whoever needs the line reads the log.
    None,
    /// `hooks.copy.json`, by `hooklog`.
    HookTable,
    /// `rulefiles.json`, by `rulefile::write_copies`. It also makes itself again when the log changed
    /// (`rulefiles::quick`).
    RuleFiles,
    /// `sessions/<id>.json`.
    Sessions,
    /// `current.json`.
    CurrentIntent,
    /// `old-runs.json`.
    OldRuns,
    /// What `around::duties` keeps for the end of a turn.
    Duties,
}

/// The log a kind lies in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum In {
    Workspace,
    Intent,
    /// The log of the intent the line is about, or the workspace log when it is about none.
    Either,
}

pub struct Kind {
    pub name: &'static str,
    pub log: In,
    pub copy: Copy,
}

const fn kind(name: &'static str, log: In, copy: Copy) -> Kind {
    Kind { name, log, copy }
}

pub const KINDS: &[Kind] = &[
    // The hook table and who may set its rules.
    kind(HOOK_ADDED, In::Workspace, Copy::HookTable),
    kind(HOOK_REMOVED, In::Workspace, Copy::HookTable),
    kind(SETTER_ADDED, In::Workspace, Copy::None),
    kind(SETTER_DROPPED, In::Workspace, Copy::None),
    // Duties and their proofs.
    kind(DUTY_ADDED, In::Intent, Copy::Duties),
    kind(DUTY_DROPPED, In::Intent, Copy::Duties),
    kind(DUTY_PROVED, In::Intent, Copy::Duties),
    kind(REMOTE_CHECK, In::Intent, Copy::None),
    kind(HANDED_BACK, In::Intent, Copy::None),
    // The state folder, a joined log and the rule files.
    kind(STATE_CARRIED, In::Workspace, Copy::None),
    kind(LOG_JOINED, In::Intent, Copy::None),
    kind(WAITING_TAKEN, In::Workspace, Copy::None),
    kind(STATE_BRANCH, In::Workspace, Copy::None),
    kind(LINE_TAKEN_OUT, In::Either, Copy::None),
    kind(RULEFILE_ACCEPTED, In::Workspace, Copy::RuleFiles),
    kind(RULEFILE_PROPOSED, In::Workspace, Copy::RuleFiles),
    kind(RULEFILE_ASKED, In::Workspace, Copy::RuleFiles),
    kind(RULEFILE_JUDGED, In::Workspace, Copy::RuleFiles),
    kind(RULEFILE_CLOSED, In::Workspace, Copy::RuleFiles),
    // Ties, the current intent and the old runs.
    kind("session.switched", In::Either, Copy::Sessions),
    kind("intent.archived", In::Workspace, Copy::Sessions),
    kind("intent.current.set", In::Workspace, Copy::CurrentIntent),
    kind("oldrun.started", In::Workspace, Copy::OldRuns),
    kind("oldrun.done", In::Workspace, Copy::OldRuns),
    kind("oldrun.aside", In::Workspace, Copy::OldRuns),
    // The acts that a token belongs to. A command reads them from the log.
    kind(VERIFY_STARTED, In::Intent, Copy::None),
    kind(VERIFY_RECORDED, In::Intent, Copy::None),
    kind(VERIFY_ABANDONED, In::Intent, Copy::None),
    kind(VERDICT_ASKED, In::Intent, Copy::None),
    kind(VERDICT_REFUSED, In::Intent, Copy::None),
    // The numbers and the readings of an old run that moved here.
    kind(NUMBERS_START, In::Intent, Copy::None),
    kind(reading::ASKED, In::Intent, Copy::None),
    kind(reading::RECORDED, In::Intent, Copy::None),
];

/// The quick copy that repeats a line of this kind. A kind that is not in the list has none.
pub fn copy_of(kind: &str) -> Copy {
    KINDS
        .iter()
        .find(|k| k.name == kind)
        .map_or(Copy::None, |k| k.copy)
}

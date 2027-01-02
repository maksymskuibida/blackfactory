//! The names of the lines of the one flow, and of some of their fields.

pub use crate::store::shape::INTENT_BEGUN as BEGUN;
pub const GATE_OPENED: &str = "gate.opened";
/// The field of the opening of a final gate with the ids of the security findings that were open then. An engine from before
/// it writes none. No number.
pub const FINDINGS: &str = "findings";
pub const PAGE_PUBLISHED: &str = "page.published";
pub const DECISION_ADDED: &str = "decision.added";
/// The field of a decision that sets a finding of a security pass aside for later: `finding`, its id (`facts::security`),
/// `by_role` and `by`, who decided, and `word`, the `quote` and the `message` of the human when the decision rests on their
/// words. No number.
pub const SECURITY_ASIDE: &str = "security_aside";
/// The field of a decision that marks such a finding as fixed: `finding`, `by_role` and `by`. No number.
pub const SECURITY_FIXED: &str = "security_fixed";
/// The field of a decision that names the files of an old run which git did not keep, by an engine that moved such runs:
/// `listed` has their names, as the folds of the entry.
pub const OUTSIDE_GIT: &str = "outside_git";
/// In that field of a note: the ids of the entries of the same run that ask nothing any more.
pub const SETTLES: &str = "settles";
pub const POLICY_NOTICED: &str = "policy.noticed";
pub const MODE_SET: &str = "mode.set";
pub const ENTRY_REDONE: &str = "entry.redone";
pub const REMINDER_GIVEN: &str = "reminder.given";
pub const VERDICT_GIVEN: &str = "verdict.given";
pub const WORD_RECORDED: &str = "word.recorded";
pub const CLEANUP_ADDED: &str = "cleanup.added";
pub const CLEANUP_REMOVED: &str = "cleanup.removed";
pub const CLEANUP_STAYS: &str = "cleanup.stays";
pub const VERIFY_STARTED: &str = "verify.started";
pub const VERIFY_RECORDED: &str = "verify.recorded";
/// The field of `verify.recorded` that names the lines of the checks it counted, by the seal each had first. An engine from
/// before the checks had names writes none. No number.
pub const CHECKS: &str = "checks";
pub const VERIFY_ABANDONED: &str = "verify.abandoned";
pub const VERDICT_ASKED: &str = "verdict.asked";
pub const VERDICT_REFUSED: &str = "verdict.refused";
pub const CHANGE_FILED: &str = "change.filed";
/// What a list put in front of the human that no line had said before: open changes and lines without a seal.
pub const LIST_SHOWN: &str = "list.shown";

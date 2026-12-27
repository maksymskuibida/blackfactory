//! The names of the lines of the one flow, and of some of their fields.

pub use crate::store::shape::INTENT_BEGUN as BEGUN;
pub const GATE_OPENED: &str = "gate.opened";
pub const PAGE_PUBLISHED: &str = "page.published";
pub const DECISION_ADDED: &str = "decision.added";
/// The field of a decision that says which run of the old flow it set aside.
pub const OLD_RUN: &str = "oldrun";
/// The field of a decision that says which failed readings of a moved run it clears: `run`, the `id` of the item, `fp`,
/// the fingerprint of the texts that were read, and [`FAILS`], the names of the readings that failed it.
pub const CLEARED: &str = "reading_cleared";
pub const FAILS: &str = "fails";
/// The field of a decision that sets a finding of a security pass aside for later: `finding`, its id (`facts::security`),
/// `by_role` and `by`, who decided, and `word`, the `quote` and the `message` of the human when the decision rests on their
/// words. No number.
pub const SECURITY_ASIDE: &str = "security_aside";
/// The field of a decision that marks such a finding as fixed: `finding`, `by_role` and `by`. No number.
pub const SECURITY_FIXED: &str = "security_fixed";
/// The field of a decision that names the files of an old run which git does not keep: the run and a short hash of each
/// file. `listed` has their names, as the folds of the entry, and `places` the working copies, clones and folders for which
/// the answer of the human holds as a whole. A line of an older engine has no `places`: the names of its folds say them.
/// Elsewhere the answer counts for these files and for no later ones.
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

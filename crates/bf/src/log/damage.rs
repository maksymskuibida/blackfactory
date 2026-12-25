//! The "no" to a log that does not verify, and what may still be written to one.

use super::load::Log;
use crate::refusal::R;
use crate::store::head::{read_head_at, Place};
use crate::store::Project;
use crate::strings;
use serde_json::Value;

/// What an append does with a log that does not verify: a line of it was changed, or lines that its recorded head
/// counts are gone from the file, for now, as in the middle of a rebase of the state, or for good, as after a rollback.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OnDamage {
    /// Write nothing. A line behind a broken one rests on something nobody can check, and it would be lost when the
    /// good copy of the file is put back.
    Refuse,
    /// Write all the same: the human takes the log as it stands, and their message is needed for that. The same step
    /// seals the whole log anew.
    Write,
}

/// Whether a log holds fewer events than its recorded head counts.
pub(crate) fn is_short(p: &Project, place: Place, log: &Log) -> bool {
    log.head_error.is_some()
        && read_head_at(p, place).is_some_and(|h| (log.events.len() as u64) < h.count)
}

/// The "no" to a log that does not verify, or nothing when it does.
pub(crate) fn refuse_damaged(place: Place, log: &Log) -> R<()> {
    refuse_unsound(
        place,
        log.chain_ok,
        log.chain_error.as_deref(),
        log.head_error.as_deref(),
    )
}

/// Whether these lines still go behind the damage of this log: the human's messages, which the hooks and any command that
/// finds one waiting write, and what they do to the absent flag, in the log of an intent that lost no line. A human who
/// comes back has to be able to end the flag while that log is damaged. The workspace log holds no flag, and takes nothing.
pub(crate) fn words_may_go(
    p: &Project,
    place: Place,
    log: &Log,
    items: &[(String, Value)],
) -> bool {
    place == Place::Intent
        && !is_short(p, place, log)
        && items.iter().all(|(kind, _)| kind.starts_with("absent."))
}

/// The refusal for a log whose chain is broken or whose head does not match.
pub(crate) fn refuse_unsound(
    place: Place,
    chain_ok: bool,
    chain_error: Option<&str>,
    head_error: Option<&str>,
) -> R<()> {
    let why = match chain_ok {
        true => head_error,
        false => Some(chain_error.unwrap_or_default()),
    };
    why.map_or(Ok(()), |why| Err(damaged(place, why)))
}

/// The one text of every "no" that rests on a log which does not verify. It names the ways on: the file is put back, the
/// human takes the log, or the work goes on in another session.
pub fn damaged(place: Place, why: &str) -> crate::refusal::Fail {
    let of = match place {
        Place::Workspace => "workspace",
        Place::Intent => "intent",
    };
    let text = |part: &str| strings::t(&format!("events.damaged_log.{part}.{of}"), &[]);
    crate::refusal::from_key(
        "events.damaged_log",
        &[
            ("which", &text("which")),
            ("why", why),
            ("elsewhere", &text("elsewhere")),
        ],
    )
}

//! The workspace log (component: events workspace): the place of the events that belong to no
//! intent. Until the per-intent logs land, the workspace log is today's one log, so its count is the
//! count of that log.

use crate::refusal::R;
use crate::store::Project;

/// The count of events in the workspace log. Until the workspace log has a file of its own this is
/// the count of today's log, which is what a head records for it.
pub fn workspace_count(p: &Project) -> R<u64> {
    Ok(super::load_log(p)?.events.len() as u64)
}

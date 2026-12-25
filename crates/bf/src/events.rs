//! The append-only run log and the state replayed from it.
//!
//! One JSON object per line in `factory/log/events.jsonl`. Every event carries a
//! sequence number, the hash of the previous event, and its own hash, so any
//! edit or deletion of a past line breaks the chain and is reported.
//! State is never stored: it is always replayed from the log. The one replay remembered, of the
//! workspace log, is used only while the log still begins with the very bytes it was made from (`memo`).

pub(crate) mod copies;
pub mod head;
pub mod hooklog;
pub mod takein;

pub use crate::base::commands::{is_whole_check_step, whole_check_steps};
pub use crate::log::append::{is_guard_input, Appended, Event, Item, Scope, NO_GUARD_INPUT_KINDS};
pub use crate::log::damage::damaged;
pub(crate) use crate::log::damage::refuse_unsound;
pub use crate::log::ending;
pub use crate::log::kinds::{self, lead::*, LEAD_KINDS, NEW_KINDS};
pub use crate::log::load::{
    load_log, load_log_at, load_whole, load_workspace_log, require_whole_workspace,
    require_writable, Log,
};
pub(crate) use crate::log::load::{log_from_bytes_with, seals_of, whole_text};
#[cfg(feature = "test_seam")]
pub use crate::log::probe;
pub(crate) use crate::log::seals::{good_lines, lines_that_hold, Seals};
pub use crate::log::tail::{load_tail, CachedHead, Tail, TailRead};
pub(crate) use crate::log::taking::{commits_named, kept_of};
pub use crate::log::taking::{DAMAGED, REPLACED, REPLACED_AT, TAKEN, TAKING, UNSEALED};
pub(crate) use crate::log::{before_the_key, parts, sidecar};
pub use head::{
    create_head, read_head, read_head_at, read_note, update_head, write_head, write_head_at,
    write_note, write_note_accepted, Head, Place, RepoHead,
};

pub use crate::project::seal::event_hash;
pub use crate::store::shape::INTENT_BEGUN;

pub use crate::decisions::{Decide, Words};

use crate::lock::raw;

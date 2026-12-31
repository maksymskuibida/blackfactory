//! The factory's state on the remote: which files are the factory's own, what of them this machine has and
//! the remote lacks, and the sync that carries them. The engine opens no connection of its own; it calls
//! git, and only `bf sync` reaches the remote.
//!
//! - [`own`] is what one repository holds of the factory's own files. The engine commits nothing else.
//! - [`sync`] commits them, fetches, puts the local commits on top of the remote's and pushes.
//! - [`join`] puts the lines of a log that both sides wrote in one order, with the help of [`numbers`], the table of
//!   what in a line names another one.
//! - `sync::choose` finds the branch that carries the state, so that nobody has to name one.
//! - `sync::begin` makes the first push to a remote that holds nothing of the factory yet.
//! - `sync::beside` carries the lines of the logs while another branch is checked out.
//! - [`waiting`] is the way of a machine that may not push to the state branch.
//! - [`compare`] reads the difference without the network, for `bf sync --check`, the checklist and the
//!   notice.
//! - [`once`] stops a sync that would send a receipt or a piece of evidence that was changed since it was written.
//! - `taken` tells whether the human took a log that no longer begins with what it held.
//! - [`witness`] tells from the history of the remote's state branch whether a log was cut.
//! - `apart` is about a state branch that shares no commit with the code.
//! - [`back`] is the way to the state branch for a text that is not about a sync.
//! - [`leave`] is the way off a branch: what stays behind on it, and the commands that work in this clone.
//! - [`notice`] is what is said before a tool call that starts a session on another machine, and before the
//!   first push of the factory's state to a remote.

mod apart;
pub mod back;
pub mod compare;
pub mod join;
pub mod leave;
pub mod notice;
pub mod numbers;
pub mod once;
pub mod own;
pub mod sessions;
pub mod sync;
mod taken;
pub mod told;
pub mod waiting;

pub use crate::history::witness;
pub use crate::project::factory::{
    any_remote, behind_a_copy, copy_first, is_branch_name, remotes, shown_dir, shown_name, Factory,
    Upstream,
};

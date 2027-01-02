//! What stands: the open list, the data of a page, the cleanup list, what the human is waited for, and how far an intent is.

pub mod cleanup;
pub(crate) mod cleanup_kept;
pub mod glossary;
pub(crate) mod ledger;
pub mod ledger_view;
pub(crate) mod left_behind;
pub mod old_places;
pub mod old_runs;
pub mod openlist;
pub mod own;
pub mod pagedata;
pub mod sizes;
pub mod stage;
pub mod summary;
pub mod waiting;

//! The state cache on disk (C-49, D-228): the folded state, the records, the receipts and the file facts
//! of an intent, kept between commands in sealed part files of the intent's state folder, keyed by the
//! log's head, the intent's origin and the size, change time and inode of each file. The cache guards
//! against mistakes, not attack (TH-23): a part that is forged, stale, torn or foreign is thrown away and
//! the next command rebuilds it from the files, so the cache changes what a command costs, never what it
//! finds.
//!
//! `parts` is the file of one part (its seal, its identity fields and its atomic write) and `key` is the
//! intent's origin and the key of a file, with the one stat walk that finds the changed, added and
//! removed files.

pub mod key;
pub mod loaded;
pub mod parts;

pub use loaded::{Asks, ColdCx, Cx, FileFacts};

use crate::store::Project;
use std::path::PathBuf;

/// Every function that reads the log, the records, the receipts, the workspace log or a summary from
/// disk, by path. They keep their names and signatures; only the cells of a command's context call them
/// in the engine, which the scan test of C-66 enforces.
pub const RAW_LOADERS: &[&str] = &[
    "events::replay",
    "events::require_chain",
    "events::load_log",
    "events::load_workspace_log",
    "events::load_log_at",
    "plan::load",
    "evidence::load_receipts",
    "Project::list_records",
    "Project::scan_records",
    "intents::Registry::load",
    "summary::read",
];

/// The folder of the intent's cache parts, in the intent's state folder, never under `factory/`.
pub fn cache_dir(p: &Project) -> PathBuf {
    p.intent_state_file("cache")
}

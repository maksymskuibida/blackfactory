//! The state cache on disk (C-49, D-228): the folded state of an intent, kept between commands in a sealed
//! part file of the intent's state folder, keyed by the log's head and the intent's origin. The cache guards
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

pub use loaded::Cx;
pub use parts::cache_dir;

/// Every function that reads the log, the receipts, the workspace log or a summary from
/// disk, by path. They keep their names and signatures; only the cells of a command's context call them
/// in the engine, which the scan test of C-66 enforces. One that has moved stands here twice: where it lies, and under its
/// old path, so that a call by that one is found too.
pub const RAW_LOADERS: &[&str] = &[
    "events::replay",
    "events::require_chain",
    "state::fold::replay",
    "state::fold::require_chain",
    "events::load_log",
    "events::load_workspace_log",
    "events::load_log_at",
    "log::load::load_log",
    "log::load::load_workspace_log",
    "log::load::load_log_at",
    "evidence::load_receipts",
    "state::receipts::load_receipts",
    "intents::Registry::load",
    "standing::summary::read_stored",
];

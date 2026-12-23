//! `bf record put [<kind>] --file <a> --file <b> ...`: the put of many files in one call (C-34, R-108,
//! TH-33). A single put is the same code with one file.
//!
//! The call runs in two phases under one call of `lock_records` and one ask of the command's context for
//! the sound state of the log (and, for a put from a working copy, one ask for the replayed state):
//!
//! - the check phase runs, for each file, every check a put of that file alone makes, and refuses two
//!   files of one ID; a refusal names the file and its field, and nothing is written;
//! - the write phase writes every record, then the guard table once, then the trace each record needs
//!   (`gates::design_made`, the accept of a legal record) in file order.
//!
//! A put from a working copy names the kind word, and every file is of that kind, so the guard, which
//! judges such a put by its kind word, still sees what the call carries (TH-33).

/// The calls the put makes of the two functions it takes once, counted where it calls them, for a test
/// build to read (R-108 acceptance 4). `lock_records`, `lock.rs` and `events.rs` stay as they are.
#[cfg(feature = "test_seam")]
mod seam {}

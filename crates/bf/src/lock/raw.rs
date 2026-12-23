//! The holds the log's own code takes (C-48, D-244): the shared and exclusive holds of the workspace
//! lock and the intent's log lock, the repository locks and the leaf lock of the note of the main
//! branch. Each decides only on the log, head and note it holds, never on a command's context, so
//! only `events/` and `statecache/` call them.

use super::{ordered, take_at, wait_ms, EngineLock, Rank};
use crate::refusal::R;
use crate::store::Project;

/// The workspace lock held exclusively, for an append to the workspace log and its head.
pub fn workspace(p: &Project, what: &str) -> R<EngineLock> {
    ordered(
        p,
        Rank::Workspace,
        p.workspace_lock_path("locks/workspace.lock"),
        what,
        false,
    )
}

/// The lock of the intent's log held exclusively, for an append and the change of its head.
pub fn intent_log(p: &Project, what: &str) -> R<EngineLock> {
    ordered(p, Rank::Log, p.engine_lock_file("log.lock"), what, false)
}

/// A shared hold on the workspace lock, for a read of the workspace log.
pub fn workspace_shared(p: &Project, what: &str) -> R<EngineLock> {
    ordered(
        p,
        Rank::Workspace,
        p.workspace_lock_path("locks/workspace.lock"),
        what,
        true,
    )
}

/// A shared hold on the intent's log lock, so a reader never sees a head one event ahead of the log.
pub fn intent_log_shared(p: &Project, what: &str) -> R<EngineLock> {
    ordered(p, Rank::Log, p.engine_lock_file("log.lock"), what, true)
}

/// The lock of one code repository, for the step that notes where its main branch stands.
pub fn repo(p: &Project, name: &str, what: &str) -> R<EngineLock> {
    super::repo(p, name, what)
}

/// The leaf lock of the list of the marked sessions, taken after an append.
pub fn state_leaf(p: &Project, file: &str, what: &str) -> R<EngineLock> {
    super::state_leaf(p, file, what)
}

/// The lock of the one file of the note of the main branch (D-55), a leaf.
pub fn main_note_file(p: &Project, what: &str) -> R<EngineLock> {
    take_at(
        p.workspace_lock_path("locks/main-note.lock"),
        what,
        wait_ms(),
    )
}

/// The lock of the quick copy of the hook table, a leaf of the state folder.
pub fn hook_table(p: &Project, what: &str) -> R<EngineLock> {
    super::state_leaf(p, "hooks.table.lock", what)
}

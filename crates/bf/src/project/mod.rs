//! The place of a project on the disk: the writing of the head of a log, the seal of a line, the
//! repository that holds the factory, which files are the factory's own, and which intents are runs of the old flow.

pub mod factory;
pub mod head;
pub mod kept;
pub mod linked;
pub mod own_files;
pub mod runs;
pub mod seal;
pub mod worktrees;

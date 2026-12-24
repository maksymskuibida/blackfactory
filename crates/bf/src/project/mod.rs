//! The place of a project on the disk: the shape of a log and the writing of its head, the seal of a line, the
//! repository that holds the factory, which files are the factory's own, and which intents are runs of the old flow.

pub mod factory;
pub mod head;
pub mod own_files;
pub mod runs;
pub mod seal;
pub mod shape;

//! The first head of a log that has none. The heads are read in `store::head` and written in `project::head`.

pub use crate::project::head::{
    create_head, update_head, write_head, write_head_at, write_note, write_note_accepted,
};
pub use crate::store::head::{
    read_head, read_head_at, read_note, Head, Place, RepoHead, PLACE_KEY, WORKSPACE_WORD,
};

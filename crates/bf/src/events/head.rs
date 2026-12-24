//! The first head of a log that has none. The heads are read in `store::head` and written in `project::head`.

use crate::refusal::R;
use crate::store::Project;

pub(crate) use crate::project::head::lock_repos;
pub use crate::project::head::{
    create_head, update_head, write_head, write_head_at, write_note, write_note_accepted,
};
pub(crate) use crate::store::head::mark_of;
pub use crate::store::head::{
    read_head, read_head_at, read_note, Head, Place, RepoHead, PLACE_KEY, WORKSPACE_WORD,
};

/// Upgrade path for `bf init` on an existing project: write the head if the state folder has none yet
/// and the log verifies under the current key.
pub fn ensure_head(p: &Project) -> R<()> {
    if read_head(p).is_some() {
        return Ok(());
    }
    let log = crate::statecache::loaded::log_whole(p)?;
    if log.chain_ok {
        write_head(
            p,
            &Head {
                count: log.events.len() as u64,
                last_hash: log.last_hash,
                ..Default::default()
            },
        )?;
    }
    Ok(())
}

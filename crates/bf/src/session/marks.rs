//! A session's first file and its conductor mark. Both renew the guard table, which holds them.

use super::files::{
    in_marked_list, locked, marked_ids, marked_path, read, remove_old, write, SessionFile,
};
use crate::refusal::R;
use crate::store::Project;
use crate::strings;
use crate::util;
use serde_json::json;

/// A session with no file is given its file, with no space and no intent: it is tied to nothing, and
/// the file is there so that the bytes of its transcripts read for the cost are known (C-9). It ties
/// nothing and writes no event and no mark. Old files are removed under the lock.
pub fn settle_new(p: &Project, id: &str) -> R<SessionFile> {
    let f = settle_new_locked(p, id)?;
    renew_table(p);
    Ok(f)
}

/// The guard table holds each session's space, intent and conductor mark (D-53), so a tie, a move and a
/// mark renew it, after the session files' own lock is let go and under the workspace lock the renewal
/// takes. The move of a decision renews it while the decision's own hold (the workspace lock, then the lock
/// of the session's log) is still held: the workspace lock is taken again as the same hold, so the order
/// is kept; the conductor mark is set after the log's lock is let go. A table that still cannot be renewed keeps the old rows until the next
/// command that changes state renews it: a session's old row stands until then, for a switch as well.
fn renew_table(p: &Project) {
    let _ = p.write_guard();
}

fn settle_new_locked(p: &Project, id: &str) -> R<SessionFile> {
    locked(p, || {
        if let Some(f) = read(p, id)? {
            return Ok(f);
        }
        let f = SessionFile {
            conductor: in_marked_list(p, id),
            first_seen: util::now_secs(),
            ..SessionFile::default()
        };
        write(p, id, &f)?;
        remove_old(p);
        Ok(read(p, id)?.unwrap_or(f))
    })
}

/// Set the conductor mark: the id goes into the list in the state folder, which is the leaf lock of
/// this module (so it may be taken from inside the log's lock), and into the session's file. It is
/// never cleared, and a read of the file takes the list into account, so a file written at the same
/// moment by another command cannot lose it.
pub fn mark_conductor(p: &Project, id: &str) -> R<()> {
    let lock = crate::lock::raw::state_leaf(
        p,
        "marked.lock",
        &strings::t("sweep_core.session_files.mark_conductor.1", &[]),
    )?;
    let mut ids = marked_ids(p);
    if ids.iter().any(|x| x == id) {
        return Ok(());
    }
    ids.push(id.to_string());
    ids.sort();
    util::atomic_write(
        &marked_path(p),
        serde_json::to_string_pretty(&json!({"ids": ids}))?.as_bytes(),
    )?;
    if let Some(mut f) = read(p, id)? {
        f.conductor = true;
        write(p, id, &f)?;
    }
    drop(lock);
    renew_table(p);
    Ok(())
}

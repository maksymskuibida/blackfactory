//! The acts on the hook table: each writes its line to the workspace log first and then the quick copy. The table, and what
//! the lines say of it, is in `events::hooklog`.

use crate::context::record::append_many_at;
use crate::events::hooklog::{
    added, beside, number, owes_the_carry, removed, table_of, write_copy,
};
use crate::events::{load_whole, Log, Place};
use crate::log::damage::refuse_damaged;
use crate::refusal::R;
use crate::state::hooks::{self as hooktable, AddError, Entry, New, QuickCopy, Read, Table};
use crate::store::Project;
use crate::strings::t;
use serde_json::{Map, Value};

/// The table to change, from a log that verifies. The lock of the workspace log is held.
fn table_to_change(p: &Project) -> R<Table> {
    let log = load_whole(p, Place::Workspace)?;
    refuse_damaged(Place::Workspace, &log)?;
    let mut table = table_of(&log.events);
    if owes_the_carry(p, &log.events) {
        // The carry-over goes into the same append and gives the old entries the same ids.
        if let Read::Table(old) = hooktable::read(&p.state_dir()) {
            let next = table.next.max(old.next);
            let old = beside(&log.events, old).into_iter();
            table.entries.extend(old.map(|o| o.entry));
            let highest = table.entries.iter().map(|e| number(&e.id)).max();
            table.next = next.max(highest.unwrap_or(0) + 1);
        }
    }
    let ended = hooktable::read_copy(&p.state_dir())
        .unwrap_or_default()
        .ended;
    table.entries.retain(|e| !ended.contains_key(&e.id));
    Ok(table)
}

fn hold(p: &Project) -> R<crate::lock::EngineLock> {
    crate::lock::raw::workspace(p, &t("around.hooks.cmd.lock", &[]))
}

/// Add an entry: the line first, then the quick copy. `extra` goes into the line beside the entry. Gives the id,
/// or why the entry is not one.
pub fn add(p: &Project, new: New, extra: Map<String, Value>) -> R<Result<String, AddError>> {
    let _lock = hold(p)?;
    let mut table = table_to_change(p)?;
    let id = match hooktable::add(&mut table, new) {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    if let Some(entry) = table.entries.last() {
        append_many_at(p, Place::Workspace, vec![added(entry, extra)])?;
    }
    said_in_the_copy(p, &id, true)?;
    Ok(Ok(id))
}

/// The table as `bf hooks list` shows it. A quick copy that does not say what the log says is written again.
pub fn current(p: &Project) -> Read {
    let log = load_whole(p, Place::Workspace).ok();
    let sound = log.filter(|l| l.chain_ok && l.head_error.is_none());
    let owes = |l: &Log| owes_the_carry(p, &l.events);
    if let Some(l) = sound.filter(|l| !l.events.is_empty() && !owes(l)) {
        let there = hooktable::copy_path(&p.state_dir()).exists();
        let table = table_of(&l.events);
        let said = there || !table.entries.is_empty();
        if said && hooktable::read_copy(&p.state_dir()).map(|c| c.table) != Some(table) {
            // Read again under the lock: an entry may have been taken out since.
            if let Ok(_lock) = hold(p) {
                let now = load_whole(p, Place::Workspace).ok();
                if let Some(now) = now.filter(|l| l.chain_ok && l.head_error.is_none()) {
                    let _ = write_copy(p, &now.events);
                }
            }
        }
    }
    match hooktable::read(&p.state_dir()) {
        Read::Table(mut table) => {
            table.entries = hooktable::entries(&p.state_dir());
            Read::Table(table)
        }
        other => other,
    }
}

/// The entry with this id, or none.
pub fn find(p: &Project, id: &str) -> R<Option<Entry>> {
    let _lock = hold(p)?;
    let entries = table_to_change(p)?.entries;
    Ok(entries.into_iter().find(|e| e.id == id))
}

/// The line of an entry is written. A quick copy that does not say so yet is a "no" that says which is which.
fn said_in_the_copy(p: &Project, id: &str, there: bool) -> R<()> {
    let state = p.state_dir();
    if hooktable::entries(&state).iter().any(|e| e.id == id) == there {
        return Ok(());
    }
    let copy = hooktable::copy_path(&state).display().to_string();
    Err(crate::refusal::from_key(
        "rebuild.hooks.copy",
        &[("id", id), ("copy", &copy)],
    ))
}

/// Take an entry out, with why. Gives whether it was there.
pub fn remove(p: &Project, id: &str, why: &str, extra: Map<String, Value>) -> R<bool> {
    let _lock = hold(p)?;
    let Some(entry) = find(p, id)? else {
        return Ok(false);
    };
    append_many_at(p, Place::Workspace, vec![removed(&entry, why, extra)])?;
    said_in_the_copy(p, id, false)?;
    Ok(true)
}

/// End entries by themselves, from a hook: `(id, why)`. Gives the ids that this call ended, so that two hooks at
/// once never both fire an entry. The mark in the quick copy ends the entry at once. The line is written now when
/// the log's lock is free soon, and by the next command that writes to the workspace log when it is not.
pub fn end(p: &Project, ids: &[(String, String)]) -> Vec<String> {
    if ids.is_empty() {
        return Vec::new();
    }
    let _cap = crate::lock::cap_wait(500);
    let state = p.state_dir();
    let taken = {
        let Ok(_lock) = crate::lock::raw::hook_table(p, &t("around.hooks.cmd.lock", &[])) else {
            return Vec::new();
        };
        let Read::Table(table) = hooktable::read(&state) else {
            return Vec::new();
        };
        let mut copy = QuickCopy {
            table,
            ended: hooktable::read_copy(&state).unwrap_or_default().ended,
        };
        let is_there = |id: &str| copy.table.entries.iter().any(|e| e.id == id);
        let taken: Vec<(String, String)> = ids
            .iter()
            .filter(|(id, _)| is_there(id) && !copy.ended.contains_key(id))
            .cloned()
            .collect();
        copy.ended.extend(taken.iter().cloned());
        if taken.is_empty() || hooktable::write_copy(&state, &copy).is_err() {
            return Vec::new();
        }
        taken
    };
    let _ = append_many_at(p, Place::Workspace, Vec::new());
    taken.into_iter().map(|(id, _)| id).collect()
}

/// Write what is due to the workspace log now, when it has any line.
pub fn settle(p: &Project) -> R<()> {
    if p.workspace_log_path().is_file() && !crate::reader::is_reader(p) {
        append_many_at(p, Place::Workspace, Vec::new())?;
    }
    Ok(())
}

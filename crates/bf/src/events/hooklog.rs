//! The hook table in the log. Every entry of the table is a sealed line `hook.added` of the workspace log, and an
//! entry that was taken out or that ended is a line `hook.removed`. The table a hook reads is a quick copy that is
//! written from those lines, so a hook reads no log.
//!
//! An older engine kept the table in a file of the state folder alone. The first command that writes to the
//! workspace log of such a machine writes the lines for it, once (`due`).

use super::{append_many_at, load_whole, Log, Place, HOOK_ADDED, HOOK_REMOVED, STATE_CARRIED};
use crate::around::hooktable::{self, Action, AddError, Entry, New, QuickCopy, Read, Table};
use crate::refusal::R;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::util;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The field of `project.init` that says that the project never had a table outside its log.
pub const NOTHING_TO_CARRY: &str = "carried";
/// The mark of a machine whose state folder was rebuilt from the log. It has no old table to carry over.
pub const REBUILT: &str = "rebuilt.json";
/// The field of the mark that says that the state folder still held the table of an older engine.
pub(super) const OLD_TABLE: &str = "old_table";
/// The mark of a machine that wrote the lines for its own old table. A table that did not read still lies there.
const CARRIED: &str = "hooks.carried";
/// What is left to tell the human of a table that could not be carried over.
const UNREAD: &str = "hooks.unread.json";

fn number(id: &str) -> u64 {
    id.strip_prefix("H-")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn is_hook_line(e: &Value) -> bool {
    e["kind"] == HOOK_ADDED || e["kind"] == HOOK_REMOVED
}

/// The table that the lines of the workspace log give.
pub fn table_of(events: &[Value]) -> Table {
    let mut table = Table::default();
    for e in events.iter().filter(|e| is_hook_line(e)) {
        let id = e["id"].as_str().unwrap_or("");
        table.next = table.next.max(number(id) + 1);
        hooktable::remove(&mut table, id);
        // An entry that a newer engine wrote and this one cannot read is left out, as a table would be.
        if let Some(mut entry) = (e["kind"] == HOOK_ADDED)
            .then(|| hooktable::entry_of(&e["entry"]))
            .flatten()
        {
            entry.id = id.to_string();
            table.entries.push(entry);
        }
    }
    table
}

/// Whether the log says that no table outside it counts any more.
pub fn is_carried(events: &[Value]) -> bool {
    let is = |e: &Value| {
        e["kind"] == STATE_CARRIED || (e["kind"] == "project.init" && e[NOTHING_TO_CARRY] == true)
    };
    events.iter().any(is)
}

pub fn is_rebuilt(p: &Project) -> bool {
    let Ok(text) = fs::read_to_string(p.state_dir().join(REBUILT)) else {
        return false;
    };
    let mark: Value = serde_json::from_str(&text).unwrap_or_default();
    mark[OLD_TABLE] != true
}

/// Whether this machine still has to write the lines for its old state folder.
fn owes_the_carry(p: &Project, events: &[Value]) -> bool {
    let state = p.state_dir();
    // The line of another lasting machine speaks of its own table, and not of one that lies here.
    let old_file = hooktable::path(&state).exists();
    !is_rebuilt(p) && !state.join(CARRIED).exists() && (old_file || !is_carried(events))
}

/// The lines that go into the workspace log before anything else is written to it.
#[derive(Default)]
pub(super) struct Due {
    pub items: Vec<(String, Value)>,
    /// The old table that could not be read: its path and why.
    unread: Option<(String, String)>,
    carries: bool,
}

/// What is due, given the log as it was read under its lock and the lines about to be written.
pub(super) fn due(p: &Project, log: &Log, next: &[(String, Value)]) -> Due {
    let state = p.state_dir();
    let mut out = Due::default();
    let copy = hooktable::read_copy(&state).unwrap_or_default();
    // The first line of a new project says itself that there is nothing to carry over.
    let is_new =
        log.events.is_empty() && next.iter().any(|(_, line)| line[NOTHING_TO_CARRY] == true);
    if !is_new && owes_the_carry(p, &log.events) {
        out.carries = true;
        let old = match hooktable::read(&state) {
            Read::Table(old) => old,
            Read::Missing => Table::default(),
            Read::Ignored(why) => {
                let path = hooktable::path(&state).display().to_string();
                out.unread = Some((path, why));
                Table::default()
            }
        };
        let old = beside(&log.events, old);
        let hooks = old.len();
        for Old { was, entry } in &old {
            out.items.push(added(entry, Map::new()));
            if let Some(why) = copy.ended.get(was) {
                out.items.push(removed(entry, why, Map::new()));
            }
        }
        out.items
            .extend(super::rulefile::first_texts(p, &log.events));
        let mut line = json!({"hooks": hooks});
        if let Some((_, why)) = &out.unread {
            line["unread"] = json!(why);
        }
        out.items.push((STATE_CARRIED.to_string(), line));
    } else if !copy.ended.is_empty() {
        let table = table_of(&log.events);
        for entry in &table.entries {
            if let Some(why) = copy.ended.get(&entry.id) {
                out.items.push(removed(entry, why, Map::new()));
            }
        }
    }
    out
}

/// An entry of an old table on its way into the log.
struct Old {
    /// The id it had, by which this machine marked it as ended.
    was: String,
    entry: Entry,
}

/// The entries of an old table that never had a line, with their ids. An id that a line gave to another entry
/// meanwhile, on another machine, is followed by the next free one.
fn beside(events: &[Value], old: Table) -> Vec<Old> {
    let lines = events.iter().filter(|e| e["kind"] == HOOK_ADDED);
    let had: Vec<Entry> = lines
        .filter_map(|e| hooktable::entry_of(&e["entry"]))
        .collect();
    let first_free = table_of(events).next;
    let mut next = first_free.max(old.next);
    let mut out = Vec::new();
    for mut entry in old.entries {
        let was = entry.id.clone();
        // Under its own id, or under the one it got when another machine had taken that. The time and the session
        // in an entry tell it from any other.
        let is_it = |e: &Entry| {
            Entry {
                id: was.clone(),
                ..e.clone()
            } == entry
        };
        if had.iter().any(is_it) {
            continue;
        }
        if number(&was) < first_free {
            entry.id = format!("H-{next}");
            next += 1;
        }
        out.push(Old { was, entry });
    }
    out
}

fn line(kind: &str, entry: &Entry, extra: Map<String, Value>) -> (String, Value) {
    let mut data = Value::Object(extra);
    data["id"] = json!(entry.id);
    data["entry"] = hooktable::entry_json(entry);
    (kind.to_string(), data)
}

fn added(entry: &Entry, extra: Map<String, Value>) -> (String, Value) {
    line(HOOK_ADDED, entry, extra)
}

fn removed(entry: &Entry, why: &str, extra: Map<String, Value>) -> (String, Value) {
    let (kind, mut data) = line(HOOK_REMOVED, entry, extra);
    data["why"] = json!(why);
    (kind, data)
}

/// Bring the quick copy to what the log says, after lines were written to it or taken in. The lock of the
/// workspace log is held.
pub(super) fn follow(p: &Project, events: &[Value], new: &[Value], due: &Due) -> R<()> {
    if let Some((path, why)) = &due.unread {
        let text = json!({"path": path, "why": why}).to_string();
        util::atomic_write(&p.state_dir().join(UNREAD), text.as_bytes())?;
    }
    if !due.carries && !new.iter().any(is_hook_line) {
        return Ok(());
    }
    if due.carries {
        util::atomic_write(&p.state_dir().join(CARRIED), b"")?;
    }
    copy_of(p, events, owes_the_carry(p, events))?;
    // What was carried over is in the log now. A file that could not be read stays where it is.
    if due.carries && due.unread.is_none() {
        let _ = fs::remove_file(hooktable::path(&p.state_dir()));
    }
    // An engine of before kept the text of tokens in a file of each intent. The lines hold their hashes.
    if due.carries {
        for (space, intent) in layout::intents_of(&p.root) {
            if let Ok(q) = p.clone().with_intent(&space, &intent) {
                crate::run::forget_old_tokens(&q);
            }
        }
    }
    Ok(())
}

/// Write the quick copy from the lines of the log. An entry that ended here and has no line for it yet stays
/// marked. On a machine whose old table waits to be carried over, its entries stay in the copy.
pub(super) fn write_copy(p: &Project, events: &[Value]) -> R<()> {
    copy_of(p, events, owes_the_carry(p, events))
}

/// The same, told whether the old table still waits.
fn copy_of(p: &Project, events: &[Value], waits: bool) -> R<()> {
    let state = p.state_dir();
    let _lock = crate::lock::raw::hook_table(p, &t("around.hooks.cmd.lock", &[]))?;
    let was = hooktable::read_copy(&state).unwrap_or_default();
    let mut table = table_of(events);
    let mut ended = was.ended;
    if waits {
        match hooktable::read(&state) {
            Read::Table(old) => {
                for Old { was, entry } in beside(events, old) {
                    // The mark goes along with an id that changes.
                    if let Some(why) = ended.remove(&was) {
                        ended.insert(entry.id.clone(), why);
                    }
                    table.entries.push(entry);
                }
            }
            Read::Missing => {}
            // The file is the only place that says what the table was.
            Read::Ignored(_) => return Ok(()),
        }
        let highest = table.entries.iter().map(|e| number(&e.id)).max();
        table.next = table.next.max(highest.unwrap_or(0) + 1);
    }
    ended.retain(|id, _| table.entries.iter().any(|e| e.id == *id));
    hooktable::write_copy(&state, &QuickCopy { table, ended })?;
    Ok(())
}

/// The table to change, from a log that verifies. The lock of the workspace log is held.
fn table_to_change(p: &Project) -> R<Table> {
    let log = load_whole(p, Place::Workspace)?;
    super::refuse_damaged(Place::Workspace, &log)?;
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

/// The entries that must not go on when a log that does not verify is sealed anew: a project that was cloned from
/// elsewhere brings no command that runs. Gives each in words, and the lines that end them.
///
/// - One that runs something, a command or an action of the engine, goes on only when `key` sealed its line and this
///   machine's quick copy held it before. The log alone cannot say that a line which ended it was cut off.
/// - One that this engine cannot read may run something, so it ends too.
pub(super) fn unproven(
    events: &[Value],
    key: &str,
    copy: Option<&QuickCopy>,
) -> (Vec<String>, Vec<(String, Value)>) {
    let mut seals = super::Seals::new(key);
    let mut open: Vec<(String, &Value, bool)> = Vec::new();
    for e in events.iter().filter(|e| is_hook_line(e)) {
        let id = e["id"].as_str().unwrap_or("").to_string();
        let holds = seals.hold(e);
        open.retain(|(other, _, _)| *other != id);
        if e["kind"] == HOOK_ADDED {
            open.push((id, &e["entry"], holds));
        }
    }
    let held_before = |entry: &Entry| {
        copy.is_some_and(|c| !c.ended.contains_key(&entry.id) && c.table.entries.contains(entry))
    };
    let why = t("rebuild.hooks.why.unproven", &[]);
    let (mut said, mut lines) = (Vec::new(), Vec::new());
    for (id, raw, holds) in open {
        let entry = hooktable::entry_of(raw).map(|mut entry| {
            entry.id = id.clone();
            entry
        });
        let what = match entry.as_ref().map(|e| &e.action) {
            Some(Action::Command { argv }) => format!("{id}: `{argv}`"),
            Some(Action::Engine { name }) => format!("{id}: `{name}`"),
            Some(_) => continue,
            None => id.clone(),
        };
        if holds && entry.as_ref().is_some_and(held_before) {
            continue;
        }
        said.push(what);
        let line = json!({"id": id, "entry": raw, "why": why});
        lines.push((HOOK_REMOVED.to_string(), line));
    }
    (said, lines)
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

/// Whether the old table of another machine may still be missing here: this state folder was rebuilt from a log
/// in which no machine has said that its table was carried over.
pub fn may_lack_the_old_table(p: &Project) -> bool {
    is_rebuilt(p) && load_whole(p, Place::Workspace).is_ok_and(|log| !is_carried(&log.events))
}

/// Whether the state folder holds a table that the human has not been told of.
pub fn is_unread_in(state: &Path) -> bool {
    state.join(UNREAD).exists()
}

/// The table that could not be carried over, to be told to the human: its path and why. `told` ends it.
pub fn unread(p: &Project) -> Option<(String, String)> {
    let text = fs::read_to_string(p.state_dir().join(UNREAD)).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some((v["path"].as_str()?.into(), v["why"].as_str()?.into()))
}

pub fn told(p: &Project) {
    let _ = fs::remove_file(p.state_dir().join(UNREAD));
}

// ---- a machine without the key ----

/// The table as a reader keeps it in the project's local folder, with what the log looked like when it was read.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct OnReader {
    log: String,
    table: Value,
    /// Whether the log says that no table outside it counts any more. A copy of an older engine does not say it.
    #[serde(default)]
    carried: Option<bool>,
    /// The entries that fired once here: the hash of each.
    #[serde(default)]
    fired: BTreeSet<String>,
}

const READER_COPY: &str = "hooks.copy.json";

/// What a file looks like without a read of it.
fn look_of(path: &Path) -> String {
    let Ok(m) = fs::metadata(path) else {
        return String::new();
    };
    let at = m.modified().ok();
    let at = at.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    format!("{} {}", m.len(), at.map_or(0, |d| d.as_nanos()))
}

fn reader_copy(root: &Path) -> OnReader {
    let file = layout::workspace_bf_file(root, READER_COPY);
    let log = layout::workspace_log(root);
    let look = look_of(&log);
    let kept: OnReader = fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    if kept.log == look && kept.carried.is_some() {
        return kept;
    }
    let text = fs::read(&log).unwrap_or_default();
    let lines: Vec<Value> = String::from_utf8_lossy(&text)
        .lines()
        .filter(|l| {
            let kinds = ["\"hook.", STATE_CARRIED, "project.init"];
            kinds.iter().any(|k| l.contains(k))
        })
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let now = OnReader {
        log: look,
        table: hooktable::as_json(&table_of(&lines)).unwrap_or_default(),
        carried: Some(is_carried(&lines)),
        fired: kept.fired,
    };
    write_reader_copy(root, &now);
    now
}

fn write_reader_copy(root: &Path, copy: &OnReader) {
    if let Ok(text) = serde_json::to_string(copy) {
        let file = layout::workspace_bf_file(root, READER_COPY);
        let _ = util::atomic_write(&file, text.as_bytes());
    }
}

/// The table on a machine without the key, as its log reads. The log is read again only when it changed.
pub fn on_reader(root: &Path) -> Table {
    hooktable::parsed(&reader_copy(root).table).unwrap_or_default()
}

/// Whether a reader may take that table for the whole one: a table that an older engine keeps in the state folder of
/// the lasting machine is not known here until that machine wrote it to the log.
pub fn is_whole_on_reader(root: &Path) -> bool {
    reader_copy(root).carried == Some(true)
}

fn mark_of(e: &Entry) -> String {
    util::sha256_hex(hooktable::entry_json(e).to_string().as_bytes())
}

/// What a reader may show of the table: the reminders and the notices. An entry that stops a call elsewhere is a
/// notice here. A command and an engine action are left out, and so is what fired once here already.
pub fn shown_on_reader(root: &Path) -> Vec<Entry> {
    let copy = reader_copy(root);
    let table = hooktable::parsed(&copy.table).unwrap_or_default();
    let all = table.entries.into_iter();
    all.filter(|e| !copy.fired.contains(&mark_of(e)))
        .filter_map(|mut e| {
            if let Action::Refuse { text } = e.action {
                e.action = Action::Notice { text };
            }
            matches!(e.action, Action::Reminder { .. } | Action::Notice { .. }).then_some(e)
        })
        .collect()
}

/// Remember that an entry which ends once it has fired fired here. `id` names it.
pub fn fired_on_reader(root: &Path, id: &str) {
    let mut copy = reader_copy(root);
    let table = hooktable::parsed(&copy.table).unwrap_or_default();
    // The mark is of the entry as the table holds it, so another entry under the same id still fires.
    copy.fired
        .extend(table.entries.iter().filter(|e| e.id == id).map(mark_of));
    write_reader_copy(root, &copy);
}

/// The marks by id, for the tests of this file.
#[cfg(test)]
fn ids(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|e| e.id.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, text: &str) -> Entry {
        let raw = json!({"id": id, "event": "stop", "action": {"kind": "reminder", "text": text},
            "scope": {"kind": "everyone"}, "end": {"kind": "always"}, "by": "s", "at": "t"});
        hooktable::entry_of(&raw).unwrap()
    }

    fn lines(of: &[(String, Value)]) -> Vec<Value> {
        of.iter()
            .map(|(k, v)| {
                let mut v = v.clone();
                v["kind"] = json!(k);
                v
            })
            .collect()
    }

    #[test]
    fn the_lines_give_the_table_and_no_id_comes_twice() {
        let (a, b) = (entry("H-1", "a"), entry("H-2", "b"));
        let log = lines(&[
            added(&a, Map::new()),
            added(&b, Map::new()),
            removed(&b, "done", Map::new()),
        ]);
        let table = table_of(&log);
        assert_eq!((ids(&table.entries), table.next), (vec!["H-1"], 3));
        assert_eq!(table.entries[0], a);
        // An entry with a form this engine does not know is left out, and its id stays taken.
        let odd = json!({"kind": HOOK_ADDED, "id": "H-9", "entry": {"action": {"kind": "sing"}}});
        assert_eq!((table_of(&[odd]).entries.len(), table_of(&[]).next), (0, 1));
    }

    #[test]
    fn an_old_entry_keeps_its_id_unless_a_line_gave_it_to_another_one() {
        let table = |entries: Vec<Entry>, next| Table {
            entries,
            next,
            ..Table::default()
        };
        let log = |text: &str| lines(&[added(&entry("H-1", text), Map::new())]);
        let new_ids = |events: &[Value]| -> Vec<String> {
            let old = table(vec![entry("H-1", "a"), entry("H-2", "b")], 3);
            beside(events, old)
                .into_iter()
                .map(|o| o.entry.id)
                .collect()
        };
        assert_eq!(new_ids(&[]), ["H-1", "H-2"]);
        // The first has its line already, also when it was taken out since.
        assert_eq!(new_ids(&log("a")), ["H-2"]);
        let mut gone = log("a");
        gone.extend(lines(&[removed(&entry("H-1", "a"), "done", Map::new())]));
        assert_eq!(new_ids(&gone), ["H-2"]);
        // Another machine gave H-1 to an entry of its own.
        assert_eq!(new_ids(&log("z")), ["H-3", "H-2"]);
    }
}

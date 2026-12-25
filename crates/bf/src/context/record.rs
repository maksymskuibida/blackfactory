//! The door to write: every line that the engine writes at the end of a log goes through here. The lines themselves are
//! written by `log::append`, under the lock of the log. This file knows what stands beside them: the messages that wait in
//! the spool, the quick copies, the lines from elsewhere, the mark of the session and the guard table.

use crate::events::hooklog;
use crate::events::takein;
use crate::log::append::{
    append_lines, Appended, Behind, Beside, Event, First, Item, Line, Scope, Section, Whole,
};
use crate::log::damage::OnDamage;
use crate::log::kinds::NEW_KINDS;
use crate::log::load::Log;
use crate::log::tail::CachedHead;
use crate::refusal::R;
use crate::state::fold::refuse_used_message;
use crate::statecache::Cx;
use crate::store::head::Place;
use crate::store::Project;
use serde_json::Value;

/// What stands beside the lines of an append, by those who know it.
struct Around;

impl Beside for Around {
    type Owes = hooklog::Due;

    fn waits(&self, p: &Project) -> bool {
        crate::turn_spool::has_pending(p)
    }

    fn recheck(&self, log: &Log, lines: &[Line]) -> R<()> {
        refuse_used_message(log, lines)
    }

    fn first(
        &self,
        p: &Project,
        place: Place,
        key: &str,
        base: &Whole,
        lines: &[Line],
    ) -> First<Self::Owes> {
        // What the state folder still owes the workspace log goes with the next line that is written to it.
        let mut owes = match place == Place::Workspace && base.is_sound {
            true => hooklog::due(p, base.log, lines),
            false => hooklog::Due::default(),
        };
        // The human's messages the prompt hook wrote to the spool and not yet to this log go first, under
        // the same lock: a message keeps its place before anything written after it.
        let (spooled, written) = crate::turn_spool::pending_for(p, place, key, base.log);
        let mut files = Vec::new();
        let mut waiting = Vec::new();
        for (file, kind, data) in spooled {
            files.push(file);
            waiting.push((kind, data));
        }
        files.extend(written);
        First {
            waiting,
            due: std::mem::take(&mut owes.items),
            files,
            owes,
        }
    }

    fn follow(&self, p: &Project, all: &[Value], new: &[Value], owes: &Self::Owes) -> bool {
        hooklog::follow(p, all, new, owes).is_ok()
    }
}

/// Append an event to a scope: to the log of an intent or to the workspace log, chained and sealed
/// with the workspace's key. Only a kind of the list of this version is taken here.
pub fn append_to(p: &Project, scope: &Scope, event: Event) -> R<Value> {
    let mut out = append_many_to(p, scope, vec![event])?;
    Ok(out.remove(0))
}

/// Append several events to one scope in one write (one load of the log, one lock). Only kinds of the list of this version are taken.
pub fn append_many_to(p: &Project, scope: &Scope, events: Vec<Event>) -> R<Vec<Value>> {
    for event in &events {
        if !NEW_KINDS.contains(&event.kind.as_str()) {
            return Err(crate::refusal::from_key(
                "events.append_to.unknown_kind",
                &[("kind", &event.kind)],
            ));
        }
    }
    let items: Vec<(String, Value)> = events.into_iter().map(|e| (e.kind, e.data)).collect();
    match scope {
        Scope::Workspace => append_many_at(p, Place::Workspace, items),
        Scope::Intent { space, intent } => {
            let q = p.clone().with_intent(space, intent)?;
            append_many_at(&q, Place::Intent, items)
        }
    }
}

/// Append one event. Takes a file lock so two processes never share a sequence number.
/// Returns the stored event.
pub fn append(p: &Project, kind: &str, data: Value) -> R<Value> {
    let mut out = append_many(p, vec![(kind.to_string(), data)])?;
    Ok(out.remove(0))
}

/// Append several events in one write to the log of the intent in hand, so a process cut off leaves
/// none of them or all of them (R-34).
pub fn append_many(p: &Project, items: Vec<(String, Value)>) -> R<Vec<Value>> {
    append_many_at(p, Place::Intent, items)
}

/// The projects whose guard table an append could not renew: the end of the command tries again (C-48).
static GUARD_DUE: std::sync::Mutex<Vec<Project>> = std::sync::Mutex::new(Vec::new());

fn leave_guard_due(p: &Project) {
    let mut due = GUARD_DUE.lock().unwrap_or_else(|e| e.into_inner());
    if !due.iter().any(|x| x.guard_path() == p.guard_path()) {
        due.push(p.clone());
    }
}

/// The after-append work, once per command: a guard renewal that failed after an append. The events are
/// durable by then, so the failure is the command's late failure, returned here and never as a failed
/// append. Called by `cli::run_command` after the command.
pub fn after_command() -> R<()> {
    let due: Vec<Project> =
        std::mem::take(&mut *GUARD_DUE.lock().unwrap_or_else(|e| e.into_inner()));
    due.iter().map(|p| p.write_guard()).fold(Ok(()), R::and)
}

/// Append several events in one write to the log of a place, under that log's lock.
pub fn append_many_at(p: &Project, place: Place, items: Vec<(String, Value)>) -> R<Vec<Value>> {
    append_many_at_known(p, place, items, None)
}

/// The same, for a caller that read the log of the place a moment ago: when the file still has the
/// length it was read at, once the lock is held, that log serves and the file is not read again.
pub fn append_many_at_known(
    p: &Project,
    place: Place,
    items: Vec<(String, Value)>,
    known: Option<&Log>,
) -> R<Vec<Value>> {
    let items = items
        .into_iter()
        .map(|(kind, data)| Item {
            kind,
            data,
            quiet: false,
        })
        .collect();
    match append_items(
        p,
        place,
        items,
        known.map_or(Behind::Whole, Behind::Known),
        OnDamage::Refuse,
        None,
    )? {
        Appended::Done(v) => Ok(v),
        Appended::NotExtending => Ok(Vec::new()),
    }
}

/// The short section (C-48, D-230): under the log's exclusive lock stat the log, read the head and the
/// bytes after the cached length, check them as the warm path does, write the lines and the head. When
/// the bytes do not extend the cached head, nothing is written and `NotExtending` comes back.
pub fn append_items_at(
    p: &Project,
    place: Place,
    items: Vec<Item>,
    cached: &CachedHead,
) -> R<Appended> {
    append_items(
        p,
        place,
        items,
        Behind::Cached(cached),
        OnDamage::Refuse,
        None,
    )
}

/// The same for a context, which renews the guard table with what it holds: `owed` says whether that is due.
fn append_items_owing(
    p: &Project,
    place: Place,
    items: Vec<Item>,
    cached: &CachedHead,
    owed: &std::cell::Cell<bool>,
) -> R<Appended> {
    append_items(
        p,
        place,
        items,
        Behind::Cached(cached),
        OnDamage::Refuse,
        Some(owed),
    )
}

/// Writes the messages that wait for the log of a place to it, though it does not verify: the human takes the log as it
/// stands, and their message is needed for that.
pub(crate) fn write_waiting(p: &Project, place: Place) -> R<()> {
    append_items(p, place, Vec::new(), Behind::Whole, OnDamage::Write, None).map(|_| ())
}

/// The append, and what is due after it, once the lock of the log is let go.
fn append_items(
    p: &Project,
    place: Place,
    items: Vec<Item>,
    behind: Behind,
    on_damage: OnDamage,
    owed: Option<&std::cell::Cell<bool>>,
) -> R<Appended> {
    let written = match append_lines(p, place, items, behind, on_damage, &Around)? {
        Section::NotExtending => return Ok(Appended::NotExtending),
        Section::Nothing => return Ok(Appended::Done(Vec::new())),
        Section::Written(written) => written,
    };
    if written.is_to_take_in {
        // A caller that holds a lock which ranks after the workspace's leaves it to the next command.
        let _ = takein::run(p);
    }
    // The conductor mark is set once the log's lock is let go, so the renewal of the guard table, which
    // takes the workspace lock that ranks before it, is not refused (D-51, D-53).
    crate::session::note_event_kinds(p, &written.kinds);
    let renews = matches!(behind, Behind::Cached(_)) && written.is_guard_input;
    if let Some(owed) = owed.filter(|_| renews) {
        owed.set(true);
    } else if renews && p.write_guard().is_err() {
        // An append that moved `input_seq` renews the guard table, outside the lock. The events are durable:
        // a failed renewal is left due for the end of the command and never read as a failed append, which
        // a retrying caller would write twice.
        leave_guard_due(p);
    }
    Ok(Appended::Done(written.lines))
}

impl Cx {
    /// Append events to the intent's log through the context: the short section of C-48 from the head the
    /// context holds, with the events folded in. When the section answers `NotExtending` the context takes
    /// the log whole once, outside the lock, and calls the section again, refusing on a second miss.
    pub fn append(&mut self, items: Vec<Item>) -> R<Vec<Value>> {
        let owed = std::cell::Cell::new(false);
        let done = self.append_through_impl(items, |p, items, head| {
            append_items_owing(p, Place::Intent, items, head, &owed)
        });
        // The events are durable by now, so a table that cannot be renewed is left due for the end of the command.
        if owed.get() && crate::guardtable::write(self).is_err() {
            leave_guard_due(self.project());
        }
        done
    }
}

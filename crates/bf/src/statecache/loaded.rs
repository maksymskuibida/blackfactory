//! The command's context (C-49, D-227): what a command loads of the log and of the other intents, loaded once and handed down as a parameter.
//!
//! `Cx` holds the project and one cell for each of: the workspace state, the folded state of the intent's
//! log and each other intent's summary. A cell is filled the first time a function asks for it, once: the
//! state from the sealed part of the state cache when that holds and the log extends its head (the tail
//! folded in), otherwise from the log by one cold path. Every later ask answers from the cell. The cache is
//! never the truth: a part that does not hold is thrown away and the cell is filled from the log, with the
//! same answer.
//!
//! `renew` brings every filled cell forward from the two heads, and an append made through the context
//! folds its own events in.

/// A test build's hook between a summary's read and the stamps taken after it.
#[cfg(feature = "test_seam")]
pub mod seam {
    use std::cell::RefCell;

    type Hook = Box<dyn Fn()>;
    thread_local! {
        static AFTER_SUMMARY_READ: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    pub(super) fn after_summary_read() {
        AFTER_SUMMARY_READ.with(|h| {
            if let Some(f) = h.borrow().as_ref() {
                f();
            }
        });
    }
}

use super::key::{self, Origin};
use super::parts::{self, Identity};
use crate::events::{
    self, Appended, CachedHead, Fold, Item, Place, State, Tail, Words, WorkspaceState,
};
use crate::evidence::{self, Receipt};
use crate::intents::Registry;
use crate::refusal::{from_key, R};
use crate::store::Project;
use crate::summary::{self, Summary};
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;

/// What the state part keeps: the folded state, and the hash of the policy words it was read with.
#[derive(Serialize, Deserialize)]
struct StateBody {
    words: String,
    fold: Fold,
}

struct WsCell {
    st: WorkspaceState,
    /// The count and last hash of the workspace log's head file when the state was taken.
    head: (u64, String),
    /// The length of the log file then. An append to a log that does not check leaves the head where it is.
    len: u64,
}

struct StCell {
    fold: Fold,
    /// Where the fold stands in the log; none when the log does not check (nothing extends it).
    head: Option<CachedHead>,
    /// Whether this process read the whole log for it. A state from a part of the cache is not.
    whole: bool,
}

/// The command's context. See the module's words.
pub struct Cx {
    p: Project,
    /// Whether parts are read and written. A context made by `Cx::cold_from_files` has none.
    cache: bool,
    ws: Option<WsCell>,
    st: Option<StCell>,
    /// The state of `replay`: the fold's state with `human_elsewhere` derived.
    derived: Option<State>,
    registry: Option<Registry>,
    summaries: RefCell<HashMap<(String, String), HeldSummary>>,
}

/// Another intent's summary a context read, and what shows a later write of it. The stat key of its file is
/// taken before the read and again after it (F-881): a write by another process between the two leaves the
/// content newer than the key, so such a summary is `settled: false` and the next renewal reads it again;
/// the read's own write (a summary built and stored) is settled, its key taken after the store.
struct HeldSummary {
    summary: Summary,
    stamp: Option<(u64, i64, i64, u64)>,
    settled: bool,
}

fn words_of(p: &Project) -> Words {
    Words::of(&p.policy.human)
}

/// The hash of the words the state was read with: a changed policy throws the part away.
fn words_hash(p: &Project) -> String {
    let h = &p.policy.human;
    util::sha256_hex(
        serde_json::to_string(&(&h.approval_words, &h.refusal_words, &h.harmless_phrases))
            .unwrap_or_default()
            .as_bytes(),
    )
}

fn head_pair(p: &Project, place: Place) -> (u64, String) {
    events::read_head_at(p, place)
        .map(|h| (h.count, h.last_hash))
        .unwrap_or((0, String::new()))
}

/// The length of the log file of a place, zero for none.
fn length_of(p: &Project, place: Place) -> u64 {
    fs::metadata(place.log_path(p)).map_or(0, |m| m.len())
}

fn same_head(now: &(u64, String), h: &CachedHead) -> bool {
    if h.count == 0 {
        return now.0 == 0;
    }
    now.0 == h.count && now.1 == h.last_hash
}

/// The sequence the open part of the intent's log begins at.
fn open_first_seq(p: &Project) -> u64 {
    use std::io::{BufRead, BufReader};
    let Ok(f) = fs::File::open(p.log_path()) else {
        return 1;
    };
    let mut line = String::new();
    let _ = BufReader::new(f).read_line(&mut line);
    events::parts::first_seq_of(line.as_bytes()).unwrap_or(1)
}

fn refused(what_key: &str) -> crate::refusal::Fail {
    from_key(
        "events.tail.refused",
        &[("what", &crate::strings::t(what_key, &[]))],
    )
}

impl Cx {
    /// A context for the command in hand. It reads nothing until a function asks.
    pub fn new(p: &Project) -> Cx {
        Cx {
            p: p.clone(),
            cache: true,
            ws: None,
            st: None,
            derived: None,
            registry: None,
            summaries: RefCell::new(HashMap::new()),
        }
    }

    /// A context that reads and writes no cache part and reads nothing until a function asks: the form the
    /// thin forms of C-66's `PENDING` build for their one call, so they never act on a cache part.
    pub fn uncached(p: &Project) -> Cx {
        let mut cx = Cx::new(p);
        cx.cache = false;
        cx
    }

    pub fn project(&self) -> &Project {
        &self.p
    }

    // ---- the workspace state ----

    fn ensure_ws(&mut self) -> R<()> {
        if self.ws.is_none() {
            // The head is read before the state: a log that grows between the two reads leaves the
            // cell behind its head, which the next renewal sees.
            let head = head_pair(&self.p, Place::Workspace);
            let len = length_of(&self.p, Place::Workspace);
            let (st, _) = events::workspace::replay_workspace_at(&self.p)?;
            self.ws = Some(WsCell { st, head, len });
        }
        Ok(())
    }

    /// Read the workspace state now, when it is not held, under a shared hold on the workspace lock.
    pub(crate) fn load_workspace(&mut self, what: &str) -> R<()> {
        if self.ws.is_some() {
            return Ok(());
        }
        let _hold = crate::lock::raw::workspace_shared(&self.p, what)?;
        self.ensure_ws()
    }

    /// The origin of the intent's items (D-228), from the marker and the workspace state held.
    pub fn origin(&mut self) -> Origin {
        let moved = match self.ensure_ws() {
            Ok(()) => self.ws.as_ref().and_then(|w| w.st.moved_first),
            Err(_) => None,
        };
        key::origin_with(&self.p, moved)
    }

    // ---- the folded state ----

    fn ensure_state(&mut self) -> R<()> {
        if self.st.is_some() {
            return Ok(());
        }
        let origin = self.origin();
        if self.cache && origin != Origin::Moving {
            let id = Identity::of(&self.p, origin);
            if let Some((cell, grew)) = self.warm_state(&id)? {
                self.st = Some(cell);
                if grew {
                    self.write_state_part(&id);
                }
                return Ok(());
            }
        }
        self.cold_state()
    }

    /// The state from its part when that holds and the log extends its head: the tail checked and folded in.
    /// None when the part is missing or does not hold, or the log does not extend the head.
    fn warm_state(&self, id: &Identity) -> R<Option<(StCell, bool)>> {
        let p = &self.p;
        let Some(part) = parts::read(p, id) else {
            return Ok(None);
        };
        let Ok(StateBody { words, mut fold }) = serde_json::from_value(part.body) else {
            return Ok(None);
        };
        if words != words_hash(p) {
            return Ok(None);
        }
        let Tail::Extends(t) = events::load_tail(p, Place::Intent, &part.head)? else {
            return Ok(None);
        };
        fold.extend(&t.events);
        let grew = !t.events.is_empty();
        Ok(Some((
            StCell {
                fold,
                head: Some(t.head),
                whole: false,
            },
            grew,
        )))
    }

    /// The cold path of the state: the whole check of the log, folded from its first event.
    fn cold_state(&mut self) -> R<()> {
        crate::loadstats::bump(crate::loadstats::Kind::Replays, 1);
        let log = events::load_whole(&self.p, Place::Intent)?;
        let mut fold = Fold::new(&words_of(&self.p));
        fold.st.chain_ok = log.chain_ok;
        fold.st.chain_error = log.chain_error.clone();
        fold.st.head_error = log.head_error.clone();
        fold.extend(&log.events);
        let sound = log.chain_ok && log.head_error.is_none();
        let head = sound.then(|| CachedHead {
            count: log.events.len() as u64,
            len: log.valid_len as u64,
            last_hash: log.last_hash.clone(),
            first_seq: open_first_seq(&self.p),
        });
        let whole = true;
        self.st = Some(StCell { fold, head, whole });
        self.derived = None;
        if sound && self.cache {
            let origin = self.origin();
            let id = Identity::of(&self.p, origin);
            self.write_state_part(&id);
        }
        Ok(())
    }

    /// Write the part of the state, after the state it carries was applied.
    fn write_state_part(&self, id: &Identity) {
        if !self.cache {
            return;
        }
        let Some(cell) = &self.st else {
            return;
        };
        let Some(head) = &cell.head else {
            return;
        };
        let Ok(fold) = serde_json::to_value(&cell.fold) else {
            return;
        };
        let body = json!({"words": words_hash(&self.p), "fold": fold});
        parts::write(&self.p, id, head, body);
    }

    fn ensure_derived(&mut self) -> R<()> {
        self.ensure_ws()?;
        self.ensure_state()?;
        if self.derived.is_none() {
            if let (Some(cell), Some(ws)) = (&self.st, &self.ws) {
                let mut st = cell.fold.state();
                events::derive_human_with(&self.p, &mut st, &ws.st);
                self.derived = Some(st);
            }
        }
        Ok(())
    }

    /// The folded state of the intent's log, as `events::replay` gives it: the fold, and
    /// `human_elsewhere` from the workspace state.
    pub fn state(&mut self) -> R<&State> {
        self.ensure_derived()?;
        self.derived
            .as_ref()
            .ok_or_else(|| refused("events.tail.unsound"))
    }

    /// Every line of the intent's log as it stands, with the chain checked as `state` checks it. The
    /// commands of the one flow read their own events from these lines.
    pub fn log_lines(&mut self) -> R<Vec<Value>> {
        // With no intent in hand there is no log, and no path to one can be built.
        if !self.p.layout.has_intent() {
            return Err(crate::refusal::from_key("layout.intent.unset", &[]));
        }
        self.ensure_derived()?;
        Ok(events::load_log(&self.p)?.events)
    }

    /// The log of the intent as it stands now, with what its check found: a broken one is told, not refused. A log this
    /// process has read already, and that nobody has written to since, is not read again.
    pub fn log(&self) -> R<events::Log> {
        events::load_log(&self.p)
    }

    /// The same for the workspace log.
    pub fn workspace_log(&self) -> R<events::Log> {
        events::load_workspace_log(&self.p)
    }

    /// The log of either place.
    pub fn log_at(&self, place: Place) -> R<events::Log> {
        events::load_log_at(&self.p, place)
    }

    /// Bring what is held up to the logs as they stand now. What cannot be brought forward is let go, and the next ask
    /// reads it again.
    pub(crate) fn freshen(&mut self) {
        if self.renew().is_err() {
            self.ws = None;
            self.st = None;
            self.derived = None;
            self.registry = None;
        }
    }

    /// The state of the log as it stands now, as `events::replay` gives it: from a read of the whole log, never from a
    /// part of the cache, so a line edited in place shows. One read serves every later ask, with the lines written since.
    /// A log that does not check is read as it stands, and its state says what is wrong with it.
    pub fn state_now(&mut self) -> R<&State> {
        self.freshen();
        if !self.st.as_ref().is_some_and(|c| c.whole) {
            let log = events::load_log(&self.p)?;
            let mut fold = Fold::new(&words_of(&self.p));
            fold.st.chain_ok = log.chain_ok;
            fold.st.chain_error = log.chain_error.clone();
            fold.st.head_error = log.head_error.clone();
            fold.extend(&log.events);
            let first_seq = open_first_seq(&self.p);
            // The lines of a closed part are not in this read, so such a log is read again at the next ask.
            let goes_on = log.chain_ok && log.head_error.is_none() && first_seq == 1;
            let head = goes_on.then(|| CachedHead {
                count: log.events.len() as u64,
                len: log.valid_len as u64,
                last_hash: log.last_hash.clone(),
                first_seq,
            });
            crate::loadstats::bump(crate::loadstats::Kind::Replays, 1);
            let whole = true;
            self.st = Some(StCell { fold, head, whole });
            self.derived = None;
        }
        if self.derived.is_none() {
            let mut st = self.st.as_ref().map(|c| c.fold.state()).unwrap_or_default();
            if self.ensure_ws().is_ok() {
                if let Some(ws) = &self.ws {
                    events::derive_human_with(&self.p, &mut st, &ws.st);
                }
            }
            self.derived = Some(st);
        }
        self.derived
            .as_ref()
            .ok_or_else(|| refused("events.tail.unsound"))
    }

    /// Refuse when the intent's log does not check. The verdict is the one of a read of the whole log made here, never
    /// of a part of the cache. The state of that read serves the later asks of the command.
    pub fn require_whole(&mut self) -> R<()> {
        // What is held already may come from a part, or from a read of a moment ago.
        self.st = None;
        self.derived = None;
        let st = self.state_now()?;
        events::require_sound(st)?;
        // A log with closed parts, or that names files beside it, is more than this read saw: the next ask reads it.
        let is_all = self.st.as_ref().is_some_and(|c| c.head.is_some())
            && !self.log()?.events.iter().any(events::sidecar::names_a_file);
        if !is_all {
            self.st = None;
            self.derived = None;
            return Ok(());
        }
        // The hooks start from the kept state, so it is brought up to the log here, as an ask of it would.
        if self.cache {
            let origin = self.origin();
            if origin != Origin::Moving {
                self.write_state_part(&Identity::of(&self.p, origin));
            }
        }
        Ok(())
    }

    /// The spaces and intents as the workspace log has them now.
    pub fn registry_now(&mut self) -> R<&Registry> {
        self.freshen();
        self.registry()
    }

    /// Every line of the workspace log. One that does not check is an error, as for `registry`.
    pub fn workspace_lines(&mut self) -> R<Vec<Value>> {
        self.registry()?;
        let log = events::load_workspace_log(&self.p)?;
        if !log.chain_ok {
            // Without the key nothing can be checked, which is no damage.
            return Err(match crate::reader::is_reader(&self.p) {
                true => refused("events.tail.unsound"),
                false => {
                    events::damaged(Place::Workspace, log.chain_error.as_deref().unwrap_or(""))
                }
            });
        }
        Ok(log.events)
    }

    /// The context of another intent of this workspace, for a question about that intent alone.
    pub fn of_intent(&self, space: &str, name: &str) -> R<Cx> {
        let mut cx = Cx::new(&self.p.clone().with_intent(space, name)?);
        cx.cache = self.cache;
        Ok(cx)
    }

    /// The context of the same workspace with no intent in hand, or with the one of `q`.
    pub fn at(&self, q: &Project) -> Cx {
        let mut cx = Cx::new(q);
        cx.cache = self.cache;
        cx
    }

    /// The receipts of the intent, read from their files.
    pub fn receipts(&mut self) -> R<Vec<Receipt>> {
        evidence::load_receipts(&self.p)
    }

    // ---- the registry and the summaries ----

    /// The spaces and intents that exist, from the workspace state held.
    pub fn registry(&mut self) -> R<&Registry> {
        self.ensure_ws()?;
        if self.registry.is_none() {
            let ws = self.ws.as_ref().map(|w| &w.st);
            if let Some(ws) = ws {
                self.registry = Some(Registry::from_state(&self.p, ws)?);
            }
        }
        self.registry
            .as_ref()
            .ok_or_else(|| refused("events.tail.unsound"))
    }

    /// The sealed summary of another intent, read at most once by this context.
    pub fn summary(&self, space: &str, name: &str) -> R<Summary> {
        let key = (space.to_string(), name.to_string());
        if let Some(h) = self.summaries.borrow().get(&key) {
            return Ok(h.summary.clone());
        }
        // The key is taken before the read and again after it. When the two differ and the read did not
        // write the file itself, another process wrote it in between and the content may be newer than the
        // key: the held summary is not settled and the next renewal reads it again. A read that stored its
        // own summary changed the key itself; the key after it is the one to keep.
        let before = summary::file_stamp(&self.p, space, name);
        let (s, stored) = summary::read_stored(&self.p, space, name)?;
        #[cfg(feature = "test_seam")]
        seam::after_summary_read();
        let after = summary::file_stamp(&self.p, space, name);
        self.summaries.borrow_mut().insert(
            key,
            HeldSummary {
                summary: s.clone(),
                stamp: after,
                settled: stored || before == after,
            },
        );
        Ok(s)
    }

    // ---- renewal ----

    /// Bring every filled cell forward with no whole read: read the two heads and, when one moved, the
    /// tail after it. An empty cell stays empty. A log that does not extend the head the context holds
    /// (rotated or rewritten since) is taken whole, once.
    pub fn renew(&mut self) -> R<()> {
        self.renew_scoped(true)
    }

    /// `renew`, with the workspace cell left alone when `workspace` is false: under the intent's log lock
    /// the order allows no read of the workspace log.
    pub(crate) fn renew_scoped(&mut self, workspace: bool) -> R<()> {
        if let Some(ws) = self.ws.as_ref().filter(|_| workspace) {
            // A state of a log that does not check is never held on to, as for the intent's log.
            let sound = ws.st.chain_ok && ws.st.head_error.is_none();
            if !sound
                || length_of(&self.p, Place::Workspace) != ws.len
                || head_pair(&self.p, Place::Workspace) != ws.head
            {
                self.ws = None;
                self.ensure_ws()?;
                self.registry = None;
                self.derived = None;
            }
        }
        if let Some(cell) = &self.st {
            match cell.head.clone() {
                None => {
                    // A log that did not check is looked at again when asked, on the disk: a part of the cache, which may
                    // have been kept before a line was edited, never answers for it.
                    self.cache = false;
                    self.st = None;
                    self.derived = None;
                }
                Some(h) => {
                    if length_of(&self.p, Place::Intent) != h.len
                        || !same_head(&head_pair(&self.p, Place::Intent), &h)
                    {
                        self.extend_from(&h)?;
                    }
                }
            }
        }
        // Another intent's summary is written after a read of that intent's own log, which moves none of
        // the heads above, so each held summary is checked by one stat of its file, the head of its log and the files it
        // rests on.
        let p = &self.p;
        self.summaries.borrow_mut().retain(|(space, name), h| {
            h.settled
                && summary::file_stamp(p, space, name) == h.stamp
                && summary::holds(p, space, name, &h.summary)
        });
        Ok(())
    }

    /// Fold what the log holds after `from` into the state cell, or take the log whole when it does not
    /// extend `from`.
    fn extend_from(&mut self, from: &CachedHead) -> R<()> {
        match events::load_tail(&self.p, Place::Intent, from)? {
            Tail::Extends(t) => {
                if let Some(cell) = self.st.as_mut() {
                    cell.fold.extend(&t.events);
                    cell.head = Some(t.head);
                }
                self.derived = None;
                Ok(())
            }
            Tail::NotExtending => self.cold_state(),
        }
    }

    // ---- writes through the context ----

    /// Append events to the intent's log through the context: the short section of C-48 from the head the
    /// context holds, with the events folded in. When the section answers `NotExtending` the context takes
    /// the log whole once, outside the lock, and calls the section again, refusing on a second miss.
    pub fn append(&mut self, items: Vec<Item>) -> R<Vec<Value>> {
        let owed = std::cell::Cell::new(false);
        let done = self.append_through_impl(items, |p, items, head| {
            events::append_items_owing(p, Place::Intent, items, head, &owed)
        });
        // The events are durable by now, so a table that cannot be renewed is left due for the end of the command.
        if owed.get() && crate::guardtable::write(self).is_err() {
            events::leave_guard_due(&self.p);
        }
        done
    }

    /// `append` with the section given, for the test build alone.
    #[cfg(feature = "test_seam")]
    pub fn append_through(
        &mut self,
        items: Vec<Item>,
        section: impl FnMut(&Project, Vec<Item>, &CachedHead) -> R<Appended>,
    ) -> R<Vec<Value>> {
        self.append_through_impl(items, section)
    }

    /// `append` with the short section given: the one place a test makes the section miss twice in a row,
    /// which a real log does only when another process rotates it twice meanwhile.
    fn append_through_impl(
        &mut self,
        items: Vec<Item>,
        mut section: impl FnMut(&Project, Vec<Item>, &CachedHead) -> R<Appended>,
    ) -> R<Vec<Value>> {
        self.ensure_state()?;
        for attempt in 0..2 {
            let head = self.st.as_ref().and_then(|c| c.head.clone());
            let Some(head) = head else {
                // The log does not check: the whole check says why, and nothing is written after it.
                events::require_chain(&self.p)?;
                return Err(refused("events.tail.unsound"));
            };
            match section(&self.p, items.clone(), &head)? {
                Appended::Done(evs) => {
                    self.fold_own(&head, &evs)?;
                    return Ok(evs);
                }
                Appended::NotExtending => {
                    if attempt == 1 {
                        return Err(refused("events.tail.moved_twice"));
                    }
                    self.cold_state()?;
                }
            }
        }
        Err(refused("events.tail.moved_twice"))
    }

    /// Fold events this context wrote into the state cell. When the head they bring the log to is not
    /// known exactly (another writer was in between, or the log began with spooled messages), the tail
    /// after the old head is read instead.
    fn fold_own(&mut self, old: &CachedHead, evs: &[Value]) -> R<()> {
        let contiguous = !evs.is_empty()
            && evs
                .iter()
                .enumerate()
                .all(|(i, e)| e["seq"].as_u64() == Some(old.count + 1 + i as u64));
        if contiguous {
            let added: u64 = evs
                .iter()
                .map(|e| {
                    serde_json::to_string(e)
                        .map(|s| s.len() as u64 + 1)
                        .unwrap_or(0)
                })
                .sum();
            let len = old.len + added;
            let on_disk = fs::metadata(self.p.log_path()).map(|m| m.len()).ok();
            if on_disk == Some(len) {
                let head = CachedHead {
                    count: old.count + evs.len() as u64,
                    len,
                    last_hash: evs
                        .last()
                        .and_then(|e| e["h"].as_str())
                        .unwrap_or_default()
                        .to_string(),
                    first_seq: old.first_seq,
                };
                if let Some(cell) = self.st.as_mut() {
                    cell.fold.extend(evs);
                    cell.head = Some(head);
                    self.derived = None;
                    return Ok(());
                }
            }
        }
        self.extend_from(old)
    }
}

/// The folded state of another intent's log, for the summary built from it (`summary::read` builds the
/// summary of an intent the command is not placed at, so no ask of the command's context can give it).
pub fn replay_of_intent(q: &Project) -> crate::refusal::R<crate::events::State> {
    crate::events::replay(q)
}

/// The intent's log read whole and checked, for `events::ensure_head`, which opens a project before any
/// context exists.
pub fn log_whole(p: &Project) -> crate::refusal::R<crate::events::Log> {
    crate::events::load_log(p)
}

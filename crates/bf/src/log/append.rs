//! The one section that writes new lines at the end of a log. Everything in it happens under the lock of that log, and in
//! this order, so that a process which is killed at any point leaves what the next command can finish.
//!
//! What has to happen beside the lines is known by those who stand above the log. They answer the calls of `Beside`.

use super::damage::{refuse_damaged, words_may_go, OnDamage};
use super::load::{load_log_unlocked, Log};
use super::tail::{check_after_sized, check_tail, read_after_unlocked, CachedHead};
use super::taking::settled;
use super::{ending, remembered};
use crate::base::crash;
use crate::project::head::write_head_at;
use crate::project::seal::event_hash;
use crate::refusal::R;
use crate::store::head::{self, read_head_at, Head, Place};
use crate::store::shape::INTENT_BEGUN;
use crate::store::Project;
use crate::util;
use serde_json::{json, Map, Value};
use std::fs;
use std::io::Write;
use std::path::PathBuf;

/// A line to write: its kind and its fields.
pub type Line = (String, Value);

/// The event kinds that change no part of the guard table: a closed list, so a kind that
/// is added counts as a guard input until a test of the table says otherwise.
pub const NO_GUARD_INPUT_KINDS: &[&str] = &["human.turn.rejected"];

/// Whether an event of this kind, marked quiet or not, may change the guard table.
pub fn is_guard_input(kind: &str, quiet: bool) -> bool {
    !NO_GUARD_INPUT_KINDS.contains(&kind) && !(kind == "human.turn" && quiet)
}

/// One event of an append: its kind and fields, and the quiet mark that only a `human.turn` may carry
/// (set only by the spool drain, when it knows the human-absent flag is off).
#[derive(Clone, Debug)]
pub struct Item {
    pub kind: String,
    pub data: Value,
    pub quiet: bool,
}

impl Item {
    pub fn new(kind: &str, data: Value) -> Item {
        Item {
            kind: kind.to_string(),
            data,
            quiet: false,
        }
    }
}

/// Where an event is appended: to the log of an intent, or to the workspace log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Intent { space: String, intent: String },
    Workspace,
}

/// One event to append: its kind and its fields.
#[derive(Clone, Debug)]
pub struct Event {
    pub kind: String,
    pub data: Value,
}

impl Event {
    pub fn new(kind: &str, data: Value) -> Event {
        Event {
            kind: kind.to_string(),
            data,
        }
    }
}

/// The answer of the append section.
#[derive(Clone, Debug)]
pub enum Appended {
    /// The events written, as `append_many_at` gives them.
    Done(Vec<Value>),
    /// The log does not extend the cached head (another process rotated or rewrote it): nothing was
    /// written and the lock is let go. The caller takes the cold path and calls again from that head.
    NotExtending,
}

/// What the new lines go behind.
#[derive(Clone, Copy)]
pub enum Behind<'a> {
    /// The log as it is read now, from its first line.
    Whole,
    /// The log that the caller read a moment ago. It serves when the file still has the length it was read at.
    Known(&'a Log),
    /// The head that a context holds: only the lines after it are read. Nothing is written when the log does not go on
    /// from there.
    Cached(&'a CachedHead),
}

/// The lines that go before those of the caller, and what they settle.
#[derive(Default)]
pub struct First<T> {
    /// The messages of the human that wait for this log. They keep their place before anything written after them.
    pub waiting: Vec<Line>,
    /// What the state folder still owes the log. It is no work of the session that writes.
    pub due: Vec<Line>,
    /// The files whose messages are in the log once these lines are. They are removed then.
    pub files: Vec<PathBuf>,
    /// What `follow` needs to know of the lines that were due.
    pub owes: T,
}

/// What happens beside the lines of an append. Each call has its one place in the section, under the lock.
pub trait Beside {
    /// What `first` finds out and `follow` needs.
    type Owes: Default;
    /// Whether a message waits for any log. Only then is a whole log read where the lines after a cached head would do.
    fn waits(&self, p: &Project) -> bool;
    /// Refuses lines that rest on a message which is used already, by the log as it was read under the lock.
    fn recheck(&self, log: &Log, lines: &[Line]) -> R<()>;
    /// What goes before the lines of the caller.
    fn first(
        &self,
        p: &Project,
        place: Place,
        key: &str,
        base: &Whole,
        lines: &[Line],
    ) -> First<Self::Owes>;
    /// Brings the quick copies to what the log says, `all` with the `new` lines at its end. They are on the disk. `false`
    /// leaves the head where it is, and the copies are then made when these lines are taken in.
    fn follow(&self, p: &Project, all: &[Value], new: &[Value], owes: &Self::Owes) -> bool;
}

/// A log that was read whole, and whether it verifies with its head.
pub struct Whole<'a> {
    pub log: &'a Log,
    pub is_sound: bool,
}

/// What became of an append.
pub enum Section {
    /// The log does not go on from the cached head. Nothing was written.
    NotExtending,
    /// There was nothing to write, or nothing that a damaged log takes.
    Nothing,
    Written(Written),
}

/// What the lines leave to do once the lock is let go.
pub struct Written {
    /// The lines of the caller as they stand in the log. A caller that brought none gets the ones written before.
    pub lines: Vec<Value>,
    /// The kinds of all lines but those that were due.
    pub kinds: Vec<String>,
    /// Lines from elsewhere stand in the log that nobody took in yet, or a quick copy could not be written.
    pub is_to_take_in: bool,
    /// A line may change the guard table.
    pub is_guard_input: bool,
}

/// The end of the log that new lines go behind.
struct Base {
    /// The log, when it was read whole.
    whole: Option<Log>,
    count: u64,
    last_hash: String,
    /// The length of the file up to the end of its last whole line, and to its end.
    valid_len: u64,
    file_len: u64,
    is_sound: bool,
}

impl Base {
    fn of(log: Log) -> Base {
        Base {
            count: log.events.len() as u64,
            last_hash: log.last_hash.clone(),
            valid_len: log.valid_len as u64,
            file_len: log.file_len as u64,
            is_sound: log.chain_ok && log.head_error.is_none(),
            whole: Some(log),
        }
    }
}

/// All lines of one write, in order: the one that begins a log, the messages that waited, what was due, the caller's.
struct Lines {
    all: Vec<Line>,
    quiet: Vec<bool>,
    begun: usize,
    waiting: usize,
    due: usize,
    own: usize,
}

/// The lines as they stand in the log.
struct Sealed {
    stored: Vec<Map<String, Value>>,
    text: String,
    last_hash: String,
}

fn quiet_refused(kind: &str) -> crate::refusal::Fail {
    crate::refusal::from_key("events.append.quiet_refused", &[("kind", kind)])
}

/// Whether any item judged by a message of the log needs the log's events for its check.
fn needs_log_events(items: &[Item]) -> bool {
    items.iter().any(|i| {
        i.kind != "message.used"
            && crate::decisions::judges_turn(&i.kind)
            && i.data.get("log").is_none()
            && i.data.get("simulated").and_then(|s| s.as_bool()) != Some(true)
            && i.data.get("turn").is_some_and(|t| t.as_u64().is_some())
    })
}

/// Writes lines to the log of a place.
pub(crate) fn append_lines<B: Beside>(
    p: &Project,
    place: Place,
    items: Vec<Item>,
    behind: Behind,
    on_damage: OnDamage,
    beside: &B,
) -> R<Section> {
    may_write(p, place, &items)?;
    let _lock = place.lock(p)?;
    let _hold = crate::loadstats::hold();
    let key = p.read_key().ok_or_else(|| crate::reader::no_write(p))?;
    let Some(base) = base_of(p, place, &key, &items, behind, beside)? else {
        return Ok(Section::NotExtending);
    };
    // Behind a damaged log a line gets the number that it keeps when the human takes the log.
    let before = match &base.whole {
        Some(l) if !base.is_sound => settled(p, place, &key, &l.events)?.events.len() as u64,
        _ => base.count,
    };
    let own: Vec<Line> = items
        .iter()
        .map(|i| (i.kind.clone(), i.data.clone()))
        .collect();
    let remove = |files: &[PathBuf]| {
        for path in files {
            let _ = fs::remove_file(path);
        }
    };
    let mut first = First::default();
    if let Some(log) = &base.whole {
        if on_damage == OnDamage::Refuse && !base.is_sound && !words_may_go(p, place, log, &own) {
            // A drain alone leaves the human's messages in the spool: the next one finds them there.
            if own.is_empty() {
                return Ok(Section::Nothing);
            }
            refuse_damaged(place, log)?;
        }
        beside.recheck(log, &own)?;
        let is_sound = base.is_sound;
        first = beside.first(p, place, &key, &Whole { log, is_sound }, &own);
    }
    if first.waiting.is_empty() && first.due.is_empty() && own.is_empty() {
        remove(&first.files);
        return Ok(Section::Nothing);
    }
    let quiet: Vec<bool> = items.iter().map(|i| i.quiet).collect();
    let lines = in_order(place, base.count == 0, &first, own, quiet);
    // From here to the head the files change: a process that is ending lets this part finish and
    // starts no new one (`ending`).
    let writing = ending::enter()?;
    let log_path = place.log_path(p);
    // Heal a torn last line left by a killed process.
    if base.file_len != base.valid_len {
        crate::project::kept::keep_whole(p, &log_path)?;
        crash::at("heal", "kept");
        let f = fs::OpenOptions::new().write(true).open(&log_path)?;
        f.set_len(base.valid_len)?;
    }
    let sealed = seal(p, place, &key, before, &base.last_hash, &lines.all)?;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    crash::at("log", "before");
    crash::write(&mut f, sealed.text.as_bytes(), "log")?;
    f.flush()?;
    crash::at("log", "written");
    // Behind a log that does not verify a copy would hold lines that no later log goes on from.
    if base.is_sound {
        super::open_copy::follow(p, place, &base.last_hash, &sealed.text);
    }
    if lines.waiting + lines.due > 0 || !first.files.is_empty() {
        // The spooled messages are in the log now: their files go. A stop before this leaves files
        // whose `spool` id the log holds, and the next drain only removes them.
        let _ = f.sync_all();
        remove(&first.files);
    }
    crash::at("log", "tidied");
    let input = guard_input(&sealed.stored, &lines);
    let is_guard_input = input.is_some();
    let is_to_take_in = finish(p, place, &base, before, &sealed, input, |all, new| {
        beside.follow(p, all, new, &first.owes)
    })?;
    drop(writing);
    if let Some(log) = base.whole.filter(|_| base.is_sound) {
        remember(p, place, &key, log, &sealed.text);
    }
    Ok(Section::Written(lines.written(
        sealed.stored,
        is_to_take_in,
        is_guard_input,
    )))
}

/// What refuses an append before its log is looked at.
fn may_write(p: &Project, place: Place, items: &[Item]) -> R<()> {
    if let Some(bad) = items.iter().find(|i| i.quiet && i.kind != "human.turn") {
        return Err(quiet_refused(&bad.kind));
    }
    let log_path = place.log_path(p);
    // The engine writes nothing to a run of the old flow, whatever command asks: its log is history.
    if place == Place::Intent {
        use crate::store::shape::{of_log, Shape};
        match of_log(&log_path) {
            Shape::Old => return Err(crate::refusal::from_key("events.old_run", &[])),
            // Bytes that are no whole line would be cut off by the line behind them.
            Shape::Damaged => {
                let why = crate::strings::t("events.damaged_log.first_line", &[]);
                return Err(super::damage::damaged(place, &why));
            }
            Shape::Empty | Shape::Light => {}
        }
    }
    if crate::reader::is_reader(p) {
        return Err(crate::reader::no_write(p));
    }
    if let Some(dir) = log_path.parent() {
        fs::create_dir_all(dir)?;
    }
    Ok(())
}

/// The base the new lines go after: the whole log read as before, or only the tail after a cached head.
/// None when the log does not go on from that head.
fn base_of<B: Beside>(
    p: &Project,
    place: Place,
    key: &str,
    items: &[Item],
    behind: Behind,
    beside: &B,
) -> R<Option<Base>> {
    let from = match behind {
        Behind::Cached(from) => from,
        Behind::Known(k) if is_still(p, place, k) => return Ok(Some(Base::of(k.clone()))),
        _ => return Ok(Some(Base::of(load_log_unlocked(p, place)?))),
    };
    remembered::note_load();
    crate::loadstats::bump_at(crate::loadstats::Kind::LogLoads, place, 1);
    let read = read_after_unlocked(p, place, from);
    let Some((t, file_len)) = check_after_sized(p, place, from, key, read)? else {
        return Ok(None);
    };
    if place == Place::Workspace || needs_log_events(items) || beside.waits(p) {
        // The checks that need every event of the log read it, once, inside the section.
        return Ok(Some(Base::of(load_log_unlocked(p, place)?)));
    }
    Ok(Some(Base {
        whole: None,
        count: t.head.count,
        last_hash: t.head.last_hash,
        valid_len: t.head.len,
        file_len,
        is_sound: true,
    }))
}

/// Whether a log read a moment ago verified and its file has the same length still.
fn is_still(p: &Project, place: Place, k: &Log) -> bool {
    k.chain_ok
        && k.head_error.is_none()
        && fs::metadata(place.log_path(p)).is_ok_and(|m| m.len() as usize == k.file_len)
}

fn in_order<T>(
    place: Place,
    is_empty: bool,
    first: &First<T>,
    own: Vec<Line>,
    quiet: Vec<bool>,
) -> Lines {
    let mut lines = Lines {
        waiting: first.waiting.len(),
        due: first.due.len(),
        own: own.len(),
        begun: 0,
        quiet: vec![false; first.waiting.len() + first.due.len()],
        all: first
            .waiting
            .iter()
            .chain(&first.due)
            .cloned()
            .chain(own)
            .collect(),
    };
    lines.quiet.extend(quiet);
    // The first line of an intent's log says its format, whichever command appends first.
    if place == Place::Intent
        && is_empty
        && lines.all.first().map(|i| i.0.as_str()) != Some(INTENT_BEGUN)
    {
        lines
            .all
            .insert(0, (INTENT_BEGUN.to_string(), json!({"format": 1})));
        lines.quiet.insert(0, false);
        lines.begun = 1;
    }
    lines
}

/// The lines numbered, chained and sealed behind the last one of the log.
fn seal(
    p: &Project,
    place: Place,
    key: &str,
    before: u64,
    last: &str,
    lines: &[Line],
) -> R<Sealed> {
    let name = place.seal_name(p);
    let mut text = String::new();
    let mut stored: Vec<Map<String, Value>> = Vec::new();
    let mut prev = last.to_string();
    for (n, (kind, data)) in lines.iter().enumerate() {
        let mut m = match data.clone() {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        if name.is_none() {
            // The flat place's lines hold no name: a caller's own `_in` would fail its name check.
            m.remove(head::PLACE_KEY);
        }
        m.insert("seq".into(), json!(before + 1 + n as u64));
        m.insert("at".into(), json!(util::now()));
        m.insert("kind".into(), json!(kind));
        m.insert("prev".into(), json!(prev));
        if let Some(nm) = &name {
            m.insert(head::PLACE_KEY.into(), json!(nm));
        }
        let h = event_hash(key, &prev, &m);
        m.insert("h".into(), json!(h));
        prev = h;
        text.push_str(&serde_json::to_string(&Value::Object(m.clone()))?);
        text.push('\n');
        stored.push(m);
    }
    Ok(Sealed {
        stored,
        text,
        last_hash: prev,
    })
}

/// The last event that may change the guard table: its number and its hash.
fn guard_input(stored: &[Map<String, Value>], lines: &Lines) -> Option<(u64, String)> {
    let marks = lines.all.iter().zip(&lines.quiet);
    let (m, _) = stored
        .iter()
        .zip(marks)
        .rfind(|(_, ((kind, _), quiet))| is_guard_input(kind, **quiet))?;
    let hash = m.get("h").and_then(|v| v.as_str()).unwrap_or_default();
    Some((
        m.get("seq").and_then(|v| v.as_u64()).unwrap_or(0),
        hash.to_string(),
    ))
}

/// The quick copies and the head, once the lines are written. Gives whether a taking in is left to do.
fn finish(
    p: &Project,
    place: Place,
    base: &Base,
    before: u64,
    sealed: &Sealed,
    input: Option<(u64, String)>,
    follow: impl FnOnce(&[Value], &[Value]) -> bool,
) -> R<bool> {
    // The head moves with the log, but only while the two agree: a log that has been rolled back
    // must not be able to drag the head along with it.
    // Lines from elsewhere that nobody took in yet stand before the new ones. The head then stays where it is, so
    // that they are taken in with everything that rests on them, and are not passed over.
    let mut foreign = read_head_at(p, place).is_some_and(|h| h.count < before);
    if !base.is_sound {
        return Ok(false);
    }
    if let Some(l) = base.whole.as_ref().filter(|_| place == Place::Workspace) {
        let new: Vec<Value> = sealed.stored.iter().cloned().map(Value::Object).collect();
        let mut all = l.events.clone();
        all.extend(new.iter().cloned());
        // The lines are written. A quick copy that could not be is made by the taking in of the same lines.
        foreign |= !follow(&all, &new);
    }
    if !foreign {
        let count = before + sealed.stored.len() as u64;
        move_head(p, place, count, sealed.last_hash.clone(), input)?;
    }
    Ok(foreign)
}

fn move_head(
    p: &Project,
    place: Place,
    count: u64,
    last_hash: String,
    input: Option<(u64, String)>,
) -> R<()> {
    let old_head = read_head_at(p, place);
    let old_known = old_head.is_some();
    let old = old_head.unwrap_or_default();
    let (input_seq, input_hash) = match input {
        Some((n, x)) => (Some(n), Some(x)),
        // A head with no `input_seq` counts its count as it: an append of events that are
        // no guard input writes that count down, so the count moving is not read as an input moving.
        None if old.input_seq.is_none() && old_known => {
            (Some(old.count), Some(old.last_hash.clone()))
        }
        None => (old.input_seq, old.input_hash.clone()),
    };
    let head = Head {
        count,
        last_hash,
        repos: old.repos,
        policy_hash: old.policy_hash,
        policy_at: old.policy_at,
        input_seq,
        input_hash,
    };
    write_head_at(p, place, &head)
}

/// Keep the log already read, with the new lines as a load would read them back: the next load of
/// this process reads no file.
fn remember(p: &Project, place: Place, key: &str, mut full: Log, text: &str) {
    let old_count = full.events.len() as u64;
    let old_last = full.last_hash.clone();
    if let Some((evs, last)) = check_tail(p, place, text, key, old_count, &old_last) {
        full.events.extend(evs);
        full.last_hash = last;
        full.valid_len += text.len();
        full.file_len = full.valid_len;
        remembered::keep_written(p, place, &full);
    }
}

impl Lines {
    fn written(
        self,
        stored: Vec<Map<String, Value>>,
        is_to_take_in: bool,
        is_guard_input: bool,
    ) -> Written {
        // What was due is no work of this session.
        let due = self.begun + self.waiting..self.begun + self.waiting + self.due;
        let kinds = self.all.into_iter().enumerate();
        let kinds = kinds
            .filter(|(i, _)| !due.contains(i))
            .map(|(_, (kind, _))| kind);
        // A caller with events of its own gets its own events back; a drain alone gets the messages it wrote.
        let skip = match self.own {
            0 => self.begun,
            _ => due.end,
        };
        Written {
            kinds: kinds.collect(),
            lines: stored.into_iter().skip(skip).map(Value::Object).collect(),
            is_to_take_in,
            is_guard_input,
        }
    }
}

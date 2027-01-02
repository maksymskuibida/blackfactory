//! What a taking of the logs (`bf head accept`) would take, and what the human was told of it.
//!
//! `faults` is the one answer to what is wrong with each log that a taking takes now, and which lines go with it. The
//! "no", the note of what was told, the check of the human's word and the line that a taking leaves all use it.
//!
//! The note (`FILE`) keeps what was told by what it was about: one entry for each log, with the bytes of the log as they
//! lay there, its head and its versions in the remote's history. Anything else there is a new fault. The entry names the
//! sessions that the text was printed to, and only a later message of such a session answers it.

use super::rebuild;
use crate::events::{self, load_whole, read_head_at, Place};
use crate::history::witness;
use crate::log::damage::kept_copy;
use crate::project::factory::KEPT;
use crate::refusal::{from_key, R};
use crate::remote::shown_name;
use crate::state::fold::State;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// One log that a taking takes, and everything that is wrong with it, the lines that go among it.
#[derive(Clone, Debug)]
pub struct Fault {
    pub p: Project,
    pub place: Place,
    text: String,
    /// The part of the text that names the copy with the lines that are gone.
    copy: Option<String>,
    /// Whether good lines go with it, which the text names.
    pub loses: bool,
    is: About,
}

impl Fault {
    /// `what` is all but the bad lines by their numbers and the lines that go. Those are looked for here, in the whole
    /// history. Where the clone lacks some of it, that is fetched before anything is taken.
    pub(crate) fn new(
        p: &Project,
        place: Place,
        events: &[Value],
        mut what: Vec<String>,
    ) -> R<Fault> {
        if let Some(command) = witness::to_fetch(p, place)? {
            let log = names_of_log(p, place).remove(0);
            let of = [
                ("log", log),
                ("what", what.join("; ")),
                ("command", command),
            ];
            let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
            return Err(from_key("events.take.fetch", &of));
        }
        let text = text_of(p, place)?;
        let is_one_file =
            fs::metadata(place.log_path(p)).is_ok_and(|m| m.len() == text.len() as u64);
        what.extend(bad_lines(p, place, &text, is_one_file));
        what.extend(lines_taken_out(p, place, &text)?);
        if !text[whole(&text)..].trim_ascii().is_empty() {
            what.push(t("events.take.torn", &[]));
        }
        let lost = witness::lost(p, place, events)?;
        if !lost.is_empty() {
            what.push(rebuild::lost_in_words(p, place, &lost));
        }
        let of = [
            ("log", names_of_log(p, place).remove(0)),
            ("what", what.join("; ")),
        ];
        let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
        let text_of_all = t("events.take.fault", &of);
        let copy = read_head_at(p, place).and_then(|h| kept_copy(p, place, events, &h.last_hash));
        Ok(Fault {
            copy: copy.filter(|copy| text_of_all.contains(copy)),
            text: text_of_all,
            is: About::now(p, place, &text)?,
            p: p.clone(),
            place,
            loses: !lost.is_empty(),
        })
    }

    /// What is printed, noted and written into the log.
    pub fn text(&self) -> String {
        self.text.clone()
    }

    /// The text for a command that named the copy before it.
    fn text_behind_the_copy(&self, printed: &str) -> String {
        let again = || t("events.kept_copy.again", &[]);
        match &self.copy {
            Some(copy) if printed.contains(copy) => self.text.replacen(copy, &again(), 1),
            _ => self.text(),
        }
    }
}

/// The faults in one text, behind what this command printed already. The one copy that was named there is not named twice.
/// Beside another copy each is named, because "above" would not say which one is meant.
fn in_words_behind(printed: &str, faults: &[Fault]) -> String {
    let all = in_words(faults);
    let copies: BTreeSet<&str> = [printed, all.as_str()]
        .into_iter()
        .flat_map(|text| text.split(KEPT).skip(1))
        .map(|name| name.split('`').next().unwrap_or(name))
        .collect();
    match copies.len() {
        1 => joined(faults.iter().map(|f| f.text_behind_the_copy(printed))),
        _ => all,
    }
}

/// The log as it lies there, the closed parts too. Empty when it is gone.
fn text_of(p: &Project, place: Place) -> R<Vec<u8>> {
    match place.log_path(p).is_file() {
        true => Ok(events::whole_text(p, place)?.0),
        false => Ok(Vec::new()),
    }
}

/// Where the last whole line ends. What stands behind it is no line yet.
fn whole(text: &[u8]) -> usize {
    text.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1)
}

/// The numbers of the lines that cannot be read, that this key did not seal for this log, and that do not follow the
/// line before them, each kind in words. Nothing of their text is shown, because anybody who may push can have written it.
/// While the log is one file, a command shows the lines that cannot be read.
fn bad_lines(p: &Project, place: Place, text: &[u8], is_one_file: bool) -> Vec<String> {
    let text = String::from_utf8_lossy(&text[..whole(text)]);
    let (mut unread, mut unsealed, mut astray) = (Vec::new(), Vec::new(), Vec::new());
    let mut prev = String::new();
    let sealed = events::seals_of(p, place, &text).unwrap_or_default();
    let lines = (1..).zip(text.lines());
    let lines = lines.filter(|(_, line)| !line.trim().is_empty());
    for ((n, _), (e, good)) in lines.zip(sealed) {
        match good {
            _ if e.is_null() => {
                unread.push(n);
                continue;
            }
            false => unsealed.push(n),
            true if e["prev"] != prev.as_str() => astray.push(n),
            _ => {}
        }
        prev = e["h"].as_str().unwrap_or("").to_string();
    }
    let mut out = Vec::new();
    if is_one_file && !unread.is_empty() {
        let these: Vec<String> = unread.iter().map(|n| format!("{n}p")).collect();
        let of = [
            ("lines", these.join(";")),
            ("log", shown_name(&names_of_log(p, place).remove(0))),
        ];
        let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
        out.push(t("events.take.lines.show", &of));
    }
    let of = [
        ("events.take.lines.unsealed", unsealed),
        ("events.take.lines.astray", astray),
    ];
    let of = of.into_iter().filter(|(_, lines)| !lines.is_empty());
    out.extend(of.map(|(key, lines)| t(key, &[("lines", &rebuild::ranges(&lines))])));
    out
}

/// The numbers of lines by their kind.
type ByKind<'a> = BTreeMap<&'a str, Vec<usize>>;

/// The lines that count for nothing after a taking, and those of which only the names stay, by their kind. A kind is named only when the engine knows it, because
/// anybody may have written the line.
fn lines_taken_out(p: &Project, place: Place, text: &[u8]) -> R<Vec<String>> {
    let text = String::from_utf8_lossy(&text[..whole(text)]);
    let Some(key) = p.read_key() else {
        return Ok(Vec::new());
    };
    let lines = (1..).zip(text.lines());
    let read = |(n, l): (usize, &str)| Some((n, serde_json::from_str::<Value>(l).ok()?));
    let (numbers, events): (Vec<usize>, Vec<Value>) = lines
        .filter_map(read)
        .filter(|(_, e)| e.is_object())
        .unzip();
    let holds = events::lines_that_hold(p, place, &key, &events);
    let old = events::before_the_key::lines_of(p, place)?;
    let (mut out, mut stay) = (ByKind::new(), ByKind::new());
    let mut first = true;
    for (i, ((n, e), holds)) in numbers.into_iter().zip(&events).zip(holds).enumerate() {
        let is_kept = events::kept_of(e, first).is_some();
        if !holds && i >= old {
            let row = e["kind"].as_str().and_then(crate::remote::numbers::row_of);
            let to = if is_kept { &mut stay } else { &mut out };
            to.entry(row.map_or("?", |r| r.kind)).or_default().push(n);
            first &= !is_kept;
            continue;
        }
        first = false;
    }
    let in_words = |key: &str, lines: &ByKind| {
        let each = lines.iter().map(|(kind, lines)| {
            let of = [
                ("lines", rebuild::ranges(lines)),
                ("kind", kind.to_string()),
            ];
            let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
            t("events.take.lines.kind", &of)
        });
        let each: Vec<String> = each.collect();
        (!each.is_empty()).then(|| t(key, &[("lines", &each.join(", "))]))
    };
    let all = [
        in_words("events.take.lines.out", &out),
        in_words("events.take.lines.stay", &stay),
    ];
    Ok(all.into_iter().flatten().collect())
}

/// What a fault is about. Two that are equal in it are the same one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct About {
    /// The whole lines: how many bytes, and their hash. None when the file is gone.
    lines: Option<(usize, String)>,
    /// The hash of what stands behind the last line break.
    torn: Option<String>,
    head: Option<(u64, String)>,
    /// The hash of the names of its versions in the history that is asked about it.
    versions: String,
}

impl About {
    fn now(p: &Project, place: Place, text: &[u8]) -> R<About> {
        let (lines, torn) = text.split_at(whole(text));
        let is_there = place.log_path(p).is_file();
        Ok(About {
            lines: is_there.then(|| (lines.len(), util::sha256_hex(lines))),
            torn: (!torn.trim_ascii().is_empty()).then(|| util::sha256_hex(torn)),
            head: read_head_at(p, place).map(|h| (h.count, h.last_hash)),
            versions: util::sha256_hex(witness::versions_of(p, place)?.join("\n").as_bytes()),
        })
    }

    /// Whether the log of `now` is still what this was about. The engine writes the human's message and other lines of its
    /// own behind a log that is not short: those do not make another fault of it. The first of them takes away what stood
    /// behind the last line break.
    fn holds(&self, now: &Fault) -> R<bool> {
        if *self == now.is {
            return Ok(true);
        }
        let (Some((len, hash)), None) = (&self.lines, &now.is.torn) else {
            return Ok(false);
        };
        let text = text_of(&now.p, now.place)?;
        if text.len() <= *len
            || util::sha256_hex(&text[..*len]) != *hash
            || (&self.head, &self.versions) != (&now.is.head, &now.is.versions)
        {
            return Ok(false);
        }
        let (old, new) = text.split_at(*len);
        let read = |text: &[u8]| {
            let text = String::from_utf8_lossy(text);
            events::seals_of(&now.p, now.place, &text).unwrap_or_default()
        };
        let last = read(old).into_iter().rfind(|(e, _)| !e.is_null());
        let mut prev = last.map_or(Value::from(""), |(e, _)| e["h"].clone());
        Ok(read(new).into_iter().all(|(e, good)| {
            let follows = good && e["prev"] == prev;
            prev = e["h"].clone();
            follows
        }))
    }
}

/// All of them in one text.
pub fn in_words(faults: &[Fault]) -> String {
    joined(faults.iter().map(Fault::text))
}

fn joined(texts: impl Iterator<Item = String>) -> String {
    texts.collect::<Vec<_>>().join(". ")
}

/// The logs that a command of this project rests on.
fn both(p: &Project) -> Vec<(Project, Place)> {
    let mut all = vec![(p.clone(), Place::Workspace)];
    if p.layout.has_intent() {
        all.push((p.clone(), Place::Intent));
    }
    all
}

/// What is wrong with each log that a taking would take now, in the order in which it takes them. Empty when there is
/// nothing to take. It is a "no" when something else has to be done first.
pub fn faults(p: &Project) -> R<Vec<Fault>> {
    match rebuild::is_due(p) {
        true => rebuild::faults(p),
        false => faults_of(both(p)),
    }
}

/// How many lines the head counts of a log that has no file any more. None when the file is there, or there never was one.
pub(crate) fn gone(p: &Project, place: Place) -> Option<u64> {
    let head = read_head_at(p, place).filter(|h| h.count > 0)?;
    (!place.log_path(p).is_file()).then_some(head.count)
}

/// What the engine finds wrong with a log on a machine that has its state.
fn wrong_with(p: &Project, place: Place) -> R<Option<(events::Log, Vec<String>)>> {
    if let Some(n) = gone(p, place) {
        let mut what = vec![t("events.take.gone", &[("n", &n.to_string())])];
        let log = load_whole(p, place)?;
        let head = read_head_at(p, place);
        what.extend(crate::log::open_copy::way_back(p, place, &log.events));
        what.extend(head.and_then(|h| kept_copy(p, place, &log.events, &h.last_hash)));
        return Ok(Some((log, what)));
    }
    if !place.log_path(p).is_file() {
        return Ok(None);
    }
    if place == Place::Intent {
        if let Some(first) = first_line_unread(p)? {
            return Err(first);
        }
    }
    let mut log = load_whole(p, place)?;
    let errors = [log.chain_error.take(), log.head_error.take()];
    let what: Vec<String> = errors.into_iter().flatten().collect();
    Ok((!what.is_empty()).then_some((log, what)))
}

/// The same for the command that takes them. Its own "no" says what comes first, and nothing is printed behind it.
pub fn faults_to_take(p: &Project) -> R<Vec<Fault>> {
    faults(p).inspect_err(|_| SAID.store(true, Ordering::Relaxed))
}

/// The "no" to an intent's log whose first line cannot be read. That line says which flow the log belongs to, so no taking
/// can go on without it, and a version with a good one has to come back.
pub(crate) fn first_line_unread(p: &Project) -> R<Option<crate::refusal::Fail>> {
    let path = Place::Intent.log_path(p);
    if !path.is_file() {
        return Ok(None);
    }
    let text = text_of(p, Place::Intent)?;
    if crate::store::shape::of_text(&text[..]) != crate::store::shape::Shape::Damaged {
        return Ok(None);
    }
    let is_good =
        |text: &str| events::log_from_bytes_with(p, Place::Intent, text.as_bytes(), None).chain_ok;
    let log = names_of_log(p, Place::Intent).remove(0);
    Ok(Some(
        match witness::good_version(p, Place::Intent, is_good)? {
            Some((commit, command, _)) => {
                let of = [
                    ("log", log.as_str()),
                    ("commit", &commit),
                    ("command", &command),
                ];
                from_key("events.take.first_line", &of)
            }
            None => from_key(
                "events.take.first_line_lost",
                &[("log", &log), ("shown", &shown_name(&log))],
            ),
        },
    ))
}

fn faults_of(places: Vec<(Project, Place)>) -> R<Vec<Fault>> {
    let mut out = Vec::new();
    for (q, place) in places {
        if let Some((log, what)) = wrong_with(&q, place)? {
            out.push(Fault::new(&q, place, &log.events, what)?);
        }
    }
    Ok(out)
}

/// What was told of one log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    about: About,
    text: String,
    /// By the session that the text was printed to, empty when none is known: the messages of the human that were there
    /// then. A message is known by the name it had in the spool, and by its seal.
    before: BTreeMap<String, BTreeSet<String>>,
}

/// By the log: the space with the intent, and nothing for the workspace log.
type Said = BTreeMap<String, Entry>;

const FILE: &str = "log-told.json";

fn file(p: &Project) -> PathBuf {
    p.state_dir().join(FILE)
}

fn read(p: &Project) -> Said {
    let text = fs::read_to_string(file(p)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

fn write(p: &Project, said: &Said) -> R<()> {
    match said.is_empty() {
        true => {
            let _ = fs::remove_file(file(p));
        }
        false => util::atomic_write(&file(p), serde_json::to_string(said)?.as_bytes())?,
    }
    Ok(())
}

fn name_of(p: &Project, place: Place) -> String {
    match place {
        Place::Workspace => String::new(),
        Place::Intent => format!("{}/{}", p.space(), p.intent()),
    }
}

fn names_of(e: &Value) -> impl Iterator<Item = String> + '_ {
    let names = [e["spool"].as_str(), e["h"].as_str()];
    names.into_iter().flatten().map(str::to_string)
}

/// The session that a hook answers, as its payload names it.
static SPEAKS_TO: Mutex<Option<String>> = Mutex::new(None);

pub fn speaks_to(session: &str) {
    *SPEAKS_TO.lock().unwrap_or_else(|e| e.into_inner()) = Some(session.to_string());
}

/// The session that reads what this command prints. Empty when nothing says which one it is.
fn listener() -> String {
    let named = SPEAKS_TO.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let named = named.filter(|id| !id.is_empty());
    named
        .or_else(crate::decisions::asking_session)
        .unwrap_or_default()
}

/// These faults were printed to the session of this command. What was told of the same fault before stays as it was.
pub fn printed(p: &Project, faults: &[Fault]) -> R<()> {
    let was = read(p);
    let (mut said, me) = (was.clone(), listener());
    let mut now: Option<BTreeSet<String>> = None;
    for fault in faults {
        let name = name_of(&fault.p, fault.place);
        let same = match said.remove(&name) {
            Some(entry) if entry.about.holds(fault)? => Some(entry),
            _ => None,
        };
        let mut entry = same.unwrap_or_else(|| Entry {
            about: fault.is.clone(),
            text: fault.text(),
            before: BTreeMap::new(),
        });
        if !entry.before.contains_key(&me) {
            let now = now.get_or_insert_with(|| messages(p));
            entry.before.insert(me.clone(), now.clone());
        }
        said.insert(name, entry);
    }
    match said == was {
        true => Ok(()),
        false => write(p, &said),
    }
}

/// Forget what was told of a log that is right again. Nothing else ends an entry but another fault of the same log.
fn forget(p: &Project) {
    let was = read(p);
    let mut said = was.clone();
    said.retain(|name, _| {
        let (q, place) = match name.split_once('/') {
            None => (Ok(p.clone()), Place::Workspace),
            Some((space, intent)) => (p.clone().with_intent(space, intent), Place::Intent),
        };
        let wrong = q.and_then(|q| wrong_with(&q, place));
        !matches!(wrong, Ok(None))
    });
    if said != was {
        let _ = write(p, &said);
    }
}

/// The messages of the human that were there when the missing lines of a log came back. They were about the log without
/// those lines, so they take none.
const BROUGHT_BACK: &str = "log-brought-back.json";

fn before_a_bring_back(p: &Project) -> BTreeSet<String> {
    let text = fs::read_to_string(p.state_dir().join(BROUGHT_BACK)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// Whether this message came after its session was told what is wrong with the log of `place`, and no lines came back since.
pub(crate) fn came_after_it_was_told(p: &Project, place: Place, message: &Value) -> bool {
    let old = before_a_bring_back(p);
    if names_of(message).any(|n| old.contains(&n)) {
        return false;
    }
    let from = message["session"].as_str().unwrap_or("");
    let said = read(p);
    let before = said.get(&name_of(p, place)).map(|entry| &entry.before);
    let before = before.and_then(|b| b.get(from).or_else(|| b.get("")));
    before.is_some_and(|b| !names_of(message).any(|n| b.contains(&n)))
}

/// The missing lines of the log of `place` are about to come back: what was told of it is over, and no message from before
/// takes a log any more. `p` is open on the intent of that log.
pub(crate) fn ends_with_a_bring_back(p: &Project, place: Place) -> R<()> {
    let mut names = before_a_bring_back(p);
    names.extend(messages(p));
    let text = serde_json::to_string(&names)?;
    util::atomic_write(&p.state_dir().join(BROUGHT_BACK), text.as_bytes())?;
    let mut said = read(p);
    match said.remove(&name_of(p, place)) {
        Some(_) => write(p, &said),
        None => Ok(()),
    }
}

/// The messages of the human that lie in the logs here or wait in the spool.
fn messages(p: &Project) -> BTreeSet<String> {
    let mut all: BTreeSet<String> = crate::turn_spool::waiting_names(p).into_iter().collect();
    for (q, place) in both(p) {
        let events = load_whole(&q, place).map(|log| log.events);
        let events = events.unwrap_or_default();
        let turns = events.iter().filter(|e| e["kind"] == "human.turn");
        all.extend(turns.flat_map(names_of));
    }
    all
}

/// A command that ended well printed that a log does not verify, without everything that is wrong.
static SPOKE: AtomicBool = AtomicBool::new(false);

/// The "no" of this command says already what comes before any taking.
static SAID: AtomicBool = AtomicBool::new(false);

/// What this command printed that names a copy of a log.
static NAMED: Mutex<String> = Mutex::new(String::new());

/// The command prints this text for a person, as its answer or as its "no". With `--json` the answer goes to a program
/// that may read nothing else, so it is not noted.
pub fn prints(text: &str) {
    if text.contains(KEPT) {
        *NAMED.lock().unwrap_or_else(|e| e.into_inner()) += text;
    }
}

pub fn spoke() {
    SPOKE.store(true, Ordering::Relaxed);
}

/// After a command on a machine that has its state: a "no" can rest on a log, and it names one reason. So everything that
/// is wrong is printed once behind it, to each session.
pub fn after_a_command(p: &Project, refused: bool) {
    if crate::reader::is_reader(p) {
        return;
    }
    if file(p).exists() {
        forget(p);
    }
    if !(refused || SPOKE.load(Ordering::Relaxed)) {
        return;
    }
    match faults(p) {
        Ok(faults) if !faults.iter().all(|f| was_told(p, f, &listener())) => print(p, &faults),
        Ok(_) => {}
        Err(crate::refusal::Fail::Refused(first)) if !SAID.load(Ordering::Relaxed) => {
            eprintln!("{}", first.because)
        }
        Err(_) => {}
    }
}

fn was_told(p: &Project, fault: &Fault, session: &str) -> bool {
    let said = read(p);
    let entry = said.get(&name_of(&fault.p, fault.place));
    entry
        .is_some_and(|e| e.before.contains_key(session) && e.about.holds(fault).unwrap_or_default())
}

fn print(p: &Project, faults: &[Fault]) {
    let printed_before = NAMED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let all = in_words_behind(&printed_before, faults);
    eprintln!("{}", t("events.take.all_wrong", &[("all", &all)]));
    let _ = printed(p, faults);
}

/// A command that ends well tells the human to take the logs: a new key was made. `others` are the logs that a taking in
/// this session does not take.
pub fn say_of(p: &Project, others: &[String]) -> R<()> {
    let faults = faults_of(both(p))?;
    if !faults.is_empty() {
        print(p, &faults);
    }
    if !others.is_empty() {
        eprintln!(
            "{}",
            t("events.take.others", &[("logs", &others.join(", "))])
        );
    }
    Ok(())
}

/// Whether this message is of a session that every one of these faults was printed to, and came after it. Then each
/// fault carries the text that was printed. If not, this "no" prints them all.
pub fn answers(p: &Project, message: &Value, faults: &mut [Fault]) -> R<()> {
    let old = before_a_bring_back(p);
    if names_of(message).any(|n| old.contains(&n)) {
        let text = message["text"].as_str().unwrap_or("").trim();
        return Err(from_key("events.take.brought_back", &[("message", text)]));
    }
    let (said, me) = (read(p), listener());
    let mut texts = Vec::new();
    for fault in faults.iter() {
        let Some(entry) = said.get(&name_of(&fault.p, fault.place)) else {
            break;
        };
        let from = message["session"].as_str().unwrap_or("");
        // Where no session is known to either side, the text was printed to whoever reads this one.
        let before = match me.is_empty() {
            true => entry.before.get(from).or_else(|| entry.before.get("")),
            false => entry.before.get(from),
        };
        let is_later = before.is_some_and(|b| !names_of(message).any(|n| b.contains(&n)));
        if !is_later || !entry.about.holds(fault)? {
            break;
        }
        texts.push(entry.text.clone());
    }
    if texts.len() == faults.len() {
        for (fault, text) in faults.iter_mut().zip(texts) {
            fault.text = text;
        }
        return Ok(());
    }
    printed(p, faults)?;
    Err(from_key("events.take.early", &[("why", &in_words(faults))]))
}

/// A message as the sentences of taking are compared with it: small letters, without the space at its ends and without one
/// closing full stop. Any other sign stays, so a question is none of them.
fn as_sentence(text: &str) -> String {
    let text = text.trim().to_lowercase();
    let text = text.strip_suffix('.').unwrap_or(&text);
    text.trim_end().to_string()
}

/// The names a human can put behind a sentence that takes a log: the path, and the space with the intent. The name
/// of an intent alone can be an ordinary word.
fn names_of_log(p: &Project, place: Place) -> Vec<String> {
    let path = place.log_path(p);
    let path = path.strip_prefix(&p.root).unwrap_or(&path);
    let mut names = vec![path.to_string_lossy().into_owned()];
    match place {
        Place::Workspace => names.push("workspace".to_string()),
        Place::Intent => names.push(format!("{}/{}", p.space(), p.intent())),
    }
    names
}

/// Whether a message is one of the sentences, alone or with the name of the log behind it. A taking takes every log that
/// is wrong, so a name counts only when it is the one log.
fn is_a_taking(faults: &[Fault], said: &str, sentences: &[String]) -> bool {
    if sentences.iter().any(|one| one == said) {
        return true;
    }
    let rest = |one: &String| said.strip_prefix(one.as_str())?.strip_prefix(' ');
    let named: Vec<&str> = sentences.iter().filter_map(rest).collect();
    match faults {
        [one] => {
            let names = names_of_log(&one.p, one.place);
            names
                .iter()
                .any(|name| named.contains(&as_sentence(name).as_str()))
        }
        _ => false,
    }
}

/// Whether the words take a log as it stands. The human's whole message is one of the sentences of the policy, and no
/// newer message speaks of the log, refuses or puts off. Nothing else is read into a message. An answer in a question box
/// counts by its own text alone, because Claude wrote the question.
pub fn words_take_a_log(p: &Project, st: &State, turn: u64, faults: &[Fault]) -> R<()> {
    let Some(turn) = st.turns.iter().find(|t| t.seq == turn) else {
        return Ok(());
    };
    let human = &p.policy.human;
    if let Some(word) = human.words().refusal_in(&turn.text) {
        let of = [("word", word.as_str()), ("message", turn.text.as_str())];
        return Err(from_key("events.take.refusing", &of));
    }
    // Before the first look at the rule files nobody accepted the policy, so its list adds no sentence.
    let file = crate::store::layout::policy_file(&p.root);
    let taking = match crate::rulefiles::settings_text(p, &file) {
        Some(_) => human.taking_words.clone(),
        None => crate::policy::default_taking(),
    };
    // An entry with no letter is no sentence.
    let sentences = |all: &[String]| -> Vec<String> {
        let all = all.iter().map(|one| as_sentence(one));
        all.filter(|one| one.contains(char::is_alphabetic))
            .collect()
    };
    let mut taking = sentences(&taking);
    if taking.is_empty() {
        taking = sentences(&crate::policy::default_taking());
    }
    let mut said = as_sentence(&turn.text);
    if turn.picked {
        // The mark that Claude puts behind the answer it would pick.
        let mark = t("events.take.recommended", &[]);
        said = as_sentence(said.strip_suffix(mark.as_str()).unwrap_or(&said));
    }
    if !is_a_taking(faults, &said, &taking) {
        let phrase = taking.first().map(String::as_str).unwrap_or("");
        let of = [("message", turn.text.trim()), ("phrase", phrase)];
        return Err(from_key("events.take.no_phrase", &of));
    }
    let names = t("events.take.names", &[]);
    let mut about: Vec<String> = names.split('|').map(str::to_string).collect();
    about.extend(taking);
    let newer = st.turns.iter().rfind(|t| {
        let speaks = crate::decisions::first_hit(&t.text, &about).is_some()
            || human.words().refusal_in(&t.text).is_some();
        t.seq > turn.seq && speaks && !crate::gates::recorded_text_is_host(&t.text)
    });
    match newer {
        Some(t) => Err(from_key("events.take.older", &[("message", &t.text)])),
        None => Ok(()),
    }
}

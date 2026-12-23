//! The state folder made again from the log. A machine that holds the key and whose state folder says nothing of
//! the project, a cloud machine that is new or a lasting one that lost all but its key file, checks every seal and
//! writes the heads and the quick copies again. Until that has worked it answers as a reader does.
//!
//! It makes no network call and reads the clone as it is. What the clone holds of the remote's state branch is the
//! witness that no log was cut (`remote::witness`).

use super::copies::{self, Lines};
use super::hooklog::REBUILT;
use super::kinds::Copy;
use super::takein::{head_on, intents};
use super::told::Fault;
use super::{load_whole, read_head_at, write_head_at, Head, Log, Place, RepoHead};
use crate::refusal::{from_key, Fail, R};
use crate::remote::witness;
use crate::statecache::Cx;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What the last rebuild of this process said "no" to, for the answers that come after it.
static WHY_NOT: Mutex<Option<WhyNot>> = Mutex::new(None);

#[derive(Clone, Default)]
struct WhyNot {
    why: String,
    /// The faults that `why` prints, when the human may take the logs.
    faults: Vec<Fault>,
    /// Whether a sync is the way out.
    apart: bool,
    /// Whether the human may take the logs as they stand.
    takeable: bool,
}

/// How long the hook at the start of a session looks at the history. The harness stops the hook soon after.
const IN_A_HOOK: std::time::Duration = std::time::Duration::from_secs(6);

/// The field of the mark (`REBUILT`) while the steps after the heads are not done yet.
const OPEN: &str = "open";
/// The commit from which on the witness could look, when the clone lacks older versions.
const FROM: &str = "from";
/// The lines of older versions that the key did not seal, as `left_out` names them.
const LEFT_OUT: &str = "left_out";
/// The intents whose log nothing here holds, by name.
const GONE: &str = "gone";
/// How many versions with such lines are named one by one.
const NAMED: usize = 10;

/// Why the state folder of this machine is not there yet, when that is what makes it a reader. Whoever asks prints it, so
/// the faults in it count as told.
pub fn why_not(p: &Project) -> Option<String> {
    if p.read_key().is_none() || !is_due(p) {
        return None;
    }
    let kept = WHY_NOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(no) = kept else {
        return Some(t("rebuild.not_tried", &[]));
    };
    if no.takeable {
        let _ = super::told::printed(p, &no.faults);
    }
    Some(no.why)
}

/// Whether this machine has the key and its state folder still has to be made again. What the human says until then
/// waits in the spool.
pub fn is_awaited(p: &Project) -> bool {
    p.read_key().is_some() && is_due(p)
}

/// The same with no project opened, for the guard.
pub fn is_awaited_at(root: &Path) -> bool {
    let state = Project::state_dir_of_root(root);
    state.is_some_and(|state| is_due_at(&state, root) && crate::key::read(&state, root).is_some())
}

/// Whether the rebuild of this process said that this clone and the remote both have lines of their own. Then the sync
/// joins them with the key alone, and the rebuild comes after it.
pub fn waits_for_a_sync() -> bool {
    let kept = WHY_NOT.lock().unwrap_or_else(|e| e.into_inner());
    kept.as_ref().is_some_and(|no| no.apart)
}

/// Whether the rebuild of this process said "no" to a log that the human may take as it stands.
pub fn may_be_taken() -> bool {
    let kept = WHY_NOT.lock().unwrap_or_else(|e| e.into_inner());
    kept.as_ref().is_some_and(|no| no.takeable)
}

fn holds_a_line(log: &Path) -> bool {
    fs::metadata(log).is_ok_and(|m| m.len() > 0)
}

/// Whether the state folder says nothing of a project that has a log. The caller knows that this machine has the
/// key. While the head of the workspace log is there, this is one look at the folder.
pub fn is_due_at(state: &Path, root: &Path) -> bool {
    if layout::workspace_head(state).exists() {
        return false;
    }
    if holds_a_line(&layout::workspace_log(root)) {
        return true;
    }
    // An older project may have no workspace log yet. Its intents tell.
    let mut any = false;
    for (space, intent) in layout::intents_of(root) {
        let Ok(l) = layout::Layout::new(root.to_path_buf()).with_intent(&space, &intent) else {
            continue;
        };
        if l.head_file(state).exists() {
            return false;
        }
        any |= crate::hook::shape::of_log(&l.log_file()) == crate::hook::shape::Shape::Light;
    }
    any
}

pub fn is_due(p: &Project) -> bool {
    is_due_at(&p.state_dir(), &p.root)
}

/// What a rebuild did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// The commit the clone stands on, short; empty outside a repository.
    pub commit: String,
    /// Whether the remote's state branch could be asked about the logs.
    pub confirmed: bool,
    /// The lines of older versions of the logs that the key did not seal, in words. Empty when there are none.
    pub left_out: String,
    /// The intents whose log nothing here holds, by name. Empty when there are none.
    pub gone: String,
}

impl Done {
    /// The one line the session gets.
    pub fn line(&self) -> String {
        let mut line = t("rebuild.done", &[("commit", &self.commit)]);
        if !self.confirmed {
            line = format!("{line} {}", t("rebuild.done.unconfirmed", &[]));
        }
        if !self.left_out.is_empty() {
            let of = [("lines", self.left_out.as_str())];
            line = format!("{line} {}", t("rebuild.done.left_out", &of));
        }
        if !self.gone.is_empty() {
            let of = [("intents", self.gone.as_str())];
            line = format!("{line} {}", t("rebuild.done.gone", &of));
        }
        line
    }
}

/// Numbers in order, with those that follow each other as one range.
pub(crate) fn ranges(numbers: &[usize]) -> String {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for n in numbers {
        match out.last_mut() {
            Some((_, to)) if *to + 1 == *n => *to = *n,
            _ => out.push((*n, *n)),
        }
    }
    let shown = out.into_iter().map(|(from, to)| match from == to {
        true => from.to_string(),
        false => t(
            "rebuild.left_out.range",
            &[("from", &from.to_string()), ("to", &to.to_string())],
        ),
    });
    shown.collect::<Vec<_>>().join(", ")
}

/// The lines that were left out, in words: the log, the commit and the numbers, and none of their text, which anybody
/// may have written.
fn left_out(all: &[(String, witness::LeftOut)]) -> String {
    let mut out = each_named(all.iter().take(NAMED));
    if all.len() > NAMED {
        let n = (all.len() - NAMED).to_string();
        out.push(t("rebuild.left_out.more", &[("n", &n)]));
    }
    out.join("; ")
}

/// The good lines that nothing brings back, all of them: the human gives them up with the taking.
fn given_up(log: &str, cut: &witness::Cut) -> String {
    let all: Vec<_> = cut
        .given_up
        .iter()
        .map(|l| (log.to_string(), l.clone()))
        .collect();
    each_named(all.iter()).join("; ")
}

fn each_named<'a>(all: impl Iterator<Item = &'a (String, witness::LeftOut)>) -> Vec<String> {
    let one = |(log, l): &(String, witness::LeftOut)| {
        let lines = ranges(&l.lines);
        let of = [
            ("lines", lines.as_str()),
            ("log", log),
            ("commit", &l.commit),
        ];
        t("rebuild.left_out.one", &of)
    };
    all.map(one).collect()
}

/// Make the state folder again, when it is due and this machine has the key. `None` when there was nothing to do. A
/// "no" leaves nothing behind.
pub fn run(p: &Project) -> R<Option<Done>> {
    let _kept = crate::gitx::remember();
    if p.read_key().is_none() {
        return Ok(None);
    }
    if !is_due(p) {
        finish_a_stopped_one(p)?;
        // What fails here is done by a later command.
        let _ = finish_the_taking(p);
        return Ok(None);
    }
    let mut no = WhyNot::default();
    let mut answer = held(p, &mut no);
    if let (true, Err(e)) = (no.takeable, &answer) {
        // The taking takes every log, so everything that is wrong is said before it. Where something else has to be done
        // first, that is the reason, and nothing is offered to the human.
        match faults(p) {
            Ok(all) => {
                let (why, texts) = (why_of(e), super::told::in_words(&all));
                let of = [("why", why.as_str()), ("all", &texts)];
                no.faults = all;
                answer = Err(from_key("rebuild.refuse.wrong", &of));
            }
            Err(first) => {
                no.takeable = false;
                answer = Err(first);
            }
        }
    }
    let mut why = WHY_NOT.lock().unwrap_or_else(|e| e.into_inner());
    *why = answer.as_ref().err().map(|e| WhyNot {
        why: why_of(e),
        ..no
    });
    drop(why);
    if matches!(answer, Ok(Some(_))) {
        let _ = finish_the_taking(p);
    }
    answer
}

/// The same from a hook, which has a limit of time. A command has none and does what the hook could not.
pub fn run_in_a_hook(p: &Project) -> R<Option<Done>> {
    let time = match () {
        #[cfg(feature = "test_seam")]
        () if std::env::var_os("BF_TEST_REBUILD_LATE").is_some() => std::time::Duration::ZERO,
        () => IN_A_HOOK,
    };
    let _limit = witness::limit(time);
    run(p)
}

/// The human takes the logs as they stand, while the rebuild says "no" to one of them. Each log that it does not take
/// is sealed anew and says so in a line of its own, as after any other `bf head accept`. Then the state folder is
/// made again. The words wait in the spool until then, and are judged there first.
pub fn take(cx: &Cx, quote: &str) -> R<Value> {
    let p = cx.project();
    let _kept = crate::gitx::remember();
    let key = p.read_key().ok_or_else(|| crate::reader::no_write(p))?;
    let mut p = p.clone();
    p.layout.intent = None;
    p.ensure_state()?;
    // One taking at a time, to its end: a second one with the same words would call itself the first.
    let one = fs::File::create(p.state_dir().join(TAKING_LOCK))?;
    one.lock()?;
    let waiting = crate::turn_spool::unplaced(&p);
    let mut faults = faults(&p)?;
    let turn = super::judge_the_taking(&cx.at(&p), &waiting, quote, &faults)?;
    let spool = waiting[turn as usize - 1]["spool"].clone();
    // A taking that was cut off goes on with the words it began with.
    if !notes_in(&p).iter().any(|n| n["spool"] == spool) {
        super::told::answers(&p, &waiting[turn as usize - 1], &mut faults)?;
    }
    let mut out = json!({"accepted": true});
    let mut before: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    p.ensure_state()?;
    let words = Words { spool, quote };
    let mut is_new = false;
    let taken = seal_the_refused(&p, &key, &words, &mut out, &mut before, &mut is_new);
    let done = taken.and_then(|()| run(&p).map(|_| ()));
    // What the taking left to a sync, or what only shows once the damaged log is whole again.
    let left = done.is_err() && waits_for_a_sync();
    if left {
        out["sync"] = json!(true);
    }
    let Err(e) = done else {
        return Ok(out);
    };
    let _lock = super::raw::workspace(&p, &t("rebuild.lock", &[]))?;
    // Once the state folder rests on the logs they stay as they are, and hold messages that lie nowhere else.
    if left || !is_due(&p) {
        return match out["logs"].is_array() {
            true => Ok(out),
            false => Err(e),
        };
    }
    for (path, bytes) in &before {
        util::atomic_write(path, bytes)?;
    }
    // A note of an earlier try stays: a log may be sealed on its words.
    if is_new {
        let mut notes = notes_in(&p);
        notes.retain(|n| n["spool"] != words.spool);
        write_notes(&p, &notes)?;
    }
    Err(e)
}

/// The words that take the logs.
struct Words<'a> {
    /// The name of their message in the spool, and then in the log.
    spool: Value,
    quote: &'a str,
}

/// What was taken on which words, until the line that rests on them is written: a list of `spool`, `quote` and
/// `logs`, which gives the hash that each log had at the first `bf head accept` with these words.
/// It is written before the first log is sealed, so that a later command finishes a taking that was cut off.
const NOTES: &str = "taking.json";
const TAKING_LOCK: &str = "taking.lock";

fn notes_in(p: &Project) -> Vec<Value> {
    let text = fs::read_to_string(p.state_dir().join(NOTES)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

fn write_notes(p: &Project, notes: &[Value]) -> R<()> {
    let file = p.state_dir().join(NOTES);
    match notes {
        [] => match fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
        _ => Ok(util::atomic_write(
            &file,
            serde_json::to_string(notes)?.as_bytes(),
        )?),
    }
}

/// Write the line that rests on the words, once the state folder is there and the words are in the log of their
/// session. It names the logs that say they were taken on them. With none, nothing was taken and the words stay free.
fn finish_the_taking(p: &Project) -> R<()> {
    if notes_in(p).is_empty() {
        return Ok(());
    }
    stop_here("finish")?;
    let p = Project::discover_workspace(&p.root)?;
    let _lock = super::raw::workspace(&p, &t("rebuild.lock", &[]))?;
    crate::turn_spool::drain_all(&p)?;
    let places = std::iter::once((p.clone(), Place::Workspace));
    let places = places.chain(intents(&p).into_iter().map(|q| (q, Place::Intent)));
    let mut logs = Vec::new();
    for (q, place) in places {
        let events = load_whole(&q, place)?.events;
        logs.push((q, place, events));
    }
    let mut left = notes_in(&p);
    while let Some(note) = left.first() {
        let of = |e: &Value| e["kind"] == "head.accept" && e[super::TAKING] == note["spool"];
        let taken: Vec<String> = logs
            .iter()
            .filter(|(_, _, events)| events.iter().any(|e| of(e) && e["turn"].is_null()))
            .map(|(q, place, _)| layout_name(&p, &place.log_path(q)))
            .collect();
        let mut events = logs.iter().flat_map(|(_, _, events)| events);
        let is_written = events.any(|e| of(e) && !e["turn"].is_null());
        let said = logs.iter().find_map(|(q, place, events)| {
            let said = events.iter().find(|e| e["spool"] == note["spool"])?;
            Some((q, *place, said["seq"].clone()))
        });
        if let Some((q, place, turn)) = said.filter(|_| !is_written && !taken.is_empty()) {
            let line = json!({"turn": turn, "quote": note["quote"], "logs": taken, super::TAKING: note["spool"]});
            super::append_many_at(q, place, vec![("head.accept".to_string(), line)])?;
        }
        stop_here("line")?;
        left.remove(0);
        write_notes(&p, &left)?;
    }
    Ok(())
}

/// Seal each log anew that the rebuild refuses. All of them are looked at first, and nothing is written when one of them
/// is not for the human to take. `before` gets each log as it was,
/// and `is_new` whether this call wrote the note.
fn seal_the_refused(
    p: &Project,
    key: &str,
    words: &Words,
    out: &mut Value,
    before: &mut Vec<(PathBuf, Vec<u8>)>,
    is_new: &mut bool,
) -> R<()> {
    let _lock = super::raw::workspace(p, &t("rebuild.lock", &[]))?;
    // Another command may have taken them while this one waited.
    if !is_due(p) {
        return Err(from_key("rebuild.refuse.nothing", &[]));
    }
    on_the_state_branch(p)?;
    if let witness::Standing::NotFetched(command, push) = witness::standing(p)? {
        return Err(from_key(
            "rebuild.refuse.fetch",
            &[("command", &command), ("push", &push)],
        ));
    }
    let all = std::iter::once((p.clone(), Place::Workspace));
    let all = all.chain(intents(p).into_iter().map(|q| (q, Place::Intent)));
    let (mut here, mut refused, mut problems) = (Vec::new(), Vec::new(), Vec::new());
    // Those that a sync joins are left to it.
    let mut for_a_sync = None;
    let mut sealed = Vec::new();
    for (q, place) in all {
        let mine = |e: &Value| e["kind"] == "head.accept" && e[super::TAKING] == words.spool;
        let events = load_whole(&q, place)?.events;
        let earlier = events.iter().find(|e| mine(e)).cloned();
        match looked_at(&q, place)? {
            Looked::First(e) => return Err(e),
            Looked::Apart(e) => {
                for_a_sync.get_or_insert(e);
            }
            Looked::Wrong(fault) => {
                problems.push(fault.text());
                refused.push((q.clone(), place, fault.text(), fault.loses));
            }
            Looked::Good => {
                if let Some(line) = earlier {
                    problems.push(line["problem"].as_str().unwrap_or("").to_string());
                    sealed.push((q.clone(), place));
                }
            }
        }
        if place == Place::Intent {
            here.push(place_of(&q));
        }
    }
    if let Some((path, cut)) = witness::missing(p, &here)? {
        return Err(no_to(p, &path, &cut));
    }
    if let Some(e) = for_a_sync {
        if refused.is_empty() && sealed.is_empty() {
            return Err(e);
        }
        out["sync"] = json!(true);
    }
    // The same words take only what they were first used for, as it was then: no other log, and none that was taken on
    // them already and changed since.
    let mut named = serde_json::Map::new();
    for (q, place, ..) in &refused {
        let path = place.log_path(q);
        let hash = util::sha256_hex(&fs::read(&path)?);
        named.insert(layout_name(p, &path), json!(hash));
    }
    let mut notes = notes_in(p);
    match notes.iter().find(|n| n["spool"] == words.spool) {
        Some(note) => {
            if let Some((log, _)) = named.iter().find(|(log, hash)| note["logs"][log] != **hash) {
                return Err(from_key("rebuild.refuse.words", &[("log", log)]));
            }
        }
        None if refused.is_empty() => return Err(from_key("rebuild.refuse.nothing", &[])),
        None => {
            notes.push(json!({"spool": words.spool, "quote": words.quote, "logs": named}));
            write_notes(p, &notes)?;
            *is_new = true;
        }
    }
    stop_here("note")?;
    let (mut logs, mut events, mut damaged) = (Vec::new(), 0, 0);
    // Those that an earlier try with the same words sealed before it was cut off.
    for (q, place) in &sealed {
        logs.push(layout_name(p, &place.log_path(q)));
    }
    for (q, place, why, was_told) in refused {
        let path = place.log_path(&q);
        let _held = match place {
            Place::Intent => Some(super::raw::intent_log(&q, &t("rebuild.lock", &[]))?),
            Place::Workspace => None,
        };
        before.push((path.clone(), fs::read(&path)?));
        let taken = super::seal_anew(&q, place, key, &why, &words.spool, was_told)?;
        stop_here("sealed")?;
        logs.push(layout_name(p, &path));
        events += taken.events;
        damaged += taken.damaged.len();
        if place == Place::Workspace {
            out["hooks_ended"] = json!(taken.ended);
            out["rules_taken"] = json!(taken.rules);
        }
    }
    out["logs"] = json!(logs);
    out["events"] = json!(events);
    out["problems"] = json!(problems);
    out[super::DAMAGED] = json!(damaged);
    Ok(())
}

fn place_of(q: &Project) -> (String, String) {
    (q.space().to_string(), q.intent().to_string())
}

fn mark_of(p: &Project) -> Option<Value> {
    let text = fs::read_to_string(p.state_dir().join(REBUILT)).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_mark(p: &Project, mark: &Value) -> R<()> {
    util::atomic_write(&p.state_dir().join(REBUILT), mark.to_string().as_bytes())?;
    Ok(())
}

/// A rebuild that was stopped after it wrote the heads left the last copies undone.
fn finish_a_stopped_one(p: &Project) -> R<()> {
    let is_open = |p: &Project| mark_of(p).filter(|m| m[OPEN] == true);
    if is_open(p).is_none() {
        return Ok(());
    }
    let _lock = super::raw::workspace(p, &t("rebuild.lock", &[]))?;
    match is_open(p) {
        Some(mark) => finish(p, &super::takein::all_lines(p)?, mark),
        None => Ok(()),
    }
}

/// The steps that need a machine that is no reader any more: the duties and the guard's table, from the settings as
/// the accepted texts say them.
fn finish(p: &Project, lines: &Lines, mut mark: Value) -> R<()> {
    let mut p = p.clone();
    p.reload_policy()?;
    copies::write(&p, lines, lines, &[Copy::Duties])?;
    p.write_guard()?;
    if let Some(m) = mark.as_object_mut() {
        m.remove(OPEN);
    }
    write_mark(&p, &mark)
}

fn why_of(e: &Fail) -> String {
    match e {
        Fail::Refused(r) => r.because.clone(),
        other => other.to_string(),
    }
}

/// What is wrong with each log that a taking would take now (`told::faults`). A "no" when something else comes first: the
/// clone is behind the remote, or a commit brings a log back.
pub(super) fn faults(p: &Project) -> R<Vec<Fault>> {
    if let Some(command) = witness::behind(p)? {
        return Err(from_key("rebuild.refuse.behind", &[("command", &command)]));
    }
    let all = std::iter::once((p.clone(), Place::Workspace));
    let all = all.chain(intents(p).into_iter().map(|q| (q, Place::Intent)));
    let (mut out, mut here) = (Vec::new(), Vec::new());
    for (q, place) in all {
        if place == Place::Intent {
            here.push(place_of(&q));
        }
        match looked_at(&q, place)? {
            Looked::Wrong(fault) => out.push(*fault),
            Looked::First(e) => return Err(e),
            Looked::Apart(_) | Looked::Good => {}
        }
    }
    if let Some((path, cut)) = witness::missing(p, &here)? {
        return Err(no_to(p, &path, &cut));
    }
    Ok(out)
}

/// What a taking finds in one log.
enum Looked {
    Good,
    /// The human may take it.
    Wrong(Box<Fault>),
    /// A sync joins it.
    Apart(Fail),
    /// This comes before any taking.
    First(Fail),
}

fn looked_at(q: &Project, place: Place) -> R<Looked> {
    let (mut asked, mut no) = (Asked::default(), WhyNot::default());
    let answer = checked(q, place, &mut asked, &mut no).err();
    no.takeable |= asked.apart.is_some() && asked.taken_before;
    let is_apart = answer.is_none();
    let Some(e) = answer.or(asked.apart) else {
        return Ok(Looked::Good);
    };
    Ok(match (no.takeable, is_apart) {
        (true, _) => {
            let events = load_whole(q, place)?.events;
            let fault = Fault::new(q, place, &events, asked.problems)?;
            Looked::Wrong(Box::new(fault))
        }
        (false, true) => Looked::Apart(e),
        (false, false) => Looked::First(e),
    })
}

/// The good lines that go with a taking, in words.
pub(super) fn lost_in_words(p: &Project, place: Place, lost: &[witness::LeftOut]) -> String {
    let log = layout_name(p, &place.log_path(p));
    let n: usize = lost.iter().map(|l| l.lines.len()).sum();
    let all: Vec<_> = lost.iter().map(|l| (log.clone(), l.clone())).collect();
    let lines = each_named(all.iter()).join("; ");
    let of = [("n", n.to_string()), ("log", log), ("lines", lines)];
    let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
    t("rebuild.taken.given_up", &of)
}

fn held(p: &Project, no: &mut WhyNot) -> R<Option<Done>> {
    let _lock = super::raw::workspace(p, &t("rebuild.lock", &[]))?;
    // Another command may have done it while this one waited.
    if !is_due(p) {
        return Ok(None);
    }
    // Everything is read and checked before the first file is written.
    on_the_state_branch(p)?;
    if let witness::Standing::NotFetched(command, push) = witness::standing(p)? {
        return Err(from_key(
            "rebuild.refuse.fetch",
            &[("command", &command), ("push", &push)],
        ));
    }
    let mut asked = Asked::default();
    let workspace = checked(p, Place::Workspace, &mut asked, no)?;
    let mut lines = Lines::default();
    let mut heads: Vec<(Project, Head)> = Vec::new();
    for q in intents(p) {
        let log = checked(&q, Place::Intent, &mut asked, no)?;
        let was = read_head_at(&q, Place::Intent).unwrap_or_else(|| fresh_head(&q));
        heads.push((q.clone(), head_on(&log, was)));
        lines.intents.push((q, log.events));
    }
    let here: Vec<(String, String)> = heads
        .iter()
        .map(|(q, _)| (q.space().to_string(), q.intent().to_string()))
        .collect();
    if let Some((path, cut)) = witness::missing(p, &here)? {
        return Err(no_to(p, &path, &cut));
    }
    let gone = logs_that_are_gone(p, &workspace.events, &here)?;
    // Only when a sync is all that is left to do.
    if let Some(e) = asked.apart {
        no.apart = true;
        no.takeable = asked.taken_before;
        return Err(e);
    }
    let head = head_on(&workspace, Head::default());
    lines.workspace = workspace.events;
    let before = Before::of(p);
    let mark = json!({FROM: asked.from, OPEN: true, LEFT_OUT: left_out(&asked.left_out),
        GONE: gone.join(", ")});
    let confirmed = witness::any_to_ask(p)? && !asked.nothing;
    let written = write(p, &lines, &heads, &head, mark, confirmed);
    if written.is_err() {
        before.put_back();
    }
    written.map(Some)
}

/// The "no" when the configuration names another state branch than the newest sealed line about it. The history of the
/// branch is the witness of the logs, so who can name another one can name one where they were always short.
fn on_the_state_branch(p: &Project) -> R<()> {
    let now = p.config.state_branch.trim();
    match witness::recorded_branch(p)?.as_deref() {
        Some(sealed) if sealed != now => {
            let top = crate::remote::shown_dir(&p.root);
            let key = match now {
                "" => "rebuild.refuse.branch_unnamed",
                _ => "rebuild.refuse.branch",
            };
            use crate::remote::shown_name;
            let remote = shown_name(&witness::remote_name(p));
            // A name that git does not take as one is in no command.
            if !now.is_empty() && !witness::is_branch_name(p, now) {
                let of = [("name", now), ("sealed", sealed)];
                return Err(from_key("rebuild.refuse.branch_name", &of));
            }
            // The way back leaves this branch, and what was committed on it stays there.
            let way = crate::remote::leave::to(p, sealed, false)?;
            let left = way.at_the_end();
            let of = [
                ("left", left.as_str()),
                ("switch", &way.command),
                ("sealed", sealed),
                ("now", now),
                ("sealed_shown", &shown_name(sealed)),
                ("now_shown", &shown_name(now)),
                ("top", top.as_str()),
                ("remote", &remote),
            ];
            Err(from_key(key, &of))
        }
        _ => Ok(()),
    }
}

/// The intents whose log is not here and in no version that the clone holds, although a sealed line of the workspace log
/// rests on it: a message in it, or how many lines it had. In a shallow clone that is a "no", because the rest of the
/// history can hold it. Otherwise nothing brings it back, and they are named.
fn logs_that_are_gone(
    p: &Project,
    workspace: &[Value],
    here: &[(String, String)],
) -> R<Vec<String>> {
    let is_of = |e: &Value, s: &str, i: &str| {
        let named = e["log"].as_str() == Some(&format!("{s}/{i}"))
            && (e["turn"].as_u64().is_some() || e["message"].as_u64().is_some());
        let counted = e["space"] == s && e["intent"] == i;
        named || (counted && e[super::INTENT_LINES].as_u64().is_some_and(|n| n > 0))
    };
    let made = workspace.iter().filter(|e| e["kind"] == "intent.created");
    let made = made.filter_map(|e| Some((e["space"].as_str()?, e["intent"].as_str()?)));
    let mut gone: Vec<String> = Vec::new();
    for (s, i) in made {
        let is_here = here.iter().any(|(space, intent)| space == s && intent == i);
        let name = format!("{s}/{i}");
        if !is_here && !gone.contains(&name) && workspace.iter().any(|e| is_of(e, s, i)) {
            // A log that lies here in another form is for the checks before this one.
            let q = p.clone().with_intent(s, i);
            let lies_here = q.is_ok_and(|q| holds_a_line(&Place::Intent.log_path(&q)));
            gone.extend((!lies_here).then_some(name));
        }
    }
    if let (false, witness::Reach::From(commit)) = (gone.is_empty(), witness::reach(p)) {
        let top = crate::remote::shown_dir(&p.root);
        let names = gone.join(", ");
        let of = [
            ("intents", names.as_str()),
            ("commit", commit.as_str()),
            ("top", top.as_str()),
        ];
        return Err(from_key("rebuild.refuse.shallow", &of));
    }
    Ok(gone)
}

/// What the witness said of the logs so far.
#[derive(Default)]
struct Asked {
    /// The first log that has lines of its own beside those of the remote.
    apart: Option<Fail>,
    from: Option<String>,
    /// Whether the clone could give no version at all of one of them.
    nothing: bool,
    /// Whether an engine of before took such a log for the human.
    taken_before: bool,
    /// The lines of older versions that say nothing, each with its log.
    left_out: Vec<(String, witness::LeftOut)>,
    /// What is wrong with the logs, in words for the human.
    problems: Vec<String>,
}

fn write(
    p: &Project,
    lines: &Lines,
    heads: &[(Project, Head)],
    workspace: &Head,
    mut mark: Value,
    confirmed: bool,
) -> R<Done> {
    p.ensure_state()?;
    let done = Done {
        commit: witness::commit_here(p).unwrap_or_default(),
        confirmed,
        left_out: mark[LEFT_OUT].as_str().unwrap_or("").to_string(),
        gone: mark[GONE].as_str().unwrap_or("").to_string(),
    };
    mark["at"] = json!(util::now());
    mark["commit"] = json!(done.commit);
    // A lasting machine that lost its heads alone may still hold a table of before that no line speaks of.
    let old_table = crate::around::hooktable::path(&p.state_dir()).exists();
    mark[super::hooklog::OLD_TABLE] = json!(old_table);
    write_mark(p, &mark)?;
    crate::store::programs::note(p)?;
    for (q, head) in heads {
        write_head_at(q, Place::Intent, head)?;
    }
    let most: Vec<Copy> = copies::ALL
        .iter()
        .copied()
        .filter(|c| *c != Copy::Duties)
        .collect();
    copies::write(p, lines, lines, &most)?;
    let repos = repos_now(p);
    super::write_note_accepted(p, &BTreeMap::new(), &repos)?;
    // The messages that waited get their place before anything counts this machine as one that writes.
    crate::turn_spool::place_waiting(p)?;
    stop_here("before")?;
    if !lines.workspace.is_empty() {
        write_head_at(p, Place::Workspace, workspace)?;
    }
    stop_here("after")?;
    finish(p, lines, mark)?;
    Ok(done)
}

/// A test ends the rebuild here: `BF_TEST_REBUILD_STOPS` names the place, and with `kill` the process ends too.
fn stop_here(_place: &str) -> R<()> {
    #[cfg(feature = "test_seam")]
    match std::env::var("BF_TEST_REBUILD_STOPS").as_deref() {
        Ok(at) if at == _place => return Err(crate::refusal::err("test")),
        Ok(at) if at.strip_prefix("kill ") == Some(_place) => std::process::exit(9),
        _ => {}
    }
    Ok(())
}

/// A log with every seal checked and held to the witness, or a "no" that names it.
fn checked(p: &Project, place: Place, asked: &mut Asked, no: &mut WhyNot) -> R<Log> {
    let mut log = load_whole(p, place)?;
    let path = place.log_path(p);
    let shown = layout_name(p, &path);
    // That there is no head is what the rebuild is for. One that is still there holds.
    if read_head_at(p, place).is_none() {
        log.head_error = None;
    }
    if log.chain_error.is_some() && !super::any_line_holds(p, &log.events) {
        let state = p.state_dir().to_string_lossy().into_owned();
        let of = [("log", shown.as_str()), ("state", state.as_str())];
        return Err(from_key("rebuild.refuse.key", &of));
    }
    if let Some(why) = log.chain_error.as_ref().or(log.head_error.as_ref()) {
        // A version from before the bad place would only take lines away.
        let past = match log.chain_error.is_some() {
            true => super::good_lines(p, &log.events),
            false => log.events.len(),
        };
        let is_good = |text: &str| {
            let v = super::log_from_bytes_with(p, place, text.as_bytes(), None);
            v.chain_ok && v.events.len() > past
        };
        let good = witness::good_version(p, place, is_good)?;
        asked.problems.push(why.clone());
        let Some((commit, command, there)) = good else {
            no.takeable = true;
            let n = witness::LOOKED_AT.to_string();
            // What the history holds beside it goes with the taking too.
            let cut = witness::check(p, place, &log.events)?.cut;
            // A version with every line that is here, the bad ones too, and more: it comes back before anything is taken.
            if let Some(cut) = cut.as_ref().filter(|c| c.how == witness::How::Cut) {
                no.takeable = false;
                return Err(no_to(p, &shown, cut));
            }
            if let Some(cut) = cut.filter(|c| c.how == witness::How::Beside && c.more > 0) {
                let more = cut.more.to_string();
                let lines = given_up(&shown, &cut);
                let of = [
                    ("log", shown.as_str()),
                    ("why", why),
                    ("n", &n),
                    ("more", &more),
                    ("lines", &lines),
                    ("command", &cut.command),
                ];
                return Err(from_key("rebuild.refuse.bad_beside", &of));
            }
            let of = [("log", shown.as_str()), ("why", why), ("n", &n)];
            return Err(from_key("rebuild.refuse.bad", &of));
        };
        let there: std::collections::BTreeSet<&str> = there.lines().collect();
        let mine = String::from_utf8_lossy(&fs::read(&path)?).into_owned();
        let only_here = mine.lines().filter(|l| !there.contains(l)).count();
        let only_here = only_here.to_string();
        let of = [
            ("n", only_here.as_str()),
            ("log", shown.as_str()),
            ("why", why.as_str()),
            ("commit", commit.as_str()),
            ("command", command.as_str()),
        ];
        return Err(from_key("rebuild.refuse.seal", &of));
    }
    let found = witness::check(p, place, &log.events)?;
    asked.from = asked.from.take().or(found.from);
    let of_this = found.left_out.into_iter().map(|l| (shown.clone(), l));
    asked.left_out.extend(of_this);
    asked.nothing |= found.versions > 0 && found.compared == 0;
    match found.cut {
        Some(cut) if cut.how == witness::How::Apart => {
            // An older engine took this log for the human and did not say which one it replaced. No sync joins the two.
            let taken = |e: &Value| {
                e["kind"] == "head.accept"
                    && e[super::REPLACED].is_null()
                    && e[super::TAKING].is_null()
            };
            let n = cut.more.to_string();
            let of = [("commit", cut.commit.as_str()), ("n", &n), ("log", &shown)];
            asked.problems.push(t("rebuild.taken.apart", &of));
            asked.taken_before |= log.events.iter().any(taken);
            asked.apart.get_or_insert(no_to(p, &shown, &cut));
        }
        Some(cut) => {
            if cut.how == witness::How::Beside {
                no.takeable = true;
                // The lines that go are named with the fault.
                if cut.more == 0 {
                    let of = [("commit", cut.commit.as_str()), ("log", &shown)];
                    asked.problems.push(t("rebuild.taken.order", &of));
                }
            }
            return Err(no_to(p, &shown, &cut));
        }
        None => {}
    }
    Ok(log)
}

/// The "no" to a log that is not what the remote's history says it was.
fn no_to(p: &Project, log: &str, cut: &witness::Cut) -> Fail {
    // A clone that is only behind the remote gets the one command that brings all of it.
    if let Ok(Some(command)) = witness::behind(p) {
        return from_key("rebuild.refuse.behind", &[("command", &command)]);
    }
    let key = match cut.how {
        witness::How::Cut => "rebuild.refuse.cut",
        witness::How::Moved => "rebuild.refuse.moved",
        witness::How::Apart => "rebuild.refuse.apart",
        witness::How::Other => "rebuild.refuse.other",
        witness::How::Beside if cut.more == 0 => "rebuild.refuse.order",
        witness::How::Beside => "rebuild.refuse.beside",
    };
    let n = cut.more.to_string();
    let lines = given_up(log, cut);
    let of = [
        ("n", n.as_str()),
        ("lines", &lines),
        ("log", log),
        ("commit", cut.commit.as_str()),
        ("command", cut.command.as_str()),
    ];
    from_key(key, &of)
}

fn layout_name(p: &Project, path: &Path) -> String {
    let below = path.strip_prefix(&p.root).unwrap_or(path);
    below.to_string_lossy().into_owned()
}

/// Where the main branch of each repository stands now.
fn repos_now(p: &Project) -> BTreeMap<String, RepoHead> {
    let mut out = BTreeMap::new();
    for r in &p.repos {
        let commit = crate::gitx::branch_exists(&r.path, &r.configured)
            .then(|| crate::gitx::must(&r.path, &["rev-parse", &r.configured]).ok())
            .flatten();
        let head = RepoHead {
            branch: Some(r.configured.clone()),
            commit,
            by: None,
        };
        out.insert(r.name.clone(), head);
    }
    out
}

/// The head of an intent that this machine sees for the first time: what it knows of the main branches.
pub(super) fn fresh_head(p: &Project) -> Head {
    Head {
        repos: repos_now(p),
        ..Head::default()
    }
}

/// The files that a rebuild may write, as they were before it.
struct Before {
    state: PathBuf,
    files: Vec<(PathBuf, Vec<u8>)>,
    guard: (PathBuf, Option<Vec<u8>>),
}

fn below(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(k) if k.is_dir() => below(&e.path(), out),
            Ok(k) if k.is_file() => out.push(e.path()),
            _ => {}
        }
    }
}

impl Before {
    fn of(p: &Project) -> Before {
        let state = p.state_dir();
        let mut paths = Vec::new();
        below(&state, &mut paths);
        paths.retain(|path| !Before::is_a_message(&state, path));
        let kept = |path: PathBuf| fs::read(&path).ok().map(|bytes| (path, bytes));
        Before {
            files: paths.into_iter().filter_map(kept).collect(),
            state,
            guard: (p.guard_path(), fs::read(p.guard_path()).ok()),
        }
    }

    /// What the human said meanwhile lies in the spool, and stays there.
    fn is_a_message(state: &Path, path: &Path) -> bool {
        path.starts_with(state.join(crate::turn_spool::FOLDER))
    }

    fn put_back(&self) {
        let mut now = Vec::new();
        below(&self.state, &mut now);
        for path in now {
            // A lock file says nothing, and another command may hold it.
            let lock = path.extension().is_some_and(|x| x == "lock");
            let kept = lock || Before::is_a_message(&self.state, &path);
            if !kept && !self.files.iter().any(|(f, _)| *f == path) {
                let _ = fs::remove_file(&path);
            }
        }
        for (path, bytes) in &self.files {
            if fs::read(path).ok().as_ref() != Some(bytes) {
                let _ = util::atomic_write(path, bytes);
            }
        }
        let _ = match &self.guard {
            (path, Some(bytes)) => util::atomic_write(path, bytes),
            (path, None) => fs::remove_file(path),
        };
    }
}

/// A new key was made for a project whose logs another key sealed. There is nothing to rebuild from: the logs are
/// refused until the human takes them as they stand (`bf head accept`).
pub fn not_after_a_new_key(p: &Project) -> R<()> {
    if is_due(p) {
        write_head_at(p, Place::Workspace, &Head::default())?;
        for q in intents(p) {
            if super::read_head(&q).is_none() {
                write_head_at(&q, Place::Intent, &fresh_head(&q))?;
            }
        }
    }
    let mut logs = vec![(p.clone(), Place::Workspace)];
    logs.extend(intents(p).into_iter().map(|q| (q, Place::Intent)));
    super::before_the_key::note(&logs)?;
    // The command says that the human takes the logs from here, and it is told to the session that reads this.
    let session = crate::session::current();
    let ctx = crate::session::Ctx::resolve_for(Some(&p.root), None, None, session);
    let all = intents(p);
    let own = ctx.ok().and_then(|c| Some((c.space, c.intent?)));
    // Where nothing says which intent the session works on, a single one is it.
    let own = own.or_else(|| (all.len() == 1).then(|| place_of(&all[0])));
    let (mut here, mut others) = (p.clone(), Vec::new());
    here.layout.intent = None;
    for q in all {
        match own.as_ref() == Some(&place_of(&q)) {
            true => here = q,
            false => others.push(layout_name(p, &Place::Intent.log_path(&q))),
        }
    }
    super::told::say_of(&here, &others)
}

/// The lines of the doctor on a machine whose state folder was rebuilt: when, how far the witness reaches, and what
/// the log could not say.
pub fn doctor_lines(p: &Project) -> Vec<String> {
    let Some(mark) = mark_of(p) else {
        return Vec::new();
    };
    let of = |k: &str| mark[k].as_str().unwrap_or("").to_string();
    let mut out = vec![t(
        "rebuild.doctor.when",
        &[("at", &of("at")), ("commit", &of("commit"))],
    )];
    match witness::reach(p) {
        witness::Reach::Whole => {}
        witness::Reach::From(commit) => {
            out.push(t("rebuild.doctor.witness.from", &[("commit", &commit)]))
        }
        witness::Reach::Nothing => out.push(t("rebuild.doctor.witness.none", &[])),
    }
    if !of(FROM).is_empty() {
        let key = "rebuild.doctor.witness.partial";
        out.push(t(key, &[("commit", &of(FROM))]));
    }
    if !of(LEFT_OUT).is_empty() {
        out.push(t("rebuild.doctor.left_out", &[("lines", &of(LEFT_OUT))]));
    }
    if !of(GONE).is_empty() {
        out.push(t("rebuild.done.gone", &[("intents", &of(GONE))]));
    }
    out.push(t("rebuild.doctor.unknown", &[]));
    out
}

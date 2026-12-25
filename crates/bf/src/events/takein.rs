//! Lines that came from elsewhere. After a sync or a plain `git pull` a log may hold more lines than its head in the
//! state folder says. The next command takes them in: it checks their seals, moves the head and brings the quick
//! copies up to date.
//!
//! A log is taken in only when it was made longer: the line at the head's count still carries the head's seal. One
//! that was replaced, or that holds a line with a bad seal, is left as it is, and every act that rests on it says "no"
//! with its name (`refuse_unsound`).

use super::copies::{self, Lines};
use super::kinds::Copy;
use super::{load_whole, read_head_at, write_head_at, Head, Log, Place};
use crate::hook::shape::{of_log, Shape};
use crate::refusal::R;
use crate::store::{layout, Project};
use crate::strings::t;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

/// The seal of the last whole line of a log, read from its end, or none when it holds no line.
fn last_seal(log: &Path) -> Option<String> {
    let line = crate::hook::shape::last_line(log)?;
    let v: Value = serde_json::from_str(&line).ok()?;
    Some(v["h"].as_str()?.to_string())
}

/// Whether the log may hold a line that its head does not count. It reads the last line and the head only.
fn may_be_longer(p: &Project, place: Place) -> bool {
    let Some(seal) = last_seal(&place.log_path(p)) else {
        return false;
    };
    read_head_at(p, place).is_none_or(|h| h.last_hash != seal)
}

/// The intents of the one flow that hold a log, each as a project of its own.
pub(crate) fn intents(p: &Project) -> Vec<Project> {
    layout::intents_of(&p.root)
        .into_iter()
        .filter_map(|(space, intent)| p.clone().with_intent(&space, &intent).ok())
        .filter(|q| of_log(&q.log_path()) == Shape::Light)
        .collect()
}

/// The head that stands on the last line of a log. Its last line counts as one that may change the guard's table.
pub(crate) fn head_on(log: &Log, was: Head) -> Head {
    let count = log.events.len() as u64;
    Head {
        count,
        last_hash: log.last_hash.clone(),
        input_seq: Some(count),
        input_hash: Some(log.last_hash.clone()),
        ..was
    }
}

pub(crate) fn sound(log: &Log) -> bool {
    log.chain_ok && log.head_error.is_none()
}

/// How many lines were taken in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    pub lines: usize,
}

/// Take in what came from elsewhere. It costs a look at the last line of each log when nothing did.
pub fn run(p: &Project) -> R<Taken> {
    if crate::reader::is_reader(p) {
        return Ok(Taken::default());
    }
    let changed: Vec<Project> = intents(p)
        .into_iter()
        .filter(|q| may_be_longer(q, Place::Intent))
        .collect();
    if changed.is_empty() && !may_be_longer(p, Place::Workspace) {
        return Ok(Taken::default());
    }
    let lock = super::raw::workspace(p, &t("rebuild.takein.lock", &[]))?;
    let workspace = load_whole(p, Place::Workspace)?;
    if !sound(&workspace) {
        return Ok(Taken::default());
    }
    let seen = |q: &Project, place: Place| read_head_at(q, place).map_or(0, |h| h.count as usize);
    let mut new = Lines {
        workspace: workspace.events[seen(p, Place::Workspace)..].to_vec(),
        ..Lines::default()
    };
    let mut expected = expected_in(p);
    expected.extend(created_in(&new.workspace));
    // The locks of the logs are held until their heads stand on the lines that were read.
    let mut heads: Vec<(&Project, Head, crate::lock::EngineLock)> = Vec::new();
    for q in &changed {
        let held = super::raw::intent_log(q, &t("rebuild.takein.lock", &[]))?;
        let mut log = load_whole(q, Place::Intent)?;
        // An intent that another machine made has no head here yet. Its log is held to what the remote holds. One
        // that this machine knew and whose head is gone may have been cut, and is not taken in.
        if read_head_at(q, Place::Intent).is_none()
            && expected.contains(&name_of(q))
            && crate::remote::witness::check(q, Place::Intent, &log.events)?
                .cut
                .is_none()
        {
            log.head_error = None;
        }
        if !sound(&log) {
            continue;
        }
        new.intents
            .push((q.clone(), log.events[seen(q, Place::Intent)..].to_vec()));
        let was =
            read_head_at(q, Place::Intent).unwrap_or_else(|| crate::project::head::fresh_head(q));
        heads.push((q, head_on(&log, was), held));
    }
    let taken = Taken {
        lines: new.workspace.len() + new.intents.iter().map(|(_, e)| e.len()).sum::<usize>(),
    };
    if taken.lines == 0 {
        return Ok(taken);
    }
    expected.retain(|name| !heads.iter().any(|(q, _, _)| name_of(q) == *name));
    let has_head = |name: &String| {
        let q = name
            .split_once('/')
            .map(|(s, i)| p.clone().with_intent(s, i));
        q.is_some_and(|q| q.is_ok_and(|q| read_head_at(&q, Place::Intent).is_some()))
    };
    expected.retain(|name| !has_head(name));
    expect(p, &expected)?;
    let which: Vec<Copy> = new.copies().into_iter().collect();
    copies::write(p, &lines_with(p, &workspace)?, &new, &which)?;
    // The heads go last: a command cut off before them takes the same lines in again.
    for (q, head, _) in &heads {
        write_head_at(q, Place::Intent, head)?;
    }
    drop(heads);
    let was = read_head_at(p, Place::Workspace).unwrap_or_default();
    write_head_at(p, Place::Workspace, &head_on(&workspace, was))?;
    drop(lock);
    write_guard(p)?;
    Ok(taken)
}

/// The guard's table, from the settings as the accepted texts say them now. A running session hears from the same
/// copy that the rules changed.
fn write_guard(p: &Project) -> R<()> {
    crate::rulefiles::quick::fresh(p)?;
    let mut p = p.clone();
    p.reload_policy()?;
    p.write_guard()
}

/// The intents that another machine made and whose logs are not taken in yet, as `space/intent`. Without this list
/// one whose log had a fault when its first line came would look like one that lost its head.
const EXPECTED: &str = "intents.expected.json";

fn name_of(q: &Project) -> String {
    format!("{}/{}", q.space(), q.intent())
}

fn created_in(workspace: &[Value]) -> BTreeSet<String> {
    let made = workspace.iter().filter(|e| e["kind"] == "intent.created");
    let of = |e: &Value, k: &str| e[k].as_str().unwrap_or("").to_string();
    made.map(|e| format!("{}/{}", of(e, "space"), of(e, "intent")))
        .collect()
}

fn expected_in(p: &Project) -> BTreeSet<String> {
    let text = std::fs::read_to_string(p.state_dir().join(EXPECTED)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

fn expect(p: &Project, names: &BTreeSet<String>) -> R<()> {
    if *names != expected_in(p) {
        let text = serde_json::to_string(names)?;
        crate::util::atomic_write(&p.state_dir().join(EXPECTED), text.as_bytes())?;
    }
    Ok(())
}

/// The lines of every log.
pub(crate) fn all_lines(p: &Project) -> R<Lines> {
    lines_with(p, &load_whole(p, Place::Workspace)?)
}

/// The lines of the workspace log as read, and of every intent's log that verifies.
fn lines_with(p: &Project, workspace: &Log) -> R<Lines> {
    let mut all = Lines {
        workspace: workspace.events.clone(),
        ..Lines::default()
    };
    for q in intents(p) {
        let log = load_whole(&q, Place::Intent)?;
        if sound(&log) {
            all.intents.push((q, log.events));
        }
    }
    Ok(all)
}

/// The same from the logs as they lie here.
pub(crate) fn is_filed_in(p: &Project, run: &str, at: u64) -> bool {
    all_lines(p).is_ok_and(|lines| copies::is_filed(&lines, run, at))
}

//! A log that the human took as it stood (`bf head accept`). It no longer begins with what it held before, and a sealed
//! line of it says so. The sync carries such a log in place of the older one, here and on every other machine.

use super::join::{common, lines};
use super::Factory;
use crate::events;
use crate::log::place::log_at;
use crate::refusal::R;
use serde_json::Value;
use std::collections::BTreeSet;

/// What the line of one taking says of the log it replaced.
struct Word {
    /// The last seal of that log.
    seal: String,
    /// The commit of the remote's state branch whose lines the machine had then, or those of all branches that it asked.
    at: Vec<String>,
}

/// The takings that the log at `path` holds in `now` and not in `was`. A line that this project's key did not seal says
/// nothing. A machine without the key cannot tell, so there each counts, as every other new line does.
fn words(f: &Factory, path: &str, was: &[&str], now: &[&str]) -> Vec<Word> {
    let old: BTreeSet<&str> = was.iter().copied().collect();
    let new = |l: &&&str| l.contains("\"head.accept\"") && !old.contains(**l);
    let found: Vec<&str> = now.iter().filter(new).copied().collect();
    let Some((p, place)) = log_at(f, path).filter(|_| !found.is_empty()) else {
        return Vec::new();
    };
    let text = found.join("\n");
    let plain = |l: &&str| (serde_json::from_str(l).unwrap_or_default(), true);
    let read: Vec<(Value, bool)> =
        events::seals_of(&p, place, &text).unwrap_or_else(|| found.iter().map(plain).collect());
    let good = read
        .iter()
        .filter(|(e, good)| *good && e["kind"] == "head.accept");
    let of = |e: &Value, k: &str| e[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
    good.filter_map(|(e, _)| {
        Some(Word {
            seal: of(e, events::REPLACED)?,
            at: events::commits_named(e),
        })
    })
    .collect()
}

/// Whether `now` lacks something of `was` and holds a taking that `was` does not.
fn names_another(f: &Factory, path: &str, was: &[&str], now: &[&str]) -> Vec<Word> {
    match common(was, now) < was.len() {
        true => words(f, path, was, now),
        false => Vec::new(),
    }
}

/// Whether `now` holds any such taking, so that each of its lines has to be looked at.
pub(super) fn any(f: &Factory, path: &str, was: Option<&str>, now: Option<&str>) -> bool {
    !names_another(f, path, &lines(was), &lines(now)).is_empty()
}

/// Whether a taking leads from one text of a log to another.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Leads,
    Not,
    /// This clone lacks a commit that a taking names.
    Unknown,
}

/// The takings of `now` are followed back to `was`. The log that one of them replaced may itself be one that the human
/// took, and the line of that taking may be gone since.
fn way(f: &Factory, path: &str, was: &[&str], now: &[&str], seen: &mut BTreeSet<String>) -> R<Way> {
    let words = names_another(f, path, was, now);
    let last: Value = was
        .last()
        .and_then(|l| serde_json::from_str(l).ok())
        .unwrap_or_default();
    if words.iter().any(|w| last["h"].as_str() == Some(&*w.seal)) {
        return Ok(Way::Leads);
    }
    let mut way_there = Way::Not;
    for commit in words.iter().flat_map(|w| &w.at) {
        if !seen.insert(commit.clone()) {
            continue;
        }
        if f.commit_of(commit)?.is_none() {
            way_there = Way::Unknown;
            continue;
        }
        let then = f.blob(commit, path)?;
        let then = lines(then.as_deref());
        if common(was, &then) == was.len() {
            return Ok(Way::Leads);
        }
        match way(f, path, was, &then, seen)? {
            Way::Leads => return Ok(Way::Leads),
            Way::Unknown => way_there = Way::Unknown,
            Way::Not => {}
        }
    }
    Ok(way_there)
}

/// Whether the human took the log at `path` as `now` has it in the place of `was`. A later taking seals the lines of an
/// older one anew, so an older text of the log may hold a taking that looks new. One counts only when the log that it
/// replaced was `was`, or held all of it: it ended with the same line, or the remote's log of then begins with `was`,
/// or it was taken in the place of such a one.
pub(super) fn since(f: &Factory, path: &str, was: Option<&str>, now: Option<&str>) -> R<bool> {
    let found = way(f, path, &lines(was), &lines(now), &mut BTreeSet::new())?;
    Ok(found == Way::Leads)
}

/// Whether only the older history could tell that, and this clone is shallow and lacks it.
pub(super) fn needs_history(
    f: &Factory,
    path: &str,
    was: Option<&str>,
    now: Option<&str>,
) -> R<bool> {
    let found = way(f, path, &lines(was), &lines(now), &mut BTreeSet::new())?;
    Ok(found == Way::Unknown && f.must(&["rev-parse", "--is-shallow-repository"])? == "true")
}

/// The same for the file here, `now`, and the last commit, `was`. That commit may hold lines that never reached the
/// remote, so no taking names them. The head in the state folder says that the file is the log this machine holds.
pub(super) fn here(f: &Factory, path: &str, was: Option<&str>, now: Option<&str>) -> R<bool> {
    let (old, new) = (lines(was), lines(now));
    if names_another(f, path, &old, &new).is_empty() {
        return Ok(false);
    }
    let Some(head) = log_at(f, path).and_then(|(p, place)| events::read_head_at(&p, place)) else {
        return since(f, path, was, now);
    };
    let at = (head.count as usize).checked_sub(1);
    let line: Value = at
        .and_then(|at| serde_json::from_str(new.get(at)?).ok())
        .unwrap_or_default();
    Ok(line["h"].as_str() == Some(&*head.last_hash))
}

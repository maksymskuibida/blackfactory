//! The logs that the history holds and that are not here.

use super::asked::{logs_in_history, Asked};
use super::commands::{restore, short};
use super::lines::line_of;
use super::look::in_time;
use super::{Cut, How};
use crate::events;
use crate::events::Place;
use crate::log::place::log_at;
use crate::project::factory::Factory;
use crate::refusal::{from_key, R};
use crate::store::shape::Shape;
use crate::store::Project;
use serde_json::Value;
use std::fs;

/// The logs of the one flow in the remote's state branch that are not here as such: each with the commit and the
/// command that bring it back. `here` are the intents whose logs were read.
pub fn missing(p: &Project, here: &[(String, String)]) -> R<Option<(String, Cut)>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(None);
    };
    let asked = Asked::of(&f)?;
    let below = format!("{}factory", f.prefix);
    let Some(of) = asked.state.clone() else {
        return missing_in_history(&f, &asked.settled(), &below, here);
    };
    let list = [
        "ls-tree",
        "-r",
        "-z",
        "--name-only",
        "--full-tree",
        &of,
        "--",
        &below,
    ];
    for path in f.list(&list)? {
        let Some((q, place)) = log_at(&f, &path) else {
            continue;
        };
        let known = match place {
            Place::Workspace => fs::metadata(q.workspace_log_path()).is_ok_and(|m| m.len() > 0),
            Place::Intent => here.iter().any(|(s, i)| s == q.space() && i == q.intent()),
        };
        if known {
            continue;
        }
        // A clone without old contents may lack it. A log that is not here counts as missing then too.
        let there = f.blob(&of, &path)?;
        let is_known = there.is_some();
        let there = there.unwrap_or_default();
        let first: Value =
            serde_json::from_str(there.lines().find(|l| !l.trim().is_empty()).unwrap_or(""))
                .unwrap_or_default();
        if !is_known && place.log_path(&q).exists() {
            continue;
        }
        // The log of a run of the old flow is not rebuilt.
        if is_known && place == Place::Intent && first["kind"] != events::INTENT_BEGUN {
            continue;
        }
        // One that begins the same belongs to an intent whose folders are not in the clone.
        let local = fs::read(place.log_path(&q)).unwrap_or_default();
        let begin = |b: &[u8]| {
            b.split(|b| *b == b'\n')
                .find_map(line_of)
                .map(<[u8]>::to_vec)
        };
        if !local.is_empty() && begin(&local) == begin(there.as_bytes()) {
            continue;
        }
        let commit = short(&f, &of);
        let is_empty = local.trim_ascii().is_empty();
        let cut = Cut {
            how: if is_empty { How::Cut } else { How::Other },
            more: there.lines().count(),
            command: restore(&f, &commit, &path),
            commit,
            given_up: Vec::new(),
        };
        return Ok(Some((path, cut)));
    }
    // What only waits for a sync is not missing.
    missing_in_history(&f, &asked.settled(), &below, here)
}

/// The same for a log that the tip of the state branch lacks too, because somebody deleted it, emptied it or put
/// something else in its place. A version counts only with a good beginning, so nobody without the key can make a log missing.
fn missing_in_history(
    f: &Factory,
    of: &[String],
    below: &str,
    here: &[(String, String)],
) -> R<Option<(String, Cut)>> {
    for (path, versions) in logs_in_history(f, of, below)? {
        let Some((q, place)) = log_at(f, &path) else {
            continue;
        };
        let is_here = here.iter().any(|(s, i)| s == q.space() && i == q.intent());
        if place != Place::Intent || is_here {
            continue;
        }
        let path_here = place.log_path(&q);
        let is_light = crate::hook::shape::of_log(&path_here) == Shape::Light;
        let local = fs::read(&path_here).unwrap_or_default();
        let first_here = local.split(|b| *b == b'\n').find_map(line_of);
        // The newest version that verifies as a whole, or else the newest one that begins well.
        let mut found: Option<(String, usize)> = None;
        for (commit, id) in versions {
            in_time().map_err(|_| from_key("rebuild.refuse.late", &[]))?;
            let Some(text) = f.blob_whole(&id)? else {
                continue;
            };
            // One that would not be read as the log of an intent brings nothing back.
            let is_blank_first = text.starts_with(char::is_whitespace);
            if is_blank_first && crate::hook::shape::of_text(text.as_bytes()) == Shape::Old {
                continue;
            }
            let sealed = events::seals_of(&q, place, &text).unwrap_or_default();
            let Some((first, true)) = sealed.first() else {
                continue;
            };
            // The log of a run of the old flow is not rebuilt. One that begins the same here belongs to an intent whose
            // folders are not in the clone.
            let begins = text.split('\n').find_map(|l| line_of(l.as_bytes()));
            if first["kind"] != events::INTENT_BEGUN || (is_light && begins == first_here) {
                found = None;
                break;
            }
            let log = events::log_from_bytes_with(&q, place, text.as_bytes(), None);
            if log.chain_ok {
                found = Some((commit, sealed.len()));
                break;
            }
            found.get_or_insert((commit, sealed.len()));
        }
        if let Some((commit, more)) = found {
            let commit = short(f, &commit);
            let cut = Cut {
                how: How::Cut,
                more,
                command: restore(f, &commit, &path),
                commit,
                given_up: Vec::new(),
            };
            return Ok(Some((path, cut)));
        }
    }
    Ok(None)
}

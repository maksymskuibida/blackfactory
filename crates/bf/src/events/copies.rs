//! The quick copies of the state folder, written from the lines of the logs: which intent each session works on, the
//! current intent, what was said about the runs of the old flow. The hook table and the rule files have a module of
//! their own.

use super::hooklog;
use super::kinds::{copy_of, Copy};
use crate::flowcmd::events::{DECISION_ADDED, OLD_RUN};
use crate::oldrun::state::{self as old_runs, Entry};
use crate::refusal::R;
use crate::session::{current, files, marks};
use crate::state::rulefiles::in_force as rulefile;
use crate::store::Project;
use crate::util;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// How long the file of a session is kept (`session::files::remove_old`).
const KEPT_SECONDS: u64 = 30 * 24 * 3600;

/// The lines of the workspace log and of the logs of the intents.
#[derive(Default)]
pub(crate) struct Lines {
    pub workspace: Vec<Value>,
    /// The lines of each intent of the one flow.
    pub intents: Vec<(Project, Vec<Value>)>,
}

impl Lines {
    fn all(&self) -> impl Iterator<Item = &Value> {
        self.workspace
            .iter()
            .chain(self.intents.iter().flat_map(|(_, events)| events))
    }

    /// The quick copies that repeat a line among these.
    pub fn copies(&self) -> BTreeSet<Copy> {
        let mut out: BTreeSet<Copy> = self
            .all()
            .map(|e| copy_of(e["kind"].as_str().unwrap_or("")))
            .collect();
        // Which duties wait depends on the intents that are archived too.
        if out.contains(&Copy::Sessions) {
            out.insert(Copy::Duties);
        }
        out
    }
}

/// Every quick copy.
pub(crate) const ALL: &[Copy] = &[
    Copy::HookTable,
    Copy::RuleFiles,
    Copy::Sessions,
    Copy::CurrentIntent,
    Copy::OldRuns,
    Copy::Duties,
];

/// Write these quick copies from all the lines. `new` holds the lines this machine had not seen: only a session that
/// one of them speaks of gets its file written.
pub(crate) fn write(p: &Project, all: &Lines, new: &Lines, which: &[Copy]) -> R<()> {
    for copy in which {
        match copy {
            Copy::None => {}
            Copy::HookTable => hooklog::write_copy(p, &all.workspace)?,
            Copy::RuleFiles => rulefile::write_copies(p, &all.workspace)?,
            Copy::Sessions => write_sessions(p, all, new)?,
            Copy::CurrentIntent => write_current(p, &all.workspace)?,
            Copy::OldRuns => write_old_runs(p, all)?,
            Copy::Duties => {
                let put_away = put_away(&all.workspace);
                for (q, events) in &all.intents {
                    let place = (q.space().to_string(), q.intent().to_string());
                    // The duties of an intent that was archived wait for nobody.
                    let open = if put_away.contains(&place) {
                        &[]
                    } else {
                        &events[..]
                    };
                    crate::state::duties::copy_from(q, open)?;
                }
            }
        }
    }
    Ok(())
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// A place as a line names it: `space` and `intent`, both empty for none.
type Place = (String, String);

fn place_of(v: &Value) -> Place {
    (text(v, "space").to_string(), text(v, "intent").to_string())
}

/// A move of a session as a line tells it.
#[derive(Clone, PartialEq, Eq)]
struct Move {
    at: String,
    from: Place,
    to: Place,
    /// The words do not name the intent.
    by_meaning: bool,
}

/// Every move of every session. One move lies in two logs, and counts once.
fn moves(lines: &Lines) -> BTreeMap<String, Vec<Move>> {
    let mut out: BTreeMap<String, Vec<Move>> = BTreeMap::new();
    for e in lines.all() {
        let (from, to) = match text(e, "kind") {
            "session.switched" => (place_of(&e["from"]), place_of(&e["to"])),
            // The session that starts the move of an old run works on the new intent from then on.
            "oldrun.started" => {
                let of = |k| text(e, k).split_once('/').unwrap_or_default();
                let owned = |(s, i): (&str, &str)| (s.to_string(), i.to_string());
                (owned(of("run")), owned(of("to")))
            }
            _ => continue,
        };
        let session = text(e, "session");
        let at = text(e, "at").to_string();
        let of = out.entry(session.to_string()).or_default();
        let by_meaning = e["by_meaning"].is_object();
        let one = Move {
            at,
            from,
            to,
            by_meaning,
        };
        if !session.is_empty() && !of.contains(&one) {
            of.push(one);
        }
    }
    out
}

/// The moves of each session that no log goes on from: a move lies in the log the session left and in the one it came
/// to, and the last one is the last in both.
fn final_moves(lines: &Lines) -> BTreeMap<String, Vec<Move>> {
    let mut all = moves(lines);
    let logs =
        std::iter::once(&lines.workspace).chain(lines.intents.iter().map(|(_, events)| events));
    let apart: Vec<BTreeMap<String, Vec<Move>>> = logs
        .map(|events| {
            moves(&Lines {
                workspace: events.clone(),
                intents: Vec::new(),
            })
        })
        .collect();
    for (session, moves) in &mut all {
        let of: Vec<&Vec<Move>> = apart.iter().filter_map(|l| l.get(session)).collect();
        let ends = |m: &Move| of.iter().all(|l| !l.contains(m) || l.last() == Some(m));
        if moves.iter().any(ends) {
            moves.retain(ends);
        }
    }
    all
}

/// The last of a session's moves. The lines carry whole seconds, so moves of one second are put in order by where
/// each began.
fn last(moves: &[Move]) -> Option<&Move> {
    let at = moves.iter().map(|m| &m.at).max()?;
    let latest: Vec<&Move> = moves.iter().filter(|m| m.at == *at).collect();
    let goes_on = |m: &Move| latest.iter().any(|n| **n != *m && n.from == m.to);
    let end = latest.iter().find(|m| !goes_on(m));
    end.or(latest.last()).copied()
}

/// When each intent was archived last. Its sessions are tied to nothing from then on.
fn archived(workspace: &[Value]) -> BTreeMap<Place, String> {
    let lines = workspace.iter().filter(|e| e["kind"] == "intent.archived");
    lines
        .map(|e| (place_of(e), text(e, "at").to_string()))
        .collect()
}

/// The intents that are archived now.
fn put_away(workspace: &[Value]) -> BTreeSet<Place> {
    let mut out = BTreeSet::new();
    for e in workspace {
        match text(e, "kind") {
            "intent.archived" => out.insert(place_of(e)),
            "intent.unarchived" => out.remove(&place_of(e)),
            _ => false,
        };
    }
    out
}

/// The sessions that did work, as the lines of their messages say.
fn conductors(lines: &Lines) -> BTreeSet<&str> {
    lines
        .all()
        .filter(|e| e["kind"] == "human.turn" && e["conductor"] == true)
        .map(|e| text(e, "session"))
        .filter(|s| !s.is_empty())
        .collect()
}

fn write_sessions(p: &Project, all: &Lines, new: &Lines) -> R<()> {
    let old = util::rfc3339(util::now_secs().saturating_sub(KEPT_SECONDS));
    let gone = archived(&all.workspace);
    let spoken_of: BTreeSet<String> = moves(new).into_keys().collect();
    let ended = archived(&new.workspace);
    for (id, moves) in final_moves(all) {
        let Some(m) = last(&moves).filter(|m| m.at >= old) else {
            continue;
        };
        let over = gone.get(&m.to).is_some_and(|at| *at >= m.at);
        if !crate::session::id::valid_id(&id)
            || !(spoken_of.contains(&id) || ended.contains_key(&m.to))
        {
            continue;
        }
        let known = files::read(p, &id)?.is_some();
        files::update(p, &id, |f| {
            let of = |s: &str| (!s.is_empty() && !over).then(|| s.to_string());
            f.goes_to(of(&m.to.0), of(&m.to.1));
            // Whether it was moved before is not looked for, so it is not moved again without a name.
            (f.by_meaning, f.moved_by_meaning) = (m.by_meaning, m.by_meaning);
            // When the session first met the engine is not in the log.
            if !known {
                f.first_seen = 0;
            }
            Ok(())
        })?;
    }
    for id in conductors(new) {
        marks::mark_conductor(p, id)?;
    }
    Ok(())
}

fn write_current(p: &Project, workspace: &[Value]) -> R<()> {
    let set = workspace.iter().rev().find(|e| e["kind"] == current::EVENT);
    let Some(e) = set else {
        return Ok(());
    };
    let (space, intent) = place_of(e);
    let named = e["set"] == true && !intent.is_empty();
    current::write(p, named.then_some((space.as_str(), intent.as_str())))
}

/// Whether the log of an intent holds the entry for the human's list of `run`, set aside at `at`.
pub(crate) fn is_filed(lines: &Lines, run: &str, at: u64) -> bool {
    let of_it = |e: &Value| {
        e["kind"] == DECISION_ADDED
            && text(e, OLD_RUN) == run
            && util::secs_of(text(e, "at")).is_some_and(|filed| filed >= at)
    };
    lines
        .intents
        .iter()
        .any(|(_, events)| events.iter().any(of_it))
}

fn write_old_runs(p: &Project, lines: &Lines) -> R<()> {
    let mut runs: BTreeMap<String, Entry> = BTreeMap::new();
    for e in &lines.workspace {
        let at = util::secs_of(text(e, "at")).unwrap_or(0);
        let own = |k: &str| text(e, k).to_string();
        let entry = match text(e, "kind") {
            "oldrun.started" => Entry::Started { to: own("to"), at },
            "oldrun.done" => Entry::Done { at },
            "oldrun.aside" => Entry::Aside {
                why: own("why"),
                at,
                unfiled: !is_filed(lines, text(e, "run"), at),
            },
            _ => continue,
        };
        runs.insert(own("run"), entry);
    }
    let was = old_runs::read(&p.state_dir());
    for (run, entry) in runs {
        // A run that was started once more may move to another intent now.
        let to = |e: &Entry| match e {
            Entry::Started { to, .. } => Some(to.clone()),
            _ => None,
        };
        let same = |old: &Entry| old.word() == entry.word() && to(old) == to(&entry);
        if !was.get(&run).is_some_and(same) {
            old_runs::set(&p.state_dir(), &run, entry)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(at: &str, from: &str, to: &str) -> Move {
        let place = |i: &str| match i {
            "" => Place::default(),
            _ => ("default".to_string(), i.to_string()),
        };
        Move {
            at: at.into(),
            from: place(from),
            to: place(to),
            by_meaning: false,
        }
    }

    #[test]
    fn the_last_move_is_the_newest_and_in_one_second_the_one_nothing_goes_on_from() {
        let two = [moved("2", "a", "b"), moved("1", "", "a")];
        assert!(last(&two) == Some(&two[0]));
        let one_second = [
            moved("3", "b", "c"),
            moved("3", "a", "b"),
            moved("1", "", "a"),
        ];
        assert!(last(&one_second) == Some(&one_second[0]));
        // There and back again: the order of the lines is all there is.
        let back = [moved("3", "a", "b"), moved("3", "b", "a")];
        assert!(last(&back) == Some(&back[1]));
        assert!(last(&[]).is_none());
    }
}

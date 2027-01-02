//! The worktrees that an approved intent leaves on the disk: those that no cleanup list names and that were made after the
//! intent began. They hold back the word "finished" alone. The yes stays, and no act is refused because of them.

use super::cleanup::OldRuns;
use super::cleanup_kept::{self, Nobodys};
use super::own;
use super::stage::{derive, Derived};
use super::summary::IntentRow;
use crate::flow::decide::{Act, Standing};
use crate::log::kinds::flow::{GATE_OPENED, WORD_RECORDED};
use crate::refusal::R;
use crate::state::flow::acts_in;
use crate::state::summary::State;
use crate::statecache::Cx;
use crate::store::Project;
use crate::util::secs_of;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::UNIX_EPOCH;

fn at(line: &Value) -> Option<u64> {
    line["at"].as_str().and_then(secs_of)
}

/// When git made this worktree, in seconds. Git writes `commondir` once, when it makes the worktree, and never again. None for
/// one whose folder is gone, or where that cannot be read.
fn made_at(worktree: &Path) -> Option<u64> {
    let text = std::fs::read_to_string(worktree.join(".git")).ok()?;
    let own = worktree.join(text.trim().strip_prefix("gitdir:")?.trim());
    let made = std::fs::metadata(own.join("commondir")).ok()?.modified();
    Some(made.ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

/// What the workspace log says of the time of an intent: when it began, and when each later one did.
struct Times {
    began: u64,
    later: Vec<u64>,
}

impl Times {
    /// The first intent of a project has no line that says that it was made: it began with the first line of its own log.
    fn of(p: &Project, workspace: &[Value], log: &[Value]) -> Option<Times> {
        let created = || workspace.iter().filter(|e| e["kind"] == "intent.created");
        let is_it = |e: &&Value| e["space"] == p.space() && e["intent"] == p.intent();
        let began = at(created().rfind(is_it).or(log.first())?)?;
        let others = created().filter(|e| !is_it(e)).filter_map(at);
        let later = others.filter(|other| *other >= began).collect();
        Some(Times { began, later })
    }
}

/// When the human's word for the final gate opened last came.
fn approved_at(log: &[Value]) -> Option<u64> {
    let is_final = |e: &&Value| e["kind"] == GATE_OPENED && e["gate_kind"] == "final";
    let gate = log.iter().rfind(is_final)?["gate"].as_str()?;
    let is_yes = |a: &Act| matches!(a, Act::ApproveGate { gate: g, .. } if g == gate);
    let is_word = |e: &&Value| e["kind"] == WORD_RECORDED && acts_in(e).iter().any(is_yes);
    at(log.iter().rfind(is_word)?)
}

/// Those of the worktrees that no list names which this intent left behind. One that was there before the intent is the
/// person's own. One that was made after the yes, when a later intent had begun, is taken for the work of that one. One of an
/// old run that can still be moved is to stay where it is.
fn among(cx: &mut Cx, found: &[Nobodys]) -> Vec<String> {
    let may_be = found.iter().filter(|x| x.old == OldRuns::Past);
    let made = may_be.filter_map(|x| Some((&x.path, made_at(Path::new(&x.path))?)));
    let made: Vec<(&String, u64)> = made.collect();
    if made.is_empty() {
        return Vec::new();
    }
    // Where nobody can tell when the intent began, nothing is held against it.
    let workspace = cx.workspace_lines().unwrap_or_default();
    let log = cx.log_lines().unwrap_or_default();
    let Some(times) = Times::of(cx.project(), &workspace, &log) else {
        return Vec::new();
    };
    let yes = approved_at(&log);
    let is_of_a_later = |made: u64| {
        yes.is_some_and(|yes| made > yes) && times.later.iter().any(|began| *began <= made)
    };
    let left = made
        .into_iter()
        .filter(|(_, made)| *made >= times.began && !is_of_a_later(*made));
    // Two repositories of a project can be one.
    let left: BTreeSet<String> = left.map(|(path, _)| path.clone()).collect();
    left.into_iter().collect()
}

/// Notes on the standing of the intent in hand what it left behind, once its final gate is approved.
pub(crate) fn note(cx: &mut Cx, st: &mut Standing, found: &[Nobodys]) {
    if st.final_approved {
        st.worktrees_left = among(cx, found);
    }
}

/// The same for a line that looks at nothing else: git is asked only where the intent would read as finished.
pub(crate) fn note_if_finished(cx: &mut Cx, st: &mut Standing) {
    if st.finished {
        let found = unnamed(cx);
        note(cx, st, &found);
    }
}

/// The worktrees that no cleanup list names, as the intent in hand sees them.
fn unnamed(cx: &mut Cx) -> Vec<Nobodys> {
    let log = cx.log_lines().unwrap_or_default();
    let p = cx.project();
    cleanup_kept::nobodys(p, &cleanup_kept::named(p, &own::whole_cleanup(p, &log)))
}

/// In a list of intents: one that left worktrees behind is not complete. The summaries do not hold this, because nothing of it
/// stands in a log.
pub(super) fn mark(cx: &Cx, rows: &mut [IntentRow]) {
    let is_over = |r: &&mut IntentRow| r.state == State::Complete && !r.archived;
    let mut over = rows.iter_mut().filter(is_over).peekable();
    if over.peek().is_none() || cleanup_kept::nobodys(cx.project(), &[]).is_empty() {
        return;
    }
    for row in over {
        row.state = said(cx, &row.space, &row.name, row.state);
    }
}

/// How far an intent is, as somebody is told it. A reader that says a state takes it from here and not from `stage::derive`.
pub(crate) fn told(cx: &Cx, space: &str, name: &str) -> R<Derived> {
    let mut d = derive(cx, space, name)?;
    d.state = said(cx, space, name, d.state);
    Ok(d)
}

/// The state of an intent as somebody is told it: not complete while it left worktrees behind.
pub(crate) fn said(cx: &Cx, space: &str, name: &str, state: State) -> State {
    if state != State::Complete {
        return state;
    }
    let Ok(mut its) = cx.of_intent(space, name) else {
        return state;
    };
    let found = unnamed(&mut its);
    match among(&mut its, &found).is_empty() {
        true => state,
        false => State::Building,
    }
}

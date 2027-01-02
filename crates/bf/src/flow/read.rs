//! What is true now: what the events left, held against the promises and the content as they are.

use super::event::{EntryId, Fp, GateKind, Id, Input, JudgeMode, Shown, VerdictKind};
use super::fingerprint::promise_set_hash;
use super::replay::{Cleanup, Facts};
use super::standing::{
    ChangeKind, GateInfo, Note, Open, OpenChange, Reminder, Standing, VerifState,
};
use std::collections::{BTreeMap, BTreeSet};

/// The promises now: the fingerprint of each.
type Now<'a> = BTreeMap<&'a str, &'a str>;

/// The differences between the promises now and the approved set.
#[derive(Default)]
struct Differences {
    needs_verdict: Vec<Id>,
    open: Vec<OpenChange>,
}

/// The open list, and what is said of its entries.
#[derive(Default)]
struct OpenList {
    all: Vec<Open>,
    redo_asked: Vec<EntryId>,
    unshown: Vec<EntryId>,
}

pub(super) fn standing(facts: Facts, input: &Input) -> Standing {
    let promises = input.promises.iter();
    let now: Now = promises.map(|p| (p.id.as_str(), p.fp.as_str())).collect();
    let differences = differences(&facts, &now);
    let shown_gone = shown_gone(&facts, &now, &differences.open);
    let list = open_list(&facts, &differences.open);
    let stays = facts
        .cleanup
        .of
        .iter()
        .filter(|(_, c)| **c == Cleanup::Stays);
    let cleanup_stays = stays.map(|(k, _)| k.clone()).collect();
    let cleanup_left = cleanup_left(&facts.cleanup.of);
    let gates: Vec<GateInfo> = facts
        .gates
        .all
        .iter()
        .map(|(name, g)| GateInfo {
            name: name.clone(),
            kind: g.kind,
            promises: g.snapshot.len(),
            page_linked: !g.linked.is_empty(),
            approved: g.approved,
            outdated: g.outdated.clone(),
            moved: g.moved,
            turned_down: g.turned_down.last().map(|no| no.1).filter(|_| !g.approved),
            answered_later: facts.gates.is_answered_later(name, g),
            build_waits: g.build_waits.is_some(),
        })
        .collect();
    let final_gate = facts.gates.last_final.clone();
    let final_approved = final_gate.as_ref().is_some_and(|name| {
        gates
            .iter()
            .any(|g| &g.name == name && g.kind == GateKind::Final && g.approved)
    });
    let ended = facts.absence.ended;
    Standing {
        design_approved: facts.gates.design_approved,
        build_held: facts.gates.is_build_held(),
        final_approved,
        final_gate,
        absent: facts.absence.absent,
        mode: facts.judge.mode,
        loosen_allowed: facts.judge.loosen_allowed,
        half_moved: Vec::new(),
        worktrees_left: Vec::new(),
        gates,
        needs_verdict: differences.needs_verdict,
        open_changes: differences.open,
        shown_gone,
        back: ended,
        reminder: ended
            .filter(|_| !list.all.is_empty())
            .map(|turn| Reminder { turn }),
        open_list: list.all,
        unshown: list.unshown,
        redo_asked: list.redo_asked,
        notes: notes(&facts),
        verification: verification(&facts, input),
        under_way: facts.verifications.under_way(),
        cleanup_stays,
        finished: final_approved && cleanup_left.is_empty(),
        cleanup_left,
        approved: facts.texts.approved,
        kept_changes: facts.texts.kept_changes,
        approved_first: facts.texts.first,
        joined_away: facts.verifications.joined_away.into_iter().collect(),
        abandoned: facts.verifications.abandoned,
    }
}

fn differences(facts: &Facts, now: &Now) -> Differences {
    let texts = &facts.texts;
    let mut found = Differences::default();
    if !texts.approved_once {
        return found;
    }
    let change = |id: &str, kind: ChangeKind, approved: Option<&Fp>, now: Option<&str>| {
        let pair: Shown = (id.to_string(), approved.cloned(), now.map(str::to_string));
        let shown = texts.shown.get(id).and_then(|v| v.last());
        OpenChange {
            kind,
            listed: shown.is_some_and(|(_, p)| p.as_ref() == Some(&pair)),
            redo: texts.taken_back.contains(&pair),
            id: pair.0,
            approved: pair.1,
            now: pair.2,
        }
    };
    for (id, fp) in now {
        let Some(a) = texts.approved.get(*id) else {
            let added = change(id, ChangeKind::Added, None, Some(fp));
            found.open.push(added);
            continue;
        };
        if a == fp {
            continue;
        }
        // The latest verdict for exactly this pair of fingerprints counts. Fixes stay as notes even when strict mode
        // treats the edit as a change.
        let verdict = match facts.judge.mode {
            JudgeMode::Strict => Some(VerdictKind::Change),
            JudgeMode::Normal => texts.verdict_of(id, a, fp),
        };
        match verdict {
            Some(VerdictKind::Fix) => {}
            Some(VerdictKind::Change) => {
                let edited = change(id, ChangeKind::Edited, Some(a), Some(fp));
                found.open.push(edited);
            }
            None => found.needs_verdict.push(id.to_string()),
        }
    }
    for (id, a) in &texts.approved {
        if !now.contains_key(id.as_str()) {
            let removed = change(id, ChangeKind::Removed, Some(a), None);
            found.open.push(removed);
        }
    }
    found
}

/// A difference that was shown last and that a list shows no more, because the text moved on or the approved one
/// is back. The next list says so, or older words on that difference would cover it when it returns.
fn shown_gone(facts: &Facts, now: &Now, open: &[OpenChange]) -> Vec<Shown> {
    let texts = &facts.texts;
    let mut gone: Vec<Shown> = texts
        .shown
        .iter()
        .filter(|(id, _)| texts.approved_once && !open.iter().any(|c| &c.id == *id))
        .filter_map(|(id, pairs)| {
            let (_, from, to) = pairs.last()?.1.as_ref()?;
            let now = now.get(id.as_str()).map(|fp| (*fp).to_string());
            (from != to && now != *to).then(|| (id.clone(), now.clone(), now))
        })
        .collect();
    gone.sort();
    gone
}

fn open_list(facts: &Facts, open: &[OpenChange]) -> OpenList {
    let entries = &facts.list;
    let mut list = OpenList {
        all: open.iter().map(|c| Open::Change(c.id.clone())).collect(),
        ..OpenList::default()
    };
    for (e, _) in entries.entries.iter().filter(|(_, important)| *important) {
        if entries.redo.contains(e) {
            list.all.push(Open::Redo(e.clone()));
            list.redo_asked.push(e.clone());
        } else if !entries.covered.contains(e) {
            list.all.push(Open::Entry(e.clone()));
            if !entries.shown.contains_key(e) {
                list.unshown.push(e.clone());
            }
        }
    }
    list
}

/// Every fix, once for each pair of texts, and every decision that is not important.
fn notes(facts: &Facts) -> Vec<Note> {
    let mut notes = Vec::new();
    let mut seen_fix: BTreeSet<(&str, &str, &str)> = BTreeSet::new();
    for (id, from, to, kind) in &facts.texts.verdicts {
        if *kind == VerdictKind::Fix && seen_fix.insert((id, from, to)) {
            notes.push(Note::Fix {
                id: id.clone(),
                from: from.clone(),
                to: to.clone(),
            });
        }
    }
    let entries = facts.list.entries.iter();
    let decisions = entries.filter(|(_, important)| !important);
    notes.extend(decisions.map(|(e, _)| Note::Decision(e.clone())));
    notes
}

fn verification(facts: &Facts, input: &Input) -> Option<VerifState> {
    let r = facts.verifications.last_recorded()?;
    let set_now = promise_set_hash(input.promises);
    let ids: Vec<&str> = input.promises.iter().map(|p| p.id.as_str()).collect();
    Some(VerifState {
        n: r.n,
        holder: r.holder.clone(),
        asker: r.asker.clone(),
        current: r.content.same_as(input.content)
            && r.started_hash == set_now
            && r.set_hash == set_now,
        passing: r.passes(&ids),
        of_nothing: r.set_hash == promise_set_hash(&[]),
    })
}

/// What is left to clean up: every entry added and neither taken off nor marked "stays". The last
/// word about a key counts.
fn cleanup_left(state: &BTreeMap<String, Cleanup>) -> Vec<String> {
    state
        .iter()
        .filter(|(_, c)| **c == Cleanup::Left)
        .map(|(k, _)| k.clone())
        .collect()
}

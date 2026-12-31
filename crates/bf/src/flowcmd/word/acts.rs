//! The acts that a command asks for, from what its options name.

use super::names::{entries_ever, id_forms};
use super::WordIn;
use crate::flow::decide::{Act, ChangeKind, OpenChange, Standing};
use crate::flowcmd::gather::Gathered;
use crate::refusal::{from_key, R};
use crate::rulefiles::list::joins;
use crate::standing::openlist::CHANGE_PREFIX;
use crate::strings::t;
use std::collections::BTreeSet;

/// The open change an id names, as the promise's own id or as the lists show it.
pub fn open_change<'a>(st: &'a Standing, id: &str) -> Option<&'a OpenChange> {
    let bare = id.strip_prefix(CHANGE_PREFIX);
    st.open_changes
        .iter()
        .find(|c| c.id == id || bare == Some(c.id.as_str()))
}

/// The changes the page of the gate's newest opening showed as removed.
fn removed_on_page(g: &Gathered, gate: &str) -> Vec<String> {
    let at = g.log.opened.iter().rposition(|o| o.gate == gate);
    at.and_then(|i| g.log.shown_changes.get(i))
        .into_iter()
        .flatten()
        .filter(|(_, _, to)| to.is_none())
        .map(|(id, _, _)| id.clone())
        .collect()
}

pub(in crate::flowcmd) fn refuse_ids(key: &str, ids: &[String]) -> crate::refusal::Fail {
    from_key(key, &[("ids", &ids.join(", "))])
}

/// The ids of `--keep` or `--redo`, sorted into the entries of the list and the open changes. An id that is an
/// entry and a promise at once is the entry; the change is then named as the lists show it.
fn sorted_ids<'a>(
    ids: &[String],
    st: &'a Standing,
    entries: &BTreeSet<String>,
    unknown: &mut Vec<String>,
) -> (Vec<String>, Vec<&'a OpenChange>) {
    let (mut on_list, mut changes) = (Vec::new(), Vec::new());
    for id in ids {
        if entries.contains(id) {
            on_list.push(id.clone());
        } else if let Some(c) = open_change(st, id) {
            changes.push(c);
        } else {
            unknown.push(id.clone());
        }
    }
    (on_list, changes)
}

fn item_of(c: &OpenChange) -> (String, Option<String>) {
    let now = match c.kind {
        ChangeKind::Removed => None,
        _ => c.now.clone(),
    };
    (c.id.clone(), now)
}

/// The approval of a gate, without what the human leaves out of it. `said` tells whether the command names a change
/// itself.
fn gate_acts(
    gate: &str,
    except: &[String],
    st: &Standing,
    g: &Gathered,
    entries: &BTreeSet<String>,
    said: impl Fn(&String) -> bool,
) -> R<Vec<Act>> {
    let Some(open) = g.log.opened.iter().rev().find(|o| o.gate == gate) else {
        return Err(from_key("flowcmd.word.gate_unknown", &[("name", gate)]));
    };
    let removed = removed_on_page(g, gate);
    // A change can be named as the lists show it.
    let except: Vec<String> = except
        .iter()
        .map(|id| match open_change(st, id) {
            Some(c) => c.id.clone(),
            None => id.clone(),
        })
        .collect();
    // An entry of the list can be left out too: it stays open, whatever else the word covers.
    let on_page = |id: &String| removed.contains(id) || open.snapshot.iter().any(|s| &s.id == id);
    let is_entry = |id: &String| !joins(id) && entries.contains(id);
    let left_open: Vec<String> = except.iter().filter(|id| is_entry(id)).cloned().collect();
    let (except, unknown): (Vec<String>, Vec<String>) = except
        .into_iter()
        .filter(|id| on_page(id) || !is_entry(id))
        .partition(|id| joins(id) || on_page(id));
    if !unknown.is_empty() {
        return Err(from_key(
            "flowcmd.word.except_unknown",
            &[("name", gate), ("ids", &unknown.join(", "))],
        ));
    }
    // The approval of a gate covers what its page holds. A promise that is gone is in no page, so the
    // human's word on it is a part of its own, and this turn is the one chance to record it.
    let unsaid: Vec<String> = removed
        .iter()
        .filter(|id| {
            st.open_changes
                .iter()
                .any(|c| &c.id == *id && c.kind == ChangeKind::Removed)
                && !except.contains(id)
                && !said(id)
        })
        .cloned()
        .collect();
    if !unsaid.is_empty() {
        return Err(from_key(
            "flowcmd.word.removed_unsaid",
            &[("name", gate), ("ids", &unsaid.join(", "))],
        ));
    }
    let mut acts = vec![Act::ApproveGate {
        gate: gate.to_string(),
        except,
    }];
    if !left_open.is_empty() {
        acts.push(Act::LeaveOpen { entries: left_open });
    }
    Ok(acts)
}

/// The acts of the message, in the order the function reads them.
pub(super) fn acts_of(w: &WordIn, st: &Standing, g: &Gathered, unsealed: &[String]) -> R<Vec<Act>> {
    let mut acts = Vec::new();
    let entries = entries_ever(g, unsealed);
    let mut unknown = Vec::new();
    let (redo, redo_changes) = sorted_ids(&w.redo, st, &entries, &mut unknown);
    let (keep, keep_changes) = sorted_ids(&w.keep, st, &entries, &mut unknown);
    if !unknown.is_empty() {
        return Err(refuse_ids("flowcmd.word.entry_unknown", &unknown));
    }
    let mut approve: Vec<&OpenChange> = Vec::new();
    for id in &w.changes {
        match open_change(st, id) {
            Some(c) => approve.push(c),
            None => unknown.push(id.clone()),
        }
    }
    if !unknown.is_empty() {
        return Err(refuse_ids("flowcmd.word.change_unknown", &unknown));
    }
    // One answer for each id. An entry and a promise can share an id, so the two are looked at apart.
    let left_out: Vec<&String> = w.gate.iter().flat_map(|(_, except)| except).collect();
    let in_two = |c: &&&OpenChange| {
        let listed = [CHANGE_PREFIX, &c.id].concat();
        redo_changes.iter().any(|r| r.id == c.id)
            || left_out.iter().any(|x| **x == c.id || **x == listed)
    };
    let agreed = approve.iter().chain(&keep_changes);
    let mut both: Vec<String> = agreed.filter(in_two).map(|c| c.id.clone()).collect();
    let answered = |id: &&String| redo.contains(id) || left_out.contains(id);
    both.extend(keep.iter().filter(answered).cloned());
    if !both.is_empty() {
        return Err(refuse_ids("flowcmd.word.both", &both));
    }
    for c in keep_changes {
        if !approve.contains(&c) {
            approve.push(c);
        }
    }
    if let Some((gate, except)) = &w.gate {
        let said = |id: &String| approve.iter().chain(&redo_changes).any(|c| &c.id == id);
        acts.extend(gate_acts(gate, except, st, g, &entries, said)?);
    }
    if let Some((gate, why)) = &w.turn_down {
        acts.push(Act::TurnDown {
            gate: gate.clone(),
            why: *why,
        });
    }
    if !approve.is_empty() {
        let never: Vec<String> = approve
            .iter()
            .filter(|c| !c.listed)
            .map(|c| c.id.clone())
            .collect();
        if !never.is_empty() {
            return Err(refuse_ids("flowcmd.word.not_shown", &never));
        }
        acts.push(Act::ApproveChanges {
            items: approve.into_iter().map(item_of).collect(),
        });
    }
    if !redo_changes.is_empty() {
        acts.push(Act::RedoChanges {
            items: redo_changes.into_iter().map(item_of).collect(),
        });
    }
    if !redo.is_empty() {
        acts.push(Act::Redo { entries: redo });
    }
    if !keep.is_empty() {
        // Which of them the words name is known once the message is.
        acts.push(Act::Keep {
            entries: keep,
            named: Vec::new(),
        });
    }
    if w.seen {
        acts.push(Act::Seen);
    }
    acts.extend(super::build::acts(w, st)?);
    if w.loosen_mode {
        acts.push(Act::LoosenMode);
    }
    if let Some(on) = w.absent {
        acts.push(Act::SetAbsent { on });
    }
    if acts.is_empty() {
        return Err(from_key("flowcmd.word.none", &[]));
    }
    Ok(acts)
}

/// The ids that the acts agree to by name, and those that they have redone.
pub(super) fn acts_ids(acts: &[Act]) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut agreed, mut redo) = (BTreeSet::new(), BTreeSet::new());
    for a in acts {
        match a {
            Act::ApproveChanges { items } => agreed.extend(items.iter().map(|(id, _)| id.clone())),
            Act::Keep { entries, .. } => agreed.extend(entries.iter().cloned()),
            Act::RedoChanges { items } => redo.extend(items.iter().map(|(id, _)| id.clone())),
            Act::Redo { entries } => redo.extend(entries.iter().cloned()),
            _ => {}
        }
    }
    (agreed, redo)
}

/// The acts without the ones that set the judge or the absent flag, one of them left out or both, each time with the
/// options that name what is left out. Only where some act is left.
pub(super) fn without_settings(acts: &[Act]) -> Vec<(String, Vec<Act>)> {
    let option = |a: &Act| match a {
        Act::LoosenMode => Some("--loosen-judge"),
        Act::SetAbsent { on: true } => Some("--absent"),
        Act::SetAbsent { on: false } => Some("--back"),
        _ => None,
    };
    let all: Vec<&str> = acts.iter().filter_map(option).collect();
    let mut sets: Vec<Vec<&str>> = all.iter().map(|o| vec![*o]).collect();
    if all.len() > 1 {
        sets.push(all);
    }
    sets.into_iter()
        .map(|out| {
            let mut rest = acts.to_vec();
            rest.retain(|a| !option(a).is_some_and(|o| out.contains(&o)));
            let named: Vec<String> = out.iter().map(|o| format!("`{o}`")).collect();
            (named.join(", "), rest)
        })
        .filter(|(_, rest)| !rest.is_empty())
        .collect()
}

/// What the word leaves out of what it approves, promises and entries.
pub(in crate::flowcmd) fn left_out_of(acts: &[Act]) -> BTreeSet<String> {
    let of = |a: &Act| match a {
        Act::ApproveGate { except: ids, .. } | Act::LeaveOpen { entries: ids } => ids.clone(),
        _ => Vec::new(),
    };
    acts.iter().flat_map(of).collect()
}

/// What a word settles, each act or id with the ways it may be named. An answer in a question box must name every
/// one of them, in its question or itself: a "Yes" to another question approves nothing. The list as seen, the judge
/// and the absent flag have no name, so the words for them stand in the strings.
pub(super) fn settles(acts: &[Act]) -> Vec<Vec<String>> {
    let words = |key: &str| -> Vec<String> {
        let all = t(key, &[]);
        all.split('|').map(|w| w.trim().to_string()).collect()
    };
    let mut out = Vec::new();
    for a in acts {
        match a {
            Act::ApproveGate { gate, .. }
            | Act::TurnDown { gate, .. }
            | Act::BuildWaits { gate } => out.push(vec![gate.clone()]),
            Act::Build { gate } => {
                out.push([vec![gate.clone()], words("flowcmd.word.build.asked")].concat())
            }
            Act::ApproveChanges { items } | Act::RedoChanges { items } => {
                out.extend(items.iter().map(|(id, _)| id_forms(id)));
            }
            Act::Keep { entries, .. } | Act::Redo { entries } => {
                out.extend(entries.iter().map(|id| id_forms(id)));
            }
            Act::LeaveOpen { .. } => {}
            Act::Seen => out.push(words("flowcmd.word.asked.seen")),
            Act::LoosenMode => out.push(words("flowcmd.word.asked.loosen")),
            Act::SetAbsent { on: true } => out.push(words("flowcmd.word.asked.absent")),
            Act::SetAbsent { on: false } => out.push(words("flowcmd.word.asked.back")),
        }
    }
    out
}

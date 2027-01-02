//! What the acts would do, asked of the deciding function with the word added, and what they leave open.

use super::acts::{left_out_of, refuse_entries, refuse_ids};
use crate::flow::decide::{decide, Act, Ev, Open, Standing};
use crate::flowcmd::gather::Gathered;
use crate::flowcmd::renamed::Renamed;
use crate::flowcmd::said::Again;
use crate::flowcmd::snapshot::take;
use crate::refusal::{refuse_owned, R};
use crate::rulefiles::list::{self as rules, joins};
use crate::standing::openlist::is_without_text;
use crate::strings::t;
use std::collections::BTreeSet;

/// The events with the word added as the human's, for the question "what would this do".
pub(super) fn with_word(
    g: &Gathered,
    turn: u64,
    acts: &[Act],
    again: Option<&(String, Again)>,
) -> Vec<Ev> {
    let mut events = g.log.events.clone();
    events.extend(again.map(|(gate, read)| read.event(turn, gate)));
    events.push(Ev::Word {
        turn,
        human: true,
        acts: acts.to_vec(),
    });
    events
}

pub(super) fn standing_with(g: &Gathered, events: &[Ev]) -> Standing {
    let mut input = g.input();
    input.events = events;
    decide(&input)
}

/// The refusal for an approval of a gate that would change nothing, with the one reason that holds.
pub(super) fn no_effect(name: &str, before: &Standing) -> crate::refusal::Fail {
    let info = before.gates.iter().find(|i| i.name == name);
    let key = match info {
        Some(i) if i.build_waits => "build_waits",
        Some(i) if i.approved => "approved",
        Some(i) if !i.page_linked => "not_linked",
        _ => "final",
    };
    refuse_owned(
        t("flowcmd.word.no_effect.refused", &[("name", name)]),
        t(&format!("flowcmd.word.no_effect.because.{key}"), &[]),
        vec![t(
            &format!("flowcmd.word.no_effect.do_this.{key}"),
            &[("name", name)],
        )],
        t("flowcmd.word.no_effect.worked_when", &[]),
    )
}

/// The lines without a seal and the entries about rule files this word covers, of those a list or a gate had shown before the message: the ones it
/// keeps, the ones on the list when it says the list was seen, and the ones the gate it approves had shown.
///
/// An entry that was never shown counts too when `--keep` names it and the human's words do.
pub(super) fn unsealed_covered(
    acts: &[Act],
    before: &Standing,
    lines: &[serde_json::Value],
    workspace: &[serde_json::Value],
    turn: u64,
) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    let mut by_name: BTreeSet<&String> = BTreeSet::new();
    for a in acts {
        match a {
            Act::Keep { entries, named } => {
                out.extend(entries.iter().cloned());
                by_name.extend(named);
            }
            Act::Seen => out.extend(before.open_list.iter().filter_map(|o| match o {
                Open::Entry(id) if !left_out_of(acts).contains(id) => Some(id.clone()),
                _ => None,
            })),
            Act::ApproveGate { gate, except } => {
                let opened = lines
                    .iter()
                    .rev()
                    .find(|e| e["kind"] == "gate.opened" && e["gate"] == gate.as_str());
                let shown = opened.and_then(|e| e["shown"].as_array()).into_iter();
                out.extend(
                    shown
                        .flatten()
                        .filter_map(|v| v.as_str())
                        .filter(|id| !except.iter().any(|x| x == id))
                        .map(str::to_string),
                );
            }
            _ => {}
        }
    }
    let seen = crate::rulefiles::seen::Seen::of(lines);
    let said = lines.iter().find(|l| l["seq"].as_u64() == Some(turn));
    let kept_by_name = |id: &String| {
        by_name.contains(id) && said.is_some_and(|l| rules::kept_by_name(id, l, workspace))
    };
    out.into_iter()
        .filter(|id| joins(id))
        .filter(|id| seen.before(id, turn, &[]) || kept_by_name(id))
        .collect()
}

/// Refuse words on an entry whose id stood for another one before a sync, until this session showed the list again.
pub(super) fn refuse_renamed(
    acts: &[Act],
    own: &[serde_json::Value],
    workspace: &[serde_json::Value],
    turn: u64,
) -> R<()> {
    let Some(said) = own.iter().find(|l| l["seq"].as_u64() == Some(turn)) else {
        return Ok(());
    };
    let all = Renamed { own, workspace };
    let settled = acts.iter().flat_map(|a| match a {
        Act::Keep { entries, .. } | Act::Redo { entries } | Act::LeaveOpen { entries } => {
            entries.as_slice()
        }
        Act::ApproveGate { except, .. } => except.as_slice(),
        _ => &[],
    });
    let unsure = settled.filter(|id| all.unsure(id, said, false));
    let unsure: Vec<String> = unsure.cloned().collect();
    match unsure.is_empty() {
        true => Ok(()),
        false => Err(refuse_entries("flowcmd.word.renamed", &unsure)),
    }
}

/// The texts of the promises approved by id, beside their fingerprints: the judge and the pages read them
/// after the next edit.
pub(super) fn keep_texts(payload: &mut serde_json::Value, g: &Gathered) {
    let now = take(&g.pages).unwrap_or_default();
    for act in payload["acts"].as_array_mut().into_iter().flatten() {
        if act["act"] != "approve_changes" {
            continue;
        }
        for item in act["items"].as_array_mut().into_iter().flatten() {
            let found = now
                .iter()
                .find(|s| item["id"] == s.id.as_str() && item["fp"] == s.fp.as_str());
            if let Some(s) = found {
                item["text"] = serde_json::json!(s.text);
            }
        }
    }
}

/// The promises on the page of the gate of these acts that the word leaves unapproved without naming them.
pub(super) fn newer_shown(acts: &[Act], g: &Gathered, then: &Standing) -> Vec<String> {
    let mut answered: BTreeSet<&String> = BTreeSet::new();
    let mut gate = None;
    for a in acts {
        match a {
            Act::ApproveGate { gate: name, except } => {
                gate = Some(name);
                answered.extend(except);
            }
            Act::ApproveChanges { items } | Act::RedoChanges { items } => {
                answered.extend(items.iter().map(|(id, _)| id));
            }
            _ => {}
        }
    }
    let page = gate.and_then(|n| g.log.opened.iter().rev().find(|o| &o.gate == n));
    page.into_iter()
        .flat_map(|o| &o.snapshot)
        .filter(|s| !answered.contains(&s.id) && then.approved.get(&s.id) != Some(&s.fp))
        .map(|s| s.id.clone())
        .collect()
}

/// The edits of the policy whose text cannot be shown now.
pub(super) fn gone_texts(g: &Gathered) -> BTreeSet<String> {
    let entries = g.log.entries.iter();
    let gone = entries.filter(|(_, e)| is_without_text(e));
    gone.map(|(id, _)| id.clone()).collect()
}

/// The edits of the policy that the page of the gate of these acts had to show without their text, and that are still open.
/// The line of its opening names them.
pub(super) fn without_text(
    acts: &[Act],
    lines: &[serde_json::Value],
    then: &Standing,
) -> Vec<String> {
    let gate = acts.iter().find_map(|a| match a {
        Act::ApproveGate { gate, .. } => Some(gate.as_str()),
        _ => None,
    });
    let mut opened = lines.iter().rev().filter(|e| e["kind"] == "gate.opened");
    let opened = gate.and_then(|gate| opened.find(|e| e["gate"] == gate));
    let ids = opened.and_then(|e| e["without_text"].as_array());
    let left_out = left_out_of(acts);
    ids.into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_string))
        .filter(|id| !left_out.contains(id) && then.open_list.contains(&Open::Entry(id.clone())))
        .collect()
}

/// The "no" to words that close edits of the policy whose text nobody could show and that do not name them.
pub(in crate::flowcmd) fn refuse_without_text(ids: &[String]) -> crate::refusal::Fail {
    refuse_entries("flowcmd.word.without_text", ids)
}

/// Refuse a word that names something the human had not been shown when they spoke. Nothing is recorded then, so
/// the message can still carry its other acts.
pub(super) fn refuse_later(
    acts: &[Act],
    then: &Standing,
    unsealed: &[String],
    gone: &BTreeSet<String>,
) -> R<()> {
    let mut changes = Vec::new();
    let mut entries = Vec::new();
    for a in acts {
        match a {
            Act::ApproveChanges { items } => changes.extend(
                items
                    .iter()
                    .filter(|(id, fp)| then.approved.get(id) != fp.as_ref())
                    .map(|(id, _)| id.clone()),
            ),
            Act::Keep { entries: ids, .. } => entries.extend(
                ids.iter()
                    .filter(|id| {
                        let hidden =
                            joins(id) && !unsealed.contains(id) && !then.redo_asked.contains(id);
                        hidden || then.open_list.contains(&Open::Entry((*id).clone()))
                    })
                    .cloned(),
            ),
            _ => {}
        }
    }
    if !changes.is_empty() {
        return Err(refuse_ids("flowcmd.word.change_later", &changes));
    }
    if !entries.is_empty() && entries.iter().all(|id| gone.contains(id)) {
        return Err(refuse_without_text(&entries));
    }
    if !entries.is_empty() {
        return Err(refuse_entries("flowcmd.word.entry_later", &entries));
    }
    Ok(())
}

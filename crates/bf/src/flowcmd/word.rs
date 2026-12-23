//! `bf word`: one message of the human, with every act it carries, recorded once.
//!
//! The command finds the human's turn with the existing check of the engine (the message is the human's,
//! of this session, not used before, spoken after the engine asked), asks the deciding function whether the
//! acts take effect, and appends one `word.recorded` line. That line is the only way a human's word reaches
//! the flow: a message from another session, a note of the host, a report of an agent or the text of a hook
//! is no turn of the human, so no turn is found for it and nothing is recorded.
//!
//! The function decides what the acts do. This module only checks that what the human named exists (a gate
//! that was opened, a change that is open, an entry that is on the list) and that the acts have an effect,
//! by asking the function the same question with the word added.

use super::events::{
    decide_of, gate_kind_name, positions, reminder_given, word_recorded, REMINDER_GIVEN,
    WORD_RECORDED,
};
use super::gather::{append, gather_any, gather_log, Gathered, Want};
use super::pagedata::row_id;
use super::renamed::Renamed;
use super::said::{self, Again, Said};
use super::snapshot::take;
use crate::around::intent_rules::items_of;
use crate::decisions::names::{holds_name, Known};
use crate::decisions::{
    decide_turn_in, first_hit, same_light_gate_waiting, without, Judging, Kind, Words,
};
use crate::flow::decide::{
    abandoned_entry, decide, Act, ChangeKind, Ev, Open, OpenChange, Outdated, Standing,
};
use crate::flow::page::Page;
use crate::reader::own;
use crate::refusal::{from_key, refuse_owned, R};
use crate::rulefiles::list::{self as rules, joins};
use crate::statecache::Cx;
use crate::strings::t;
use std::collections::BTreeSet;

/// What one message of the human settles.
#[derive(Clone, Debug, Default)]
pub struct WordIn {
    /// The human's words, as they stand in the message.
    pub quote: String,
    /// A gate to approve and the promises the human leaves out of the approval.
    pub gate: Option<(String, Vec<String>)>,
    /// Open changes to approve, by id (a removed promise too).
    pub changes: Vec<String>,
    /// Entries of the list to keep as they are.
    pub keep: Vec<String>,
    /// Entries of the list to redo.
    pub redo: Vec<String>,
    /// The human says the open list was seen.
    pub seen: bool,
    /// The human allows the judge to be less strict.
    pub loosen_mode: bool,
    /// The human says they are away (`Some(true)`) or back (`Some(false)`).
    pub absent: Option<bool>,
}

impl WordIn {
    /// Whether the command names no act at all.
    pub fn settles_nothing(&self) -> bool {
        let none = |ids: &[String]| ids.is_empty();
        self.gate.is_none()
            && none(&self.changes)
            && none(&self.keep)
            && none(&self.redo)
            && !self.seen
            && !self.loosen_mode
            && self.absent.is_none()
    }
}

/// What `bf word` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordDone {
    pub turn: u64,
    pub acts: Vec<Act>,
    /// The reminder to show the list first was handed over with this word.
    pub reminder: bool,
    /// What the word said was seen and what came after the message: these stay open.
    pub came_later: Vec<String>,
    /// Promises of the gate that it does not approve, because a list or another page showed a newer text of them.
    pub newer_shown: Vec<String>,
    /// Entries the word keeps that the human asked to redo before: the redo stands until it is recorded.
    pub redo_stands: Vec<String>,
    /// The words that were taken, the message they stand in, and the caution.
    pub said: Said,
    /// The word is for a final gate, and the gate does not count: why.
    pub outdated: Option<Outdated>,
}

/// The id of an open change as the lists show it.
pub const CHANGE_PREFIX: &str = "chg-";

/// The ways an id is written: as it is, and as the lists and the pages show it.
fn id_forms(id: &str) -> Vec<String> {
    let change = [CHANGE_PREFIX, id].concat();
    vec![
        id.to_string(),
        row_id("list", id),
        row_id("list", &change),
        change,
    ]
}

/// What a text can name: the ids, and the files that entries about rule files are about.
struct Names {
    ids: Known,
    files: rules::FileNames,
}

impl Names {
    fn new<'a>(ids: impl Iterator<Item = &'a String>, files: rules::FileNames) -> Names {
        Names {
            ids: Known::new(ids.flat_map(|id| id_forms(id))),
            files,
        }
    }

    /// Whether the text holds the id itself, in one of its forms.
    fn by_id(&self, text: &str, id: &str) -> bool {
        self.ids.holds(text, &id_forms(id))
    }
}

/// Whether the words name an entry or an item: by its id, or by the file that it is about.
fn said(names: &Names, text: &str, id: &str) -> bool {
    names.by_id(text, id) || !names.files.held(text, id).is_empty()
}

/// The id as a "no" shows it: with the file beside it where the text names only that.
fn shown_as(names: &Names, text: &str, id: &str) -> String {
    let files: Vec<String> = names.files.held(text, id).into_iter().collect();
    match names.by_id(text, id) || files.is_empty() {
        true => id.to_string(),
        false => format!("{id} ({})", files.join(", ")),
    }
}

/// The ids that a text names and that are not among `answered`. A file that one of those is about is answered with it,
/// whichever other entries are about the same file.
fn named_beside<'a>(
    names: &Names,
    text: &str,
    all_ids: &'a BTreeSet<String>,
    answered: &BTreeSet<String>,
) -> BTreeSet<&'a String> {
    let files = |id: &String| names.files.held(text, id);
    let done: BTreeSet<String> = answered.iter().flat_map(files).collect();
    let named = all_ids.iter().filter(|id| !answered.contains(*id));
    named
        .filter(|id| names.by_id(text, id) || !files(id).is_subset(&done))
        .collect()
}

/// What a word settles, each act or id with the ways it may be named. An answer in a question box must name every
/// one of them, in its question or itself: a "Yes" to another question approves nothing. The list as seen, the judge
/// and the absent flag have no name, so the words for them stand in the strings.
fn settles(acts: &[Act]) -> Vec<Vec<String>> {
    let words = |key: &str| -> Vec<String> {
        let all = t(key, &[]);
        all.split('|').map(|w| w.trim().to_string()).collect()
    };
    let mut out = Vec::new();
    for a in acts {
        match a {
            Act::ApproveGate { gate, .. } => out.push(vec![gate.clone()]),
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

/// The open change an id names, as the promise's own id or as the lists show it.
pub fn open_change<'a>(st: &'a Standing, id: &str) -> Option<&'a OpenChange> {
    let bare = id.strip_prefix(CHANGE_PREFIX);
    st.open_changes
        .iter()
        .find(|c| c.id == id || bare == Some(c.id.as_str()))
}

/// Every id a message can name: the entries of the list, every item of the records whatever its kind, the promises
/// approved, and those of a page. An item that is no promise stands on the page too, so words on it are words on a part.
fn ids_ever(g: &Gathered, before: &Standing, unsealed: &[String]) -> BTreeSet<String> {
    let mut all = entries_ever(g, unsealed);
    // A rule that the lead set for the intent is an entry of the list, and its id is a name of that entry.
    let is_rule = |p: &Page, id: &str| items_of(p).iter().any(|i| i.id == id);
    let items = g
        .pages
        .iter()
        .flat_map(|p| p.items.iter().map(move |i| (p, i)));
    let items = items.filter(|(p, i)| !is_rule(p, &i.id));
    all.extend(items.map(|(_, i)| i.id.clone()));
    all.extend(before.approved.keys().cloned());
    let pages = g.log.opened.iter().flat_map(|o| &o.snapshot);
    all.extend(pages.map(|s| s.id.clone()));
    all
}

/// Every entry that ever stood on the list for the human: those of the log, and the lines without a seal.
fn entries_ever(g: &Gathered, unsealed: &[String]) -> BTreeSet<String> {
    g.log
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Decision {
                id,
                important: true,
            }
            | Ev::PolicyEdited { id } => Some(id.clone()),
            Ev::VerifyAbandoned { n, .. } => Some(abandoned_entry(*n)),
            _ => None,
        })
        .chain(unsealed.iter().cloned())
        .collect()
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

fn refuse_ids(key: &str, ids: &[String]) -> crate::refusal::Fail {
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

/// The acts of the message, in the order the function reads them.
fn acts_of(w: &WordIn, st: &Standing, g: &Gathered, unsealed: &[String]) -> R<Vec<Act>> {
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
        let Some(open) = g.log.opened.iter().rev().find(|o| &o.gate == gate) else {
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
        let on_page =
            |id: &String| removed.contains(id) || open.snapshot.iter().any(|s| &s.id == id);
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
                    && !approve.iter().any(|c| &c.id == *id)
                    && !redo_changes.iter().any(|c| &c.id == *id)
            })
            .cloned()
            .collect();
        if !unsaid.is_empty() {
            return Err(from_key(
                "flowcmd.word.removed_unsaid",
                &[("name", gate), ("ids", &unsaid.join(", "))],
            ));
        }
        acts.push(Act::ApproveGate {
            gate: gate.clone(),
            except,
        });
        if !left_open.is_empty() {
            acts.push(Act::LeaveOpen { entries: left_open });
        }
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

/// The acts without the ones that set the judge or the absent flag, one of them left out or both, each time with the
/// options that name what is left out. Only where some act is left.
fn without_settings(acts: &[Act]) -> Vec<(String, Vec<Act>)> {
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

/// The events with the word added as the human's, for the question "what would this do".
fn with_word(g: &Gathered, turn: u64, acts: &[Act], again: Option<&(String, Again)>) -> Vec<Ev> {
    let mut events = g.log.events.clone();
    events.extend(again.map(|(gate, read)| read.event(turn, gate)));
    events.push(Ev::Word {
        turn,
        human: true,
        acts: acts.to_vec(),
    });
    events
}

fn standing_with(g: &Gathered, events: &[Ev]) -> Standing {
    let mut input = g.input();
    input.events = events;
    decide(&input)
}

/// The refusal for an approval of a gate that would change nothing, with the one reason that holds.
fn no_effect(name: &str, before: &Standing) -> crate::refusal::Fail {
    let info = before.gates.iter().find(|i| i.name == name);
    let key = match info {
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

/// What the word leaves out of what it approves, promises and entries.
fn left_out_of(acts: &[Act]) -> BTreeSet<String> {
    let of = |a: &Act| match a {
        Act::ApproveGate { except: ids, .. } | Act::LeaveOpen { entries: ids } => ids.clone(),
        _ => Vec::new(),
    };
    acts.iter().flat_map(of).collect()
}

/// The lines without a seal and the entries about rule files this word covers, of those a list or a gate had shown before the message: the ones it
/// keeps, the ones on the list when it says the list was seen, and the ones the gate it approves had shown.
///
/// An entry that was never shown counts too when `--keep` names it and the human's words do.
fn unsealed_covered(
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
    let seen = own::Seen::of(lines);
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
fn refuse_renamed(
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
        false => Err(refuse_ids("flowcmd.word.renamed", &unsure)),
    }
}

/// The texts of the promises approved by id, beside their fingerprints: the judge and the pages read them
/// after the next edit.
fn keep_texts(payload: &mut serde_json::Value, g: &Gathered) {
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

/// The word with the ids of the entries as they were filed. A page shows an entry as `list.D-1` when a record
/// of the page holds an item `D-1`, and the human names what the page shows.
fn as_filed(w: &WordIn) -> WordIn {
    let filed = |ids: &[String]| -> Vec<String> {
        ids.iter()
            .map(|id| id.strip_prefix("list.").unwrap_or(id).to_string())
            .collect()
    };
    WordIn {
        keep: filed(&w.keep),
        redo: filed(&w.redo),
        ..w.clone()
    }
}

/// Record one message of the human.
pub fn record(cx: &mut Cx, w: &WordIn) -> R<WordDone> {
    let w = &as_filed(w);
    let mut g = gather_any(cx, Want::default())?;
    let mut before = decide(&g.input());
    own::join(cx, &mut g, &mut before)?;
    rules::refuse_redo(cx.project(), &w.redo)?;
    // What joins the list after the function ran can be named too.
    let mut others = own::decision_ids(cx.project());
    others.extend(rules::ids(cx.project()));
    let mut acts = acts_of(w, &before, &g, &others)?;

    // What would the acts do? The function answers with the word added as the human's.
    let lines = cx.log_lines()?;
    // What a final gate is about is read again now, and the function compares it with the page.
    let again = w.gate.as_ref().and_then(|(name, _)| {
        Some((
            name.clone(),
            said::read_again(cx.project(), &g, &lines, name)?,
        ))
    });
    let probe = with_word(&g, u64::MAX, &acts, again.as_ref());
    let after_probe = standing_with(&g, &probe);
    if let Some((name, _)) = &w.gate {
        let was = before.gates.iter().any(|i| &i.name == name && i.approved);
        let now = after_probe
            .gates
            .iter()
            .any(|i| &i.name == name && (i.approved || i.outdated.is_some()));
        if was || !now {
            return Err(no_effect(name, &before));
        }
    }

    // The human's turn, by the check the engine has always made of the human's words.
    let positions = positions(&lines);
    let st = cx.state()?.clone();
    let after = positions.after(&acts).max(st.absence_before(&acts, &[]));
    // Where the same kind of gate waits in several intents, the project can ask for the intent's name.
    let same_wait = match &w.gate {
        Some((gate, _)) if cx.project().policy.human.name_same_wait => {
            let kind = g.log.opened.iter().rev().find(|o| &o.gate == gate);
            let kind = kind.map(|o| gate_kind_name(o.kind)).unwrap_or("");
            same_light_gate_waiting(cx.project(), kind)
        }
        _ => 1,
    };
    let mut pick = |acts: &[Act], after: u64| {
        decide_turn_in(
            cx,
            &st,
            after,
            decide_of(acts),
            Kind::Gate,
            &w.quote,
            Judging {
                same_wait,
                settles: settles(acts),
                reads_refusal: agrees(acts),
                ..Judging::default()
            },
        )
    };
    let (turn, text) = match pick(&acts, after) {
        Ok(found) => found,
        Err(no) => {
            // The message may be too old for one act alone. Then the way out is to leave that one out.
            let without_late = without_settings(&acts).into_iter().find(|(_, rest)| {
                let after = positions.after(rest).max(st.absence_before(rest, &[]));
                // Any other reason keeps its own refusal.
                let late = |a: &&Act| !rest.contains(a);
                pick(rest, after).is_ok_and(|(turn, _)| {
                    let mut left_out = acts.iter().filter(late);
                    left_out.all(|a| st.too_late(a, turn, &[]))
                })
            });
            return Err(match without_late {
                Some((options, _)) => from_key("flowcmd.word.act_late", &[("options", &options)]),
                None => no,
            });
        }
    };
    refuse_renamed(&acts, &lines, &cx.workspace_lines()?, turn)?;
    let waiting: Vec<String> = before
        .gates
        .iter()
        .filter(|i| i.page_linked && !i.approved && i.outdated.is_none())
        .map(|i| i.name.clone())
        .collect();
    let answered = st.turns.iter().find(|x| x.seq == turn);
    let question = answered.map(|x| x.asked.clone()).unwrap_or_default();
    rules::refuse_keep(cx.project(), &w.keep, &w.quote, &question, &text)?;
    let about = answered.map(|x| x.about()).unwrap_or_default();
    let all_ids = ids_ever(&g, &before, &others);
    let names = Names::new(all_ids.iter(), rules::FileNames::of(cx.project()));
    let human = &cx.project().policy.human;
    let open_gate = before.gates.iter().find(|i| i.is_open());
    let open_gate = open_gate.map(|i| i.name.as_str());
    refuse_refusing(&text, &acts, w, &all_ids, &names, human, open_gate)?;
    // What the human said is judged by itself: Claude wrote the question, so its words are none of the human's. An
    // answer in a question box must fit its question too.
    let picked = answered.is_some_and(|x| x.picked);
    for words in [Some(&text), picked.then_some(&about)]
        .into_iter()
        .flatten()
    {
        refuse_other_names(words, &acts, &g, &all_ids, &names, &waiting)?;
        refuse_unnamed(words, &acts, &names)?;
        refuse_part_only(
            words,
            &acts,
            &g,
            &before,
            &all_ids,
            &names,
            &human.approval_words,
        )?;
    }

    // The question is Claude's, so an id in it alone is not named by the human. An entry that was never shown is kept by
    // its id alone, not by the file that it is about.
    for a in &mut acts {
        if let Act::Keep { entries, named } = a {
            let named_here = entries.iter().filter(|id| names.by_id(&text, id));
            *named = named_here.cloned().collect();
        }
    }
    let unsealed = unsealed_covered(&acts, &before, &lines, &cx.workspace_lines()?, turn);
    let then = standing_with(&g, &with_word(&g, turn, &acts, again.as_ref()));
    refuse_later(&acts, &then, &unsealed)?;
    // A message that a sync moved behind the opening of the gate does not speak of it.
    let unknown = cx
        .state()?
        .unknown_to
        .get(&turn)
        .cloned()
        .unwrap_or_default();
    let gate = w.gate.as_ref().map(|(name, _)| name.as_str());
    if let Some(name) =
        gate.filter(|g| !unknown.is_empty() && !positions.answers(g, turn, &unknown))
    {
        return Err(from_key(
            "flowcmd.word.gate_from_elsewhere",
            &[("name", name)],
        ));
    }
    let kept = |id: &String| w.keep.contains(id) && then.redo_asked.contains(id);
    let redo_stands: Vec<String> = then
        .redo_asked
        .iter()
        .filter(|e| kept(e))
        .cloned()
        .collect();
    // What the human said was seen is the list as it stood when they spoke.
    let mut came_later: Vec<String> = Vec::new();
    if w.seen {
        let left_out = left_out_of(&acts);
        came_later.extend(before.open_list.iter().filter_map(|o| match o {
            Open::Entry(id) if left_out.contains(id) => None,
            Open::Entry(id) if joins(id) => {
                (!unsealed.contains(id) || then.open_list.contains(o)).then(|| id.clone())
            }
            Open::Entry(_) => then.open_list.contains(o).then(|| match o {
                Open::Entry(id) | Open::Change(id) | Open::Redo(id) => id.clone(),
            }),
            _ => None,
        }));
        // Words about a list that had shown none of this say nothing of it.
        let on_list = |o: &&Open| matches!(o, Open::Entry(_));
        if !came_later.is_empty()
            && came_later.len() == before.open_list.iter().filter(on_list).count()
        {
            return Err(refuse_ids("flowcmd.word.list_later", &came_later));
        }
        let open = before.open_list.iter().filter_map(|o| match o {
            Open::Entry(id) if !came_later.contains(id) => Some(id),
            _ => None,
        });
        let closed: Vec<&String> = open.collect();
        refuse_seen_beyond(&text, &acts, &g, &closed, &all_ids, &names)?;
    }

    let newer_shown = newer_shown(&acts, &g, &then);

    // The reminder is due when this word ends the absent flag and something is left on the list, the lines
    // without a seal included.
    let left = !then.open_list.is_empty()
        || before
            .open_list
            .iter()
            .any(|o| matches!(o, Open::Entry(id) if joins(id) && !unsealed.contains(id)));
    let reminder = then.back == Some(turn) && left;
    let mut payload = word_recorded(turn, w.quote.trim(), after, &acts);
    keep_texts(&mut payload, &g);
    if let Some((_, read)) = &again {
        payload["final"] = read.json();
    }
    let said = Said {
        turn,
        quote: w.quote.trim().to_string(),
        caution: said::caution_of(cx.project(), &about, &acts),
        message: text.clone(),
        question: question.clone(),
    };
    let info = |name: &String| then.gates.iter().find(|i| &i.name == name);
    let outdated = w
        .gate
        .as_ref()
        .and_then(|(name, _)| info(name)?.outdated.clone());
    if let Some(d) = &outdated {
        payload["not_counted"] = serde_json::json!(said::outdated_words(d));
    }
    if !said.caution.is_empty() {
        payload["caution"] = serde_json::json!(said.caution);
    }
    if !unsealed.is_empty() {
        payload["unsealed"] = serde_json::json!(unsealed);
    }
    let mut items = vec![(WORD_RECORDED.to_string(), payload)];
    if reminder {
        items.push((REMINDER_GIVEN.to_string(), reminder_given(turn)));
    }
    let stored = append(cx, items)?;
    let seq = stored.first().and_then(|e| e["seq"].as_u64()).unwrap_or(0);
    if !cx.state()?.human_words.contains(&seq) {
        return Err(from_key("flowcmd.word.not_taken", &[]));
    }
    let word = rules::Word {
        covered: &unsealed,
        kept: &w.keep,
        turn,
        at: lines
            .iter()
            .find(|l| l["seq"].as_u64() == Some(turn))
            .map(crate::rulefiles::quick::said_at)
            .unwrap_or_default(),
        session: answered.map(|x| x.session.clone()).unwrap_or_default(),
        word: seq,
    };
    rules::settle_word(cx.project(), &word)?;
    Ok(WordDone {
        turn,
        acts,
        reminder,
        came_later,
        newer_shown,
        redo_stands,
        outdated,
        said,
    })
}

/// Whether the reminder to show the open list first is due, for the hook of a typed message that ended the
/// absent flag. It is recorded as given, so that it is given once. What is open without a seal counts too.
pub fn list_first(cx: &mut Cx) -> R<bool> {
    let mut g = gather_any(cx, Want::default()).or_else(|_| gather_log(cx))?;
    let Some(due) = own::standing(cx, &mut g)?.reminder else {
        return Ok(false);
    };
    append(
        cx,
        vec![(REMINDER_GIVEN.to_string(), reminder_given(due.turn))],
    )?;
    Ok(true)
}

/// Refuse a message that names another thing than the command settles and not all of what it settles: "N-2 is
/// fine" says nothing of N-1. A message that names nothing is about what it answers. The ids and the gates are
/// looked at apart, because one message can approve a gate and answer a line of the list.
fn refuse_other_names(
    text: &str,
    acts: &[Act],
    g: &Gathered,
    all_ids: &BTreeSet<String>,
    names: &Names,
    waiting: &[String],
) -> R<()> {
    let mut ids: BTreeSet<String> = BTreeSet::new();
    let mut gates: BTreeSet<String> = BTreeSet::new();
    let mut left_out: BTreeSet<String> = BTreeSet::new();
    for a in acts {
        match a {
            Act::ApproveGate { gate, except } => {
                gates.insert(gate.clone());
                left_out.extend(except.iter().cloned());
                // The words may speak of any promise on the page they approve.
                let page = g.log.opened.iter().rev().find(|o| &o.gate == gate);
                left_out.extend(
                    page.into_iter()
                        .flat_map(|o| &o.snapshot)
                        .map(|p| p.id.clone()),
                );
            }
            Act::ApproveChanges { items } | Act::RedoChanges { items } => {
                ids.extend(items.iter().map(|(id, _)| id.clone()));
            }
            Act::Keep { entries, .. } | Act::Redo { entries } => {
                ids.extend(entries.iter().cloned())
            }
            Act::LeaveOpen { entries } => left_out.extend(entries.iter().cloned()),
            Act::Seen | Act::LoosenMode | Act::SetAbsent { .. } => {}
        }
    }
    let named = |id: &String| said(names, text, id);
    let mut all_ids = all_ids.clone();
    all_ids.retain(|id| !left_out.contains(id));
    let all_gates: BTreeSet<String> = waiting.iter().cloned().collect();
    for (settled, all) in [(&ids, &all_ids), (&gates, &all_gates)] {
        if settled.is_empty() || settled.iter().all(named) {
            continue;
        }
        if let Some(other) = all.iter().find(|id| !settled.contains(*id) && named(id)) {
            let other = shown_as(names, text, other);
            return Err(from_key("decisions.turn.names_else", &[("other", &other)]));
        }
    }
    Ok(())
}

/// The promises on the page of the gate of these acts that the word leaves unapproved without naming them.
fn newer_shown(acts: &[Act], g: &Gathered, then: &Standing) -> Vec<String> {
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

/// The parts of a text between the signs in `ends`. A sign ends a part only before a space or the end, so an id such
/// as `N-1.2` stays whole. A line that ends with a colon goes on in the next one.
fn split_at<'a>(text: &'a str, ends: &str) -> Vec<(usize, &'a str)> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        let next = text[i + c.len_utf8()..].chars().next();
        let line_ends = c == '\n' && !text[start..i].trim_end().ends_with(':');
        if line_ends || (ends.contains(c) && next.is_none_or(char::is_whitespace)) {
            out.push((start, &text[start..i]));
            start = i + c.len_utf8();
        }
    }
    out.push((start, &text[start..]));
    out
}

/// The whole sentences of a message that the quoted words touch: "yes" out of "N-2: yes" speaks of N-2.
pub(crate) fn sentences_of<'a>(text: &'a str, quote: &str) -> Vec<&'a str> {
    let Some(from) = text.find(quote.trim()) else {
        return Vec::new();
    };
    let to = from + quote.trim().len();
    split_at(text, ".!?")
        .into_iter()
        .filter(|(at, s)| {
            let (a, b) = (from.max(*at), to.min(at + s.len()));
            a < b && !text[a..b].trim().is_empty()
        })
        .map(|(_, s)| s)
        .collect()
}

/// Refuse a command that settles more ids than the message names, once it names one: "N-1 is fine" is no yes to
/// N-2, and "keep D-1" says nothing of D-2. A message that names none of them is about what it answers.
fn refuse_unnamed(words: &str, acts: &[Act], names: &Names) -> R<()> {
    let (named, left): (Vec<String>, Vec<String>) = acts
        .iter()
        .filter_map(|a| match a {
            Act::ApproveChanges { items } | Act::RedoChanges { items } => {
                Some(items.iter().map(|(id, _)| id.clone()).collect())
            }
            Act::Keep { entries, .. } | Act::Redo { entries } => Some(entries.clone()),
            _ => None,
        })
        .flat_map(|ids: Vec<String>| ids)
        .partition(|id| said(names, words, id));
    if named.is_empty() || left.is_empty() {
        return Ok(());
    }
    Err(from_key(
        "flowcmd.word.only_some",
        &[("named", &named.join(", ")), ("ids", &left.join(", "))],
    ))
}

/// Refuse to take words on some ids as words about the whole list: "D-1 is fine" does not close D-2. Words that say
/// apart from any id that the list was seen are about all of it, whatever else the message names. `closed` are the
/// entries that `--seen` takes off the list.
fn refuse_seen_beyond(
    message: &str,
    acts: &[Act],
    g: &Gathered,
    closed: &[&String],
    all_ids: &BTreeSet<String>,
    names: &Names,
) -> R<()> {
    let seen = seen_words();
    // An id that is left out or taken back says nothing about the rest, and those of the page are about the gate. One that
    // is agreed to limits the message to it.
    let mut left_out = page_ids(acts, g);
    let mut agreed: BTreeSet<&String> = BTreeSet::new();
    for a in acts {
        match a {
            Act::ApproveGate { except: ids, .. } | Act::LeaveOpen { entries: ids } => {
                left_out.extend(ids.iter().cloned());
            }
            Act::RedoChanges { items } => left_out.extend(items.iter().map(|(id, _)| id.clone())),
            Act::Redo { entries } => left_out.extend(entries.iter().cloned()),
            Act::ApproveChanges { items } => agreed.extend(items.iter().map(|(id, _)| id)),
            Act::Keep { entries, .. } => agreed.extend(entries),
            Act::Seen | Act::LoosenMode | Act::SetAbsent { .. } => {}
        }
    }
    // Words that name the list itself speak of all of it, also beside an entry that the command keeps.
    let list = phrases("flowcmd.word.the_list");
    let of_all = |c: &&str| {
        let mut ids = all_ids.iter().filter(|id| said(names, c, id)).peekable();
        let of_list = first_hit(c, &list).is_some() && ids.clone().all(|id| agreed.contains(id));
        first_hit(c, &seen).is_some() && (ids.peek().is_none() || of_list)
    };
    if clauses_of(message).iter().any(of_all) {
        return Ok(());
    }
    let named = named_beside(names, message, all_ids, &left_out);
    let is_left =
        |id: &&&String| !named.contains(**id) && !left_out.contains(**id) && !agreed.contains(**id);
    let left: Vec<&str> = closed
        .iter()
        .filter(is_left)
        .map(|id| id.as_str())
        .collect();
    if named.is_empty() || left.is_empty() {
        return Ok(());
    }
    let named = named.into_iter().map(|id| shown_as(names, message, id));
    let named: Vec<String> = named.collect();
    Err(from_key(
        "flowcmd.word.only_some",
        &[("named", &named.join(", ")), ("ids", &left.join(", "))],
    ))
}

/// The words that say that the list was seen.
fn seen_words() -> Vec<String> {
    phrases("flowcmd.word.seen_words")
}

/// The phrases of a text of the strings.
fn phrases(key: &str) -> Vec<String> {
    let all = t(key, &[]);
    all.split('|').map(str::to_string).collect()
}

/// The clauses of a message, without the empty ones.
pub(crate) fn clauses_of(message: &str) -> Vec<&str> {
    split_at(message, ".!?,;:")
        .into_iter()
        .map(|(_, c)| c)
        .filter(|c| !c.trim().is_empty())
        .collect()
}

/// Whether the word "keep" stands in a text. Beside `--keep` it can be the yes.
pub(crate) fn says_keep(text: &str) -> bool {
    first_hit(text, &["keep".to_string()]).is_some()
}

/// The ids of the page of the gate of these acts.
fn page_ids(acts: &[Act], g: &Gathered) -> BTreeSet<String> {
    let gate = acts.iter().find_map(|a| match a {
        Act::ApproveGate { gate, .. } => Some(gate),
        _ => None,
    });
    let page = gate.and_then(|n| g.log.opened.iter().rev().find(|o| &o.gate == n));
    page.into_iter()
        .flat_map(|o| &o.snapshot)
        .map(|p| p.id.clone())
        .collect()
}

/// The words of refusal in a message, each with the text it stands in: its clause, and the clauses of nothing but ids on
/// either side. "N-1, N-2: no" and "redo N-1, N-2" say it of both. A clause with a word of either list of the policy
/// is more than ids.
fn refusals_in(
    message: &str,
    all_ids: &BTreeSet<String>,
    names: &Names,
    human: &crate::policy::HumanPol,
) -> Vec<(String, String)> {
    let clauses = clauses_of(message);
    let lists = Words::of(human);
    let refusing = |c: &str| lists.refusal_in(c);
    let only_ids = |c: &&str| {
        let answers = refusing(c).is_some() || first_hit(c, &human.approval_words).is_some();
        // What stands between ids is short: "and", "und", "&".
        let mut words = c
            .split_whitespace()
            .filter(|w| !w.contains(|x: char| x.is_ascii_digit()) && !names.files.is_file(w));
        !answers
            && words.all(|w| w.chars().count() <= 3)
            && all_ids.iter().any(|id| said(names, c, id))
    };
    let mut out = Vec::new();
    for (i, clause) in clauses.iter().enumerate() {
        let Some(word) = refusing(clause) else {
            continue;
        };
        let mut beside: Vec<&str> = clauses[..i]
            .iter()
            .rev()
            .take_while(|c| only_ids(c))
            .copied()
            .collect();
        beside.push(clause);
        beside.extend(clauses[i + 1..].iter().take_while(|c| only_ids(c)));
        out.push((word, beside.join(" ")));
    }
    out
}

/// Whether one of the acts approves, closes or loosens something.
fn agrees(acts: &[Act]) -> bool {
    acts.iter().any(|a| {
        !matches!(
            a,
            Act::Redo { .. }
                | Act::RedoChanges { .. }
                | Act::LeaveOpen { .. }
                | Act::SetAbsent { .. }
        )
    })
}

/// The one rule for words that approve, close or loosen: the whole message holds none of the policy's words of refusal
/// or of putting off. A message that holds one counts only through a command that leaves out every id beside such a word,
/// in `--except` or `--redo`, and only with a word of approval in it. A word of refusal beside no id
/// refuses the whole, and one beside an id that `--change` or `--keep` agrees to refuses that. Beside those two the word
/// "change" only says what they are about; with no id beside it that takes a word of approval.
/// With `--except` or `--redo` the word of approval is needed whether or not the message holds a word of refusal.
/// The engine reads no further into a sentence than this.
fn refuse_refusing(
    message: &str,
    acts: &[Act],
    w: &WordIn,
    all_ids: &BTreeSet<String>,
    names: &Names,
    human: &crate::policy::HumanPol,
    open_gate: Option<&str>,
) -> R<()> {
    let mut left: BTreeSet<&String> = BTreeSet::new();
    let mut agreed: BTreeSet<&String> = BTreeSet::new();
    // The gate, the list as seen and a looser judge cover more than the ids the command names.
    let mut covers_rest = false;
    for a in acts {
        match a {
            Act::ApproveGate { except, .. } => {
                covers_rest = true;
                left.extend(except);
            }
            Act::Seen | Act::LoosenMode => covers_rest = true,
            Act::RedoChanges { items } => left.extend(items.iter().map(|(id, _)| id)),
            Act::Redo { entries } | Act::LeaveOpen { entries } => left.extend(entries),
            Act::ApproveChanges { items } => agreed.extend(items.iter().map(|(id, _)| id)),
            Act::Keep { entries, .. } => agreed.extend(entries),
            Act::SetAbsent { .. } => {}
        }
    }
    if !agrees(acts) {
        return Ok(());
    }
    // No words of refusal of the default list, but a project may have them in its own.
    let about = ["change", "changes"];
    // For the list alone, the words that say it was seen are the yes.
    let says_seen = w.seen && first_hit(message, &seen_words()).is_some();
    let holds_keep = !w.keep.is_empty() && says_keep(message);
    let says_keep = holds_keep && open_gate.is_none();
    // Beside `--keep` the word "keep" is the yes, while no gate is open that it could be about. Each of the two covers
    // what its option names and no more, so what another option agrees to needs a word of approval. The list as seen
    // holds the entries that are kept, but no change.
    let keeps_change = acts.iter().any(|a| matches!(a, Act::ApproveChanges { .. }));
    let own_words = match (w.seen, w.keep.is_empty()) {
        (true, true) => says_seen,
        (true, false) => says_seen && (says_keep || !keeps_change),
        (false, _) => says_keep,
    };
    let others = w.gate.is_some() || !w.changes.is_empty() || w.loosen_mode;
    let approving = first_hit(message, &human.approval_words).is_some() || (own_words && !others);
    let mut refused = None;
    for (word, text) in refusals_in(message, all_ids, names, human) {
        let beside: Vec<&String> = all_ids.iter().filter(|id| said(names, &text, id)).collect();
        let of_agreed = match beside.is_empty() {
            true => !covers_rest && approving,
            false => beside.iter().all(|id| agreed.contains(*id)),
        };
        let others = human
            .refusal_words
            .iter()
            .filter(|w| !about.contains(&w.to_lowercase().as_str()));
        let others: Vec<String> = others.cloned().collect();
        if of_agreed && first_hit(&without(&text, &human.harmless_phrases), &others).is_none() {
            continue;
        }
        if beside.is_empty() || !beside.iter().all(|id| left.contains(*id)) {
            let mut no = from_key("flowcmd.word.refusing", &[("word", &word)]);
            let missing = beside.iter().filter(|id| !left.contains(**id));
            let missing: Vec<String> = missing.map(|id| shown_as(names, &text, id)).collect();
            if let (crate::refusal::Fail::Refused(r), false) = (&mut no, missing.is_empty()) {
                let ids = missing.join(", ");
                r.do_this
                    .push(t("flowcmd.word.beside_refusal", &[("ids", &ids)]));
            }
            return Err(no);
        }
        refused = Some(word);
    }
    match refused {
        Some(word) if !approving => {
            let mut no = from_key("flowcmd.word.only_refusing", &[("word", &word)]);
            if let (crate::refusal::Fail::Refused(r), Some(gate)) = (&mut no, open_gate) {
                if holds_keep {
                    let step = t("flowcmd.word.keep_beside_gate", &[("name", gate)]);
                    r.do_this.push(step);
                }
            }
            Err(no)
        }
        // Words on what is left out say nothing of the rest, also with no word of refusal among them.
        None if !approving && !left.is_empty() => {
            let ids: Vec<String> = left.into_iter().cloned().collect();
            Err(refuse_ids("flowcmd.word.only_left_out", &ids))
        }
        _ => Ok(()),
    }
}

/// Refuse to take words about a part as words about a whole gate: "N-2 is fine" approves none. Every id the message
/// names must be one the command carries, or it names every promise of the page, but for those left out or taken back. When
/// all it names is agreed to by another option, the gate needs a yes of its own.
fn refuse_part_only(
    words: &str,
    acts: &[Act],
    g: &Gathered,
    before: &Standing,
    all_ids: &BTreeSet<String>,
    names: &Names,
    approval_words: &[String],
) -> R<()> {
    let on_page = page_ids(acts, g);
    let off_page = |ids: Vec<&String>| -> Vec<String> {
        let ids = ids.into_iter().filter(|id| !on_page.contains(*id));
        ids.cloned().collect()
    };
    let mut carried: BTreeSet<String> = BTreeSet::new();
    let mut agreed: BTreeSet<String> = BTreeSet::new();
    let mut gate_name = None;
    for a in acts {
        match a {
            Act::ApproveGate { gate, except } => {
                gate_name = Some(gate);
                carried.extend(except.iter().cloned());
            }
            Act::RedoChanges { items } => carried.extend(items.iter().map(|(id, _)| id.clone())),
            Act::ApproveChanges { items } => {
                agreed.extend(off_page(items.iter().map(|(id, _)| id).collect()));
            }
            Act::Keep { entries, .. } => agreed.extend(off_page(entries.iter().collect())),
            Act::Redo { entries } | Act::LeaveOpen { entries } => {
                carried.extend(off_page(entries.iter().collect()));
            }
            Act::Seen | Act::LoosenMode | Act::SetAbsent { .. } => {}
        }
    }
    let Some(gate) = gate_name else {
        return Ok(());
    };
    carried.extend(agreed.iter().cloned());
    let mut named = named_beside(names, words, all_ids, &carried);
    let every = named.iter().all(|id| on_page.contains(*id))
        && on_page
            .iter()
            .all(|id| named.contains(id) || carried.contains(id));
    if named.is_empty() {
        // Words on what another option agrees to are no yes to the gate. It needs a yes of its own: apart from any id,
        // or a word of approval with the name of the gate, also beside an id that is agreed to.
        let of_gate = |c: &&str| {
            let (named, yes) = (holds_name(c, gate), first_hit(c, approval_words).is_some());
            let mut ids = all_ids.iter().filter(|id| said(names, c, id)).peekable();
            match ids.peek() {
                None => named || yes,
                Some(_) => named && yes && ids.all(|id| agreed.contains(id)),
            }
        };
        if clauses_of(words).iter().any(of_gate) {
            return Ok(());
        }
        let of_agreed = |id: &&String| agreed.contains(*id) && said(names, words, id);
        named = all_ids.iter().filter(of_agreed).collect();
        if named.is_empty() {
            return Ok(());
        }
    } else if every {
        return Ok(());
    }
    let ids: Vec<String> = named.into_iter().cloned().collect();
    let shown: Vec<String> = ids.iter().map(|id| shown_as(names, words, id)).collect();
    let mut no = refuse_ids("flowcmd.word.part_only", &shown);
    // The step that records words on a part alone works only for what is open.
    let (mut change, mut keep) = (Vec::new(), Vec::new());
    for id in ids {
        if before.open_changes.iter().any(|c| c.id == id) {
            change.push(id);
        } else if before.open_list.contains(&Open::Entry(id.clone())) {
            keep.push(id);
        }
    }
    if let crate::refusal::Fail::Refused(r) = &mut no {
        for (flag, ids) in [("--change", change), ("--keep", keep)] {
            if !ids.is_empty() {
                let places = [("flag", flag), ("ids", &ids.join(", "))];
                r.do_this.push(t("flowcmd.word.part_alone", &places));
            }
        }
    }
    Err(no)
}

/// Refuse a word that names something the human had not been shown when they spoke. Nothing is recorded then, so
/// the message can still carry its other acts.
fn refuse_later(acts: &[Act], then: &Standing, unsealed: &[String]) -> R<()> {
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
    if !entries.is_empty() {
        return Err(refuse_ids("flowcmd.word.entry_later", &entries));
    }
    Ok(())
}

/// One act of a word as a sentence.
pub(crate) fn act_text(act: &Act) -> String {
    let join = |v: &[String]| v.join(", ");
    let ids = |items: &[(String, Option<String>)]| {
        let ids: Vec<&str> = items.iter().map(|(i, _)| i.as_str()).collect();
        ids.join(", ")
    };
    match act {
        Act::ApproveGate { gate, except } if except.is_empty() => {
            t("flowcmd.word.done.gate", &[("name", gate)])
        }
        Act::ApproveGate { gate, except } => t(
            "flowcmd.word.done.gate_except",
            &[("name", gate), ("ids", &join(except))],
        ),
        Act::ApproveChanges { items } => t("flowcmd.word.done.changes", &[("ids", &ids(items))]),
        Act::RedoChanges { items } => t("flowcmd.word.done.redo_changes", &[("ids", &ids(items))]),
        Act::Seen => t("flowcmd.word.done.seen", &[]),
        Act::Keep { entries, .. } => t("flowcmd.word.done.keep", &[("ids", &join(entries))]),
        Act::LeaveOpen { entries } => t("flowcmd.word.done.left_open", &[("ids", &join(entries))]),
        Act::Redo { entries } => t("flowcmd.word.done.redo", &[("ids", &join(entries))]),
        Act::LoosenMode => t("flowcmd.word.done.loosen", &[]),
        Act::SetAbsent { on: true } => t("flowcmd.word.done.absent", &[]),
        Act::SetAbsent { on: false } => t("flowcmd.word.done.back", &[]),
    }
}

/// The words `bf word` prints: what was recorded, then the reminder when one is due.
pub fn done_text(d: &WordDone) -> String {
    let join = |v: &[String]| v.join(", ");
    let mut lines = vec![t(
        "flowcmd.word.done.recorded",
        &[("turn", &d.turn.to_string())],
    )];
    lines.extend(said::lines(&d.said));
    for a in &d.acts {
        lines.push(match a {
            Act::ApproveGate { gate, .. } if d.outdated.is_some() => {
                said::outdated_line(gate, &d.outdated.clone().unwrap_or_default())
            }
            Act::Keep { entries, named } => {
                let kept: Vec<String> = entries
                    .iter()
                    .filter(|e| !d.redo_stands.contains(e))
                    .cloned()
                    .collect();
                if kept.is_empty() {
                    continue;
                }
                act_text(&Act::Keep {
                    entries: kept,
                    named: named.clone(),
                })
            }
            other => act_text(other),
        });
    }
    if !d.redo_stands.is_empty() {
        lines.push(t(
            "flowcmd.word.done.redo_stands",
            &[("ids", &join(&d.redo_stands))],
        ));
    }
    if !d.newer_shown.is_empty() {
        lines.push(t(
            "flowcmd.word.done.newer_shown",
            &[("ids", &join(&d.newer_shown))],
        ));
    }
    if !d.came_later.is_empty() {
        lines.push(t(
            "flowcmd.word.done.came_later",
            &[("ids", &join(&d.came_later))],
        ));
    }
    if d.reminder {
        lines.push(t("flowcmd.word.done.reminder", &[]));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sentences_are_those_the_quoted_words_touch() {
        let text = "Approve the plan, N-1.2 looks great: yes. Keep the guesses!";
        let first = "Approve the plan, N-1.2 looks great: yes";
        assert_eq!(sentences_of(text, "yes"), [first]);
        assert_eq!(sentences_of(text, "the guesses"), [" Keep the guesses"]);
        assert_eq!(sentences_of(text, text).len(), 2);
        assert_eq!(sentences_of("Go", "Go"), ["Go"]);
        assert!(sentences_of("Go", "Stop").is_empty());
        assert_eq!(
            sentences_of("Так, N-2 добре. Ні", "добре"),
            ["Так, N-2 добре"]
        );
        assert_eq!(sentences_of("N-2:\nyes", "yes"), ["N-2:\nyes"]);
        assert_eq!(sentences_of("Fine\nyes", "yes"), ["yes"]);
        assert_eq!(sentences_of("N-1 yes,\nN-2 no", "N-1 yes"), ["N-1 yes,"]);
        let clauses: Vec<&str> = split_at(first, ",;:").into_iter().map(|(_, c)| c).collect();
        assert_eq!(clauses, ["Approve the plan", " N-1.2 looks great", " yes"]);
    }

    #[test]
    fn a_word_that_joins_ids_names_its_ends_and_an_id_with_a_dash_stays_whole() {
        let ids = ["N-1", "N-2", "N-3", "N-1.2", "N-1-2", "R2-1", "R2-2"];
        let ids = ids.map(String::from);
        let names = Names::new(ids.iter(), Default::default());
        for (text, named) in [
            ("N-1/N-2 are fine", &["N-1", "N-2"][..]),
            ("(N-1/N-2)", &["N-1", "N-2"]),
            ("N-1/3 are fine", &["N-1", "N-3"]),
            ("N-1-N-3 are fine", &["N-1", "N-3"]),
            ("N-1–N-3, yes", &["N-1", "N-3"]),
            ("N-1/9 are fine", &["N-1"]),
            ("R2-1/R2-2 are fine", &["R2-1", "R2-2"]),
            ("R2-1/2 are fine", &["R2-1", "R2-2"]),
            ("N-1-2 is fine", &["N-1-2"]),
            ("chg-N-1 is fine", &["N-1"]),
            ("list.N-2 is fine", &["N-2"]),
            ("N-1.2 is fine", &["N-1.2"]),
            ("N-2—yes", &["N-2"]),
            ("N-9/N-2 are fine", &["N-2"]),
            ("see docs/N-2/a.md", &[]),
        ] {
            let got: Vec<&String> = ids.iter().filter(|id| said(&names, text, id)).collect();
            assert_eq!(got, named, "{text}");
        }
    }

    #[test]
    fn a_clause_of_ids_alone_stands_beside_the_word_of_refusal_next_to_it() {
        let ids: BTreeSet<String> = ["N-1", "N-2", "N-3"].map(String::from).into();
        let names = Names::new(ids.iter(), Default::default());
        let human = crate::policy::HumanPol::default();
        for (text, beside) in [
            ("N-1, N-2: no", &["N-1", "N-2"][..]),
            ("N-1 and N-2: not ready", &["N-1", "N-2"]),
            ("Yes, but redo N-1, N-2", &["N-1", "N-2"]),
            ("Yes, but redo N-1, N-2 and N-3.", &["N-1", "N-2", "N-3"]),
            ("Yes, but not yet: N-1", &["N-1"]),
            ("N-1 is fine, N-2 not", &["N-2"]),
            ("N-1 yes, N-2 no", &["N-2"]),
            ("Yes, N-1. No", &["N-1"]),
            ("No, look at N-1", &[]),
        ] {
            let found = refusals_in(text, &ids, &names, &human);
            assert_eq!(found.len(), 1, "{text}");
            let got: Vec<&String> = ids
                .iter()
                .filter(|id| said(&names, &found[0].1, id))
                .collect();
            assert_eq!(got, beside, "{text}");
        }
    }
}

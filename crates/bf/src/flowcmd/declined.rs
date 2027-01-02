//! The proposed rules that a message turns down, for the check of the words of refusal in it.

use super::clauses::clauses_of;
use super::said::caution_of;
use super::uncounted;
use super::word::{left_out_of, refuse_entries, refuse_without_text, WordIn};
use crate::events::Place;
use crate::flow::decide::{Act, Open, Standing};
use crate::refusal::{from_key, Fail, R};
use crate::rulefiles::ask::{named_since, refuse_older};
use crate::rulefiles::quick::{said_at, Message};
use crate::rulefiles::seen::Seen;
use crate::rulefiles::{list as rules, plain_answer};
use crate::state::own_words;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;
use std::collections::BTreeSet;

/// The message at `turn`, as the check of newer words needs it.
#[derive(Clone, Copy)]
pub(super) struct Turn<'a> {
    pub seq: u64,
    pub text: &'a str,
    pub question: &'a str,
    pub picked: bool,
    pub lines: &'a [Value],
}

impl Turn<'_> {
    /// The line of the intent's log at `seq`, as a place that messages are older or newer than.
    fn at(&self, cx: &Cx, seq: u64) -> Message {
        let line = self.lines.iter().find(|l| l["seq"].as_u64() == Some(seq));
        Message {
            log: Place::Intent.show(cx.project()),
            seq,
            at: line.map(said_at).unwrap_or_default(),
        }
    }
}

/// The rules that a word leaves on the list although it covers it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Left {
    /// The words do not answer them.
    pub unanswered: Vec<String>,
    /// Another message of the human named them since the list was shown, so the list as seen does not close them.
    pub named: Vec<String>,
}

impl Left {
    pub fn contains(&self, id: &String) -> bool {
        self.unanswered.contains(id) || self.named.contains(id)
    }

    /// What the answer of the command says of them.
    pub(super) fn lines(&self) -> Vec<String> {
        let line = |key: &str, ids: &[String]| {
            (!ids.is_empty()).then(|| t(key, &[("ids", &own_words::entries(ids))]))
        };
        let both = [
            line("rules.answer.left_open", &self.unanswered),
            line("rules.answer.left_named", &self.named),
        ];
        let mut lines: Vec<String> = both.into_iter().flatten().collect();
        lines.extend(steps(&self.named));
        lines
    }
}

/// How each of these rule entries is answered by its id. A proposed change and a change by hand take other steps.
fn steps(ids: &[String]) -> Vec<String> {
    let line = |key: &str, by_hand: bool| {
        let of_kind = ids.iter().filter(|id| rules::is_outside(id) == by_hand);
        let ids: Vec<&str> = of_kind.map(String::as_str).collect();
        (!ids.is_empty()).then(|| t(key, &[("ids", &ids.join(", "))]))
    };
    let both = [
        line("rules.answer.step.proposal", false),
        line("rules.answer.step.outside", true),
    ];
    both.into_iter().flatten().collect()
}

/// The "no" to a list that was seen when the human named all that it would close.
fn refuse_named(named: &[String]) -> Fail {
    let (ids, steps) = (named.join(", "), steps(named).join(" "));
    from_key("rules.answer.named", &[("ids", &ids), ("steps", &steps)])
}

/// Take the rules out of what a word covers that it must leave on the list, and give them. A picked answer does not say
/// what of its question it is about.
pub(super) fn left_open(cx: &mut Cx, w: &WordIn, covered: &mut Vec<String>, said: Turn) -> R<Left> {
    let seen = (w.seen && !said.picked).then_some(said.text);
    let mut left = Left {
        unanswered: match w.seen {
            true => plain_answer::left_open(cx.project(), covered, &w.keep, seen),
            // A yes to a gate alone answers no proposal, also none that can no longer be made.
            false => {
                let proposed = rules::proposed(cx.project());
                let stays = |id: &&String| proposed.contains_key(*id) && !w.keep.contains(id);
                covered.iter().filter(stays).cloned().collect()
            }
        },
        named: Vec::new(),
    };
    if w.seen {
        let list = Seen::of(said.lines);
        let by_list = covered.iter().filter(|id| !w.keep.contains(id));
        let shown = by_list.filter_map(|id| {
            let at = list.last_before(id, said.seq, &[])?;
            Some((id.clone(), said.at(cx, at)))
        });
        let shown: Vec<_> = shown.collect();
        let named = named_since(cx, &said.at(cx, said.seq), &shown)?;
        left.unanswered.retain(|id| !named.contains(id));
        left.named.extend(named);
    }
    covered.retain(|id| !left.contains(id));
    Ok(left)
}

/// The entries of the list as it stood that a word on the whole list leaves open.
pub(super) fn still_open(
    acts: &[Act],
    before: &Standing,
    then: &Standing,
    unsealed: &[String],
) -> Vec<String> {
    let left_out = left_out_of(acts);
    let entries = before.open_list.iter().filter_map(|o| match o {
        Open::Entry(id) if !left_out.contains(id) => Some((o, id)),
        _ => None,
    });
    let stays = |(o, id): &(&Open, &String)| {
        then.open_list.contains(o) || (rules::joins(id) && !unsealed.contains(id))
    };
    entries.filter(stays).map(|(_, id)| id.clone()).collect()
}

/// The "no" to a list that was seen when the word closes nothing on it, and the entries that it closes. Beside a
/// gate, a looser judge or the absent flag the rules that it leaves open count as closed too: words on one of them alone are
/// none about the whole.
pub(super) fn closed_as_seen<'a>(
    (p, lines): (&Project, &[Value]),
    before: &'a Standing,
    came_later: &[String],
    rules_left: &Left,
    gone: &BTreeSet<String>,
    w: &WordIn,
) -> R<Vec<&'a String>> {
    let beside_more = w.gate.is_some() || w.loosen_mode || w.absent == Some(true);
    let came_later: Vec<String> = came_later
        .iter()
        .filter(|id| !beside_more || !rules_left.contains(id))
        .cloned()
        .collect();
    let on_list = before.open_list.iter().filter_map(|o| match o {
        Open::Entry(id) => Some(id),
        _ => None,
    });
    let on_list: Vec<&String> = on_list.collect();
    if came_later.is_empty() || came_later.len() < on_list.len() {
        let closed = on_list.into_iter().filter(|id| !came_later.contains(id));
        return Ok(closed.collect());
    }
    // Words about a list that had shown none of this say nothing of it.
    Err(match (&rules_left.unanswered[..], &rules_left.named[..]) {
        ([], []) if came_later.iter().all(|id| gone.contains(id)) => {
            refuse_without_text(&came_later)
        }
        ([], []) => uncounted::refuse_entries(p, lines, &came_later),
        ([], named) => refuse_named(named),
        (open, _) => refuse_entries("rules.answer.seen", open),
    })
}

/// The "no" to a list that was seen when the message names a proposed change: `--seen` settles none, and neither does `--keep` with
/// words that ask for it.
pub(super) fn refuse_as_seen(named: &BTreeSet<&String>) -> R<()> {
    let proposed = named.iter().map(|id| id.as_str());
    let proposed = proposed.filter(|id| rules::is_proposal(id));
    let proposed: Vec<String> = proposed.map(str::to_string).collect();
    match proposed.is_empty() {
        true => Ok(()),
        false => Err(refuse_entries("rules.answer.seen", &proposed)),
    }
}

/// The caution for a message, without what it says of the proposed changes that it turns down: there a word of refusal is what the
/// command is about, and the engine has read the whole message for it ([`plain_answer`]). `names` says whether a part of the
/// message names an id.
pub(super) fn caution(
    p: &Project,
    message: &str,
    acts: &[Act],
    names: &dyn Fn(&str, &str) -> bool,
) -> String {
    let mut turned_down: Vec<&String> = Vec::new();
    let mut others: Vec<Act> = Vec::new();
    for a in acts {
        match a {
            Act::Keep { entries, .. } => {
                turned_down.extend(entries.iter().filter(|id| rules::is_proposal(id)));
                if entries.iter().any(|id| !rules::is_proposal(id)) {
                    others.push(a.clone());
                }
            }
            _ => others.push(a.clone()),
        }
    }
    if turned_down.is_empty() {
        return caution_of(p, message, acts);
    }
    let is_other = |c: &&str| !turned_down.iter().any(|id| names(c, id));
    let rest: Vec<&str> = clauses_of(message).into_iter().filter(is_other).collect();
    caution_of(p, &rest.join("\n"), &others)
}

/// What the message says no to and the command closes with that, and the gate that is open.
pub(super) struct Declined<'a> {
    /// The proposed changes of rule files that the human does not want.
    pub ids: BTreeSet<String>,
    /// The others that they do not want either, and that the command does not name.
    unnamed: BTreeSet<String>,
    /// The command does nothing but close entries.
    only_keeps: bool,
    pub open_gate: Option<&'a str>,
}

impl<'a> Declined<'a> {
    /// Refuses a Keep that the message does not ask for, and one that a newer message turns around.
    pub fn of(cx: &mut Cx, w: &WordIn, before: &'a Standing, said: Turn) -> R<Declined<'a>> {
        let text = said.text;
        rules::refuse_keep(cx.project(), &w.keep, &w.quote, said.question, text)?;
        refuse_older(cx, &said.at(cx, said.seq), &w.keep)?;
        let open = before.gates.iter().find(|i| i.is_open());
        Ok(Declined {
            ids: plain_answer::declined(cx.project(), &w.keep, text)?,
            unnamed: plain_answer::declined_too(cx.project(), &w.keep, text),
            only_keeps: WordIn {
                keep: Vec::new(),
                ..w.clone()
            }
            .settles_nothing(),
            open_gate: open.map(|i| i.name.as_str()),
        })
    }

    /// The same with no "no" taken for the command's own: for a gate, a looser judge and the absent flag a word of refusal
    /// counts whatever it is about.
    pub fn as_any_other(&self) -> Declined<'a> {
        Declined {
            ids: BTreeSet::new(),
            unnamed: BTreeSet::new(),
            only_keeps: false,
            open_gate: self.open_gate,
        }
    }

    /// The "no" to a command that leaves out a rule which the message turns down as well: it goes into the same option.
    pub fn refuse_unnamed(&self, beside: &[&String]) -> R<()> {
        let is_no = |id: &&String| self.ids.contains(*id) || self.unnamed.contains(*id);
        if beside.is_empty() || !beside.iter().all(is_no) {
            return Ok(());
        }
        let all: Vec<&str> = self.ids.union(&self.unnamed).map(String::as_str).collect();
        Err(from_key("rules.answer.all", &[("ids", &all.join(","))]))
    }

    /// Whether a word of refusal beside these ids is the no that the command carries out. One beside no id counts as that when
    /// the command does nothing else.
    pub fn says(&self, beside: &[&String], agreed: &BTreeSet<&String>) -> bool {
        match beside.is_empty() {
            true => {
                self.only_keeps
                    && !self.ids.is_empty()
                    && agreed.iter().all(|id| self.ids.contains(*id))
            }
            false => beside.iter().all(|id| self.ids.contains(*id)),
        }
    }
}

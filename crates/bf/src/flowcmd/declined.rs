//! The proposed rules that a message turns down, for the check of the words of refusal in it.

use super::word::{refuse_ids, WordIn};
use crate::flow::decide::{Open, Standing};
use crate::refusal::{from_key, R};
use crate::rulefiles::{list as rules, plain_answer};
use crate::statecache::Cx;
use std::collections::BTreeSet;

/// Take the proposed rules out of what a word covers that it must leave on the list, and give them. A picked answer does not say
/// what of its question it is about.
pub(super) fn left_open(
    cx: &Cx,
    w: &WordIn,
    covered: &mut Vec<String>,
    text: &str,
    picked: bool,
) -> Vec<String> {
    let seen = (w.seen && !picked).then_some(text);
    let left = plain_answer::left_open(cx.project(), covered, &w.keep, seen);
    covered.retain(|id| !left.contains(id));
    left
}

/// The "no" to a list that was seen when the word closes nothing on it, and the entries that it closes.
pub(super) fn closed_as_seen<'a>(
    before: &'a Standing,
    came_later: &[String],
    rules_left: &[String],
) -> R<Vec<&'a String>> {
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
    Err(match rules_left.is_empty() {
        true => refuse_ids("flowcmd.word.list_later", came_later),
        false => from_key("rules.answer.seen", &[("ids", &rules_left.join(", "))]),
    })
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
    /// Refuses a Keep that the message does not ask for.
    pub fn of(
        cx: &Cx,
        w: &WordIn,
        before: &'a Standing,
        question: &str,
        text: &str,
    ) -> R<Declined<'a>> {
        rules::refuse_keep(cx.project(), &w.keep, &w.quote, question, text)?;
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

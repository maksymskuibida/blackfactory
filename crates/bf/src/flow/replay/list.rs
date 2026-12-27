//! The entries of the open list and of the notes: where each was filed and shown, which the human covered, and which
//! they asked to redo.

use super::super::event::EntryId;
use super::gates::GateState;
use super::word::Word;
use super::Parts;
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Default)]
pub(in crate::flow) struct List {
    /// Each entry, and whether it is important.
    pub(in crate::flow) entries: Vec<(EntryId, bool)>,
    pub(in crate::flow) covered: HashSet<EntryId>,
    /// The entries the human asked to redo that are not recorded redone.
    pub(in crate::flow) redo: BTreeSet<EntryId>,
    /// Where each entry, as it was filed or redone last, was put in front of the human.
    pub(in crate::flow) shown: HashMap<EntryId, Vec<usize>>,
    /// Where each entry was last filed.
    filed: HashMap<EntryId, usize>,
    /// Every redo the human asked for: where, and where it was recorded done.
    waited: Vec<(EntryId, usize, Option<usize>)>,
    redo_at: HashMap<EntryId, usize>,
}

impl List {
    /// File an entry on the open list. An entry id used again counts as a new entry: a note becomes important
    /// when the same id is filed as important, and an earlier cover of the id no longer holds.
    pub(super) fn file(&mut self, at: usize, id: &str, important: bool) {
        self.filed.insert(id.to_string(), at);
        self.shown.remove(id);
        match self.entries.iter_mut().find(|(e, _)| e == id) {
            None => self.entries.push((id.to_string(), important)),
            Some((_, imp)) => {
                if important {
                    *imp = true;
                    self.covered.remove(id);
                }
            }
        }
    }

    /// Of the entries that a page says it shows, those it can show: they exist, and whoever opened the gate knew them.
    pub(super) fn there(&self, parts: &Parts, shown: &[EntryId]) -> Vec<EntryId> {
        let exists = |e: &&EntryId| self.entries.iter().any(|(x, _)| x == *e);
        let is_hidden = |e: &EntryId| self.filed.get(e).is_some_and(|f| parts.hidden(*f));
        let there = shown.iter().filter(exists).filter(|e| !is_hidden(e));
        there.cloned().collect()
    }

    pub(super) fn shown_in_a_list(&mut self, parts: &Parts, at: usize, listed: &[EntryId]) {
        for e in listed {
            if self.filed.get(e).is_some_and(|f| !parts.hidden(*f)) {
                self.shown.entry(e.clone()).or_default().push(at);
            }
        }
    }

    pub(super) fn shown_on_a_page(&mut self, parts: &Parts, at: usize, g: &GateState) {
        for e in &g.shown {
            if self.is_of_page(g, e, |f| parts.hidden(f)) {
                self.shown.entry(e.clone()).or_default().push(at);
            }
        }
    }

    /// Whether an entry is still the one that the page of a gate showed: it was not filed anew or redone after the
    /// page was made, and it is not one that a sync put before the page.
    fn is_of_page(&self, g: &GateState, id: &str, hidden: impl Fn(usize) -> bool) -> bool {
        let filed = self.filed.get(id);
        filed < Some(&g.opened) && !filed.is_some_and(|f| hidden(*f))
    }

    /// The entries of the page of a gate that were filed anew or redone after it was made.
    pub(super) fn changed_since(&self, g: &GateState) -> Vec<EntryId> {
        let changed = |e: &&EntryId| self.filed.get(*e) >= Some(&g.opened);
        g.shown.iter().filter(changed).cloned().collect()
    }

    pub(super) fn redone(&mut self, parts: &Parts, at: usize, entry: &str) {
        // A redo that was asked elsewhere meanwhile is another one.
        let another = self.redo_at.get(entry).is_some_and(|a| parts.hidden(*a));
        if another || !self.redo.remove(entry) {
            return;
        }
        for w in self.waited.iter_mut().filter(|w| w.0 == entry) {
            w.2.get_or_insert(at);
        }
        self.covered.remove(entry);
        self.filed.insert(entry.to_string(), at);
        self.shown.remove(entry);
    }

    /// The entry asks nothing any more. A redo that the human asked for stays, and so does an entry that was filed
    /// elsewhere meanwhile.
    pub(super) fn settled(&mut self, parts: &Parts, entry: &str) {
        let is_known = self.filed.get(entry).is_some_and(|f| !parts.hidden(*f));
        if is_known && !self.redo.contains(entry) {
            self.covered.insert(entry.to_string());
        }
    }

    /// Whether the human waited for a redo when the message was written or recorded.
    pub(super) fn waits_for_a_redo(&self, word: &Word) -> bool {
        self.waited
            .iter()
            .any(|(_, asked, done)| *asked < word.at && done.is_none_or(|d| d > word.spoken))
    }

    /// Whether an entry was filed before the message.
    fn stood_before(&self, word: &Word, parts: &Parts, id: &str) -> bool {
        self.filed.get(id).is_some_and(|f| word.stood(parts, *f))
    }

    /// Whether a list or a page had shown the entry before the message as it is now.
    fn was_seen(&self, word: &Word, parts: &Parts, id: &str) -> bool {
        let shown = self.shown.get(id);
        self.stood_before(word, parts, id)
            && shown.is_some_and(|s| s.iter().any(|s| word.stood(parts, *s)))
    }

    // A redo asked ends any cover, so a cover given for an entry the human asks to redo (in this word or before) never
    // shows: the entry is on the list as "redo asked".

    /// The yes to a gate covers the entries of its page.
    pub(super) fn cover_page(&mut self, word: &Word, parts: &Parts, g: &GateState) {
        for e in &g.shown {
            let is_of_page = self.is_of_page(g, e, |f| word.hides(parts, f));
            if is_of_page && !word.left_open.contains(&e) {
                self.covered.insert(e.clone());
            }
        }
    }

    pub(super) fn cover_seen(&mut self, word: &Word, parts: &Parts) {
        for (e, _) in &self.entries {
            if self.was_seen(word, parts, e) && !word.left_open.contains(&e) {
                self.covered.insert(e.clone());
            }
        }
    }

    pub(super) fn keep(&mut self, word: &Word, parts: &Parts, ids: &[EntryId], named: &[EntryId]) {
        for id in ids {
            let by_name = named.contains(id) && self.stood_before(word, parts, id);
            if by_name || self.was_seen(word, parts, id) {
                self.covered.insert(id.clone());
            }
        }
    }

    pub(super) fn ask_redo(&mut self, at: usize, ids: &[EntryId]) {
        for id in ids {
            if !self.entries.iter().any(|(e, imp)| e == id && *imp) {
                continue;
            }
            if self.redo.insert(id.clone()) {
                self.waited.push((id.clone(), at, None));
            }
            self.redo_at.insert(id.clone(), at);
            self.covered.remove(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::flow::decide::{decide, Act, Content, Ev, Input, JudgeMode, Open};

    fn open(events: &[Ev]) -> Vec<Open> {
        let content = Content {
            repos: Vec::new(),
            clean: true,
        };
        let input = Input {
            events,
            promises: &[],
            content: &content,
            mode: JudgeMode::Normal,
        };
        decide(&input).open_list
    }

    #[test]
    fn a_settled_entry_is_open_no_more_until_it_is_filed_again_and_a_redo_stays() {
        let filed = Ev::Decision {
            id: "D".into(),
            important: true,
        };
        let settled = Ev::Settled { entry: "D".into() };
        let redo = Ev::Word {
            turn: 1,
            human: true,
            acts: vec![Act::Redo {
                entries: vec!["D".into()],
            }],
        };
        let is_open = [Open::Entry("D".into())];
        assert!(open(&[filed.clone(), settled.clone()]).is_empty());
        assert_eq!(open(&[settled.clone(), filed.clone()]), is_open);
        let again = [filed.clone(), settled.clone(), filed.clone()];
        assert_eq!(open(&again), is_open);
        let asked = [filed.clone(), redo, settled.clone()];
        assert_eq!(open(&asked), [Open::Redo("D".into())]);
        // The note was written on another machine, which did not know the entry.
        let part = Ev::Part {
            part: 1,
            hides: vec![(0, 0)],
        };
        assert_eq!(open(&[filed, part, settled]), is_open);
    }
}

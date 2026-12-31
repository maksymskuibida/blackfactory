//! The human's word: one turn of the human, and what each of its acts covers.

use super::super::event::{Act, EntryId, Fp, GateKind, Id, NoWhy};
use super::super::standing::Outdated;
use super::gates::outdated;
use super::{Facts, Parts};
use std::collections::{BTreeMap, HashSet};

/// One turn of the human. What they could answer to is what stood before the message and what a sync put neither
/// before the message nor before the line that records it.
pub(super) struct Word<'a> {
    turn: u64,
    /// Where the line stands that records the word.
    pub(super) at: usize,
    /// Where the message stands.
    pub(super) spoken: usize,
    /// The parts of the log that it did not know.
    unknown: Vec<(u64, u64)>,
    /// What was approved before the word. A gate approved in the same word moves what a change is compared with, and the
    /// human saw the change against what was approved then.
    pub(super) base: BTreeMap<Id, Fp>,
    /// The promises whose change is to be taken back. They are left out of the gate that the same word approves.
    pub(super) redone: HashSet<&'a Id>,
    /// The entries that the word leaves on the list.
    pub(super) left_open: Vec<&'a EntryId>,
    asks_redo: bool,
}

impl Word<'_> {
    /// Whether what stands at this place is among what the word did not know.
    pub(super) fn hides(&self, parts: &Parts, at: usize) -> bool {
        parts.within(&self.unknown, at)
    }

    /// Whether what stands at this place stood in front of the human when they wrote the message.
    pub(super) fn stood(&self, parts: &Parts, at: usize) -> bool {
        at < self.spoken && !self.hides(parts, at)
    }
}

impl<'a> Facts<'a> {
    /// Read a word of the human that was not read before.
    pub(super) fn word(&mut self, at: usize, turn: u64, acts: &'a [Act]) {
        let (spoken, unknown) = self.said.get(&turn).copied().unwrap_or((at, &[]));
        let mut word = Word {
            turn,
            at,
            spoken,
            unknown: [unknown, self.parts.hides].concat(),
            base: self.texts.approved.clone(),
            redone: HashSet::new(),
            left_open: Vec::new(),
            asks_redo: false,
        };
        for act in acts {
            match act {
                Act::RedoChanges { items } => {
                    word.redone.extend(items.iter().map(|(id, _)| id));
                    word.asks_redo |= !items.is_empty();
                }
                Act::Redo { entries } => word.asks_redo |= !entries.is_empty(),
                Act::LeaveOpen { entries } => word.left_open.extend(entries),
                _ => {}
            }
        }
        for act in acts {
            self.act(&word, act);
        }
    }

    fn act(&mut self, word: &Word, act: &'a Act) {
        match act {
            Act::ApproveGate { gate, except } => self.approve_gate(word, gate, except),
            Act::TurnDown { gate, why } => self.turn_down(word, gate, *why),
            Act::BuildWaits { gate } => self.build_waits(word, gate),
            Act::Build { gate } => self.build(word, gate),
            Act::ApproveChanges { items } => self.texts.approve(word, &self.parts, items),
            Act::RedoChanges { items } => self.texts.take_back(items),
            Act::Seen => self.list.cover_seen(word, &self.parts),
            Act::Keep { entries, named } => self.list.keep(word, &self.parts, entries, named),
            Act::Redo { entries } => self.list.ask_redo(word.at, entries),
            Act::LeaveOpen { .. } => {}
            Act::LoosenMode => {
                // Words that the human wrote before the mode was set are about something else.
                let mut set_at = self.judge.set_at.iter();
                self.judge.loosen_allowed |= set_at.all(|a| word.stood(&self.parts, *a));
            }
            Act::SetAbsent { on } => {
                // So are words written before the flag was moved last.
                let stood = |a: &usize| *a == word.at || word.stood(&self.parts, *a);
                let after = self.absence.set_at.iter().all(stood);
                self.absence.set_at.push(word.at);
                if after {
                    self.absence.set(*on, word.turn);
                }
            }
        }
    }

    /// A no to the page of a gate. It takes no approval back that was recorded before it.
    fn turn_down(&mut self, word: &Word, gate: &str, why: NoWhy) {
        let Some(g) = self.gates.named(gate) else {
            return;
        };
        let is_linked = g.linked.iter().any(|l| word.stood(&self.parts, *l));
        if !is_linked || g.approved {
            return;
        }
        g.turned_down.push((word.spoken, why));
        self.texts.turn_down(word.spoken, &g.snapshot);
    }

    /// The mark on an approved design: its build waits. A word that did not know this opening says nothing of it.
    fn build_waits(&mut self, word: &Word, gate: &str) {
        let parts = &self.parts;
        let Some(g) = self.gates.named(gate) else {
            return;
        };
        if g.kind == GateKind::Design && g.approved && !word.hides(parts, g.opened) {
            g.build_waits = Some(word.spoken);
        }
    }

    /// The human's word to build. One that was written before the mark, or did not know it, is about something else.
    fn build(&mut self, word: &Word, gate: &str) {
        let parts = &self.parts;
        let Some(g) = self.gates.named(gate) else {
            return;
        };
        if g.build_waits.is_some_and(|at| word.stood(parts, at)) {
            g.build_waits = None;
        }
    }

    fn approve_gate(&mut self, word: &Word, gate: &'a str, except: &[Id]) {
        let parts = &self.parts;
        let read = self.gates.reread.get(&(word.turn, gate));
        let Some((_, g)) = self.gates.all.iter_mut().find(|(n, _)| n == gate) else {
            return;
        };
        let is_linked = g.linked.iter().any(|l| word.stood(parts, *l));
        let is_older = g.turned_down.iter().any(|(no, _)| !word.stood(parts, *no));
        if !is_linked || is_older || word.hides(parts, g.opened) || g.approved {
            return;
        }
        // A final gate is approved only when a design gate was approved before it and a verification that counts exists
        // (the commands refuse to open it otherwise).
        let is_final = g.kind == GateKind::Final;
        if is_final && !(self.gates.design_approved && self.verifications.any_is_recorded()) {
            return;
        }
        let mode = self.judge.mode;
        let texts = &mut self.texts;
        let newer = texts.approve_page(word, parts, mode, &g.snapshot, except);
        texts.keep_first(g.kind == GateKind::Design);
        g.outdated = None;
        if is_final {
            let left_open = word.left_open.iter().copied();
            let differs = Outdated {
                left_out: except.iter().chain(left_open).cloned().collect(),
                newer,
                changed: self.list.changed_since(g),
                redo: word.asks_redo || self.list.waits_for_a_redo(word),
                elsewhere: g.moved || parts.any_in(&word.unknown),
                ..outdated(g, read, self.verifications.newest())
            };
            g.outdated = differs.any().then_some(differs);
        }
        g.approved = g.outdated.is_none();
        g.approved_at = word.at;
        self.list.cover_page(word, parts, g);
        let is_over = is_final && g.approved;
        if g.kind == GateKind::Design {
            self.gates.design_approved = true;
        }
        // The human took the finished work, so no build of it waits.
        if is_over {
            for (_, g) in &mut self.gates.all {
                g.build_waits = None;
            }
        }
    }
}

//! The events of an intent, read one after the other: what they leave, before it is held against the promises and the
//! content now.

mod gates;
mod list;
mod texts;
mod verifications;
mod word;

use super::event::{in_ranges, EntryId, Ev, Fp, GateKind, Id, Input, JudgeMode, Ranges};
use gates::{GateState, Gates, Read};
use list::List;
use std::collections::{BTreeMap, HashMap, HashSet};
use texts::Texts;
use verifications::{Recorded, Start, Verifications};

/// The parts of the log the events lie in, as far as they were read.
#[derive(Default)]
pub(super) struct Parts<'a> {
    /// The part of each event, by its place. An [`Ev::Part`] itself lies in none.
    of: Vec<Option<u64>>,
    part: u64,
    hides: Ranges<'a>,
}

impl Parts<'_> {
    /// Whether the event at this place lies in one of the ranges.
    fn within(&self, ranges: &[(u64, u64)], at: usize) -> bool {
        !ranges.is_empty() && self.of[at].is_some_and(|part| in_ranges(ranges, part))
    }

    /// Whether the event that is read now did not know the one at this place.
    fn hidden(&self, at: usize) -> bool {
        self.within(self.hides, at)
    }

    /// Whether the event that is read now did not know one of those at these places.
    fn hides_one_of(&self, places: &[usize]) -> bool {
        places.iter().any(|at| self.hidden(*at))
    }

    /// Whether any event at all lies in the ranges.
    fn any_in(&self, ranges: &[(u64, u64)]) -> bool {
        !ranges.is_empty() && self.of.iter().flatten().any(|p| in_ranges(ranges, *p))
    }
}

/// The judge mode.
pub(super) struct Judge {
    pub(super) mode: JudgeMode,
    pub(super) loosen_allowed: bool,
    /// Where it was set.
    set_at: Vec<usize>,
}

/// The absent flag.
#[derive(Default)]
pub(super) struct Absence {
    pub(super) absent: bool,
    /// The turn of the latest word that ended the flag and whose reminder is not handed over.
    pub(super) ended: Option<u64>,
    /// Where it was set.
    set_at: Vec<usize>,
}

impl Absence {
    fn set(&mut self, on: bool, turn: u64) {
        if self.absent && !on {
            self.ended = Some(turn);
        }
        self.absent = on;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Cleanup {
    Left,
    Gone,
    Stays,
}

/// The cleanup list.
#[derive(Default)]
pub(super) struct Cleanups<'a> {
    pub(super) of: BTreeMap<String, Cleanup>,
    /// Where each entry was added last.
    added_at: HashMap<&'a String, usize>,
}

impl<'a> Cleanups<'a> {
    fn add(&mut self, at: usize, key: &'a String) {
        self.of.insert(key.clone(), Cleanup::Left);
        self.added_at.insert(key, at);
    }

    fn mark(&mut self, parts: &Parts, key: &String, now: Cleanup) {
        if !self.added_at.get(key).is_some_and(|at| parts.hidden(*at)) {
            self.of.insert(key.clone(), now);
        }
    }
}

/// What the events leave.
pub(super) struct Facts<'a> {
    parts: Parts<'a>,
    pub(super) texts: Texts,
    pub(super) gates: Gates<'a>,
    pub(super) list: List,
    pub(super) verifications: Verifications,
    pub(super) judge: Judge,
    pub(super) absence: Absence,
    pub(super) cleanup: Cleanups<'a>,
    /// Where each message of the human stands, and what it did not know.
    said: HashMap<u64, (usize, Ranges<'a>)>,
    /// The turns of the human that were read.
    turns: HashSet<u64>,
}

/// Read every event.
pub(super) fn read_all<'a>(input: &Input<'a>) -> Facts<'a> {
    let mut facts = Facts {
        parts: Parts::default(),
        texts: Texts::default(),
        gates: Gates::default(),
        list: List::default(),
        verifications: Verifications::default(),
        judge: Judge {
            mode: input.mode,
            loosen_allowed: false,
            set_at: Vec::new(),
        },
        absence: Absence::default(),
        cleanup: Cleanups::default(),
        said: HashMap::new(),
        turns: HashSet::new(),
    };
    for (at, ev) in input.events.iter().enumerate() {
        facts.take(at, ev);
    }
    facts
}

impl<'a> Facts<'a> {
    fn take(&mut self, at: usize, ev: &'a Ev) {
        if let Ev::Part { part, hides } = ev {
            (self.parts.part, self.parts.hides) = (*part, hides);
            self.parts.of.push(None);
            return;
        }
        self.parts.of.push(Some(self.parts.part));
        match ev {
            Ev::Part { .. } => {}
            Ev::GateOpened {
                gate,
                kind,
                snapshot,
                shown,
            } => self.gate_opened(at, gate, *kind, snapshot, shown),
            Ev::PageLinked { gate } => self.page_linked(at, gate),
            Ev::Reread {
                turn,
                gate,
                content,
                set_hash,
            } => {
                let content = content.as_ref();
                let read = Read { content, set_hash };
                self.gates.reread.insert((*turn, gate), read);
            }
            Ev::Said { turn } => {
                self.said.entry(*turn).or_insert((at, self.parts.hides));
            }
            Ev::Listed { changes, entries } => {
                self.list.shown_in_a_list(&self.parts, at, entries);
                self.texts.shown_in_a_list(at, changes);
            }
            Ev::Word { turn, human, acts } => {
                if *human && self.turns.insert(*turn) {
                    self.word(at, *turn, acts);
                }
            }
            Ev::Verdict {
                id,
                from,
                to,
                kind,
                by_judge,
            } => {
                if *by_judge {
                    let verdict = (id.clone(), from.clone(), to.clone(), *kind);
                    self.texts.verdicts.push(verdict);
                }
            }
            Ev::ModeSet { to } => self.mode_set(at, *to),
            Ev::Absent { on, turn } => {
                let knew = !self.parts.hides_one_of(&self.absence.set_at);
                self.absence.set_at.push(at);
                if knew {
                    self.absence.set(*on, *turn);
                }
            }
            Ev::ReminderGiven { turn } => {
                if self.absence.ended == Some(*turn) {
                    self.absence.ended = None;
                }
            }
            Ev::Redone { entry } => self.list.redone(&self.parts, at, entry),
            Ev::Settled { entry } => self.list.settled(&self.parts, entry),
            Ev::Decision { id, important } => self.list.file(at, id, *important),
            Ev::PolicyEdited { id } => self.list.file(at, id, true),
            Ev::CleanupAdded { key } => self.cleanup.add(at, key),
            Ev::CleanupRemoved { key } => self.cleanup.mark(&self.parts, key, Cleanup::Gone),
            Ev::CleanupStays { key } => self.cleanup.mark(&self.parts, key, Cleanup::Stays),
            Ev::VerifyStarted { .. } | Ev::VerifyRecorded { .. } => self.verification(at, ev),
            Ev::VerifyAbandoned { n, why } => {
                if let Some(id) = self.verifications.abandon(&self.parts, at, *n, why) {
                    self.list.file(at, &id, true);
                }
            }
        }
    }

    fn gate_opened(
        &mut self,
        at: usize,
        gate: &str,
        kind: GateKind,
        snapshot: &[(Id, Fp)],
        shown: &[EntryId],
    ) {
        let is_final = kind == GateKind::Final;
        let newest = self.verifications.newest();
        let state = GateState {
            kind,
            showed: newest.filter(|_| is_final).cloned(),
            outdated: None,
            snapshot: snapshot.to_vec(),
            shown: self.list.there(&self.parts, shown),
            opened: at,
            linked: Vec::new(),
            moved: is_final && self.parts.any_in(self.parts.hides),
            approved: false,
            approved_at: 0,
            build_waits: None,
            turned_down: Vec::new(),
        };
        self.gates.open(gate, state);
    }

    /// The start of a verification, or its record. A record counts only from the holder of the token, who is not the
    /// identity that asked, on the content of the start.
    fn verification(&mut self, at: usize, ev: &Ev) {
        match ev {
            Ev::VerifyStarted {
                n,
                asker,
                content,
                set_hash,
            } => {
                let start = Start {
                    asker: asker.clone(),
                    content: content.clone(),
                    set_hash: set_hash.clone(),
                };
                self.verifications.start(&self.parts, at, *n, start);
            }
            Ev::VerifyRecorded {
                n,
                holder,
                holds_token,
                content,
                set_hash,
                items,
            } => {
                let elsewhere = self.verifications.touched(&self.parts, at);
                let start = self.verifications.awaits(*n);
                let start = start.filter(|start| {
                    *holds_token && *holder != start.asker && content.same_as(&start.content)
                });
                if let Some(start) = start {
                    let record = Recorded {
                        n: *n,
                        holder: holder.clone(),
                        asker: start.asker.clone(),
                        content: content.clone(),
                        started_hash: start.set_hash.clone(),
                        set_hash: set_hash.clone(),
                        items: items.clone(),
                    };
                    let parts = &self.parts;
                    self.verifications.record(parts, at, record, elsewhere);
                }
            }
            _ => {}
        }
    }

    fn page_linked(&mut self, at: usize, gate: &str) {
        let Some(g) = self.gates.named(gate) else {
            return;
        };
        let known = g.linked.iter().any(|l| !self.parts.hidden(*l));
        if known || self.parts.hidden(g.opened) {
            return;
        }
        g.linked.push(at);
        self.texts.shown_on_a_page(at, &g.snapshot);
        self.list.shown_on_a_page(&self.parts, at, g);
    }

    fn mode_set(&mut self, at: usize, to: JudgeMode) {
        let judge = &mut self.judge;
        let looser = judge.mode == JudgeMode::Strict && to == JudgeMode::Normal;
        if !looser {
            judge.mode = to;
        } else if judge.loosen_allowed && !self.parts.hides_one_of(&judge.set_at) {
            judge.mode = to;
            judge.loosen_allowed = false;
        }
        judge.set_at.push(at);
        if to == JudgeMode::Strict {
            judge.loosen_allowed = false;
        }
    }
}

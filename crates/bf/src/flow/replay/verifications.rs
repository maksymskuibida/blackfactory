//! The final verifications: which was started, recorded, given up, and which a sync took away.

use super::super::event::{abandoned_entry, Content, EntryId, Id, VerifyItem, Who};
use super::Parts;
use std::collections::{BTreeSet, HashMap};

pub(in crate::flow) struct Start {
    pub(super) asker: Who,
    pub(super) content: Content,
    pub(super) set_hash: String,
}

#[derive(Clone)]
pub(in crate::flow) struct Recorded {
    pub(in crate::flow) n: u64,
    pub(in crate::flow) holder: Who,
    pub(in crate::flow) asker: Who,
    pub(in crate::flow) content: Content,
    /// The promise set the verifier was given at the start.
    pub(in crate::flow) started_hash: String,
    /// The promise set at the record.
    pub(in crate::flow) set_hash: String,
    pub(super) items: Vec<VerifyItem>,
}

impl Recorded {
    /// Whether two records of one verification hold the same result for the same promises.
    fn says_the_same(&self, other: &Recorded) -> bool {
        let results = |r: &Recorded| {
            let mut all: Vec<(Id, bool)> = r
                .items
                .iter()
                .map(|i| (i.id.clone(), i.pass && i.receipts_ok))
                .collect();
            all.sort();
            all
        };
        self.set_hash == other.set_hash && results(self) == results(other)
    }

    /// Whether the items name exactly one passing item, receipts sealed, for every promise, and nothing else.
    pub(in crate::flow) fn passes(&self, promises: &[&str]) -> bool {
        let mut want: BTreeSet<&str> = promises.iter().copied().collect();
        if want.len() != promises.len() || self.items.len() != promises.len() {
            return false;
        }
        self.items
            .iter()
            .all(|i| i.pass && i.receipts_ok && want.remove(i.id.as_str()))
    }
}

#[derive(Default)]
pub(in crate::flow) struct Verifications {
    starts: HashMap<u64, Start>,
    /// In the order they were started, without the abandoned ones.
    order: Vec<u64>,
    /// The valid records.
    records: HashMap<u64, Recorded>,
    pub(in crate::flow) abandoned: Vec<(u64, String)>,
    /// Where a verification was started, recorded or given up.
    touched_at: Vec<usize>,
    recorded_at: HashMap<u64, usize>,
    /// Those that a join took away.
    pub(in crate::flow) joined_away: BTreeSet<u64>,
    given_up_moved: BTreeSet<u64>,
}

impl Verifications {
    /// The verification that was started last, when it is recorded.
    pub(super) fn newest(&self) -> Option<&Recorded> {
        self.order.last().and_then(|n| self.records.get(n))
    }

    pub(super) fn any_is_recorded(&self) -> bool {
        !self.records.is_empty()
    }

    /// The number of the one that was started last, while it is not recorded.
    pub(in crate::flow) fn under_way(&self) -> Option<u64> {
        let last = self.order.last().copied();
        last.filter(|n| !self.records.contains_key(n))
    }

    /// Of those that are recorded, the one that was started last.
    pub(in crate::flow) fn last_recorded(&self) -> Option<&Recorded> {
        self.order.iter().rev().find_map(|n| self.records.get(n))
    }

    /// Note that a verification is started, recorded or given up here. Whether that was done without knowing what the
    /// other machine did with one.
    pub(super) fn touched(&mut self, parts: &Parts, at: usize) -> bool {
        let elsewhere = parts.hides_one_of(&self.touched_at);
        self.touched_at.push(at);
        elsewhere
    }

    pub(super) fn start(&mut self, parts: &Parts, at: usize, n: u64, start: Start) {
        if self.touched(parts, at) {
            self.joined_away.insert(n);
        }
        if let std::collections::hash_map::Entry::Vacant(free) = self.starts.entry(n) {
            free.insert(start);
            self.order.push(n);
        }
    }

    /// The start of a verification that takes a record: an abandoned one takes none.
    pub(super) fn awaits(&self, n: u64) -> Option<&Start> {
        self.starts.get(&n).filter(|_| self.order.contains(&n))
    }

    pub(super) fn record(&mut self, parts: &Parts, at: usize, record: Recorded, elsewhere: bool) {
        let n = record.n;
        if elsewhere {
            // The same verification recorded on both sides counts when the two say the same.
            let theirs = self.recorded_at.get(&n).is_some_and(|a| parts.hidden(*a));
            let there = self.records.get(&n);
            if theirs && !there.is_some_and(|r| r.says_the_same(&record)) {
                self.records.remove(&n);
            }
            if !self.records.contains_key(&n) {
                self.joined_away.insert(n);
            }
            return;
        }
        if self.joined_away.contains(&n) {
            return;
        }
        // The token is single use: only the first valid record of a verification counts.
        self.recorded_at.entry(n).or_insert(at);
        self.records.entry(n).or_insert(record);
    }

    /// Give up a verification that is under way. The entry it leaves on the list for the human.
    pub(super) fn abandon(
        &mut self,
        parts: &Parts,
        at: usize,
        n: u64,
        why: &str,
    ) -> Option<EntryId> {
        let elsewhere = self.touched(parts, at);
        if !self.order.contains(&n) || self.records.contains_key(&n) {
            return None;
        }
        // Given up here without knowing what the other machine did: an earlier one must not come to count by
        // that alone, however often it is given up. One that was started here was never known there.
        if elsewhere && (self.joined_away.insert(n) || self.given_up_moved.contains(&n)) {
            self.given_up_moved.insert(n);
            return None;
        }
        self.order.retain(|m| *m != n);
        self.joined_away.remove(&n);
        self.abandoned.push((n, why.to_string()));
        Some(abandoned_entry(n))
    }
}

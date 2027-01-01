//! The texts of the promises: which the human's word covers, which differences were shown, and the judge's verdicts.

use super::super::event::{Fp, Id, JudgeMode, Shown, VerdictKind};
use super::super::standing::KeptChange;
use super::word::Word;
use super::Parts;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Default)]
pub(in crate::flow) struct Texts {
    pub(in crate::flow) approved: BTreeMap<Id, Fp>,
    /// Before the first approval of a gate there is no baseline, so there are no differences.
    pub(in crate::flow) approved_once: bool,
    pub(in crate::flow) kept_changes: Vec<KeptChange>,
    /// The design as the human approved it first: each promise with the text that their word covered first. One that came
    /// after that approval is not in it.
    pub(in crate::flow) first: BTreeMap<Id, Fp>,
    /// A design was approved, so `first` stands.
    is_designed: bool,
    pub(in crate::flow) verdicts: Vec<(Id, Fp, Fp, VerdictKind)>,
    /// For each promise the differences shown, in order. A place without a difference says that the one before it is
    /// gone from the list.
    pub(in crate::flow) shown: HashMap<Id, Vec<(usize, Option<Shown>)>>,
    /// The changes the human asked to take back.
    pub(in crate::flow) taken_back: HashSet<Shown>,
    /// For each promise of a page that the human turned down, where those messages stand.
    turned_down: HashMap<Id, Vec<usize>>,
}

impl Texts {
    /// The latest verdict for exactly this pair of fingerprints.
    pub(in crate::flow) fn verdict_of(
        &self,
        id: &str,
        from: &str,
        to: &str,
    ) -> Option<VerdictKind> {
        self.verdicts
            .iter()
            .rev()
            .find(|(i, f, t, _)| i == id && f == from && t == to)
            .map(|v| v.3)
    }

    pub(super) fn shown_in_a_list(&mut self, at: usize, changes: &[Shown]) {
        for c in changes {
            let of = self.shown.entry(c.0.clone()).or_default();
            of.push((at, (c.1 != c.2).then(|| c.clone())));
        }
    }

    /// From here the page shows the text of each of its promises, so one the human leaves out of the approval can be
    /// approved by id later.
    pub(super) fn shown_on_a_page(&mut self, at: usize, snapshot: &[(Id, Fp)]) {
        for (id, fp) in snapshot {
            let pair = (id.clone(), self.approved.get(id).cloned(), Some(fp.clone()));
            let of = self.shown.entry(id.clone()).or_default();
            of.push((at, Some(pair)));
        }
    }

    /// Whether the human was shown another text of a promise after the page: the yes is not about the one on the page.
    /// A text that nobody was shown takes no such place, so a line that only says that a difference is gone is passed
    /// over.
    fn is_newer_shown(&self, word: &Word, parts: &Parts, id: &str, fp: &Fp) -> bool {
        let shown = self.shown.get(id).and_then(|v| {
            let mut texts = v.iter().rev().filter(|(s, _)| word.stood(parts, *s));
            texts.find_map(|(_, shown)| shown.as_ref())
        });
        shown.is_some_and(|(_, _, to)| to.as_ref() != Some(fp))
    }

    /// The yes to a gate covers the texts of its page, but for those that it leaves out, that the same word takes back,
    /// and of which the human was shown another one since. The last are the answer.
    pub(super) fn approve_page(
        &mut self,
        word: &Word,
        parts: &Parts,
        mode: JudgeMode,
        snapshot: &[(Id, Fp)],
        except: &[Id],
    ) -> Vec<Id> {
        let mut newer_texts = Vec::new();
        for (id, fp) in snapshot {
            let newer = self.is_newer_shown(word, parts, id, fp);
            if newer && !except.contains(id) {
                newer_texts.push(id.clone());
            }
            if except.contains(id) || word.redone.contains(id) || newer {
                continue;
            }
            let from = self.approved.insert(id.clone(), fp.clone());
            // The first approval is the baseline: nothing changed against it.
            if !self.approved_once || from.as_ref() == Some(fp) {
                continue;
            }
            let verdict = from.as_ref().and_then(|f| self.verdict_of(id, f, fp));
            if mode == JudgeMode::Normal && verdict == Some(VerdictKind::Fix) {
                continue;
            }
            self.kept_changes.push(KeptChange {
                id: id.clone(),
                from,
                to: Some(fp.clone()),
            });
        }
        self.approved_once = true;
        newer_texts
    }

    /// After a page was approved: keep the texts approved first, up to the first design.
    pub(super) fn keep_first(&mut self, is_design: bool) {
        if self.is_designed {
            return;
        }
        for (id, fp) in &self.approved {
            self.first.entry(id.clone()).or_insert_with(|| fp.clone());
        }
        self.is_designed = is_design;
    }

    /// The human turned down a page with these promises. One that was approved and is not on it was shown as removed.
    pub(super) fn turn_down(&mut self, at: usize, snapshot: &[(Id, Fp)]) {
        let of_page = snapshot.iter().map(|(id, _)| id);
        for id in of_page.chain(self.approved.keys()) {
            self.turned_down.entry(id.clone()).or_default().push(at);
        }
    }

    pub(super) fn approve(&mut self, word: &Word, parts: &Parts, items: &[(Id, Option<Fp>)]) {
        for (id, fp) in items {
            let mut noes = self.turned_down.get(id).into_iter().flatten();
            if noes.any(|no| !word.stood(parts, *no)) {
                continue;
            }
            // Only the pair of texts shown last before the message: words about a newer text do not cover an older one
            // that is put back, nor words from before a difference was gone the one that returns.
            let last = self
                .shown
                .get(id)
                .and_then(|v| v.iter().rev().find(|(s, _)| word.stood(parts, *s)))
                .and_then(|(_, shown)| shown.as_ref());
            let answers = last.is_some_and(|(_, from, to)| {
                let from = from.as_ref();
                to == fp && (from == word.base.get(id) || from == self.approved.get(id))
            });
            if !answers {
                continue;
            }
            let from = match fp {
                Some(fp) => self.approved.insert(id.clone(), fp.clone()),
                None => self.approved.remove(id),
            };
            if self.approved_once && from != *fp {
                self.kept_changes.push(KeptChange {
                    id: id.clone(),
                    from,
                    to: fp.clone(),
                });
            }
        }
    }

    pub(super) fn take_back(&mut self, items: &[(Id, Option<Fp>)]) {
        for (id, fp) in items {
            let was = self.approved.get(id).cloned();
            self.taken_back.insert((id.clone(), was, fp.clone()));
        }
    }
}

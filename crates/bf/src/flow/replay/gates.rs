//! The gates: what the page of each showed, and whether a yes to a final gate counts.

use super::super::event::{Content, EntryId, Fp, GateKind, Id, NoWhy};
use super::super::fingerprint::hash_pairs;
use super::super::standing::Outdated;
use super::verifications::Recorded;
use std::collections::HashMap;

pub(in crate::flow) struct GateState {
    pub(in crate::flow) kind: GateKind,
    /// For a final gate: the verification that counted when it was opened, which its page showed.
    pub(super) showed: Option<Recorded>,
    pub(in crate::flow) outdated: Option<Outdated>,
    pub(super) snapshot: Vec<(Id, Fp)>,
    pub(super) shown: Vec<EntryId>,
    /// Where the opening stands in the events: the page shows what was there then.
    pub(super) opened: usize,
    /// Where the links of the page stand in the events. There is a second one only when the first was not known to
    /// whoever recorded it.
    pub(in crate::flow) linked: Vec<usize>,
    /// See [`super::super::standing::GateInfo::moved`].
    pub(in crate::flow) moved: bool,
    pub(in crate::flow) approved: bool,
    /// Where the messages stand that said no to its page, and why. A yes counts only behind all of them.
    pub(in crate::flow) turned_down: Vec<(usize, NoWhy)>,
}

/// What was read when a word for a final gate was recorded.
pub(super) struct Read<'a> {
    pub(super) content: Option<&'a Content>,
    pub(super) set_hash: &'a str,
}

#[derive(Default)]
pub(in crate::flow) struct Gates<'a> {
    pub(in crate::flow) all: Vec<(String, GateState)>,
    pub(in crate::flow) design_approved: bool,
    /// The name of the gate that was opened last as a final gate.
    pub(in crate::flow) last_final: Option<String>,
    /// What was read for the word of a turn, for one gate.
    pub(super) reread: HashMap<(u64, &'a str), Read<'a>>,
}

impl Gates<'_> {
    pub(super) fn named(&mut self, name: &str) -> Option<&mut GateState> {
        let mut all = self.all.iter_mut();
        all.find(|(n, _)| n == name).map(|(_, g)| g)
    }

    pub(super) fn open(&mut self, name: &str, state: GateState) {
        if state.kind == GateKind::Final {
            self.last_final = Some(name.to_string());
        }
        match self.named(name) {
            Some(g) => *g = state,
            None => self.all.push((name.to_string(), state)),
        }
    }
}

/// What differs between the page of a final gate and what was read for the word that approves it. `newest` is
/// the verification that counts at the word.
pub(super) fn outdated(g: &GateState, read: Option<&Read>, newest: Option<&Recorded>) -> Outdated {
    let pairs: Vec<(&str, &str)> = g
        .snapshot
        .iter()
        .map(|(id, fp)| (id.as_str(), fp.as_str()))
        .collect();
    let ids: Vec<&str> = pairs.iter().map(|(id, _)| *id).collect();
    let page_set = hash_pairs(&pairs);
    let content = read.and_then(|r| r.content);
    // A verification of exactly the page: its promises at the start and at the record, all passing, and the content.
    let of_page =
        |r: &Recorded| r.started_hash == page_set && r.set_hash == page_set && r.passes(&ids);
    let showed = g.showed.as_ref();
    Outdated {
        content: matches!((content, showed), (Some(c), Some(r)) if !c.same_as(&r.content)),
        unclean: content.is_some_and(|c| !c.clean),
        promises: read.is_some_and(|r| r.set_hash != page_set),
        unread: read.is_some_and(|r| r.content.is_none()),
        older: read.is_none(),
        verification: !showed.is_some_and(of_page)
            || !newest.is_some_and(|n| {
                of_page(n) && showed.is_some_and(|r| n.content.same_as(&r.content))
            }),
        ..Outdated::default()
    }
}

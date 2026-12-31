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
    pub(in crate::flow) snapshot: Vec<(Id, Fp)>,
    pub(super) shown: Vec<EntryId>,
    /// Where the opening stands in the events: the page shows what was there then.
    pub(super) opened: usize,
    /// Where the links of the page stand in the events. There is a second one only when the first was not known to
    /// whoever recorded it.
    pub(in crate::flow) linked: Vec<usize>,
    /// See [`super::super::standing::GateInfo::moved`].
    pub(in crate::flow) moved: bool,
    pub(in crate::flow) approved: bool,
    /// Where the word stands that approved it.
    pub(super) approved_at: usize,
    /// Where the message stands that lets the build of this design wait for another word of the human. A new opening of the gate
    /// has none.
    pub(in crate::flow) build_waits: Option<usize>,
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

    /// Whether the build of the design gate that was approved last waits for the human's word.
    pub(in crate::flow) fn is_build_held(&self) -> bool {
        let gates = self.all.iter().map(|(_, g)| g);
        let designs = gates.filter(|g| g.kind == GateKind::Design && g.approved);
        let last = designs.max_by_key(|g| g.approved_at);
        last.is_some_and(|g| g.build_waits.is_some())
    }

    /// Whether the human approved a later design gate of the same series, as design-2 after design-1, whose page held every
    /// promise of this one, and said no to this one last before that page was made. Nothing is left to ask here then. In any
    /// doubt it still waits: a gate that is not named any more would never be answered.
    pub(in crate::flow) fn is_answered_later(&self, name: &str, g: &GateState) -> bool {
        let holds = |later: &GateState, id: &Id| later.snapshot.iter().any(|(x, _)| x == id);
        let answers = |(later_name, later): &(String, GateState)| {
            let is_later =
                later.approved && later.kind == GateKind::Design && later.opened > g.opened;
            is_later
                && series(later_name) == series(name)
                && g.turned_down.iter().all(|(no, _)| *no < later.opened)
                && g.snapshot.iter().all(|(id, _)| holds(later, id))
        };
        let can_be = !g.approved && g.kind == GateKind::Design && !g.snapshot.is_empty();
        can_be && self.all.iter().any(answers)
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

/// The name of a gate without the number at its end: design-1, design-2 and design are one series.
fn series(name: &str) -> &str {
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit());
    match bare.trim_end_matches(['-', '_']) {
        "" => name,
        series => series,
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

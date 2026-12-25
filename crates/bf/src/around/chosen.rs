//! Which entries of the hook table apply to a call, by the gates that are approved now.

use super::hooktable::{self, Call, End, Entry};
use crate::facts::gather::{gather, gather_log, Gathered, Want};
use crate::flow::decide::decide;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// The entries that apply to a call. One whose gate is approved has ended, but on a machine without the key none is
/// taken out.
pub(crate) fn chosen<'a>(cx: &mut Cx, entries: &'a [Entry], call: &Call) -> Vec<&'a Entry> {
    let asked = RefCell::new(&mut *cx);
    // The standing is read only when an entry that fits this call ends at a gate, once for each intent.
    let known: RefCell<BTreeMap<String, Option<BTreeSet<String>>>> = RefCell::default();
    let found = RefCell::new(BTreeSet::new());
    let gate_approved = |e: &Entry, gate: &str| {
        let mut known = known.borrow_mut();
        let is = known
            .entry(e.intent.clone())
            .or_insert_with(|| approved_gates(&mut asked.borrow_mut(), &e.intent))
            .as_ref()
            .is_some_and(|gates| gates.contains(gate));
        if is {
            found.borrow_mut().insert(e.id.clone());
        }
        is
    };
    let selected = hooktable::select(entries, call, &gate_approved);
    let found = found.into_inner();
    // The end of a refusing entry is a line of the log, so it is not taken out here.
    let why = |e: &Entry| match &e.end {
        End::Gate { name } => t("rebuild.hooks.why.gate", &[("name", name)]),
        _ => String::new(),
    };
    let ended: Vec<(String, String)> = entries
        .iter()
        .filter(|e| !e.is_refusal() && found.contains(&e.id))
        .filter(|e| !e.intent.is_empty() && e.intent == call.intent)
        .map(|e| (e.id.clone(), why(e)))
        .collect();
    let p = cx.project();
    if !crate::reader::is_reader(p) {
        crate::context::hook_table::end(p, &ended);
    }
    selected
}

/// The approved gates of the intent an entry was made for, and of the one in hand for an entry that names none.
/// The caller's own intent does not matter. `None` when they cannot be read, as for a run of the old flow.
pub(crate) fn approved_gates(cx: &mut Cx, intent: &str) -> Option<BTreeSet<String>> {
    let of = |cx: &mut Cx| -> Option<BTreeSet<String>> {
        let g = facts_of(cx, false)?;
        let gates = decide(&g.input()).gates.into_iter();
        Some(gates.filter(|g| g.approved).map(|g| g.name).collect())
    };
    if intent.is_empty() || intent == intent_of(cx.project()) {
        return of(cx);
    }
    let (space, name) = intent.split_once('/')?;
    let mut other = cx.of_intent(space, name).ok()?;
    if crate::store::shape::of(other.project()) == crate::store::shape::Shape::Old {
        return None;
    }
    of(&mut other)
}

pub(crate) fn facts_of(cx: &mut Cx, content: bool) -> Option<Gathered> {
    gather(cx, None, Want { content })
        .or_else(|_| gather_log(cx))
        .ok()
}

pub(crate) fn intent_of(p: &Project) -> String {
    if p.layout.has_intent() {
        format!("{}/{}", p.space(), p.intent())
    } else {
        String::new()
    }
}

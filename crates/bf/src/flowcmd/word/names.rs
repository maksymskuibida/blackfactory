//! What a text of the human names: the ids of the entries and the items, in each form that a list shows them, and the files
//! that they are about.

use crate::decisions::names::Known;
use crate::flow::decide::{abandoned_entry, Ev, Standing};
use crate::flow::page::Page;
use crate::flowcmd::gather::Gathered;
use crate::flowcmd::pagedata::row_id;
use crate::rulefiles::list as rules;
use crate::rulefiles::of_intent::items_of;
use crate::standing::openlist::CHANGE_PREFIX;
use crate::state::own_words;
use std::collections::BTreeSet;

/// The ways an id is written: as it is, and as the lists and the pages show it.
pub(super) fn id_forms(id: &str) -> Vec<String> {
    let change = [CHANGE_PREFIX, id].concat();
    vec![
        id.to_string(),
        row_id("list", id),
        row_id("list", &change),
        change,
    ]
}

/// What a text can name: the ids, and the files that entries about rule files are about.
pub(super) struct Names {
    ids: Known,
    pub(super) files: rules::FileNames,
    /// The entries of the engine's own whose id no item has or had: a "no" says in words what each is.
    own: BTreeSet<String>,
}

impl Names {
    pub(super) fn new<'a>(ids: impl Iterator<Item = &'a String>, files: rules::FileNames) -> Names {
        Names {
            ids: Known::new(ids.flat_map(|id| id_forms(id))),
            files,
            own: BTreeSet::new(),
        }
    }

    /// The names of a command: of every id that a message can name, with the entries told apart from the items.
    pub(super) fn of(
        g: &Gathered,
        before: &Standing,
        unsealed: &[String],
        files: rules::FileNames,
    ) -> Names {
        let items = items_ever(g, before);
        let mut own = entries_ever(g, unsealed);
        let all: BTreeSet<&String> = own.iter().chain(&items).collect();
        let names = Names::new(all.into_iter(), files);
        own.retain(|id| !items.contains(id));
        Names { own, ..names }
    }

    /// An id for the middle of a sentence, an entry of the engine's own with what it is.
    pub(super) fn in_words(&self, id: &str) -> String {
        match self.own.contains(id) {
            true => own_words::entry(id),
            false => id.to_string(),
        }
    }

    /// Whether the text holds the id itself, in one of its forms.
    pub(super) fn by_id(&self, text: &str, id: &str) -> bool {
        self.ids.holds(text, &id_forms(id))
    }
}

/// Whether the words name an entry or an item: by its id, or by the file that it is about.
pub(super) fn is_said(names: &Names, text: &str, id: &str) -> bool {
    names.by_id(text, id) || !names.files.held(text, id).is_empty()
}

/// The id as a "no" shows it: an entry with what it is, and with the file beside it where the text names only that.
pub(super) fn shown_as(names: &Names, text: &str, id: &str) -> String {
    let files: Vec<String> = names.files.held(text, id).into_iter().collect();
    match names.by_id(text, id) || files.is_empty() {
        true => names.in_words(id),
        false => format!("{} ({})", names.in_words(id), files.join(", ")),
    }
}

/// The ids that a text names and that are not among `answered`. A file that one of those is about is answered with it,
/// whichever other entries are about the same file.
pub(super) fn named_beside<'a>(
    names: &Names,
    text: &str,
    all_ids: &'a BTreeSet<String>,
    answered: &BTreeSet<String>,
) -> BTreeSet<&'a String> {
    let files = |id: &String| names.files.held(text, id);
    let done: BTreeSet<String> = answered.iter().flat_map(files).collect();
    let named = all_ids.iter().filter(|id| !answered.contains(*id));
    named
        .filter(|id| names.by_id(text, id) || !files(id).is_subset(&done))
        .collect()
}

/// Every id a message can name: the entries of the list, every item of the records whatever its kind, the promises
/// approved, and those of a page. An item that is no promise stands on the page too, so words on it are words on a part.
pub(super) fn ids_ever(g: &Gathered, before: &Standing, unsealed: &[String]) -> BTreeSet<String> {
    let mut all = entries_ever(g, unsealed);
    all.extend(items_ever(g, before));
    all
}

/// Every item that the records hold or a page showed, and every promise approved.
pub(super) fn items_ever(g: &Gathered, before: &Standing) -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    // A rule that the lead set for the intent is an entry of the list, and its id is a name of that entry.
    let is_rule = |p: &Page, id: &str| items_of(p).iter().any(|i| i.id == id);
    let items = g
        .pages
        .iter()
        .flat_map(|p| p.items.iter().map(move |i| (p, i)));
    let items = items.filter(|(p, i)| !is_rule(p, &i.id));
    all.extend(items.map(|(_, i)| i.id.clone()));
    all.extend(before.approved.keys().cloned());
    let pages = g.log.opened.iter().flat_map(|o| &o.snapshot);
    all.extend(pages.map(|s| s.id.clone()));
    all
}

/// Every entry that ever stood on the list for the human: those of the log, and the lines without a seal.
pub(super) fn entries_ever(g: &Gathered, unsealed: &[String]) -> BTreeSet<String> {
    g.log
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Decision {
                id,
                important: true,
            }
            | Ev::PolicyEdited { id } => Some(id.clone()),
            Ev::VerifyAbandoned { n, .. } => Some(abandoned_entry(*n)),
            _ => None,
        })
        .chain(unsealed.iter().cloned())
        .collect()
}

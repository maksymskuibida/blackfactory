//! What a file of the records of a move may hold. The list is closed: `check` refuses every other line, so no text can stand in an approved
//! file that no reader and no gate shows.
//!
//! - A promise and any other item, each with the lines indented under it. Whoever reads promises, contradictions and what is not carried sees
//!   all their parts. Of any other item only the page may show them, and it drops a part without a value and shows only a piece of those in
//!   [`HIDING`], so such an item has none of these. Its `options:` are ones that the page can show ([`can_choose`]).
//! - A head line that is a field: `version:`, `date:`, `approve:` and `changes:`, each with a value of its own shape
//!   ([`crate::flow::above`]), and the entries of the list under `changes:`, which the page of the gate shows.
//! - A heading of any rank that stands over a promise: both readers of that promise see it, and it is under the read mark.
//! - A `##` or `###` heading over an item that stays under it on the page of the gate. Contradictions and what is not carried leave their
//!   headings there, so over them stand only the names that the page has for these two sections.
//! - A title over no promise, when it says the same as a `##` heading of the file that may stand there.

use super::check::p_section_is_not_carried;
use super::pairs::is_contradiction;
use crate::flow::above::{Kind, Loose};
use crate::flow::page::{Item, Page};
use crate::strings::t;
use std::collections::BTreeSet;

/// The names that the page of the gate has for the sections it writes itself of what the records hold.
const NAMES: [&str; 2] = ["oldrun.gate.pairs.title", "oldrun.gate.not_carried.title"];

/// The parts of which the page shows a piece: a pointer of its own, a fold that needs a name and a text, an address behind a label, and a
/// picture, which has to be there.
const HIDING: [&str; 4] = ["old", "fold", "link", "picture"];

fn is_same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Whether the page of the gate shows the item under the headings that it has in its file.
fn stays(item: &&Item) -> bool {
    !is_contradiction(item) && !p_section_is_not_carried(&item.section)
}

/// Whether the page shows the words of this `##` or `###` heading.
fn is_shown(page: &Page, line: usize) -> bool {
    let is_name = |name: &str| NAMES.iter().any(|key| is_same(name, &t(key, &[])));
    page.sections.iter().any(|s| {
        let mut here = page
            .items
            .iter()
            .filter(stays)
            .filter(|i| i.section == s.name);
        let mut groups = s.groups.iter().filter(|g| g.line == line);
        match s.line == line {
            true => is_name(&s.name) || here.next().is_some(),
            false => groups.any(|g| is_name(&g.name) || here.any(|i| i.group == g.name)),
        }
    })
}

/// Whether the line is one of those that a file of the records may hold.
fn may_stand(page: &Page, x: &Loose) -> bool {
    let repeats = |text: &str| {
        let over = page.loose.iter().filter(|x| x.kind == Kind::Heading(2));
        let mut over = over.filter(|x| x.is_over || is_shown(page, x.line));
        over.any(|x| is_same(x.text.trim_start_matches('#'), text))
    };
    match &x.kind {
        Kind::Item(_) | Kind::Change => true,
        Kind::Text => false,
        Kind::Heading(_) if x.is_over => true,
        Kind::Heading(1) => repeats(x.text.trim_start_matches('#')),
        Kind::Heading(_) => is_shown(page, x.line),
    }
}

/// The text of an option without the marks of the proposed one, and whether it had one: `pick` in square brackets, or that after `my`.
fn unmarked(option: &str) -> (String, bool) {
    let is_mark = |x: &str| {
        let words: Vec<String> = x.split(' ').map(str::to_ascii_lowercase).collect();
        words == ["pick"] || words == ["my", "pick"]
    };
    let (mut text, mut rest, mut has_mark) = (String::new(), option, false);
    while let Some(at) = rest.find('[') {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        text += before;
        rest = match after.split_once(']').filter(|(x, _)| is_mark(x)) {
            Some((_, behind)) => {
                has_mark = true;
                text.push(' ');
                behind
            }
            None => {
                text.push('[');
                after
            }
        };
    }
    text += rest;
    (text.trim().to_string(), has_mark)
}

/// Whether the page can show these options: at least one, each with a text and a key of its own, and at most one of them proposed. The key
/// is what stands before a `)`, or a letter by the place of the option.
fn can_choose(options: &str) -> bool {
    let all = options.split(['|', '\n']).map(str::trim);
    let all: Vec<_> = all.filter(|x| !x.is_empty()).map(unmarked).collect();
    let is_key =
        |k: &str| (1..=3).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric());
    let key = |(at, (text, _)): (usize, &(String, bool))| {
        let own = text
            .split_once(')')
            .filter(|(k, rest)| is_key(k) && rest.starts_with(char::is_whitespace));
        own.map_or_else(
            || char::from_u32('a' as u32 + at as u32).map(String::from),
            |(k, _)| Some(k.to_string()),
        )
    };
    let keys: BTreeSet<Option<String>> = all.iter().enumerate().map(key).collect();
    !all.is_empty()
        && keys.len() == all.len()
        && all.iter().all(|x| !x.0.is_empty())
        && all.iter().filter(|x| x.1).count() < 2
}

/// The parts that an item may not have, with the line of the item. Several parts `options:` of one item are one list on the page.
fn hiding(page: &Page) -> impl Iterator<Item = (usize, String)> + '_ {
    let promises: BTreeSet<usize> = page.promises().iter().map(|i| i.line).collect();
    let items = page.items.iter().filter(stays);
    let items = items.filter(move |i| !promises.contains(&i.line));
    items.flat_map(|i| {
        let options = i.parts.iter().filter(|(name, _)| name == "options");
        let options: Vec<&str> = options.map(|(_, text)| text.as_str()).collect();
        let is_broken = !options.is_empty() && !can_choose(&options.join(" | "));
        let hides = move |name: &str, text: &str| {
            text.trim().is_empty() || HIDING.contains(&name) || name == "options" && is_broken
        };
        let parts = i.parts.iter().filter(move |(name, text)| hides(name, text));
        parts.map(|(name, _)| (i.line, format!("{}, {name}:", i.id)))
    })
}

/// The lines of a file that are none of those, each with its number. A `note:` that a heading took is told by itself
/// ([`super::check::Gap::Note`]).
pub fn others(page: &Page) -> Vec<(usize, String)> {
    let headings = page.sections.iter();
    let headings = headings.flat_map(|s| std::iter::once(s).chain(&s.groups));
    let notes: Vec<&str> = headings.map(|h| h.note.as_str()).collect();
    let is_note = |x: &&Loose| {
        let note = x.text.strip_prefix("note:").map(str::trim);
        let note = note.filter(|x| !x.is_empty());
        note.is_some_and(|note| notes.iter().any(|all| all.contains(note)))
    };
    let all = page.loose.iter().filter(|x| !may_stand(page, x));
    let all = all
        .filter(|x| !is_note(x))
        .map(|x| (x.line, x.text.to_string()));
    let mut all: Vec<(usize, String)> = all.chain(hiding(page)).collect();
    all.sort();
    all
}

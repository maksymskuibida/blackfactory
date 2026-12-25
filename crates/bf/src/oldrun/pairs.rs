//! The places where two texts that the human approved in an old run contradict each other. The new promises are written to one
//! of the two, so each pair is an entry of the records that the human sees first on the page of the gate:
//!
//! ```text
//! - X-1 | contradiction | The two name another day.
//!   one: R-3, 2026-01-12
//!     It goes out on the day of the visit.
//!   other: D-8, 2026-02-03
//!     It goes out the day before.
//!   proposal: D-8 holds, because it is the later one.
//!   picked: D-8
//!   said: the human's answer
//! ```
//!
//! Two places of one text are an entry too. Both sides name its id then, and `proposal` and `picked` say `one` or `other`. An
//! earlier and a later approval of one id are none: the later text is the only one that can be quoted.
//!
//! Both sides quote whole sentences or whole lines of the approved text, because a piece of a sentence can say the opposite of
//! it: a quote is one or more whole units ([`super::units`]). `picked` and `said` come with the human's answer. `picked` is one of the two ids, `both` when they see no
//! contradiction, or `neither`. The words of `said` stand in a message of the human that answers the entry, and those of a pick of one
//! side name that side. `neither`
//! leaves a hole, so a promise with `from: X-1` and the same `said` fills it. Without a pick, their yes to the gate takes the
//! proposal. Whether every contradiction was found is for a reader.

use super::check::{from_ids, mentions, p_section_is_not_carried, MACHINERY};
use super::facts::Facts;
use super::sentences::{collapsed, is_label};
use super::units::{in_fields, titled, units, Unit, TITLE};
use crate::flow::page::{Item, Page};
use crate::strings::t;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// The kind of an item that names two approved texts that contradict each other.
pub const CONTRADICTION: &str = "contradiction";

/// What `picked` says when the human lets both texts stand, or neither.
const BOTH: &str = "both";
const NEITHER: &str = "neither";

/// How the proposal and a pick name the two sides when both stand in one approved text.
pub const ONE: &str = "one";
pub const OTHER: &str = "other";

/// The parts that an entry has.
const PARTS: [&str; 5] = ["one", "other", "proposal", "picked", "said"];

/// A text that the human approved last for an id, cut into its units, and when.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Old {
    pub units: Vec<Unit>,
    pub at: String,
    /// Since when the human's texts of this id hold each unit, in the order of the units: at the earliest and at the latest. An
    /// amendment of one sentence makes the others no younger.
    pub since: Vec<(String, String)>,
    /// The kind of its record, such as `requirement`.
    pub kind: String,
}

/// The approved texts by their old id.
pub type Texts = BTreeMap<String, Old>;

/// The texts of every approved id that is no plan machinery.
pub fn approved_texts(facts: &Facts) -> Texts {
    let is_machinery = |kind: &str| MACHINERY.iter().any(|k| kind.eq_ignore_ascii_case(k));
    let approved = facts.approved.iter().filter(|a| !is_machinery(&a.kind));
    let texts = approved.map(|a| {
        let units = titled(a, facts);
        let old = Old {
            since: since(a, &units),
            units,
            at: a.at.clone(),
            kind: a.kind.clone(),
        };
        (a.id.clone(), old)
    });
    texts.filter(|(_, old)| !old.units.is_empty()).collect()
}

/// For each unit the time of the first of the human's texts that holds it, with no text without it since: at the latest by its
/// words with the marks before them, and at the earliest by its words alone. An entry above that came or went gives a list
/// another number, and a new number can also be another date, so between the two nobody can tell. A move to another field
/// is no change.
fn since(a: &super::facts::Approved, now: &[Unit]) -> Vec<(String, String)> {
    let theirs = a.texts.iter().filter(|x| x.by == "human");
    let earlier: Vec<(&str, Vec<Unit>)> = theirs
        .map(|x| {
            let of_then = super::facts::Approved {
                record: x.record.clone(),
                title: a.title.clone(),
                ..Default::default()
            };
            (x.at.as_str(), units(&of_then))
        })
        .collect();
    // The words of each earlier text are made once, and not again for every unit of now.
    let said = |words: fn(&Unit) -> String| -> Vec<(&str, BTreeSet<String>)> {
        let all = earlier.iter().rev();
        all.map(|(at, units)| (*at, units.iter().map(words).collect()))
            .collect()
    };
    let whole = |u: &Unit| collapsed(&u.words());
    let (by_bare, by_whole) = (said(bare), said(whole));
    let first = |held: &[(&str, BTreeSet<String>)], words: String| {
        let held = held.iter().take_while(|(_, said)| said.contains(&words));
        held.last().map_or(a.at.clone(), |(at, _)| at.to_string())
    };
    let both = |u: &Unit| (first(&by_bare, bare(u)), first(&by_whole, whole(u)));
    now.iter().map(both).collect()
}

/// The words of a unit without the marks that its lines begin with.
fn bare(u: &Unit) -> String {
    let lines = u.under.iter().chain([&u.text]);
    let words = lines.flat_map(|line| line.split_whitespace().skip_while(|w| is_label(w)));
    words.collect::<Vec<_>>().join(" ")
}

impl Old {
    /// The number of the title.
    pub fn title_unit(&self) -> Option<usize> {
        let first = self.units.first().filter(|u| u.field == TITLE);
        first.map(|u| u.n)
    }

    /// The title, which can turn around what stands below it (`Out of scope`).
    pub fn title(&self) -> &str {
        let first = self.units.first().filter(|u| u.field == TITLE);
        first.map_or("", |u| u.text.as_str())
    }

    /// The numbers of these units with all others of the same fields, and the title, which can turn around what stands below it
    /// (`Out of scope`). All of them without `only`.
    pub fn shown_with(&self, only: Option<&BTreeSet<usize>>) -> BTreeSet<usize> {
        let first = self.units.iter().take(1).filter(|u| u.field == TITLE);
        let these: BTreeSet<usize> = match only {
            Some(these) => these.iter().copied().chain(first.map(|u| u.n)).collect(),
            None => self.units.iter().map(|u| u.n).collect(),
        };
        let all = in_fields(&self.units, &these);
        all.into_iter().map(|u| u.n).collect()
    }

    /// Every unit as a line of its own, by its number.
    pub fn all_lines(&self) -> Vec<String> {
        self.units.iter().map(unit_line).collect()
    }

    /// The units as lines, each with its number and its field. With `only` some of them, the others of the same fields stand
    /// beside them and are told apart.
    pub fn lines(&self, only: Option<&BTreeSet<usize>>) -> String {
        let is_named = |u: &Unit| only.is_none_or(|n| n.contains(&u.n));
        let shown = self.shown_with(only);
        let shown = self.units.iter().filter(|u| shown.contains(&u.n));
        let lines = shown.map(|u| match is_named(u) {
            true => unit_line(u),
            false => t("oldrun.pair.unit.beside", &[("line", &unit_line(u))]),
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    /// Where these words stand as whole units, one after the other: the places in `units`. The mark of a first entry may be
    /// left out, and what stands above that entry may be quoted with it.
    fn find(&self, words: &str) -> Vec<Range<usize>> {
        let quote: Vec<&str> = words.split_whitespace().collect();
        let places = (0..self.units.len()).filter_map(|first| {
            let next = starts(&self.units[first]);
            let next = next.iter().find_map(|line| self.end(&quote, line, first))?;
            Some(first..next)
        });
        let mut out: Vec<Range<usize>> = Vec::new();
        for place in places {
            // The line that leads in is a unit too: quoted with its entry, it is one place and not two.
            match out.last_mut().filter(|x| x.end == place.end) {
                Some(_) => {}
                None => out.push(place),
            }
        }
        out
    }

    /// The place after the last unit of the quote, when it begins with `line` and goes on with the units after `first`. Each of
    /// these may be quoted as it is printed, with what stands above it.
    fn end(&self, quote: &[&str], line: &[&str], first: usize) -> Option<usize> {
        let left = quote.strip_prefix(line)?;
        let next = first + 1;
        if left.is_empty() {
            return Some(next);
        }
        let lines = with_above(self.units.get(next)?);
        lines.iter().find_map(|line| self.end(left, line, next))
    }

    /// The quoted units with what stands above them, which can turn them around, on one line. What stands above two in a row is
    /// said once.
    pub fn quoted(&self, words: &str) -> Option<String> {
        let found = self.find(words);
        let at = found.first().filter(|_| found.len() == 1)?;
        let units = &self.units[at.clone()];
        let line = |(n, u): (usize, &Unit)| match n > 0 && units[n - 1].under == u.under {
            true => u.text.clone(),
            false => u.words(),
        };
        let lines: Vec<String> = units.iter().enumerate().map(line).collect();
        Some(lines.join(" "))
    }

    /// The quoted units where they stand, in the whole field.
    pub fn in_place(&self, words: &str) -> String {
        let found = self.find(words);
        let Some(at) = found.first().filter(|_| found.len() == 1) else {
            return String::new();
        };
        let these = self.units[at.clone()].iter().map(|u| u.n).collect();
        self.lines(Some(&these))
    }
}

fn unit_line(u: &Unit) -> String {
    let of = [
        ("n", &*u.n.to_string()),
        ("field", &*u.field),
        ("text", &*u.words()),
    ];
    t("oldrun.pair.unit", &of)
}

/// How a quote may begin: with the words of a unit, with or without their marks, or with what stands above it.
fn starts(unit: &Unit) -> Vec<Vec<&str>> {
    let own: Vec<&str> = unit.text.split_whitespace().collect();
    let marks = own.iter().take_while(|w| is_label(w)).count();
    let below = (1..=marks).filter(|n| *n < own.len());
    let below = below.map(|n| own[n..].to_vec());
    with_above(unit).into_iter().chain(below).collect()
}

/// The words of a unit, alone and with each part of what stands above it.
fn with_above(unit: &Unit) -> Vec<Vec<&str>> {
    let from = (0..=unit.under.len()).rev();
    let words = |n: usize| {
        let all = unit.under[n..].iter().chain([&unit.text]);
        all.flat_map(|x| x.split_whitespace()).collect()
    };
    from.map(words).collect()
}

/// Finds the message of the human that holds these words and answers an entry with these ids, whole.
pub type Said<'a> = &'a dyn Fn(&str, &[&str]) -> Option<String>;

/// What the entries are checked against.
pub struct Against<'a> {
    pub texts: &'a Texts,
    pub said: Said<'a>,
}

/// One of the two texts of a contradiction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Side {
    pub id: String,
    pub date: String,
    pub words: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contradiction {
    pub id: String,
    pub sentence: String,
    pub one: Side,
    pub other: Side,
    pub proposal: String,
    pub picked: String,
    pub said: String,
    /// The message of the human that holds the words in `said`. Without one the pick is nobody's.
    pub message: Option<String>,
}

/// Something an entry lacks or gets wrong: the item, its place, and the words that say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub id: String,
    pub file: String,
    pub line: usize,
    pub what: String,
}

impl Fault {
    pub fn words(&self) -> String {
        t(
            "oldrun.pair.fault",
            &[
                ("id", &self.id),
                ("file", &self.file),
                ("line", &self.line.to_string()),
                ("what", &self.what),
            ],
        )
    }
}

/// The entries of the files, and what is wrong with them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub entries: Vec<Contradiction>,
    pub faults: Vec<Fault>,
}

/// Whether an item is the entry of a contradiction.
pub fn is_contradiction(item: &Item) -> bool {
    item.kind.eq_ignore_ascii_case(CONTRADICTION)
}

pub fn part(item: &Item, name: &str) -> String {
    let texts = item.parts.iter().filter(|(n, _)| n == name);
    let texts: Vec<&str> = texts.map(|(_, text)| text.as_str()).collect();
    texts.join("\n").trim().to_string()
}

fn side(item: &Item, name: &str) -> Side {
    let text = part(item, name);
    let (head, words) = text.split_once('\n').unwrap_or((&text, ""));
    let (id, date) = head.split_once(',').unwrap_or((head, ""));
    Side {
        id: id.trim().to_string(),
        date: date.trim().to_string(),
        words: words.trim().to_string(),
    }
}

fn contradiction(item: &Item) -> Contradiction {
    let picked = part(item, "picked");
    Contradiction {
        id: item.id.clone(),
        sentence: item.sentence.clone(),
        one: side(item, "one"),
        other: side(item, "other"),
        proposal: collapsed(&part(item, "proposal")),
        picked: picked.trim_end_matches('.').to_string(),
        said: collapsed(&part(item, "said")),
        message: None,
    }
}

impl Contradiction {
    pub fn sides(&self) -> [&Side; 2] {
        [&self.one, &self.other]
    }

    /// Whether both sides stand in one approved text. Its id names neither of them, so `one` and `other` do.
    pub fn is_in_one_text(&self) -> bool {
        self.one.id == self.other.id
    }

    /// What names each side in the proposal and in a pick.
    pub fn names(&self) -> [&str; 2] {
        match self.is_in_one_text() {
            true => [ONE, OTHER],
            false => [&self.one.id, &self.other.id],
        }
    }

    /// The side that lost to the pick of the human, when they picked one of the two.
    pub fn lost(&self) -> Option<&Side> {
        let [one, other] = self.names();
        match self.picked.as_str() {
            "" => None,
            x if x == one => Some(&self.other),
            x if x == other => Some(&self.one),
            _ => None,
        }
    }

    /// Whether the order of the approvals answers the entry: the proposal is for the text that was approved later.
    pub fn is_by_time(&self, texts: &Texts) -> bool {
        !self.is_in_one_text() && later(self, texts) == Some(self.proposed())
    }

    /// The name of the side that the proposal is for.
    pub fn proposed(&self) -> &str {
        let first = self.proposal.split_whitespace().next().unwrap_or("");
        first.trim_end_matches([',', ':', '.'])
    }

    /// The text that the human picked and the one that lost to it, when they picked one of the two.
    pub fn outcome(&self) -> Option<(&str, &str)> {
        let lost = self.lost()?;
        let won = match std::ptr::eq(lost, &self.one) {
            true => &self.other,
            false => &self.one,
        };
        Some((&won.id, &lost.id))
    }

    /// Whether the human picked something else than what the promises were written to.
    pub fn is_overruled(&self) -> bool {
        !self.picked.is_empty() && self.picked != self.proposed()
    }
}

/// The entries of these pages, each with the message of the human that holds its pick.
pub fn entries(pages: &[&Page], said: Said) -> Vec<Contradiction> {
    let items = pages.iter().flat_map(|p| &p.items);
    items
        .filter(|i| is_contradiction(i))
        .map(|i| with_message(i, said))
        .collect()
}

fn with_message(item: &Item, said: Said) -> Contradiction {
    let mut c = contradiction(item);
    let ids = [c.id.as_str(), &c.one.id, &c.other.id];
    c.message = said(&c.said, &ids).filter(|_| !c.said.is_empty());
    c
}

/// The words that a side quotes, with what stands above them where the approved text has them.
pub fn told(texts: &Texts, side: &Side) -> String {
    let words = texts.get(&side.id).and_then(|old| old.quoted(&side.words));
    words.unwrap_or_else(|| collapsed(&side.words))
}

/// The entries whose two texts the human let neither hold: each waits for a promise that names it.
pub fn unfilled(pages: &[Page]) -> BTreeSet<String> {
    let items = pages.iter().flat_map(|p| &p.items);
    let entries = items.filter(|i| is_contradiction(i)).map(contradiction);
    let neither = entries.filter(|c| c.picked == NEITHER);
    neither.map(|c| c.id).collect()
}

/// The picks of the human that went against a proposal, in words, for each unit that such an entry quotes: the old id and the
/// number. The entry itself stands there with the number 0. A
/// promise that names one of these was written to the other text, so it has to be read again. These words are part of the fingerprint
/// and are shown to nobody: a reader is told by [`picks`].
pub fn overruled(
    texts: &Texts,
    pages: &[&Page],
    said: Said,
) -> BTreeMap<(String, usize), Vec<String>> {
    let mut out: BTreeMap<(String, usize), Vec<String>> = BTreeMap::new();
    let entries = entries(pages, said).into_iter();
    for c in entries.filter(Contradiction::is_overruled) {
        let (one, other) = (told(texts, &c.one), told(texts, &c.other));
        let of = [
            ("id", c.id.as_str()),
            ("one", &c.one.id),
            ("words", &one),
            ("other", &c.other.id),
            ("others", &other),
            ("picked", &c.picked),
            // The whole message, because a sentence of it can say something else by itself.
            ("said", c.message.as_ref().unwrap_or(&c.said)),
        ];
        let key = match c.picked.as_str() {
            BOTH => "oldrun.pair.overruled.both",
            NEITHER => "oldrun.pair.overruled.neither",
            _ => "oldrun.pair.overruled.one",
        };
        let pick = t(key, &of);
        out.insert((c.id.clone(), 0), vec![pick.clone()]);
        for side in c.sides() {
            let old = texts.get(&side.id);
            let units = old.and_then(|old| Some(&old.units[old.find(&side.words).pop()?]));
            for u in units.into_iter().flatten() {
                out.entry((side.id.clone(), u.n))
                    .or_default()
                    .push(pick.clone());
            }
        }
    }
    out
}

/// Which of the two texts of an entry holds and why, for the readers.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Pick {
    /// The entry.
    pub id: String,
    /// The ids of the two texts in the order of the entry.
    pub of: [String; 2],
    pub words: String,
}

/// For each entry the text that holds: the human picked it, or its words were approved later, or it is proposed. This is the only
/// place that tells a reader so. A pick that no message of the human holds is a gap of the check, and is not told as theirs. An entry
/// that names no text to hold is a gap too.
pub fn picks(texts: &Texts, entries: &[Contradiction]) -> Vec<Pick> {
    let one = |c: &Contradiction| {
        let is_picked = c.message.is_some() && !c.picked.is_empty();
        let holds = if is_picked { &c.picked } else { c.proposed() };
        let [first, second] = c.names();
        let key = match holds {
            BOTH if is_picked => "oldrun.pick.both",
            NEITHER if is_picked => "oldrun.pick.neither",
            x if x != first && x != second => return None,
            _ if is_picked => "oldrun.pick.one",
            _ if c.is_by_time(texts) => "oldrun.pick.later",
            _ => "oldrun.pick.open",
        };
        let (won, lost) = match holds == second {
            true => (&c.other, &c.one),
            false => (&c.one, &c.other),
        };
        let of = [
            ("id", c.id.as_str()),
            ("one", &won.id),
            ("words", &told(texts, won)),
            ("other", &lost.id),
            ("others", &told(texts, lost)),
            ("said", c.message.as_deref().unwrap_or_default()),
        ];
        Some(Pick {
            id: c.id.clone(),
            of: [c.one.id.clone(), c.other.id.clone()],
            words: t(key, &of),
        })
    };
    entries.iter().filter_map(one).collect()
}

/// Where the quoted words stand in the approved text of this id, or what is wrong with them.
fn place(texts: &Texts, id: &str, words: &str) -> Result<Range<usize>, String> {
    let of = [("of", id), ("words", words)];
    if !words.contains(char::is_alphanumeric) {
        return Err(t("oldrun.pair.no_words", &of));
    }
    let Some(old) = texts.get(id) else {
        return Err(t("oldrun.pair.no_text", &of));
    };
    let found = old.find(words);
    match found.as_slice() {
        [] => {
            let all: Vec<&str> = old.units.iter().map(|u| u.text.as_str()).collect();
            let key = match collapsed(&all.join(" ")).contains(&collapsed(words)) {
                true => "oldrun.pair.not_whole",
                false => "oldrun.pair.not_there",
            };
            Err(t(key, &of))
        }
        // A line that leads in to others says nothing without them.
        [one] if old.units[one.end - 1].text.ends_with(':') => Err(t("oldrun.pair.not_whole", &of)),
        [one] => Ok(one.clone()),
        all => {
            let n = all.len().to_string();
            let of = [("of", id), ("words", words), ("n", &n)];
            Err(t("oldrun.pair.several", &of))
        }
    }
}

/// The units of its approved text that a side of an entry quotes, by their numbers.
pub fn quoted(texts: &Texts, side: &Side) -> BTreeSet<usize> {
    let place = place(texts, &side.id, &side.words).ok();
    let units = place.and_then(|at| texts.get(&side.id)?.units.get(at));
    units.into_iter().flatten().map(|u| u.n).collect()
}

/// The units that the entries quote, and the one before and after each in the same field: what a contradiction is about can go on
/// in the next sentence. Where a quote stands nowhere, every unit of its text, until the entry is mended.
pub fn disputed(texts: &Texts, entries: &[Contradiction]) -> BTreeSet<(String, usize)> {
    let mut out = BTreeSet::new();
    for side in entries.iter().flat_map(Contradiction::sides) {
        let Some(old) = texts.get(&side.id) else {
            continue;
        };
        let these = quoted(texts, side);
        let is_near = |at: usize| {
            let same = |x: &Unit| these.contains(&x.n) && x.field == old.units[at].field;
            let near = old.units.iter().skip(at.saturating_sub(1));
            near.take(at + 2 - at.saturating_sub(1)).any(same)
        };
        let near = (0..old.units.len()).filter(|at| these.is_empty() || is_near(*at));
        out.extend(near.map(|at| (side.id.clone(), old.units[at].n)));
    }
    out
}

/// The day of a time, as an entry writes it.
pub fn day(at: &str) -> &str {
    at.get(..10).unwrap_or(at)
}

/// Read the entries from the files and check them against the approved texts. Each page comes with whether it is a record,
/// which a gate shows, or another file such as the ledger.
pub fn look(against: &Against, pages: &[(&Page, bool)]) -> Found {
    let mut found = Found::default();
    let records = || pages.iter().filter(|(_, rec)| *rec).map(|(p, _)| *p);
    for (page, rec) in pages {
        for item in page.items.iter().filter(|i| is_contradiction(i)) {
            let c = with_message(item, against.said);
            let mut wrong = wrong_in(&c, against.texts);
            if !rec {
                wrong.push(t("oldrun.pair.in_no_record", &[]));
            }
            if p_section_is_not_carried(&item.section) {
                wrong.push(t("oldrun.pair.left_out", &[]));
            }
            let names = item.parts.iter().map(|(name, _)| name.as_str());
            for name in names.filter(|name| !PARTS.contains(name)) {
                wrong.push(t("oldrun.pair.unread_part", &[("name", name)]));
            }
            let fills =
                |i: &Item| from_ids(i).contains(&c.id) && collapsed(&part(i, "said")) == c.said;
            let mut promises = records().flat_map(Page::promises);
            if c.picked == NEITHER && !promises.any(fills) {
                wrong.push(t("oldrun.pair.no_new_promise", &[("id", &c.id)]));
            }
            found.faults.extend(wrong.into_iter().map(|what| Fault {
                id: item.id.clone(),
                file: page.file.clone(),
                line: item.line,
                what,
            }));
            found.entries.push(c);
        }
    }
    found
}

/// What is wrong with the entry of a contradiction, by itself.
fn wrong_in(c: &Contradiction, texts: &Texts) -> Vec<String> {
    let mut out = Vec::new();
    for (name, side) in [("one", &c.one), ("other", &c.other)] {
        if side.id.is_empty() {
            out.push(t("oldrun.pair.no_side", &[("name", name)]));
            continue;
        }
        out.extend(place(texts, &side.id, &side.words).err());
        let Some(old) = texts.get(&side.id) else {
            continue;
        };
        let is = day(&old.at);
        let (oldest, youngest) = ages(side, texts).unwrap_or_default();
        let all = [&old.at, &oldest, &youngest];
        let known = PRECISE
            .iter()
            .any(|to| all.iter().any(|at| stamp(at, *to) == side.date));
        if !known {
            let of = [("of", side.id.as_str()), ("said", &side.date), ("is", is)];
            out.push(t("oldrun.pair.date", &of));
        }
    }
    let ids = [("one", c.one.id.as_str()), ("other", c.other.id.as_str())];
    // Two places of one text may contradict each other, and one place cannot.
    let (one, other) = (quoted(texts, &c.one), quoted(texts, &c.other));
    if !c.one.id.is_empty() && c.is_in_one_text() && !one.is_disjoint(&other) {
        out.push(t("oldrun.pair.one_id", &ids));
    }
    out.extend(wrong_proposal(c, texts));
    let [first, second] = c.names();
    let known = [BOTH, NEITHER, first, second];
    match (c.picked.is_empty(), c.said.is_empty()) {
        (true, true) => {}
        (false, false) => {
            if !known.contains(&c.picked.as_str()) {
                let of = [
                    ("one", first),
                    ("other", second),
                    ("picked", c.picked.as_str()),
                ];
                out.push(t("oldrun.pair.bad_pick", &of));
            }
            match c.message.is_none() {
                true => out.push(t("oldrun.pair.not_theirs", &[("said", &c.said)])),
                false => out.extend(wrong_words(c, texts)),
            }
        }
        _ => out.push(t("oldrun.pair.half_pick", &[])),
    }
    out
}

/// What is wrong with the pick of one side when the words given for it do not name that side. Whether words that name both point to
/// the picked one is for a reader.
fn wrong_words(c: &Contradiction, texts: &Texts) -> Option<String> {
    let [first, second] = c.names();
    let named = named(c, texts);
    let (is_named, is_other_named) = match c.picked.as_str() {
        x if x == first => (named[0], named[1]),
        x if x == second => (named[1], named[0]),
        _ => return None,
    };
    let key = match is_other_named {
        true => "oldrun.pair.other_named",
        false => "oldrun.pair.none_named",
    };
    let of = [
        ("picked", c.picked.as_str()),
        ("said", &c.said),
        ("one", first),
        ("words", &told(texts, &c.one)),
        ("other", second),
        ("others", &told(texts, &c.other)),
    ];
    (!is_named).then(|| t(key, &of))
}

/// Which of the two sides the words given for a pick name: by the id of the text, by its place in the entry, or by the quoted words
/// themselves. The id of one text that holds both sides names neither.
fn named(c: &Contradiction, texts: &Texts) -> [bool; 2] {
    let said = plain(&c.said);
    let quotes = c.sides().map(|side| {
        let units = quoted(texts, side);
        let old = texts.get(&side.id).into_iter().flat_map(|old| &old.units);
        let units = old.filter(|u| units.contains(&u.n)).map(bare);
        let all = units.chain([side.words.clone()]).map(|words| plain(&words));
        // One word, such as a heading, can stand in any answer.
        let all = all.filter(|words| words.split_whitespace().count() > 1);
        all.collect::<Vec<_>>()
    });
    let places = [
        "oldrun.pair.ways_to_say_first",
        "oldrun.pair.ways_to_say_second",
    ];
    [0, 1].map(|at| {
        let id = c.sides()[at].id.to_uppercase();
        let by_id = !c.is_in_one_text() && mentions(&c.said.to_uppercase(), &id);
        let ways = t(places[at], &[]);
        let by_place = ways.split(" | ").any(|way| said.contains(&plain(way)));
        // Words that are a part of what the other side says are not said of this one.
        let by_words = |words: &String| {
            let longer = quotes[1 - at].iter();
            let longer = longer.filter(|x| x.len() > words.len() && x.contains(words.as_str()));
            let rest = longer.fold(said.clone(), |rest, x| rest.replace(x.as_str(), " | "));
            rest.contains(words.as_str())
        };
        by_id || by_place || quotes[at].iter().any(by_words)
    })
}

/// Words without their case and punctuation, each between two spaces, so that a whole word is found and no piece of one.
fn plain(words: &str) -> String {
    let words = words.to_lowercase();
    let words = words.split(|c: char| !c.is_alphanumeric());
    let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    format!(" {} ", words.join(" "))
}

/// Since when the human's approved text holds what this side quotes: its oldest and its youngest unit.
fn ages(side: &Side, texts: &Texts) -> Option<(String, String)> {
    let old = texts.get(&side.id)?;
    let units = quoted(texts, side);
    let of_units = || units.iter().filter_map(|n| old.since.get(n - 1));
    let or_all = |x: Option<&String>| x.unwrap_or(&old.at).clone();
    let oldest = of_units().map(|(earliest, _)| earliest).min();
    let youngest = of_units().map(|(_, latest)| latest).max();
    Some((or_all(oldest), or_all(youngest)))
}

/// How much of a time is shown: the day, the minute or the second.
const PRECISE: [usize; 3] = [10, 16, 19];

/// A time to the day, the minute or the second, as an entry and the page show it.
fn stamp(at: &str, to: usize) -> String {
    at.get(..to).unwrap_or(at).replace('T', " ")
}

/// How precise the times of the two sides have to be, so that the later one is seen to be the later. The day where neither is.
fn precise(c: &Contradiction, texts: &Texts) -> usize {
    let tells = |to: &usize| {
        let (won, lost) = by_time(c, texts)?;
        (stamp(&won, *to) > stamp(&lost, *to)).then_some(*to)
    };
    PRECISE.iter().find_map(tells).unwrap_or(PRECISE[0])
}

/// Since when the words of the later side stand, and since when the youngest of the other side do.
fn by_time(c: &Contradiction, texts: &Texts) -> Option<(String, String)> {
    let won = later_side(c, texts)?;
    let [winner, loser] = [c.sides()[won], c.sides()[1 - won]];
    Some((ages(winner, texts)?.0, ages(loser, texts)?.1))
}

/// When the human approved what this side of the entry quotes: its oldest sentence and its youngest. To the day, or as precise
/// as it takes to tell which side is the later one.
pub fn times(c: &Contradiction, side: &Side, texts: &Texts) -> Option<(String, String)> {
    let (oldest, youngest) = ages(side, texts)?;
    let to = precise(c, texts);
    Some((stamp(&oldest, to), stamp(&youngest, to)))
}

/// What is wrong with the dates of an entry whose proposal is for the later side: whoever reads the entry has to see that it is.
/// The day on which a record was approved last can be younger than the words that are quoted from it.
fn wrong_dates(c: &Contradiction, texts: &Texts) -> Option<String> {
    let won = later_side(c, texts)?;
    let of_words = |side: &Side| {
        let (oldest, youngest) = ages(side, texts)?;
        let mut stamps = PRECISE
            .iter()
            .flat_map(|to| [stamp(&oldest, *to), stamp(&youngest, *to)]);
        stamps.any(|x| x == side.date).then_some(())
    };
    let (winner, loser) = (c.sides()[won], c.sides()[1 - won]);
    // One date with its time and one without are compared by the day.
    let both = winner.date.len().min(loser.date.len());
    let shows = winner.date.get(..both) > loser.date.get(..both);
    if shows && of_words(winner).is_some() && of_words(loser).is_some() {
        return None;
    }
    let to = precise(c, texts);
    let (since, last) = by_time(c, texts)?;
    let mut at = [stamp(&since, to), stamp(&last, to)];
    if won == 1 {
        at.reverse();
    }
    let of = [
        ("of", c.names()[won]),
        ("one", &c.one.id),
        ("one_at", &at[0]),
        ("other", &c.other.id),
        ("other_at", &at[1]),
    ];
    Some(t("oldrun.pair.dates", &of))
}

/// The side whose words the human approved last. The words count and not the record they stand in: another sentence of it may
/// have been amended since. Nothing when the two are of one time, or when only a part of the one side is younger than the other.
pub fn later<'a>(c: &'a Contradiction, texts: &Texts) -> Option<&'a str> {
    later_side(c, texts).map(|at| c.sides()[at].id.as_str())
}

/// The same as the number of the side, because both can stand in one text.
fn later_side(c: &Contradiction, texts: &Texts) -> Option<usize> {
    let (one, other) = (ages(&c.one, texts)?, ages(&c.other, texts)?);
    match (one.0 > other.1, other.0 > one.1) {
        (true, _) => Some(0),
        (_, true) => Some(1),
        _ => None,
    }
}

/// A proposal begins with the id it is for, and calls that one the later only when it is.
fn wrong_proposal(c: &Contradiction, texts: &Texts) -> Option<String> {
    let [one, other] = c.names();
    let ids = [("one", one), ("other", other)];
    let first = c.proposed();
    if first.is_empty() || !c.names().contains(&first) {
        return Some(t("oldrun.pair.no_proposal", &ids));
    }
    if !says_later(&c.proposal) {
        return None;
    }
    match later_side(c, texts).map(|at| c.names()[at]) == Some(first) {
        true => wrong_dates(c, texts),
        false => Some(t("oldrun.pair.not_later", &[("of", first)])),
    }
}

/// Whether a proposal gives the time as a reason: with one word for "younger" anywhere, whatever it is said of. The engine does not
/// read which of the two texts it means.
fn says_later(proposal: &str) -> bool {
    let ways = t("oldrun.pair.ways_to_say_later", &[]);
    let ways: Vec<&str> = ways.split(" | ").collect();
    let words = proposal.to_lowercase();
    let mut words = words.split(|c: char| !c.is_alphanumeric());
    words.any(|w| ways.contains(&w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::page::parse;
    use crate::oldrun::facts::Approved;
    use serde_json::json;

    const ONE: &str = "It goes out on the day of the visit.";
    const OTHER: &str = "It goes out the day before.";

    fn texts() -> Texts {
        let of = |id: &str, title: &str, text: &str, at: &str| Approved {
            id: id.into(),
            kind: "requirement".into(),
            at: at.into(),
            record: Some(
                json!({"title": title, "text": text, "not_covered": ["Cards", "It must never:\n- ring"]}),
            ),
            ..Approved::default()
        };
        let facts = Facts {
            approved: vec![
                of(
                    "R-3",
                    "The letter",
                    "It goes out on the day\nof the visit. We can't do it at night.",
                    "2026-01-12T08:00:00Z",
                ),
                of(
                    "D-8",
                    "The day",
                    "It goes out the day before.",
                    "2026-02-03T08:00:00Z",
                ),
            ],
            ..Facts::default()
        };
        approved_texts(&facts)
    }

    fn found_in(text: &str, is_record: bool) -> Found {
        let texts = texts();
        let against = Against {
            texts: &texts,
            said: &|words, ids| {
                let is_theirs = words != "at noon" && ids == ["X-1", "R-3", "D-8"];
                is_theirs.then(|| format!("X-1: {words}"))
            },
        };
        look(&against, &[(&parse("d.md", text).unwrap(), is_record)])
    }

    fn faults(text: &str) -> String {
        let all = found_in(text, true).faults;
        all.iter().map(Fault::words).collect::<Vec<_>>().join("\n")
    }

    fn entry(end: &str) -> String {
        format!("# D\n\n## Contradictions\n\n- X-1 | contradiction | They name another day.\n  one: R-3, 2026-01-12\n    {ONE}\n  other: D-8, 2026-02-03\n    {OTHER}\n  proposal: D-8 holds, because it is the later one.\n{end}")
    }

    fn pick(p: &str) -> String {
        entry(&format!("  picked: {p}\n  said: {p}: the day before.\n"))
    }

    #[test]
    fn a_right_entry_has_no_fault_with_a_pick_and_without() {
        for text in [entry(""), pick("D-8"), pick("R-3"), pick("both")] {
            assert_eq!(faults(&text), "", "{text}");
        }
        let found = found_in(&pick("D-8"), true);
        assert_eq!(
            found.entries[0].message.as_deref(),
            Some("X-1: D-8: the day before.")
        );
    }

    #[test]
    fn an_entry_with_a_wrong_id_date_quote_proposal_part_or_pick_is_named() {
        let good = entry("");
        for (from, to, says) in [
            (ONE, OTHER, "do not stand in"),
            (ONE, "We can", "piece of a sentence"),
            (ONE, "do it at night.", "piece of a sentence"),
            (ONE, "It must never:", "piece of a sentence"),
            ("2026-01-12", "2026-01-13", "approved on 2026-01-12"),
            ("R-3, 2026", "R-9, 2026", "approved no text of R-9"),
            ("D-8 holds, because", "Ask, because", "no proposal"),
            (
                "D-8 holds, because",
                "R-3 holds, because",
                "R-3 the later one",
            ),
            ("  proposal:", "  note: I doubt it.\n  proposal:", "`note:`"),
            (
                "## Contradictions",
                "## Not carried",
                "under \"Not carried\"",
            ),
        ] {
            let said = faults(&good.replace(from, to));
            assert!(
                said.contains(says) && said.contains("X-1 (d.md"),
                "{says}: {said}"
            );
        }
        for (end, says) in [
            ("  picked: D-8\n", "both `picked:` and `said:`"),
            ("  picked: Q-1\n  said: the day before.\n", "`Q-1`"),
            (
                "  picked: D-8\n  said: at noon\n",
                "in no message of the human",
            ),
        ] {
            let said = faults(&entry(end));
            assert!(said.contains(says), "{says}: {said}");
        }
        let ledger = found_in(&good, false).faults;
        assert!(ledger[0].words().contains("no gate shows"), "{ledger:?}");
    }

    #[test]
    fn a_pick_of_neither_is_filled_by_a_promise_in_the_words_of_the_human() {
        assert!(faults(&pick("neither")).contains("no promise of the records fills it"));
        let new = "\n## New\n\n- N-1 | promise | It goes out two days before.\n  from: X-1\n  said: neither: the day before.\n";
        assert_eq!(faults(&[pick("neither").as_str(), new].concat()), "");
        let other = new.replace("said: neither: the day", "said: a day");
        assert_ne!(faults(&[pick("neither").as_str(), &other].concat()), "");
    }

    #[test]
    fn a_pick_of_one_text_needs_words_that_name_it() {
        let check = |picked: &str, said: &str| {
            let end = format!("  picked: {picked}\n  said: {said}\n");
            faults(&entry(&end))
        };
        for (picked, said) in [
            ("D-8", "D-8."),
            ("D-8", "I take d-8, not R-3."),
            ("D-8", "It goes out the day before"),
            ("D-8", "The second one."),
            ("R-3", "The first text holds."),
            ("R-3", "\"it goes out on the day of the visit\" is right."),
            ("both", "Either is fine."),
        ] {
            assert_eq!(check(picked, said), "", "{picked}: {said}");
        }
        let texts = format!("R-3: {ONE} | D-8: {OTHER}");
        for (picked, said) in [
            ("D-8", "R-3."),
            ("D-8", "The first text holds."),
            ("R-3", "It goes out the day before."),
        ] {
            let said = check(picked, said);
            let says = format!("they picked {picked}, and their words");
            assert!(said.contains(&says) && said.contains(&texts), "{said}");
            assert!(said.contains("name only the other text"), "{said}");
        }
        // A piece of the text, the id of another one, and a yes name neither.
        for said in ["the day before.", "D-80.", "Yes.", "X-1: as you like."] {
            let said = check("D-8", said);
            assert!(
                said.contains("name neither text") && said.contains(&texts),
                "{said}"
            );
        }
    }

    #[test]
    fn a_pick_inside_one_text_is_named_by_its_place_or_its_words_and_never_by_the_id() {
        let (two, texts) = ("We can't do it at night.", texts());
        let c = |picked: &str, said: &str| {
            let side = |words: &str| Side {
                id: "R-3".into(),
                date: "2026-01-12".into(),
                words: words.into(),
            };
            Contradiction {
                one: side(ONE),
                other: side(two),
                picked: picked.into(),
                said: said.into(),
                ..Contradiction::default()
            }
        };
        for (picked, said) in [
            (super::ONE, "The first text."),
            (super::OTHER, "The second text, in R-3."),
            (super::OTHER, "We can't do it at night."),
        ] {
            assert_eq!(wrong_words(&c(picked, said), &texts), None, "{said}");
        }
        let said = |picked: &str, said: &str| wrong_words(&c(picked, said), &texts).unwrap();
        assert!(said(super::ONE, "R-3 holds.").contains("name neither text"));
        assert!(said(super::ONE, "The second text.").contains("name only the other text"));
    }

    /// Words of one side that are a part of what the other one says are not said of it.
    #[test]
    fn the_longer_words_of_the_other_text_do_not_name_the_shorter() {
        let old = |words: &str| Old {
            units: vec![Unit {
                n: 1,
                text: words.into(),
                ..Unit::default()
            }],
            ..Old::default()
        };
        let texts: Texts = [("R-1", "It goes out"), ("R-2", "It goes out by day.")]
            .map(|(id, words)| (id.to_string(), old(words)))
            .into();
        let c = |said: &str| Contradiction {
            one: Side {
                id: "R-1".into(),
                words: "It goes out".into(),
                ..Side::default()
            },
            other: Side {
                id: "R-2".into(),
                words: "It goes out by day.".into(),
                ..Side::default()
            },
            said: said.into(),
            ..Contradiction::default()
        };
        assert_eq!(named(&c("It goes out by day."), &texts), [false, true]);
        assert_eq!(named(&c("It goes out."), &texts), [true, false]);
    }

    /// Whoever reads an entry sees from its dates that "the later one" is the later one, and the check gives the lines to write.
    #[test]
    fn the_dates_of_an_entry_bear_out_that_its_proposal_is_for_the_later_text() {
        let approved = |id: &str, texts: &[(&str, &str)]| {
            let text = |(at, words): &(&str, &str)| super::super::facts::Text {
                by: "human".into(),
                at: at.to_string(),
                record: Some(json!({"text": words})),
                ..Default::default()
            };
            let texts: Vec<_> = texts.iter().map(text).collect();
            let last = texts.last().unwrap();
            Approved {
                id: id.into(),
                at: last.at.clone(),
                record: last.record.clone(),
                texts: texts.clone(),
                ..Approved::default()
            }
        };
        for (other_at, given, wanted) in [
            // R-1 was amended last, and not in the quoted sentence.
            (
                "2026-01-05T08:00:00Z",
                ["2026-01-06", "2026-01-05"],
                ["2026-01-02", "2026-01-05"],
            ),
            (
                "2026-01-02T09:30:00Z",
                ["2026-01-02", "2026-01-02"],
                ["2026-01-02 08:00", "2026-01-02 09:30"],
            ),
            (
                "2026-01-02T08:00:07Z",
                ["2026-01-02", "2026-01-02"],
                ["2026-01-02 08:00:00", "2026-01-02 08:00:07"],
            ),
            // Only one side with its time says nothing.
            (
                "2026-01-02T09:30:00Z",
                ["2026-01-02", "2026-01-02 09:30"],
                ["2026-01-02 08:00", "2026-01-02 09:30"],
            ),
        ] {
            let facts = Facts {
                approved: vec![
                    approved(
                        "R-1",
                        &[
                            ("2026-01-02T08:00:00Z", "By day."),
                            ("2026-01-06T08:00:00Z", "By day. It is long."),
                        ],
                    ),
                    approved("R-2", &[(other_at, "At night.")]),
                ],
                ..Facts::default()
            };
            let texts = approved_texts(&facts);
            let look_at = |[one, other]: [&str; 2], proposal: &str| {
                let page = format!(
                    "# D\n\n## Contradictions\n\n- X-1 | contradiction | When.\n  one: R-1, {one}\n    By day.\n  other: R-2, {other}\n    At night.\n  proposal: {proposal}\n"
                );
                let against = Against {
                    texts: &texts,
                    said: &|_, _| None,
                };
                let found = look(&against, &[(&parse("d.md", &page).unwrap(), true)]);
                let said: Vec<String> = found.faults.iter().map(Fault::words).collect();
                (said.join("\n"), found.entries[0].clone())
            };
            let later = "R-2 holds, because it is the later one.";
            let (said, _) = look_at(given, later);
            for line in [
                format!("`one: R-1, {}`", wanted[0]),
                format!("`other: R-2, {}`", wanted[1]),
            ] {
                assert!(said.contains(&line), "{line}: {said}");
            }
            let (said, c) = look_at(wanted, later);
            assert_eq!(said, "");
            // The page shows the same times.
            let shown = c.sides().map(|s| times(&c, s, &texts).unwrap().1);
            assert_eq!(shown, wanted.map(str::to_string));
            // The day of the record is none of the quoted words, though it is younger than the other side.
            let (said, _) = look_at([wanted[0], "2026-01-09"], later);
            assert!(said.contains("the date"), "{said}");
            for (reason, says) in [
                ("R-2 holds, because it is the later text.", ""),
                ("R-2 holds, because it came later than R-1.", ""),
                (
                    "R-1 holds, because it is the later text.",
                    "calls R-1 the later one",
                ),
                (
                    "R-1 holds, because it came later.",
                    "calls R-1 the later one",
                ),
                ("R-1 holds, because it is newer.", "calls R-1 the later one"),
                (
                    "R-1 holds, as the most recent one.",
                    "calls R-1 the later one",
                ),
                (
                    "R-1 holds, because it is the later one and replaces R-2.",
                    "calls R-1 the later one",
                ),
                (
                    "R-1 holds, because it came later and R-2 is out of date.",
                    "calls R-1 the later one",
                ),
                (
                    "R-1 holds, because next to R-2 it is the later one.",
                    "calls R-1 the later one",
                ),
                (
                    "R-1 holds, because it says more, though R-2 is the later one.",
                    "calls R-1 the later one",
                ),
            ] {
                let (said, _) = look_at(wanted, reason);
                assert!(
                    said.contains(says) && said.is_empty() == says.is_empty(),
                    "{reason}: {said}"
                );
            }
            // Naming the other side beside it takes nothing away.
            let (said, _) = look_at(
                ["2026-01-06", wanted[1]],
                "R-2 holds, because it is the later one and replaces R-1.",
            );
            assert!(
                said.contains(&format!("`one: R-1, {}`", wanted[0])),
                "{said}"
            );
            // With another reason the day of the record will do.
            let (said, _) = look_at(
                ["2026-01-06", &other_at[..10]],
                "R-2 holds, because it says more.",
            );
            assert_eq!(said, "");
        }
    }

    /// The winning side shows since when its words stand, too, and two sentences of one text can be of two days.
    #[test]
    fn the_later_side_shows_its_own_day_also_inside_one_text() {
        let text = |at: &str, words: &str| super::super::facts::Text {
            by: "human".into(),
            at: at.into(),
            record: Some(json!({"text": words})),
            ..Default::default()
        };
        let texts = vec![
            text("2026-01-02T08:00:00Z", "By day."),
            text("2026-01-03T08:00:00Z", "By day. At night."),
            text("2026-01-08T08:00:00Z", "By day. At night. It is long."),
        ];
        let last = texts.last().unwrap().clone();
        let facts = Facts {
            approved: vec![Approved {
                id: "R-1".into(),
                at: last.at.clone(),
                record: last.record.clone(),
                texts,
                ..Approved::default()
            }],
            ..Facts::default()
        };
        let texts = approved_texts(&facts);
        let said = |one: &str, other: &str| {
            let page = format!(
                "# D\n\n## Contradictions\n\n- X-1 | contradiction | When.\n  one: R-1, {one}\n    By day.\n  other: R-1, {other}\n    At night.\n  proposal: other holds, because it is the later one.\n"
            );
            let against = Against {
                texts: &texts,
                said: &|_, _| None,
            };
            let found = look(&against, &[(&parse("d.md", &page).unwrap(), true)]);
            found
                .faults
                .iter()
                .map(Fault::words)
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(said("2026-01-02", "2026-01-03"), "");
        // One of the two with its time: the days tell it.
        assert_eq!(said("2026-01-02", "2026-01-03 08:00"), "");
        for (one, other) in [
            ("2026-01-02", "2026-01-08"),
            ("2026-01-08", "2026-01-08"),
            ("2026-01-08", "2026-01-03"),
        ] {
            let said = said(one, other);
            assert!(
                said.contains("`one: R-1, 2026-01-02`")
                    && said.contains("`other: R-1, 2026-01-03`"),
                "{one} {other}: {said}"
            );
        }
    }

    #[test]
    fn a_sentence_is_as_old_as_its_words_and_doubt_makes_neither_side_the_later() {
        let approved = |id: &str, texts: &[(&str, &str, &str)]| {
            let text = |(day, by, words): &(&str, &str, &str)| super::super::facts::Text {
                by: by.to_string(),
                at: format!("2026-01-{day}T08:00:00Z"),
                record: Some(json!({"text": words})),
                ..Default::default()
            };
            let texts: Vec<_> = texts.iter().map(text).collect();
            let last = texts.iter().rev().find(|x| x.by == "human").unwrap();
            Approved {
                id: id.into(),
                at: last.at.clone(),
                record: last.record.clone(),
                texts: texts.clone(),
                ..Approved::default()
            }
        };
        let facts = Facts {
            approved: vec![
                approved(
                    "R-1",
                    &[
                        ("02", "human", "Same.\nGone. Back."),
                        ("03", "judge", "Other."),
                        ("04", "human", "Same.\nBack."),
                        ("06", "human", "New.\nSame.\nGone. Back."),
                    ],
                ),
                approved("R-2", &[("05", "human", "Middle.")]),
                approved("R-3", &[("02", "human", "First.")]),
            ],
            ..Facts::default()
        };
        let texts = approved_texts(&facts);
        let side = |id: &str, words: &str| Side {
            id: id.into(),
            date: String::new(),
            words: words.into(),
        };
        let of = |words: &str, id: &str, other: &str| {
            let c = Contradiction {
                one: side("R-1", words),
                other: side(id, other),
                ..Contradiction::default()
            };
            later(&c, &texts).map(str::to_string)
        };
        let (r1, r2) = (Some("R-1".to_string()), Some("R-2".to_string()));
        // Amended around it, and with a text of the judge between.
        assert_eq!(of("Same.", "R-2", "Middle."), r2);
        assert_eq!(of("New.", "R-2", "Middle."), r1);
        // It was gone and came back, so it counts from then.
        assert_eq!(of("Gone.", "R-2", "Middle."), r1);
        // One of its sentences is older and one younger than the other text, and two are of one time.
        assert_eq!(of("New. Same.", "R-2", "Middle."), None);
        assert_eq!(of("Same.", "R-3", "First."), None);
        // A number is a word: at the end it is another sentence, and at the start it may only count a list.
        let changed = |was: &str, now: &str| {
            let texts = [("02", "human", was), ("06", "human", now)];
            let facts = Facts {
                approved: vec![
                    approved("R-1", &texts),
                    approved("R-2", &[("05", "human", "Middle.")]),
                ],
                ..Facts::default()
            };
            let c = Contradiction {
                one: side("R-1", now),
                other: side("R-2", "Middle."),
                ..Contradiction::default()
            };
            later(&c, &approved_texts(&facts)).map(str::to_string)
        };
        assert_eq!(changed("It goes out at 9.", "It goes out at 10."), r1);
        assert_eq!(changed("Set at: nine.", "Set to: nine."), r1);
        assert_eq!(changed("3. Juli is the day.", "5. Juli is the day."), None);
        assert_eq!(changed("3. Juli is the day.", "3. Juli is the day."), r2);
    }

    #[test]
    fn a_quote_is_told_with_the_line_that_turns_it_around() {
        let old = &texts()["R-3"];
        assert_eq!(old.quoted("ring").unwrap(), "2. It must never: - ring");
        assert_eq!(old.quoted(ONE).unwrap(), ONE);
        assert_eq!(old.quoted("no such words"), None);
    }

    #[test]
    fn only_a_pick_against_the_proposal_overrules_what_was_written_to_it() {
        let of = |text: &str| overruled(&texts(), &[&parse("d.md", text).unwrap()], &|_, _| None);
        assert!(of(&entry("")).is_empty() && of(&pick("D-8")).is_empty());
        let picked = of(&pick("R-3"));
        // The title is unit 1, and the fields stand in the order of their names.
        let units: Vec<(&str, usize)> = picked.keys().map(|(id, n)| (id.as_str(), *n)).collect();
        assert_eq!(units, [("D-8", 5), ("R-3", 5), ("X-1", 0)]);
        assert!(picked
            .values()
            .all(|p| p.len() == 1 && p[0].contains("picked R-3") && p[0].contains(ONE)));
        assert_eq!(of(&pick("both")).len(), 3);
    }

    #[test]
    fn a_quote_and_named_units_are_shown_in_their_whole_field() {
        let old = &texts()["R-3"];
        assert_eq!(old.title(), "The letter");
        let title = "Beside it, 1 (title): The letter";
        assert_eq!(
            old.in_place("ring"),
            format!("{title}\nBeside it, 2 (not_covered): 1. Cards\nBeside it, 3 (not_covered): 2. It must never:\n4 (not_covered): 2. It must never: - ring")
        );
        // As the unit is printed, and as the text itself has it.
        for words in [
            "2. It must never: - ring",
            "It must never: - ring",
            "- ring",
        ] {
            let place = old.in_place(words);
            assert!(
                place.ends_with("\n4 (not_covered): 2. It must never: - ring"),
                "{words}: {place}"
            );
        }
        // Several entries as they are printed, each with the line above it, and as the text has them.
        let list = Approved {
            record: Some(json!({"title": "T", "text": "It must never:\n- ring\n- blink\n- sing"})),
            ..Approved::default()
        };
        let old_list = Old {
            units: units(&list),
            ..Old::default()
        };
        for words in [
            "It must never: - ring\nIt must never: - blink",
            "It must never: It must never: - ring It must never: - blink",
            "- ring - blink",
            "ring\n- blink",
        ] {
            let place = old_list.in_place(words);
            assert!(
                place.contains("\n4 (text)") && place.contains("Beside it, 5 (text)"),
                "{words}: {place}"
            );
        }
        assert_eq!(old_list.in_place("- ring - sing"), "");
        let of_text = old.in_place(ONE);
        assert!(
            of_text.contains(&format!("\n5 (text): {ONE}")) && !of_text.contains("Cards"),
            "{of_text}"
        );
        let all = old.lines(None);
        assert!(
            !all.contains("Beside it") && all.lines().count() == old.units.len(),
            "{all}"
        );
    }
}

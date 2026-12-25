//! What a gate of a moved run shows, and in which order: the contradictions between approved texts, the promises
//! that rest on no approved text, what is not carried, what only the judge approved, the proposed rules, and then the records, each promise with the old words it stands on behind a
//! fold. The page itself is laid out by [`crate::flowcmd::moved`].

use super::check::{from_ids, p_section_is_not_carried, says_new};
use super::coverage::{ranges, WayOut, Why};
use super::facts::{Approved, Facts, JudgedChange};
use super::pairs::{self, day, Contradiction, Found, Old, Side, Texts};
use super::plan_fields::{is_of_plan, Sum};
use super::sentences::collapsed;
use super::units::{added, lines_of, PINS};
use crate::flow::page::{Heading, Item, Page};
use crate::flowcmd::moved::Moved;
use crate::flowcmd::pagedata::{row_id, Entry, Section};
use crate::strings::t;
use std::collections::{BTreeMap, BTreeSet};

/// What the page is made of besides the records.
pub struct Given<'a> {
    pub facts: &'a Facts,
    /// The approved texts by their old id.
    pub texts: &'a Texts,
    /// The entries of the contradictions.
    pub pairs: &'a Found,
    /// The approved claims that go because the human said so.
    pub ways_out: &'a [WayOut],
    /// What no item names and only served the plan of the old flow.
    pub plan_fields: &'a [Sum],
    /// The old words that an item names, each as the place where the page holds them ([`pointer`]).
    pub old_words: &'a dyn Fn(&Item) -> Vec<String>,
    /// Which lines of the promises are the approved words.
    pub conditions: &'a Lines,
    /// What those places hold, by the name that they are pointed at with.
    pub lines: Vec<(String, Vec<String>)>,
    /// A record of the old run as text.
    pub text: &'a dyn Fn(&serde_json::Value) -> String,
}

/// How the condition lines of the promises stand to the words that the human approved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    /// How many are those words, unchanged.
    pub kept: usize,
    /// How many of these a reader had to judge all the same ([`super::kept::Why`]).
    pub alone: usize,
    pub rewritten: Vec<Rewritten>,
}

/// A condition line that is not the approved words it stands for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rewritten {
    pub promise: String,
    pub words: String,
    /// The units it names: the old id and the number.
    pub units: BTreeSet<(String, usize)>,
    pub kind: Kind,
}

/// Why a line is likely to have other words, by what the engine sees of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// It names units of several approved texts, as where a later one changed a part of an earlier one.
    Several,
    /// A contradiction entry quotes one of its units or the one beside it.
    Disputed,
    #[default]
    Other,
}

impl Kind {
    pub fn of(units: &BTreeSet<(String, usize)>, disputed: &BTreeSet<(String, usize)>) -> Kind {
        let texts: BTreeSet<&String> = units.iter().map(|(id, _)| id).collect();
        match (texts.len(), units.is_disjoint(disputed)) {
            (2.., _) => Kind::Several,
            (_, false) => Kind::Disputed,
            _ => Kind::Other,
        }
    }
}

/// How many lines there are of each kind, for the face of their section.
fn kinds(lines: &[Rewritten]) -> String {
    let all = [
        (Kind::Several, "oldrun.gate.rewritten.several"),
        (Kind::Disputed, "oldrun.gate.rewritten.disputed"),
        (Kind::Other, "oldrun.gate.rewritten.other"),
    ];
    let count = |kind| lines.iter().filter(|l| l.kind == kind).count();
    let all = all.map(|(kind, key)| (count(kind), key));
    let some = all.into_iter().filter(|(n, _)| *n > 0);
    let said = some.map(|(n, key)| t(key, &[("n", &n.to_string())]));
    let promises: BTreeSet<&String> = lines.iter().map(|l| &l.promise).collect();
    let of = [("n", &*promises.len().to_string())];
    let head = t("oldrun.gate.rewritten.in", &of);
    [head].into_iter().chain(said).collect::<Vec<_>>().join(" ")
}

/// The records of a gate in the order of a moved run.
pub fn arrange(given: &Given, pages: &[Page]) -> Moved {
    let mut left: Vec<Page> = pages.to_vec();
    let (mut not_carried, mut new, mut answered) = (Vec::new(), Vec::new(), Vec::new());
    for page in &mut left {
        let promises: BTreeSet<String> = page.promises().iter().map(|i| i.id.clone()).collect();
        for mut item in std::mem::take(&mut page.items) {
            if pairs::is_contradiction(&item) {
                // Its section below is written from what was read of it.
                continue;
            }
            let old = (given.old_words)(&item);
            item.parts.retain(|(name, _)| name != PINS);
            let is_promise = promises.contains(&item.id);
            // A promise that rests on no approved text is new to the human, whatever its section says.
            if is_promise && old.is_empty() {
                match from_ids(&item).is_empty() {
                    true => new.push(item),
                    false => answered.push(item),
                }
                continue;
            }
            // The check lets a line name no unit only where the promise says that a part of it is new.
            let added = match is_promise && says_new(&item) {
                true => added(&item).join("\n"),
                false => String::new(),
            };
            if !added.is_empty() {
                item.parts.push((ADDED.to_string(), added));
            }
            let folds = old.into_iter().map(|place| (OLD.to_string(), place));
            item.parts.extend(folds);
            // A promise under this heading is a gap, and the page must not call it left out.
            if p_section_is_not_carried(&item.section) && !is_promise {
                // The check found these words in a message, unlike those of a promise.
                let names_units = lines_of(&item).iter().any(|l| !l.named.is_empty());
                for (name, _) in item.parts.iter_mut().filter(|_| names_units) {
                    if name == "said" {
                        *name = FOUND.to_string();
                    }
                }
                not_carried.push(item);
            } else {
                page.items.push(item);
            }
        }
        drop_empty(page);
        rename_ours(page);
    }
    let shown: BTreeSet<&str> = pages
        .iter()
        .flat_map(|p| &p.items)
        .map(|i| i.id.as_str())
        .collect();
    let pairs = given
        .pairs
        .entries
        .iter()
        .filter(|c| shown.contains(c.id.as_str()));
    // Where the later text holds by the order of the approvals, the human reads one sentence and may open the cases.
    let is_settled = |c: &&Contradiction| c.picked.is_empty() && c.is_by_time(given.texts);
    let (by_time, open): (Vec<&Contradiction>, Vec<_>) = pairs.partition(is_settled);
    // An answer that a message of theirs holds is no open question any more.
    let (picked, open): (Vec<&Contradiction>, Vec<_>) = open
        .into_iter()
        .partition(|c| c.message.is_some() && !c.picked.is_empty());
    let told = |all: Vec<&Contradiction>| -> Vec<Entry> {
        let one = |c: &Contradiction| contradiction(c, given.texts);
        all.into_iter().map(one).collect()
    };
    let by_time = told(by_time);
    // What goes in whole values of the old plan is counted, and what somebody wrote stands open.
    let is_plan = |i: &Item| only_of_plan(i, given.texts);
    let (plan_only, not_carried): (Vec<Item>, Vec<Item>) =
        not_carried.into_iter().partition(is_plan);
    let judged = given.facts.changed_by_judge.iter();
    let judged = judged.map(|c| judged_change(given, c)).collect();
    let as_they_are = |all: Vec<Item>| all.into_iter().map(as_it_is).collect::<Vec<_>>();
    let lines = given.conditions;
    let ways_out = ways_out(given);
    let caution = counts(lines, by_time.len(), picked.len(), not_carried.len());
    let mut beside = closed("rewritten", rewritten(&lines.rewritten, given.texts));
    if let Some(s) = &mut beside {
        // An entry is a promise here, and the count is that of the lines.
        s.name = counted("rewritten", lines.rewritten.len());
        s.face = kinds(&lines.rewritten);
    }
    // Open before the promises stand only the contradictions that wait for the human, and what goes on their word. The new promises are promises, so they stand
    // with the others, after what is closed.
    let first = [section("pairs", told(open)), section("ways_out", ways_out)];
    let reasons = reasons(&not_carried);
    let mut left_out = closed("not_carried", as_they_are(not_carried));
    if let Some(s) = &mut left_out {
        s.face = reasons;
    }
    let last = [
        beside,
        left_out,
        closed("picked_pairs", told(picked)),
        closed("by_time", by_time),
        closed("plan_only", as_they_are(plan_only)),
        closed("judged", judged),
        closed(
            "plan_fields",
            given.plan_fields.iter().map(plan_field).collect(),
        ),
        section("new", as_they_are(new)),
        section("answered", as_they_are(answered)),
    ];
    let first: Vec<Section> = first.into_iter().flatten().collect();
    let last: Vec<Section> = last.into_iter().flatten().collect();
    let entries = first.iter().chain(&last).flat_map(|s| &s.entries);
    let parts = entries.map(|e| &e.parts);
    let parts = parts.chain(left.iter().flat_map(|p| &p.items).map(|i| &i.parts));
    let places = parts.flatten().filter(|(name, _)| name == OLD);
    let used: BTreeSet<&str> = places.filter_map(|(_, x)| x.lines().nth(1)).collect();
    let texts = given
        .lines
        .iter()
        .filter(|(name, _)| used.contains(name.as_str()));
    let texts = texts.cloned().collect();
    Moved {
        texts,
        first,
        last,
        pages: left,
        caution: caution.join("\n"),
        labels: LABELS
            .iter()
            .map(|(name, key)| (name.to_string(), t(key, &[])))
            .collect(),
    }
}

/// For what reasons the entries leave something out, each with its number: for the face of their section. What the engine can tell
/// comes first, and the others go by the kind that the record gives them.
fn reasons(entries: &[Item]) -> String {
    let (mut on_word, mut replaced) = (0, 0);
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for i in entries {
        let is_on_word = i.parts.iter().any(|(name, _)| name == FOUND);
        let is_replaced = lines_of(i).iter().any(|l| !l.by.is_empty());
        match (is_on_word, is_replaced) {
            (true, _) => on_word += 1,
            (_, true) => replaced += 1,
            _ => *kinds.entry(&i.kind).or_default() += 1,
        }
    }
    let of_kind = |(kind, n): (&&str, &usize)| {
        let of = [("name", *kind), ("n", &*n.to_string())];
        t("oldrun.gate.counted", &of)
    };
    let others: usize = kinds.values().sum();
    let kinds: Vec<String> = kinds.iter().map(of_kind).collect();
    let all = [
        ("oldrun.gate.not_carried.on_word", on_word),
        ("oldrun.gate.not_carried.replaced", replaced),
        ("oldrun.gate.not_carried.others", others),
    ];
    let some = all.into_iter().filter(|(_, n)| *n > 0);
    let told =
        |(key, n): (&str, usize)| t(key, &[("n", &n.to_string()), ("kinds", &kinds.join(", "))]);
    some.map(told).collect::<Vec<_>>().join(" ")
}

/// What the human reads of the move before anything else: how many lines are their words, and what a yes takes from the closed
/// sections.
fn counts(lines: &Lines, by_time: usize, picked: usize, not_carried: usize) -> Vec<String> {
    let mut caution = Vec::new();
    if by_time > 0 {
        let key = match by_time {
            1 => "oldrun.gate.by_time.one",
            _ => "oldrun.gate.by_time",
        };
        caution.push(t(key, &[("n", &by_time.to_string())]));
    }
    if lines.kept + lines.rewritten.len() > 0 {
        let of = [
            ("n", &*lines.kept.to_string()),
            ("all", &*(lines.kept + lines.rewritten.len()).to_string()),
            ("k", &*lines.rewritten.len().to_string()),
        ];
        let key = match lines.rewritten.len() {
            0 => "oldrun.gate.kept.all",
            1 => "oldrun.gate.kept.one",
            _ => "oldrun.gate.kept",
        };
        caution.insert(0, t(key, &of));
        let away = match lines.alone {
            0 => None,
            1 => Some("oldrun.gate.kept.alone.one"),
            _ => Some("oldrun.gate.kept.alone"),
        };
        let of = [("n", &*lines.alone.to_string())];
        if let Some(key) = away {
            caution.insert(1, t(key, &of));
        }
    }
    if picked > 0 {
        let of = [("n", &*picked.to_string())];
        caution.push(t("oldrun.gate.picked_pairs.count", &of));
    }
    if not_carried > 0 {
        let of = [("n", &*not_carried.to_string())];
        caution.push(t("oldrun.gate.not_carried.count", &of));
    }
    caution
}

/// The rewritten lines of a promise, each with the approved words it stands for open under it.
fn rewritten(lines: &[Rewritten], texts: &Texts) -> Vec<Entry> {
    let of_promise = |lines: &[Rewritten]| {
        let id = lines[0].promise.as_str();
        let n = lines.len().to_string();
        let key = match lines.len() {
            1 => "oldrun.gate.rewritten.of.one",
            _ => "oldrun.gate.rewritten.of",
        };
        Entry {
            id: row_id("lines", id),
            kind: "rewritten".into(),
            sentence: t(key, &[("id", id), ("n", &n)]),
            parts: lines
                .iter()
                .flat_map(|line| beside_its_words(line, texts))
                .collect(),
        }
    };
    let by_promise = lines.chunk_by(|a, b| a.promise == b.promise);
    by_promise.map(of_promise).collect()
}

/// A line and its units, with the title of their text, which can turn them around. Those of a second old text stand below
/// without the line.
fn beside_its_words(line: &Rewritten, texts: &Texts) -> Vec<(String, String)> {
    let mut by_id: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for (id, n) in &line.units {
        by_id.entry(id).or_default().insert(*n);
    }
    let place = |(at, (id, units)): (usize, (&str, BTreeSet<usize>))| {
        let words = if at == 0 { line.words.as_str() } else { "" };
        let title = texts.get(id).and_then(Old::title_unit);
        let shown = units.iter().copied().chain(title).collect();
        let place = pointer(words, id, &units, &shown);
        (OLD.to_string(), [&*place, OPEN].join("\n"))
    };
    by_id.into_iter().enumerate().map(place).collect()
}

/// Whether an entry leaves out nothing but values of fields that only served the plan of the old flow.
fn only_of_plan(item: &Item, texts: &Texts) -> bool {
    let named = lines_of(item).into_iter().flat_map(|l| l.named);
    let mut units = Vec::new();
    for of in named {
        let old = texts.get(&of.id).map(|old| &old.units);
        let numbers = old.and_then(|all| Some((all, of.numbers(all)?)));
        let Some((all, numbers)) = numbers else {
            return false;
        };
        units.extend(all.iter().filter(|u| numbers.contains(&u.n)));
    }
    !units.is_empty() && units.into_iter().all(is_of_plan)
}

/// Where the page holds an old text, as the part [`OLD`]: the name of the fold, the name of the text, the numbers of the lines to
/// mark and of those to show. No numbers are all.
pub fn pointer(name: &str, of: &str, marks: &BTreeSet<usize>, shown: &BTreeSet<usize>) -> String {
    // Each stands on a line of its own, and a title or a line of a record may be wrapped.
    [&*collapsed(name), of, &ranges(marks), &ranges(shown)].join("\n")
}

/// An item of the records as an entry of a section.
fn as_it_is(i: Item) -> Entry {
    Entry {
        id: i.id,
        kind: i.kind,
        sentence: i.sentence,
        parts: i.parts,
    }
}

/// The titles of the sections that the engine writes on this page.
const OURS: [&str; 13] = [
    "oldrun.gate.rewritten.title",
    "oldrun.gate.by_time.title",
    "oldrun.gate.picked_pairs.title",
    "oldrun.gate.plan_only.title",
    "oldrun.gate.plan_fields.title",
    "oldrun.gate.ways_out.title",
    "oldrun.gate.answered.title",
    "oldrun.gate.new.title",
    "oldrun.gate.pairs.title",
    "oldrun.gate.not_carried.title",
    "oldrun.gate.judged.title",
    "flowcmd.page.rules.title",
    "flowcmd.page.open.title",
];

/// A section of the records with a title of the engine gets another one: what stands in it was compared by nobody.
fn rename_ours(page: &mut Page) {
    let ours: Vec<String> = OURS.iter().map(|key| t(key, &[]).to_lowercase()).collect();
    let other = |name: &mut String| {
        if ours.contains(&collapsed(name).to_lowercase()) {
            *name = t("oldrun.gate.of_records", &[("name", name)]);
        }
    };
    page.sections.iter_mut().for_each(|s| other(&mut s.name));
    page.items.iter_mut().for_each(|i| other(&mut i.section));
}

/// The parts of the entries here that are facts on the page, each with the key of its label.
const LABELS: [(&str, &str); 6] = [
    (FOUND, "oldrun.gate.fact.found"),
    (ADDED, "oldrun.gate.fact.added"),
    ("message", "oldrun.gate.fact.message"),
    (FIRST, "oldrun.gate.fact.first"),
    (SECOND, "oldrun.gate.fact.second"),
    ("said", "oldrun.gate.fact.said"),
];

/// Take out the groups and sections that hold nothing any more. One with a note stays, because the note is the records' own.
fn drop_empty(page: &mut Page) {
    let items = &page.items;
    for s in &mut page.sections {
        let name = s.name.clone();
        let holds = |g: &Heading| items.iter().any(|i| i.section == name && i.group == g.name);
        s.groups.retain(|g| holds(g) || !g.note.is_empty());
    }
    let holds = |s: &Heading| items.iter().any(|i| i.section == s.name);
    let says = |s: &Heading| !s.note.is_empty() || !s.groups.is_empty();
    let kept = |s: &Heading| holds(s) || (says(s) && !p_section_is_not_carried(&s.name));
    page.sections.retain(kept);
}

fn section(name: &str, entries: Vec<Entry>) -> Option<Section> {
    let of = |what: &str| t(&["oldrun.gate", name, what].join("."), &[]);
    (!entries.is_empty()).then(|| Section {
        name: of("title"),
        note: of("note"),
        entries,
        folded: false,
        face: String::new(),
    })
}

/// The title of a section with a number behind it.
fn counted(name: &str, n: usize) -> String {
    let title = t(&["oldrun.gate", name, "title"].join("."), &[]);
    let of = [("name", title.as_str()), ("n", &n.to_string())];
    t("oldrun.gate.counted", &of)
}

/// A section that stands closed, with the number of its entries in its name.
fn closed(name: &str, entries: Vec<Entry>) -> Option<Section> {
    let n = entries.len();
    let mut section = section(name, entries)?;
    section.name = counted(name, n);
    section.folded = true;
    Some(section)
}

/// The part with words of the human that stand in a message of theirs.
const FOUND: &str = "found";

/// The part with the lines of a promise that rest on nothing approved.
const ADDED: &str = "added";

/// The parts with the two texts of a contradiction that the human answered. They stand open beside their words.
const FIRST: &str = "first-text";
const SECOND: &str = "second-text";

/// The part that stands behind a fold of its own on the page, named by its first line.
const FOLD: &str = "fold";

/// The part that stands behind a fold too, and whose text the page holds once for all that show it.
const OLD: &str = "old";

/// The last line of a pointer whose text is not behind a fold.
const OPEN: &str = "open";

/// A line that says what a text is, and the text under it with its own lines.
fn under(line: String, text: &str) -> String {
    [line.as_str(), text].join("\n")
}

fn contradiction(c: &Contradiction, texts: &Texts) -> Entry {
    let side = |s: &Side| {
        let words = pairs::told(texts, s);
        let title = texts.get(&s.id).map_or("", Old::title);
        let (oldest, youngest) = pairs::times(c, s, texts).unwrap_or_default();
        let date = match oldest == youngest {
            true => youngest,
            false => t(
                "oldrun.gate.side.days",
                &[("oldest", &oldest), ("youngest", &youngest)],
            ),
        };
        let of = [
            ("id", s.id.as_str()),
            ("date", &date),
            ("words", &words),
            ("title", title),
        ];
        t("oldrun.gate.side", &of)
    };
    let place = |s: &Side| {
        let old = texts.get(&s.id)?;
        let marks = pairs::quoted(texts, s);
        let name = t("oldrun.gate.in_place", &[("id", &s.id)]);
        let place = || pointer(&name, &s.id, &marks, &old.shown_with(Some(&marks)));
        (!marks.is_empty()).then(|| (OLD.to_string(), place()))
    };
    let picked = |key: &str| Some(t(key, &[("picked", &by_name(&c.picked))]));
    let state = match (c.picked.is_empty(), c.message.is_some()) {
        (true, _) => None,
        (false, true) => picked("oldrun.gate.picked"),
        (false, false) => picked("oldrun.gate.unconfirmed"),
    };
    let (first, second) = (side(&c.one), side(&c.other));
    let more = [
        t("oldrun.gate.first", &[("text", &first)]),
        t("oldrun.gate.second", &[("text", &second)]),
    ];
    // The human compares a pick with their words, so both texts of it stand on the face of the card.
    let texts_of_it = match c.picked.is_empty() {
        true => vec![("more", more.join("\n"))],
        false => {
            // It decides nothing any more, and it stands in the records all the same, so the page still shows it.
            let proposed = [("proposal", &*by_name(&c.proposal))];
            let proposed = t("oldrun.gate.proposed", &proposed);
            vec![(FIRST, first), (SECOND, second), ("more", proposed)]
        }
    };
    let parts = [
        ("state", state.unwrap_or_default()),
        ("message", c.message.clone().unwrap_or_default()),
    ];
    // Once the human picked, the proposal and its reason are over.
    let key = match (c.is_in_one_text(), c.picked.is_empty(), c.message.is_some()) {
        (true, true, _) => "oldrun.gate.pair.inside",
        (false, true, _) => "oldrun.gate.pair",
        (true, false, true) => "oldrun.gate.pair.inside.picked",
        (false, false, true) => "oldrun.gate.pair.picked",
        (true, false, false) => "oldrun.gate.pair.inside.unconfirmed",
        (false, false, false) => "oldrun.gate.pair.unconfirmed",
    };
    let of = [
        ("one", c.one.id.as_str()),
        ("other", &c.other.id),
        ("what", &c.sentence),
        ("proposal", &by_name(&c.proposal)),
        ("picked", &by_name(&c.picked)),
    ];
    let places = [&c.one, &c.other].into_iter().filter_map(place);
    Entry {
        id: c.id.clone(),
        kind: pairs::CONTRADICTION.into(),
        sentence: t(key, &of),
        parts: parts
            .into_iter()
            .chain(texts_of_it)
            .map(|(name, text)| (name.to_string(), text))
            .chain(places)
            .collect(),
    }
}

/// A proposal or a pick as a person reads it: one that begins with `one` or `other` names a side of one text.
fn by_name(words: &str) -> String {
    let (first, rest) = words.split_at(words.find([' ', ',', ':', '.']).unwrap_or(words.len()));
    let key = match first {
        pairs::ONE => "oldrun.gate.side.one",
        pairs::OTHER => "oldrun.gate.side.other",
        _ => return words.to_string(),
    };
    [&*t(key, &[]), rest].concat()
}

/// The approved claims that go on the word of the human, each with that word and the old text. The old text goes by a yes to
/// this page, so they see here what the session took their word for.
fn ways_out(given: &Given) -> Vec<Entry> {
    let one = |(at, way): (usize, &WayOut)| {
        let old = given.texts.get(&way.id);
        let title = old.map_or("", Old::title);
        let (key, entry, by, words) = match &way.why {
            Why::Pick { entry, by } => ("oldrun.gate.ways_out.pick", &**entry, &**by, ""),
            Why::Word(words) => ("oldrun.gate.ways_out.word", "", "", &**words),
        };
        let of = [
            ("id", way.id.as_str()),
            ("title", title),
            ("entry", entry),
            ("by", by),
            ("words", words),
        ];
        let named = [("id", way.id.as_str()), ("title", title)];
        let name = t("oldrun.gate.ways_out.text", &named);
        let shown = old.map(|old| old.shown_with(Some(&way.units)));
        let fold = pointer(&name, &way.id, &way.units, &shown.unwrap_or_default());
        // One message can settle many entries, and its words are printed under the first.
        let row = |at: usize| [&*given.ways_out[at].id, &*(at + 1).to_string()].join("-");
        let mut before = given.ways_out[..at].iter();
        let message = match before.position(|w| w.message == way.message) {
            Some(first) => {
                let first = row_id("goes", &row(first));
                t("oldrun.gate.ways_out.same", &[("id", &first)])
            }
            None => way.message.clone(),
        };
        Entry {
            id: row_id("goes", &row(at)),
            kind: "goes".into(),
            sentence: t(key, &of),
            parts: vec![("message".into(), message), (OLD.to_string(), fold)],
        }
    };
    given.ways_out.iter().enumerate().map(one).collect()
}

/// A field that only served the plan of the old flow, with its counts, and what stands in it behind a fold.
fn plan_field(sum: &Sum) -> Entry {
    let line = t("oldrun.gate.plan_fields.values", &[("field", &sum.field)]);
    Entry {
        id: row_id("field", &sum.field),
        kind: "field".into(),
        sentence: sum.line(),
        parts: vec![(FOLD.to_string(), under(line, &sum.values()))],
    }
}

/// A change that only the judge approved, with both texts.
fn judged_change(given: &Given, c: &JudgedChange) -> Entry {
    let approved = given.facts.approved.iter().find(|a| a.id == c.id);
    let of = [
        ("id", c.id.as_str()),
        ("amend", c.amend.as_str()),
        ("date", day(&c.at)),
    ];
    let key = match (c.removed, approved.is_some()) {
        (true, _) => "oldrun.gate.judged.removed",
        (false, true) => "oldrun.gate.judged.changed",
        (false, false) => "oldrun.gate.judged.added",
    };
    let text = |record: &Option<serde_json::Value>| match record {
        Some(record) => (given.text)(record),
        None => t("oldrun.gate.judged.no_text", &[]),
    };
    let theirs = (!c.removed).then(|| text(&c.record));
    let both = [
        (
            "oldrun.gate.judged.yours",
            approved.map(|a| text(&a.record)),
        ),
        ("oldrun.gate.judged.theirs", theirs),
    ];
    let both = both
        .into_iter()
        .filter_map(|(key, text)| Some(under(t(key, &[]), &text?)));
    let verdicts = given.facts.judged.iter().filter(|j| j.subject == c.amend);
    let why: Vec<&str> = verdicts
        .flat_map(|j| &j.reasons)
        .map(String::as_str)
        .collect();
    let mut parts = vec![("why".to_string(), why.join(" "))];
    if c.seen {
        parts.push(("state".into(), t("oldrun.gate.judged.seen", &[])));
    }
    parts.extend(both.map(|text| (FOLD.to_string(), text)));
    Entry {
        id: row_id("judged", &c.id),
        kind: "judged".into(),
        sentence: t(key, &of),
        parts,
    }
}

/// What each approval of the human changed in the text of an id, one fold for each: the lines that went and the lines that came.
/// What the judge approved in between is not told here.
pub fn history(a: &Approved, text: &dyn Fn(&serde_json::Value) -> String) -> Vec<(String, String)> {
    let theirs = a.texts.iter().filter(|x| x.by == "human");
    let theirs: Vec<_> = theirs
        .filter_map(|x| Some((x, text(x.record.as_ref()?))))
        .collect();
    let told = theirs.windows(2).filter_map(|w| {
        let changed = changed_lines(&w[0].1, &w[1].1)?;
        let after = w[1].0;
        let (what, by) = after.source.split_once(':').unwrap_or(("", &after.source));
        let of = [("by", by), ("date", day(&after.at))];
        let key = match what {
            "amend" => "oldrun.gate.history.amend",
            _ => "oldrun.gate.history.gate",
        };
        Some((t(key, &of), changed))
    });
    told.collect()
}

/// The lines that only one of the two texts has, those of the first text first. The number of an entry does not count, because an
/// entry that goes gives the ones below it another. Nothing when no line differs.
fn changed_lines(before: &str, after: &str) -> Option<String> {
    let bare = |line: &str| {
        let numbered = line.split_once(". ");
        let entry = numbered.filter(|(n, _)| n.chars().all(|c| c.is_ascii_digit()));
        entry.map_or(line, |(_, rest)| rest).to_string()
    };
    let lines = |text: &str| -> Vec<String> { text.lines().map(bare).collect() };
    let (was, now) = (lines(before), lines(after));
    let only = |of: &[String], other: &[String]| {
        let gone = of.iter().filter(|l| !other.contains(l));
        gone.cloned().collect::<Vec<_>>().join("\n")
    };
    let sides = [
        ("oldrun.gate.history.was", only(&was, &now)),
        ("oldrun.gate.history.now", only(&now, &was)),
    ];
    let told = sides.into_iter().filter(|(_, text)| !text.is_empty());
    let told: Vec<String> = told.map(|(key, text)| under(t(key, &[]), &text)).collect();
    let same = collapsed(before) == collapsed(after);
    match told.is_empty() {
        true if same => None,
        // Lines that only changed their order, or one of two equal lines that went: both texts say it.
        true => Some(
            [
                under(t("oldrun.gate.history.was", &[]), before),
                under(t("oldrun.gate.history.now", &[]), after),
            ]
            .join("\n"),
        ),
        false => Some(told.join("\n")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::facts::{Judged, Text};
    use super::super::units::Unit;
    use super::*;
    use crate::flow::page::parse;
    use serde_json::{json, Value};

    fn text(v: &Value) -> String {
        v["text"].as_str().unwrap_or("").to_string()
    }

    fn approved(id: &str, texts: &[(&str, &str, &str)]) -> Approved {
        let of = |(source, by, words): &(&str, &str, &str)| Text {
            source: source.to_string(),
            by: by.to_string(),
            at: "2026-02-03T08:00:00Z".into(),
            record: Some(json!({"text": words})),
            ..Text::default()
        };
        let all: Vec<Text> = texts.iter().map(of).collect();
        let last = all.iter().rev().find(|x| x.by == "human").unwrap();
        Approved {
            id: id.into(),
            at: last.at.clone(),
            record: last.record.clone(),
            texts: all.clone(),
            ..Approved::default()
        }
    }

    const FILE: &str = "# D\n\n## Promises\n\n- N-1 | promise | It goes out by day.\n  from: R-2\n- N-5 | promise | It has a stamp.\n  from: new\n\n## Not carried\n\n- R-3 | dropped | Nobody asked.\n- N-9 | promise | Hidden.\n\n## Contradictions\n\n- X-1 | contradiction | Day or night.\n  one: R-1, 2026-02-03\n    At night.\n  other: R-2, 2026-02-03\n    By day.\n  proposal: R-2 holds, because it is shorter.\n";

    fn moved(file: &str, message: Option<&str>) -> Moved {
        let facts = Facts {
            approved: vec![approved(
                "R-1",
                &[
                    ("gate:g1", "human", "Never."),
                    ("amend:A-1", "human", "At night."),
                ],
            )],
            changed_by_judge: vec![JudgedChange {
                id: "R-1".into(),
                amend: "A-2".into(),
                at: "2026-03-04T08:00:00Z".into(),
                record: Some(json!({"text": "At noon."})),
                seen: true,
                ..JudgedChange::default()
            }],
            judged: vec![Judged {
                kind: "amend.judge".into(),
                subject: "A-2".into(),
                verdict: "keep".into(),
                reasons: vec!["It is brighter.".into()],
                seen: false,
                seq: 9,
                at: String::new(),
            }],
            ..Facts::default()
        };
        let old = |id: &str, field: &str, texts: &[&str]| {
            let all = std::iter::once(("title", "Hours")).chain(texts.iter().map(|x| (field, *x)));
            let unit = |(at, (field, text)): (usize, (&str, &str))| Unit {
                n: at + 1,
                field: field.into(),
                under: Vec::new(),
                text: text.into(),
                ..Unit::default()
            };
            let old = Old {
                units: all.enumerate().map(unit).collect(),
                at: "2026-02-03T08:00:00Z".into(),
                ..Old::default()
            };
            (id.to_string(), old)
        };
        let texts = Texts::from([
            old("R-1", "not_covered", &["At night.", "Soon."]),
            old("R-2", "text", &["By day."]),
        ]);
        let page = parse("d.md", file).unwrap();
        let against = pairs::Against {
            texts: &texts,
            said: &|_, _| message.map(str::to_string),
        };
        let given = Given {
            facts: &facts,
            texts: &texts,
            pairs: &pairs::look(&against, &[(&page, true)]),
            ways_out: &[],
            plan_fields: &[],
            old_words: &|i| match i.id.as_str() {
                "N-5" => Vec::new(),
                id => vec![format!("Old words of {id}\n{id}\n\n")],
            },
            conditions: &Lines {
                kept: 3,
                alone: 1,
                rewritten: vec![Rewritten {
                    promise: "N-1".into(),
                    words: "By day.".into(),
                    kind: Kind::Several,
                    units: [("R-1", 2), ("R-1", 3), ("R-2", 2)]
                        .map(|(id, n)| (id.to_string(), n))
                        .into(),
                }],
            },
            lines: vec![
                ("N-1".into(), vec!["Old.".into()]),
                ("N-7".into(), vec!["Unused.".into()]),
            ],
            text: &text,
        };
        arrange(&given, &[page])
    }

    fn part<'a>(e: &'a Entry, name: &str) -> &'a str {
        let found = e.parts.iter().find(|(n, _)| n == name);
        found.map_or("", |(_, v)| v)
    }

    #[test]
    fn what_the_human_has_to_look_at_stands_first_and_each_item_has_its_old_words() {
        let m = moved(FILE, None);
        let names: Vec<&str> = m.first.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Contradictions"]);
        // The rest stands closed, with a number, and the new promises stand open with the others.
        let last: Vec<(&str, bool)> = m.last.iter().map(|s| (s.name.as_str(), s.folded)).collect();
        assert_eq!(
            last,
            [
                ("Rewritten lines (1)", true),
                ("Not carried (1)", true),
                ("Decided without you (1)", true),
                ("New promises", false)
            ]
        );
        assert!(m.last[0]
            .face
            .starts_with("Promises with such lines: 1. Lines that join words"));
        assert!(m.last[0].face.ends_with(": 1."), "{}", m.last[0].face);
        assert!(
            m.caution.starts_with(
                "3 of 4 lines are your approved words, unchanged. 1 line was rewritten"
            ),
            "{}",
            m.caution
        );
        assert!(
            m.caution.contains("One of the unchanged lines"),
            "{}",
            m.caution
        );
        let line = &m.last[0].entries[0];
        assert_eq!(line.sentence, "N-1 says 1 line in other words.");
        assert_eq!(part(line, OLD), "By day.\nR-1\n2-3\n1-3\nopen");
        assert_eq!(line.parts[1].1, "\nR-2\n2\n1-2\nopen");
        assert_eq!(line.parts.len(), 2);
        let x = &m.first[0].entries[0];
        assert_eq!(
            x.sentence,
            "R-1 and R-2: Day or night. Proposed: R-2 holds, because it is shorter."
        );
        // A pick that no message of the human holds is not told as theirs.
        let proposal = "proposal: R-2 holds, because it is shorter.";
        let picked = format!("{proposal}\n  picked: R-1\n  said: At night.");
        let picked = moved(&FILE.replace(proposal, &picked), None);
        assert_eq!(
            picked.first[0].entries[0].sentence,
            "R-1 and R-2: Day or night. The session entered R-1 as your pick."
        );
        assert!(part(x, "more").starts_with(
            "First text: R-1 (Hours), approved on 2026-02-03: At night.\nSecond text: R-2"
        ));
        assert_eq!(part(x, OLD), "Where it stands in R-1\nR-1\n2\n1-3");
        assert_eq!(
            part(&m.last[1].entries[0], OLD),
            "Old words of R-3\nR-3\n\n"
        );
        // A text that nothing shows is not on the page.
        assert_eq!(m.texts, [("N-1".to_string(), vec!["Old.".to_string()])]);
        assert_eq!(m.last[3].entries[0].id, "N-5");
        assert!(m.last[2].folded && m.last[2].name == "Decided without you (1)");
        let judged = &m.last[2].entries[0];
        assert!(
            judged.sentence.contains("A-2 on 2026-03-04")
                && part(judged, "state").contains("saw it")
        );
        let folds: Vec<&str> = judged
            .parts
            .iter()
            .filter(|(n, _)| n == FOLD)
            .map(|(_, v)| v.as_str())
            .collect();
        assert!(
            folds[0].ends_with("At night.") && folds[1].ends_with("At noon."),
            "{folds:?}"
        );
        // A promise is never called left out: it stays among the records, under a title that is not the engine's.
        let left: Vec<&str> = m.pages[0]
            .sections
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(left, ["Promises", "Not carried, from the records"]);
        let ids: Vec<&str> = m.pages[0].items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["N-1", "N-9"]);
        assert!(m.pages[0].items[0]
            .parts
            .contains(&(OLD.to_string(), "Old words of N-1\nN-1\n\n".to_string())));
    }

    #[test]
    fn a_section_of_the_records_never_stands_under_a_title_of_the_engine() {
        for title in ["Decided without you", "CONTRADICTIONS", "Open list"] {
            let m = moved(&FILE.replace("## Promises", &format!("## {title}")), None);
            assert_eq!(
                m.pages[0].sections[0].name,
                format!("{title}, from the records")
            );
            assert_eq!(m.pages[0].items[0].section, m.pages[0].sections[0].name);
        }
    }

    #[test]
    fn a_pick_stands_with_the_whole_message_of_the_human_or_as_nobodys() {
        let picked = [FILE, "  picked: R-1\n  said: At night.\n"].concat();
        let m = moved(&picked, Some("For X-1: At night."));
        assert!(m.first.is_empty(), "an answered one is not open");
        let x = m
            .last
            .iter()
            .find(|s| s.name == "Contradictions you answered (1)");
        let x = &x.unwrap().entries[0];
        assert!(part(x, "state").starts_with("The session entered R-1 as your pick"));
        assert_eq!(part(x, "message"), "For X-1: At night.");
        // Both texts stand beside the message, and not behind a fold.
        assert_eq!(
            part(x, FIRST),
            "R-1 (Hours), approved on 2026-02-03: At night."
        );
        assert!(part(x, SECOND).ends_with(": By day."));
        assert_eq!(
            part(x, "more"),
            "Proposed before you picked: R-2 holds, because it is shorter."
        );
        let m = moved(&picked, None);
        let x = &m.first[0].entries[0];
        assert!(part(x, "state").contains("finds no message of yours"));
        assert_eq!(part(x, "message"), "");
    }

    #[test]
    fn an_amended_text_has_only_the_lines_that_changed_and_nothing_of_the_judge() {
        let texts = [
            ("gate:g1", "human", "T\n1. One.\n2. Two."),
            ("amend:A-1", "human", "T\n1. Two.\n2. Three."),
            ("amend:A-2", "judge", "No."),
        ];
        let told = history(&approved("R-1", &texts), &text);
        assert_eq!(
            told,
            [(
                "Changed by amendment A-1 on 2026-02-03".to_string(),
                "Before:\nOne.\nAfter:\nThree.".to_string()
            )]
        );
        assert_eq!(changed_lines("T\nOne.", "T\nOne."), None);
        let order = changed_lines("T\nOne.\nTwo.", "T\nTwo.\nOne.").unwrap();
        assert_eq!(order, "Before:\nT\nOne.\nTwo.\nAfter:\nT\nTwo.\nOne.");
    }
}

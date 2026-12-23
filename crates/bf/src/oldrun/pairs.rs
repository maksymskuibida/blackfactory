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
//! Both sides quote whole sentences or whole lines of the approved text, because a piece of a sentence can say the opposite of
//! it: a quote is one or more whole units ([`super::units`]). `picked` and `said` come with the human's answer. `picked` is one of the two ids, `both` when they see no
//! contradiction, or `neither`. The words of `said` stand in a message of the human that answers the entry. `neither`
//! leaves a hole, so a promise with `from: X-1` and the same `said` fills it. Without a pick, their yes to the gate takes the
//! proposal. Whether every contradiction was found is for a reader.

use super::check::{from_ids, mentions, p_section_is_not_carried, MACHINERY};
use super::facts::Facts;
use super::sentences::{collapsed, is_label};
use super::units::{in_fields, units, Unit, TITLE};
use crate::flow::page::{Item, Page};
use crate::strings::t;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// The kind of an item that names two approved texts that contradict each other.
pub const CONTRADICTION: &str = "contradiction";

/// What `picked` says when the human lets both texts stand, or neither.
const BOTH: &str = "both";
const NEITHER: &str = "neither";

/// The parts that an entry has.
const PARTS: [&str; 5] = ["one", "other", "proposal", "picked", "said"];

/// A text that the human approved last for an id, cut into its units, and when.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Old {
    pub units: Vec<Unit>,
    pub at: String,
}

/// The approved texts by their old id.
pub type Texts = BTreeMap<String, Old>;

/// The texts of every approved id that is no plan machinery.
pub fn approved_texts(facts: &Facts) -> Texts {
    let is_machinery = |kind: &str| MACHINERY.iter().any(|k| kind.eq_ignore_ascii_case(k));
    let approved = facts.approved.iter().filter(|a| !is_machinery(&a.kind));
    let texts = approved.map(|a| {
        let old = Old {
            units: units(a),
            at: a.at.clone(),
        };
        (a.id.clone(), old)
    });
    texts.filter(|(_, old)| !old.units.is_empty()).collect()
}

impl Old {
    /// The title, which can turn around what stands below it (`Out of scope`).
    pub fn title(&self) -> &str {
        let first = self.units.first().filter(|u| u.field == TITLE);
        first.map_or("", |u| u.text.as_str())
    }

    /// The units as lines, each with its number and its field. With `only` some of them, the others of the same fields stand
    /// beside them and are told apart.
    pub fn lines(&self, only: Option<&BTreeSet<usize>>) -> String {
        let is_named = |u: &Unit| only.is_none_or(|n| n.contains(&u.n));
        // The title can turn around what stands below it (`Out of scope`), so it is shown too.
        let first = self.units.iter().take(1).filter(|u| u.field == TITLE);
        let shown: BTreeSet<usize> = match only {
            Some(these) => these.iter().copied().chain(first.map(|u| u.n)).collect(),
            None => self.units.iter().map(|u| u.n).collect(),
        };
        let lines = in_fields(&self.units, &shown).into_iter().map(|u| {
            let of = [
                ("n", &*u.n.to_string()),
                ("field", &*u.field),
                ("text", &*u.words()),
            ];
            match is_named(u) {
                true => t("oldrun.pair.unit", &of),
                false => t("oldrun.pair.unit.beside", &of),
            }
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

    /// The id that the proposal is for.
    pub fn proposed(&self) -> &str {
        let first = self.proposal.split_whitespace().next().unwrap_or("");
        first.trim_end_matches([',', ':', '.'])
    }

    /// The text that the human picked and the one that lost to it, when they picked one of the two.
    pub fn outcome(&self) -> Option<(&str, &str)> {
        match self.picked.as_str() {
            "" => None,
            x if x == self.one.id => Some((x, &self.other.id)),
            x if x == self.other.id => Some((x, &self.one.id)),
            _ => None,
        }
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
/// promise that names one of these was written to the other text, so it has to be read again.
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
        if side.date != is {
            let of = [("of", side.id.as_str()), ("said", &side.date), ("is", is)];
            out.push(t("oldrun.pair.date", &of));
        }
    }
    let ids = [("one", c.one.id.as_str()), ("other", c.other.id.as_str())];
    if !c.one.id.is_empty() && c.one.id == c.other.id {
        out.push(t("oldrun.pair.one_id", &ids));
    }
    out.extend(wrong_proposal(c, texts));
    let known = [BOTH, NEITHER, &c.one.id, &c.other.id];
    match (c.picked.is_empty(), c.said.is_empty()) {
        (true, true) => {}
        (false, false) => {
            if !known.contains(&c.picked.as_str()) {
                let of = [ids[0], ids[1], ("picked", c.picked.as_str())];
                out.push(t("oldrun.pair.bad_pick", &of));
            }
            if c.message.is_none() {
                out.push(t("oldrun.pair.not_theirs", &[("said", &c.said)]));
            }
        }
        _ => out.push(t("oldrun.pair.half_pick", &[])),
    }
    out
}

/// The side whose text the human approved last, when the two were not approved at one time.
pub fn later<'a>(c: &'a Contradiction, texts: &Texts) -> Option<&'a str> {
    let at = |side: &Side| texts.get(&side.id).map(|old| old.at.clone());
    let (one, other) = (at(&c.one)?, at(&c.other)?);
    match one.cmp(&other) {
        std::cmp::Ordering::Less => Some(&c.other.id),
        std::cmp::Ordering::Greater => Some(&c.one.id),
        std::cmp::Ordering::Equal => None,
    }
}

/// A proposal begins with the id it is for, and calls that one the later only when it is.
fn wrong_proposal(c: &Contradiction, texts: &Texts) -> Option<String> {
    let ids = [("one", c.one.id.as_str()), ("other", c.other.id.as_str())];
    let first = c.proposed();
    if first.is_empty() || !c.sides().iter().any(|s| s.id == first) {
        return Some(t("oldrun.pair.no_proposal", &ids));
    }
    let proposal = c.proposal.to_lowercase();
    let ways = t("oldrun.pair.ways_to_say_later", &[]);
    let says_later = ways.split(" | ").any(|x| mentions(&proposal, x));
    let wrong = says_later && later(c, texts) != Some(first);
    wrong.then(|| t("oldrun.pair.not_later", &[("of", first)]))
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
                let all = "X-1: the day before.";
                (all.contains(words) && ids == ["X-1", "R-3", "D-8"]).then(|| all.to_string())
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
        entry(&format!("  picked: {p}\n  said: the day before.\n"))
    }

    #[test]
    fn a_right_entry_has_no_fault_with_a_pick_and_without() {
        for text in [entry(""), pick("D-8"), pick("R-3"), pick("both")] {
            assert_eq!(faults(&text), "", "{text}");
        }
        let found = found_in(&pick("D-8"), true);
        assert_eq!(
            found.entries[0].message.as_deref(),
            Some("X-1: the day before.")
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
        let new = "\n## New\n\n- N-1 | promise | It goes out two days before.\n  from: X-1\n  said: the day before.\n";
        assert_eq!(faults(&[pick("neither").as_str(), new].concat()), "");
        let other = new.replace("said: the day", "said: a day");
        assert_ne!(faults(&[pick("neither").as_str(), &other].concat()), "");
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
            at: String::new(),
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

//! Whether a line of a promise is the approved words themselves. The engine joins the units that the line names, those of one text
//! in their order there, and compares word by word. A line that is equal is kept: its meaning cannot have changed on the way. White
//! space, the mark of a list, the case of the first letter and a full stop at the end of a unit do not count.
//!
//! - A unit counts with what stands above it: `ring` says the opposite without its `It must never:`. A line of several units
//!   has what they share once.
//! - A unit counts with the name of its field, unless the field states what it is about, as `text` does: `at night` in the field
//!   `not_covered` says the opposite alone, and `C-22` in `protects` says nothing. Units of one field have the name once.
//! - A number at the start of a unit may only be left out where the engine wrote it to count the entries of a list. In
//!   `3. Juli` it is a word like any other.
//!
//! Kept words can still say something else than they did, when what they lean on is not beside them. So a reader still judges a
//! kept line ([`Line::left`]) in these cases, and is told the first of them that holds:
//!
//! - The text is a threat, whose words say what must not happen.
//! - The unit before it in its field stands neither on this line nor on the one above. `Otherwise a login is shown.` says
//!   nothing without the entry before it.
//! - No line up to this one names the title of the text: it may be `Out of scope`.
//! - The unit is one of several named values, such as `then: ..` beside `when: ..`.
//! - The words name another record of the old run.
//! - The words point at something by the place they stood at, such as `this file`, `above` or `the rest`.
//! - A contradiction quotes the unit or the one beside it. The read-back adds this one.

use super::check::mentions;
use super::pairs::{Old, Texts};
use super::sentences::is_label;
use super::units::{lines_of, Unit, TITLE};
use crate::flow::page::Item;
use crate::strings::t;
use std::collections::{BTreeMap, BTreeSet};

/// The fields whose words state something by themselves. The title is one too.
const PLAIN: &[&str] = &[
    TITLE,
    "text",
    "statement",
    "description",
    "summary",
    "decision",
    "rule",
    "acceptance",
    "criteria",
    "acceptance_criteria",
    "steps",
];

/// Also in such a field a unit with fewer words and no end of a sentence needs the name.
const FEW_WORDS: usize = 4;

/// A line of a promise. Its sentence is line 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub n: usize,
    pub words: String,
    /// The units it names: the old id and the number.
    pub units: BTreeSet<(String, usize)>,
    /// It is the words of these units. A line that names none is not.
    pub kept: bool,
    /// Why a reader judges it all the same.
    pub left: Option<Why>,
}

/// Why a reader judges a line that is kept. The first one that holds is the one that is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub enum Why {
    Threat,
    Before,
    Title,
    Value,
    Record,
    Place,
    Disputed,
}

impl Why {
    pub const ALL: [Why; 7] = [
        Why::Threat,
        Why::Before,
        Why::Title,
        Why::Value,
        Why::Record,
        Why::Place,
        Why::Disputed,
    ];

    /// The reason in a sentence.
    pub fn said(self) -> String {
        let key = match self {
            Why::Threat => "oldrun.kept.why.threat",
            Why::Before => "oldrun.kept.why.before",
            Why::Title => "oldrun.kept.why.title",
            Why::Value => "oldrun.kept.why.value",
            Why::Record => "oldrun.kept.why.record",
            Why::Place => "oldrun.kept.why.place",
            Why::Disputed => "oldrun.kept.why.disputed",
        };
        t(key, &[])
    }
}

/// How many lines are kept, how many say it in other words, and how many name no unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Counts {
    pub kept: usize,
    pub rewritten: usize,
    pub bare: usize,
}

impl Counts {
    /// Count lines, each with whether it is kept and whether it names a unit.
    pub fn add(&mut self, lines: impl Iterator<Item = (bool, bool)>) {
        for line in lines {
            match line {
                (true, _) => self.kept += 1,
                (false, true) => self.rewritten += 1,
                (false, false) => self.bare += 1,
            }
        }
    }

    /// The counts in a sentence, or nothing when no line names a unit.
    pub fn said(&self) -> Option<String> {
        let all = self.kept + self.rewritten;
        let of = [
            ("kept", &*self.kept.to_string()),
            ("rewritten", &self.rewritten.to_string()),
            ("all", &all.to_string()),
        ];
        (all > 0).then(|| t("oldrun.check.lines", &of))
    }
}

/// A unit that a line names, with its text.
type Named<'a> = (&'a str, &'a Old, &'a Unit);

/// The lines of an item with the units they name. What the old run does not have is a gap of the check and is left out here.
pub fn lines(item: &Item, texts: &Texts) -> Vec<Line> {
    let mut out = Vec::new();
    let mut above: BTreeSet<(String, usize)> = BTreeSet::new();
    let mut titled: BTreeSet<&str> = BTreeSet::new();
    for (n, line) in lines_of(item).into_iter().enumerate() {
        let mut named: Vec<Named> = Vec::new();
        let mut seen: BTreeSet<(&str, usize)> = BTreeSet::new();
        for of in &line.named {
            let Some((id, old)) = texts.get_key_value(&of.id) else {
                continue;
            };
            let numbers = of.numbers(&old.units).unwrap_or_default();
            let units = old.units.iter().filter(|u| numbers.contains(&u.n));
            named.extend(units.map(|u| (id.as_str(), old, u)));
        }
        named.retain(|(id, _, u)| seen.insert((id, u.n)));
        // The texts stand in the order of the brackets, and the units of each in their own order.
        let mut order: BTreeMap<&str, usize> = BTreeMap::new();
        for (at, (id, ..)) in named.iter().enumerate() {
            order.entry(id).or_insert(at);
        }
        named.sort_by_key(|(id, _, u)| (order[id], u.n));
        let titles = named.iter().filter(|(_, _, u)| u.field == TITLE);
        titled.extend(titles.map(|(id, ..)| *id));
        let of = |(id, _, u): &Named| (id.to_string(), u.n);
        let units: BTreeSet<(String, usize)> = named.iter().map(of).collect();
        // The texts that have a title which no line up to here names.
        let mut untitled: BTreeSet<&str> = order.keys().copied().collect();
        untitled.retain(|id| {
            let has_title = || texts[*id].units.iter().any(|u| u.field == TITLE);
            !titled.contains(id) && has_title()
        });
        let left_by = |(id, old, u): &Named| {
            let is_untitled = untitled.contains(id);
            let is_threat = old.kind.eq_ignore_ascii_case(THREAT);
            // The sentence before each unit is on this line or on the one above.
            let is_away = leans_on(old, u).is_some_and(|before| {
                let before = (id.to_string(), before);
                !units.contains(&before) && !above.contains(&before)
            });
            [
                (is_threat, Why::Threat),
                (is_away, Why::Before),
                (is_untitled, Why::Title),
                (is_named_value(u), Why::Value),
            ]
        };
        let names_a_record = line.words.split_whitespace().any(is_id)
            || texts.keys().any(|id| mentions(&line.words, id));
        let of_words = [
            (names_a_record, Why::Record),
            (points_at_a_place(&line.words), Why::Place),
        ];
        let all = named.iter().flat_map(left_by).chain(of_words);
        out.push(Line {
            n,
            kept: is_kept(n, &line.words, &named),
            left: all.filter(|(holds, _)| *holds).map(|(_, why)| why).min(),
            words: line.words,
            units: units.clone(),
        });
        above = units;
    }
    out
}

/// The kind of a record whose words say what must not happen.
const THREAT: &str = "threat";

/// The unit before this one, when it is of the same field. The numbers of the units count up, so it is found without a walk
/// through a long text.
fn before<'a>(old: &'a Old, unit: &Unit) -> Option<&'a Unit> {
    let n = unit.n.checked_sub(1)?;
    let at = old.units.binary_search_by_key(&n, |u| u.n).ok()?;
    let last = &old.units[at];
    (last.field == unit.field && last.field != TITLE).then_some(last)
}

/// The unit that has to stand beside this one: the one before it in the field. A line that leads in to this one is on its own line
/// already, and then it is the one before that line.
fn leans_on(old: &Old, unit: &Unit) -> Option<usize> {
    let mut last = before(old, unit)?;
    while unit.under.contains(&last.text) {
        last = before(old, last)?;
    }
    Some(last.n)
}

/// Whether the unit is one of several named values, such as `then: ..` beside `when: ..`, which mean something only together.
fn is_named_value(unit: &Unit) -> bool {
    let mut above = unit.under.iter();
    above.any(|x| x.ends_with(':') && is_label(x))
}

/// Whether a word has the form of an id, such as `Q-1`. A word that only looks like one costs a reader a look.
fn is_id(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    word.split_once('-').is_some_and(|(kind, number)| {
        !kind.is_empty()
            && kind.chars().all(|c| c.is_ascii_uppercase())
            && number.starts_with(|c: char| c.is_ascii_digit())
    })
}

/// Whether the words point at something by the place they stood at. The list leans to the wide side: a line too many costs a
/// reader a look.
fn points_at_a_place(words: &str) -> bool {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let words = words.join(" ");
    let ways = t("oldrun.kept.points", &[]);
    ways.split(" | ").any(|x| mentions(&words, x))
}

/// Whether the unit goes on with a paragraph.
fn goes_on(old: &Old, unit: &Unit) -> bool {
    let begins = |text: &str| text.split_whitespace().next().is_some_and(is_mark);
    before(old, unit).is_some_and(|b| b.under == unit.under) && !begins(&unit.text)
}

/// A sign that stands before an entry of a list or a heading.
fn is_sign(word: &str) -> bool {
    matches!(word, "-" | "*" | "+" | "•") || (word.len() <= 6 && word.chars().all(|c| c == '#'))
}

fn number(word: &str) -> Option<u64> {
    word.strip_suffix(['.', ')'])?.parse().ok()
}

fn is_mark(word: &str) -> bool {
    is_sign(word) || number(word).is_some()
}

/// What a line has to hold for one unit, or for what stands above it.
struct Piece<'a> {
    /// The number of a list, which may be left out.
    number: Option<&'a str>,
    words: Vec<&'a str>,
}

fn piece(text: &str, counts: bool) -> Piece<'_> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let words = without_signs(&words);
    // The engine writes the number of an entry above what stands in it, too, and nothing else on that line.
    let counts = counts || words.len() == 1;
    match words.first().filter(|w| counts && number(w).is_some()) {
        Some(number) => Piece {
            number: Some(number),
            words: without_signs(&words[1..]).to_vec(),
        },
        None => Piece {
            number: None,
            words: words.to_vec(),
        },
    }
}

/// The words after the signs of a list. The one before a number may be a minus.
fn without_signs<'a, 'b>(mut words: &'b [&'a str]) -> &'b [&'a str] {
    while let [sign, next, ..] = words {
        if !is_sign(sign) || next.starts_with(|c: char| c.is_ascii_digit()) {
            break;
        }
        words = &words[1..];
    }
    words
}

/// What the line has to be, piece by piece.
fn pieces<'a>(named: &[Named<'a>], fields: &'a [String]) -> Vec<Piece<'a>> {
    let mut out = Vec::new();
    // What stands above the last unit, with the unit itself, and its field.
    let mut path: Vec<&str> = Vec::new();
    let mut within: Option<(&str, &str)> = None;
    for ((id, old, unit), field) in named.iter().zip(fields) {
        let same = within == Some((id, &unit.field));
        let own: Vec<&str> = unit
            .under
            .iter()
            .chain([&unit.text])
            .map(String::as_str)
            .collect();
        let is_shared = |(a, b): &(&&str, &&str)| same && a == b;
        let shared = own.iter().zip(&path).take_while(is_shared).count();
        let words = unit.text.split_whitespace().count();
        let ends = unit.text.trim_end().ends_with(['.', '!', '?', ':']);
        let is_bare =
            unit.under.iter().all(|x| x.split_whitespace().all(is_mark)) && !goes_on(old, unit);
        let is_short = unit.field != TITLE && words < FEW_WORDS && !ends && is_bare;
        if !same && (is_short || !PLAIN.contains(&&*unit.field)) {
            out.push(Piece {
                number: None,
                words: vec![field],
            });
        }
        let last = own.len() - 1;
        let own_pieces = own.iter().enumerate().skip(shared);
        out.extend(own_pieces.map(|(i, text)| piece(text, i == last && unit.numbered)));
        path = own;
        within = Some((id, &unit.field));
    }
    out
}

fn is_kept(n: usize, line: &str, named: &[Named]) -> bool {
    let words: Vec<&str> = line.split_whitespace().collect();
    // A line below the sentence has a number of its own in the promise, or it has none.
    let has_number = n > 0 && words.first().is_some_and(|w| number(w).is_some());
    let same = |words: &[&str]| is_same(words, named);
    !named.is_empty() && (same(&words) || (has_number && same(&words[1..])))
}

fn is_same(line: &[&str], named: &[Named]) -> bool {
    let fields: Vec<String> = named
        .iter()
        .map(|(_, _, u)| u.field.clone() + ":")
        .collect();
    let mut left = line;
    let mut is_first = true;
    for piece in pieces(named, &fields) {
        left = without_signs(left);
        if piece.number.is_some() && left.first() == piece.number.as_ref() {
            left = without_signs(&left[1..]);
        }
        if left.len() < piece.words.len() {
            return false;
        }
        let (here, rest) = left.split_at(piece.words.len());
        let last = here.len().saturating_sub(1);
        let mut words = here.iter().zip(&piece.words).enumerate();
        let same = |(i, (a, b)): (usize, (&&str, &&str))| {
            let (a, b) = match i == last {
                true => (bare_end(a), bare_end(b)),
                false => (*a, *b),
            };
            a == b || (is_first && i == 0 && same_but_case(a, b))
        };
        if !words.all(same) {
            return false;
        }
        is_first &= here.is_empty();
        left = rest;
    }
    left.is_empty()
}

fn bare_end(word: &str) -> &str {
    word.strip_suffix('.').unwrap_or(word)
}

/// Whether only the case of the first letter differs.
fn same_but_case(a: &str, b: &str) -> bool {
    let (mut a, mut b) = (a.chars(), b.chars());
    let first = |x: Option<char>| x.map(|c| c.to_lowercase().collect::<String>());
    first(a.next()) == first(b.next()) && a.as_str() == b.as_str()
}

#[cfg(test)]
mod tests {
    use super::super::facts::Approved;
    use super::super::units::units;
    use super::*;
    use serde_json::{json, Value};

    fn texts(record: Value) -> Texts {
        let approved = Approved {
            id: "R-1".into(),
            record: Some(record),
            ..Default::default()
        };
        let old = Old {
            units: units(&approved),
            ..Old::default()
        };
        Texts::from([("R-1".to_string(), old)])
    }

    /// The lines of a promise with these ones.
    fn of(texts: &Texts, own: &[&str]) -> Vec<Line> {
        let more: String = own[1..].iter().map(|l| format!("  {l}\n")).collect();
        let page = format!("# D\n\n## P\n\n- N-1 | promise | {}\n{more}", own[0]);
        let page = crate::flow::page::parse("d.md", &page).unwrap();
        lines(&page.items[0], texts)
    }

    fn kept(texts: &Texts, line: &str) -> bool {
        of(texts, &[line])[0].kept
    }

    #[test]
    fn a_line_is_kept_only_when_it_is_the_words_of_its_units() {
        let t = texts(
            json!({"title": "The letter", "text": "It goes out at 9. Never at night. It is short"}),
        );
        for line in [
            "The letter [R-1 1]",
            "the letter. [R-1 1]",
            "It goes out at 9. [R-1 2]",
            "- it  goes out at 9 [R-1 2]",
            "It goes out at 9. Never at night. [R-1 2-3]",
            "It goes out at 9. Never at night. [R-1 3] [R-1 2]",
            "It is short. [R-1 4]",
        ] {
            assert!(kept(&t, line), "{line}");
        }
        for line in [
            "It goes out at 10. [R-1 2]",
            "It goes out. [R-1 2]",
            "It goes out at 9 daily. [R-1 2]",
            "Never at night. It goes out at 9. [R-1 2-3]",
            "Never at night. It goes out at 9. [R-1 3] [R-1 2]",
            "It goes out at 9. [R-1 2-3]",
            "It goes Out at 9. [R-1 2]",
            "It goes out at 9? [R-1 2]",
            "It goes out at 9.",
            "It goes out at 9. [R-7 2]",
        ] {
            assert!(!kept(&t, line), "{line}");
        }
    }

    #[test]
    fn what_stands_above_a_unit_belongs_to_it_and_is_said_once() {
        let t = texts(json!({"text": "It must never:\n- ring\n- blink at night\n"}));
        let units = &t["R-1"].units;
        assert_eq!((units.len(), &*units[1].text), (3, "- ring"), "{units:?}");
        for line in [
            "It must never: ring [R-1 2]",
            "It must never: - ring. - blink at night [R-1 2-3]",
            "It must never: ring blink at night [R-1 1-3]",
        ] {
            assert!(kept(&t, line), "{line}");
        }
        for line in [
            "ring [R-1 2]",
            "blink at night [R-1 3]",
            "It must never: ring It must never: blink at night [R-1 2-3]",
        ] {
            assert!(!kept(&t, line), "{line}");
        }
    }

    #[test]
    fn a_number_is_left_out_only_where_it_counts_the_entries_of_a_list() {
        let list = texts(json!({"steps": ["Open the box.", "Close it again."]}));
        for (n, line) in ["Close it again. [R-1 2]", "2. Close it again. [R-1 2]"]
            .iter()
            .enumerate()
        {
            assert!(kept(&list, line), "{n}");
        }
        // The sentence of a promise has no number of its own, and a line below it has one that nobody counts.
        assert!(!kept(&list, "3. Close it again. [R-1 2]"));
        assert!(of(&list, &["Both.", "7. Close it again. [R-1 2]"])[1].kept);
        let own = of(
            &list,
            &[
                "Both.",
                "1. Close it again. [R-1 2]",
                "2. 1. Open the box. [R-1 1]",
            ],
        );
        assert!(own[1].kept && own[2].kept, "{own:?}");
        // A date is no mark of a list.
        let date = texts(json!({"text": "3. Juli is the day."}));
        assert!(kept(&date, "3. Juli is the day. [R-1 1]"));
        let own = of(
            &date,
            &[
                "One.",
                "1. 3. Juli is the day. [R-1 1]",
                "2. 5. Juli is the day. [R-1 1]",
                "3. Juli is the day. [R-1 1]",
            ],
        );
        assert_eq!(
            own.iter().map(|l| l.kept).collect::<Vec<_>>(),
            [false, true, false, true]
        );
        // Neither is one that comes first, or that stands behind another date.
        let first = texts(json!({"text": "1. Januar is the day. 2. Juli is another."}));
        assert!(!of(&first, &["One.", "7. Januar is the day. [R-1 1]"])[1].kept);
        let minus = texts(json!({"text": "- 5 degrees at most."}));
        assert!(
            kept(&minus, "- 5 degrees at most. [R-1 1]")
                && !kept(&minus, "5 degrees at most. [R-1 1]")
        );
        // A number inside a sentence is a word like any other.
        let limit = texts(json!({"text": "It lasts at most 3."}));
        assert!(!kept(&limit, "It lasts at most 5. [R-1 1]"));
    }

    #[test]
    fn a_unit_that_is_no_sentence_is_kept_with_the_name_of_its_field() {
        let t = texts(json!({"protects": ["C-22", "C-23"], "layer": "engine", "text": "Runs."}));
        let units = &t["R-1"].units;
        let fields: Vec<&str> = units.iter().map(|u| &*u.field).collect();
        assert_eq!(fields, ["layer", "protects", "protects", "text"]);
        for line in [
            "layer: engine [R-1 1]",
            "protects: C-22 [R-1 2]",
            "protects: C-22 C-23 [R-1 2-3]",
            "Runs. [R-1 4]",
        ] {
            assert!(kept(&t, line), "{line}");
        }
        for line in ["engine [R-1 1]", "C-22 [R-1 2]", "protects: C-24 [R-1 2]"] {
            assert!(!kept(&t, line), "{line}");
        }
    }

    #[test]
    fn a_unit_whose_field_turns_it_around_is_kept_only_with_that_field() {
        let t = texts(
            json!({"not_covered": "It is sent at night too.", "why": ["Nobody reads it at noon.", "It is cheap that way."]}),
        );
        assert!(kept(&t, "not_covered: It is sent at night too. [R-1 1]"));
        assert!(!kept(&t, "It is sent at night too. [R-1 1]"));
        assert!(kept(
            &t,
            "why: Nobody reads it at noon. It is cheap that way. [R-1 2-3]"
        ));
        assert!(!kept(&t, "It is cheap that way. [R-1 3]"));
    }

    #[test]
    fn a_line_stands_alone_until_the_title_of_its_text_is_named() {
        let t = texts(json!({"title": "Out of scope", "text": "The letter has a stamp."}));
        let of = of(
            &t,
            &[
                "The letter has a stamp. [R-1 2]",
                "Out of scope [R-1 1]",
                "The letter has a stamp. [R-1 2]",
            ],
        );
        assert!(of.iter().all(|l| l.kept), "{of:?}");
        assert_eq!(
            of.iter().map(|l| l.left).collect::<Vec<_>>(),
            [Some(Why::Title), None, None]
        );
    }

    #[test]
    fn a_small_change_of_the_words_makes_the_line_a_rewritten_one() {
        let t = texts(
            json!({"title": "The letter", "text": "3. Juli is the last day. It is not sent to Anna within 5 days of that.", "acceptance": ["12 letters at most."]}),
        );
        let kept = |own: &[&str]| -> Vec<bool> { of(&t, own).iter().map(|l| l.kept).collect() };
        let units = &t["R-1"].units;
        assert_eq!(units[1].text, "1. 12 letters at most.", "{units:?}");
        let good = [
            "The letter [R-1 1]",
            "1. 3. Juli is the last day. [R-1 3]",
            "2. It is not sent to Anna within 5 days of that. [R-1 4]",
            "3. 12 letters at most. [R-1 2]",
        ];
        assert_eq!(kept(&good), [true; 4]);
        for (from, to) in [
            ("within 5", "within 6"),
            (" not", ""),
            ("Anna", "Hanna"),
            ("1. 3. Juli", "1. 4. Juli"),
            ("1. 3. Juli", "4. Juli"),
            ("1. 3. Juli", "1. Juli"),
            ("last", "first"),
            ("3. 12", "3. 13"),
            ("3. 12", "13"),
            ("[R-1 4]", "[R-1 3-4]"),
            ("[R-1 4]", "[R-1 2]"),
            ("that.", "that. Never."),
        ] {
            let bad = good.map(|l| l.replace(from, to));
            let bad: Vec<&str> = bad.iter().map(String::as_str).collect();
            assert_eq!(
                kept(&bad).iter().filter(|k| !**k).count(),
                1,
                "{from} -> {to}: {bad:?}"
            );
        }
    }

    #[test]
    fn a_unit_that_ends_with_brackets_is_kept_with_a_full_stop_after_them() {
        let t = texts(json!({"text": "It is shown as in the drawing [draft 3]"}));
        assert!(kept(&t, "It is shown as in the drawing [draft 3]. [R-1 1]"));
    }

    #[test]
    fn a_line_stands_alone_without_the_unit_before_it() {
        let alone = |record: Value, own: &[&str]| -> Vec<bool> {
            let lines = of(&texts(record), own);
            assert!(lines.iter().all(|l| l.kept), "{lines:?}");
            lines.iter().map(|l| l.left.is_some()).collect()
        };
        let text = || json!({"text": "The letter goes out. It is short. It is blue."});
        assert_eq!(
            alone(
                text(),
                &[
                    "The letter goes out. [R-1 1]",
                    "It is short. [R-1 2]",
                    "It is blue. [R-1 3]"
                ]
            ),
            [false; 3]
        );
        assert_eq!(
            alone(
                text(),
                &[
                    "The letter goes out. It is short. [R-1 1-2]",
                    "It is blue. [R-1 3]"
                ]
            ),
            [false; 2]
        );
        assert_eq!(
            alone(
                text(),
                &["The letter goes out. [R-1 1]", "It is blue. [R-1 3]"]
            ),
            [false, true]
        );
        // An entry of a list can lean on the one before it as well, and so can what follows a list.
        let list = || json!({"acceptance": ["A signed-in user sees the page.", "Otherwise a login is shown."]});
        assert_eq!(
            alone(list(), &["Otherwise a login is shown. [R-1 2]"]),
            [true]
        );
        assert_eq!(
            alone(
                list(),
                &[
                    "A signed-in user sees the page. [R-1 1]",
                    "Otherwise a login is shown. [R-1 2]"
                ]
            ),
            [false; 2]
        );
        let never =
            || json!({"text": "It must never:\n- ring\n- blink\n\nThis does not hold for admins."});
        assert_eq!(
            alone(never(), &["This does not hold for admins. [R-1 4]"]),
            [true]
        );
        assert_eq!(
            alone(
                never(),
                &[
                    "It must never: ring blink [R-1 2-3]",
                    "This does not hold for admins. [R-1 4]"
                ]
            ),
            [false; 2]
        );
        assert_eq!(alone(never(), &["It must never: blink [R-1 3]"]), [true]);
        // The line that leads in can lean on what stands before it.
        let lead = || json!({"text": "A signed-in user may edit.\n\nOtherwise:\n- the login is shown\n- nothing is saved"});
        assert_eq!(
            alone(lead(), &["Otherwise: the login is shown [R-1 3]"]),
            [true]
        );
        assert_eq!(
            alone(
                lead(),
                &[
                    "A signed-in user may edit. [R-1 1]",
                    "Otherwise: the login is shown [R-1 3]"
                ]
            ),
            [false; 2]
        );
        // A value that means something only with the one beside it.
        let when = || json!({"acceptance": [{"when": "signed in", "then": "The page opens."}]});
        assert_eq!(alone(when(), &["then: The page opens. [R-1 1]"]), [true]);
    }

    #[test]
    fn the_words_of_a_threat_and_those_that_name_a_record_stand_alone() {
        let mut t = texts(json!({"description": "Anyone can read the mail of others."}));
        let line = ["Anyone can read the mail of others. [R-1 1]"];
        assert_eq!(of(&t, &line)[0].left, None);
        t.get_mut("R-1").unwrap().kind = "threat".into();
        assert!(of(&t, &line)[0].kept);
        assert_eq!(of(&t, &line)[0].left, Some(Why::Threat));
        for line in ["It is as R-2 has it. [R-1 1]", "As answered (Q-1). [R-1 1]"] {
            let words = line.trim_end_matches(" [R-1 1]");
            let left = of(&texts(json!({"text": words})), &[line])[0].left;
            assert_eq!(left, Some(Why::Record), "{line}");
        }
        // An id of another form is known from the old run.
        let mut t = texts(json!({"text": "It is as idea.md has it."}));
        let line = ["It is as idea.md has it. [R-1 1]"];
        assert_eq!(of(&t, &line)[0].left, None);
        t.insert("idea.md".into(), Old::default());
        assert_eq!(of(&t, &line)[0].left, Some(Why::Record));
    }

    #[test]
    fn the_words_that_point_at_a_place_are_left_to_a_reader() {
        let left = |words: &str| {
            let of = of(
                &texts(json!({"text": words})),
                &[&format!("{words} [R-1 1]")],
            );
            assert!(of[0].kept, "{words}");
            of[0].left
        };
        for words in [
            "This file wins.",
            "This  text counts now",
            "It is as said above.",
            "The remaining pages stay.",
            "The rest stays as it is.",
            "The latter wins.",
            "Here nothing is saved",
            "The first is the shorter one.",
            "These entries are old.",
        ] {
            assert_eq!(left(words), Some(Why::Place), "{words}");
        }
        for words in [
            "There is a file for each letter.",
            "The user can restart.",
            "The first-time user sees a page.",
        ] {
            assert_eq!(left(words), None, "{words}");
        }
    }

    #[test]
    fn a_line_has_one_reason_and_the_guide_names_the_words_that_point() {
        // The unit before it is away, no title is named and the words point at a place: the first reason is told.
        let t = texts(json!({"title": "Letters", "text": "It is blue. This file wins."}));
        assert_eq!(
            of(&t, &["This file wins. [R-1 3]"])[0].left,
            Some(Why::Before)
        );
        let guide = include_str!("../../../../docs/engine.md");
        let ways = crate::strings::t("oldrun.kept.points", &[]);
        for way in ways.split(" | ") {
            assert!(guide.contains(&format!("`{way}`")), "{way}");
        }
    }

    #[test]
    fn the_lines_are_counted_by_what_they_are() {
        let t = texts(json!({"title": "The letter", "text": "It goes out at 9."}));
        let mut counts = Counts::default();
        let lines = of(
            &t,
            &[
                "The letter [R-1 1]",
                "It goes out at nine. [R-1 2]",
                "All of it.",
            ],
        );
        counts.add(lines.iter().map(|l| (l.kept, !l.units.is_empty())));
        assert_eq!((counts.kept, counts.rewritten, counts.bare), (1, 1, 1));
    }
}

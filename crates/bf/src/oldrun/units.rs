//! The units of an approved text of an old run, and how a new record names those it keeps.
//!
//! The engine numbers the sentences and the list entries of each approved text that is not plan machinery, from 1: the title
//! first, then the fields of the record in one order. `bf oldrun units` prints them, each with the name of its field, and the pin of
//! the text, a short hash of all its units as they are numbered. A pin that is not the one of today says that
//! the text or the way it is cut has changed, so that no number shifts unseen.
//!
//! A promise says in numbered lines what it keeps, and each line ends with the units it stands for:
//!
//! ```text
//! - N-4 | promise | A reminder goes out once, the day before the visit. [R-12 1-2]
//!   1. It is sent at 9 in the visitor's own time zone. [R-12 3] [D-3 2, 4-5]
//!   2. It is never sent at night. [R-12 field acceptance]
//!   pins: R-12 1f0c9a2e, D-3 77ab01cd
//!   see: N-9
//! ```
//!
//! An entry under "Not carried" has the old id as its own and names units of that id only. `[by ID]` names the approved text
//! that replaced them:
//!
//! ```text
//! - R-12 | partial | What of it is not kept.
//!   1. The reasons for the choice bind nothing. [R-12 field why]
//!   2. The older hour. [R-12 6] [by D-3]
//!   pins: R-12 1f0c9a2e
//! - R-13 | dropped | It was replaced. [R-13 all] [by D-3]
//!   pins: R-13 5e6f7a8b
//! ```
//!
//! A claim goes whole only when each such line names a later text. An earlier one will do when the human picked it in the entry
//! of a contradiction ([`super::pairs`]), or when such an entry proposes it as the later one by the age of the sentences: then for
//! the units that the entry quotes, and no others. A part `said:` with words of the human lets go what no text replaced, when a message
//! of theirs holds these words and names the old id or a contradiction that it stands in.
//!
//! Units are named by numbers and ranges, by `field NAME`, or by `all`. The sentence of an item may name units too.

use super::facts::{Approved, Facts};
use super::sentences::{is_label, Sentences};
use crate::flow::page::Item;
use crate::strings::t;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The part that holds the pin of each text an item names units of.
pub const PINS: &str = "pins";

/// The part that names other new records. It holds ids only and says nothing of the promise.
pub const SEE: &str = "see";

/// The name of the field of the first unit.
pub const TITLE: &str = "title";

/// How many characters a pin has.
const PIN: usize = 8;

/// One sentence or list entry of an approved text.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Unit {
    pub n: usize,
    /// The field of the record it stands in.
    pub field: String,
    /// What stands above it inside that field and gives it its meaning: the names of the fields and the entries of a list it
    /// stands in, and the line that leads in to it. `- ring` says the opposite without its `It must never:`.
    pub under: Vec<String>,
    pub text: String,
    /// The titles of the records that the unit names, when it is nothing but their ids ([`titled`]). It is an aid for
    /// who reads the unit and no part of the approved text, so no pin and no mark depends on it.
    #[serde(skip)]
    pub names: Vec<(String, String)>,
    /// The number at its start is none of its own: it counts the entries of a list in the record.
    #[serde(skip)]
    pub numbered: bool,
}

impl Unit {
    /// The unit as a person reads it, with what stands above it.
    pub fn words(&self) -> String {
        let above = self.under.iter().map(String::as_str);
        let all: Vec<&str> = above.chain([self.text.as_str()]).collect();
        all.join(" ")
    }

    /// The same for a list that a reader or a writer works from: with the title behind a unit that is only an id.
    pub fn told(&self) -> String {
        let words = self.words();
        let quoted = |(id, title): &(String, String)| match self.names.len() {
            1 => t("oldrun.unit.title", &[("title", title)]),
            _ => t("oldrun.unit.title_of", &[("id", id), ("title", title)]),
        };
        let titles: Vec<String> = self.names.iter().map(quoted).collect();
        match titles.is_empty() {
            true => words,
            false => {
                let titles = titles.join(", ");
                t(
                    "oldrun.unit.names",
                    &[("text", &words), ("titles", &titles)],
                )
            }
        }
    }

    /// The words that may be ids, without the marks at their ends: all that stands after the marks and names of fields.
    fn lone_words(&self) -> Vec<&str> {
        let words = self.text.split_whitespace().skip_while(|w| is_label(w));
        words.map(|w| w.trim_end_matches(MARKS)).collect()
    }
}

/// What can stand behind an id that is a unit by itself or one of several.
const MARKS: [char; 5] = [',', ';', '.', ':', '!'];

/// The units of an approved text, each that is nothing but ids of other records with the titles of those records.
/// An id alone says nothing to who reads it.
pub fn titled(old: &Approved, facts: &Facts) -> Vec<Unit> {
    let mut all = units(old);
    for unit in &mut all {
        let of = |id: &str| facts.approved.iter().find(|a| a.id == id);
        let named: Option<Vec<&Approved>> = unit.lone_words().into_iter().map(of).collect();
        let named = named.into_iter().flatten();
        let named = named.map(|a| (a.id.clone(), a.title.trim().to_string()));
        unit.names = named.filter(|(_, title)| !title.is_empty()).collect();
    }
    all
}

/// These units and all others of the fields they stand in, in their order. What turns a sentence around can stand anywhere above
/// it, so whoever compares one is shown the whole field.
pub fn in_fields<'a>(units: &'a [Unit], these: &BTreeSet<usize>) -> Vec<&'a Unit> {
    let named = units.iter().filter(|u| these.contains(&u.n));
    let fields: BTreeSet<&str> = named.map(|u| u.field.as_str()).collect();
    let all = units.iter();
    all.filter(|u| fields.contains(u.field.as_str())).collect()
}

/// The units of the text the human approved last. Empty when the old log holds no text.
pub fn units(old: &Approved) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    let mut add = |field: &str, under: Vec<String>, text: String, numbered: bool| {
        out.push(Unit {
            n: out.len() + 1,
            field: field.to_string(),
            under,
            text,
            names: Vec::new(),
            numbered,
        })
    };
    let Some(record) = &old.record else {
        return out;
    };
    let line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let own = record["title"].as_str().map(line).unwrap_or_default();
    let title = if own.is_empty() {
        line(&old.title)
    } else {
        own
    };
    if !title.is_empty() {
        add(TITLE, Vec::new(), title, false);
    }
    let whole = BTreeMap::from([("text", record)]);
    let fields: Vec<(&str, &Value)> = match record {
        Value::Object(map) => {
            // One order, whatever order the log has.
            let named: BTreeMap<&str, &Value> = map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            // A title that is no text is a field like any other.
            let known = |name: &str, v: &Value| {
                matches!(name, "id" | "kind") || (name == TITLE && v.is_string())
            };
            named.into_iter().filter(|(k, v)| !known(k, v)).collect()
        }
        _ => whole.into_iter().collect(),
    };
    for (name, value) in fields {
        pieces(value, "", &[], &mut |under, text, numbered| {
            add(name, under, text, numbered)
        });
    }
    out
}

/// Takes a piece: what stands above it, its text, and whether the number at its start counts the entries of a list.
type Add<'a> = dyn FnMut(Vec<String>, String, bool) + 'a;

/// Cut a value into its pieces, each with what stands above it. `mark` is the number of the entry that the value is.
fn pieces(value: &Value, mark: &str, above: &[String], add: &mut Add) {
    let inside: Vec<String> = match mark.is_empty() {
        true => above.to_vec(),
        false => above.iter().cloned().chain([mark.to_string()]).collect(),
    };
    match value {
        Value::Object(fields) if !fields.is_empty() => {
            let fields: BTreeMap<&String, &Value> = fields.iter().collect();
            for (name, value) in fields {
                let name = format!("{name}:");
                match is_empty(value) {
                    // A name with nothing under it still says that there is such a thing.
                    true => add(inside.clone(), name, false),
                    false => {
                        let below: Vec<String> = inside.iter().cloned().chain([name]).collect();
                        pieces(value, "", &below, add);
                    }
                }
            }
        }
        Value::Array(list) if !list.is_empty() => {
            let mut above = inside;
            for (at, entry) in list.iter().enumerate() {
                let mark = format!("{}.", at + 1);
                let mut last = None;
                pieces(entry, &mark, &above, &mut |under, text, numbered| {
                    last = Some(text.clone());
                    add(under, text, numbered)
                });
                // An entry that ends with a colon leads in to all that follow.
                let leads = entry.as_str().is_some_and(is_open);
                above.extend(last.filter(|_| leads));
            }
        }
        Value::Null | Value::Object(_) | Value::Array(_) => of_text("", mark, above, add),
        Value::String(text) => of_text(text, mark, above, add),
        other => of_text(&other.to_string(), mark, above, add),
    }
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(list) => list.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    }
}

fn of_text(text: &str, mark: &str, above: &[String], add: &mut Add) {
    let lines: Vec<&str> = text.lines().collect();
    if text.trim().is_empty() && !mark.is_empty() {
        add(above.to_vec(), mark.to_string(), true);
    }
    // The mark stands at the start of the first piece.
    let mut numbered = !mark.is_empty();
    for (under, words) in led(&lines, mark) {
        for piece in words {
            let under = above.iter().chain(&under).cloned().collect();
            add(under, piece, std::mem::take(&mut numbered));
        }
    }
}

/// A line that leads in to lines below it.
struct Lead<'a> {
    line: &'a str,
    /// Its last sentence.
    words: String,
    /// What the first line below it is, once there is one.
    first: Option<First>,
}

struct First {
    /// It is an entry of a list.
    listed: bool,
    /// An empty line stands above it.
    spaced: bool,
    indent: usize,
}

impl Lead<'_> {
    /// Whether this line stands no longer under it. Where that is not plain it still does: a reader then sees a line too many
    /// above a unit, and never one too few.
    fn ends(&self, line: &str, gap: bool) -> bool {
        let level = heading(self.line);
        if heading(line) > 0 {
            return level == 0 || heading(line) <= level;
        }
        if level > 0 {
            return false;
        }
        let (own, mark) = (mark_of(self.line), mark_of(line));
        let (left, here) = (indent(self.line), indent(line));
        // The next entry of the list that the leading line itself stands in, or of one around that.
        let beside =
            own.is_some() && mark.is_some() && (here < left || (here == left && mark == own));
        let Some(first) = &self.first else {
            return beside;
        };
        let after = match first.listed {
            true => here <= first.indent,
            false => !first.spaced || (own.is_some() && here <= left),
        };
        beside || (mark.is_none() && gap && after)
    }
}

/// The sentences of a text, in runs that stand under the same lines. A line leads in to the lines below it when it ends with a
/// colon, when it is a heading, or when a list begins below it. `label` stands before the first line.
fn led(lines: &[&str], mut label: &str) -> Vec<(Vec<String>, Vec<String>)> {
    let mut out: Vec<(Vec<String>, Vec<String>)> = Vec::new();
    let mut leads: Vec<Lead> = Vec::new();
    // The lines since the last cut, whether an empty line stands above, and the entry of a list that goes on.
    let (mut run, mut gap): (Vec<String>, bool) = (Vec::new(), false);
    let mut entry: Option<&str> = None;
    let mut cut = |leads: &[Lead], run: &mut Vec<String>| -> Option<String> {
        // The splitter takes the first line of a text for its title.
        let lines = ["-".to_string(), std::mem::take(run).join("\n")].join("\n");
        let words = Sentences::of(&lines).pieces();
        let last = words.last().cloned();
        if last.is_some() {
            out.push((leads.iter().map(|l| l.words.clone()).collect(), words));
        }
        last
    };
    for (at, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            gap = true;
            continue;
        }
        // An empty line ends a sentence, also one without a full stop.
        if gap {
            cut(&leads, &mut run);
        }
        if let Some(from) = leads.iter().position(|l| l.ends(line, gap)) {
            cut(&leads, &mut run);
            leads.truncate(from);
        }
        if let Some(top) = leads.last_mut() {
            top.first.get_or_insert(First {
                listed: mark_of(line).is_some(),
                spaced: gap,
                indent: indent(line),
            });
        }
        if mark_of(line).is_some() || gap || heading(line) > 0 {
            entry = Some(*line).filter(|l| mark_of(l).is_some());
        }
        gap = false;
        run.push(match std::mem::take(&mut label) {
            "" => line.to_string(),
            label => [label, line].join(" "),
        });
        let next = lines[at + 1..].iter().find(|l| !l.trim().is_empty());
        let list_below = next.is_some_and(|next| {
            // Not the next entry of the list that this line stands in.
            mark_of(next).is_some() && entry.is_none_or(|own| indent(next) > indent(own))
        });
        let colon = is_open(line);
        if colon || heading(line) > 0 || list_below {
            let words = cut(&leads, &mut run).unwrap_or_default();
            // The further line of an entry ends where the entry does, unless it may have ended that one.
            let of_entry = entry.filter(|own| !colon || indent(line) > indent(own));
            leads.push(Lead {
                line: of_entry.unwrap_or(line),
                words,
                first: None,
            });
        }
    }
    cut(&leads, &mut run);
    out
}

/// Whether a text ends with a colon, also inside marks for bold or slanted type.
fn is_open(text: &str) -> bool {
    let end = |c: char| c.is_whitespace() || matches!(c, '*' | '_');
    text.trim_end_matches(end).ends_with(':')
}

/// The level of a heading, or 0 for a line that is none.
fn heading(line: &str) -> usize {
    let first = line.split_whitespace().next().unwrap_or("");
    match first.chars().all(|c| c == '#') && first.len() <= 6 {
        true => first.len(),
        false => 0,
    }
}

/// The kind of mark that begins an entry of a list.
fn mark_of(line: &str) -> Option<char> {
    let first = line.split_whitespace().next()?;
    let number = first.strip_suffix(['.', ')']).unwrap_or("");
    match first {
        "-" | "*" | "+" | "•" => first.chars().next(),
        _ => number.parse::<u64>().ok().map(|_| '1'),
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The pin of a text: a short hash of its units as they are numbered.
pub fn pin(units: &[Unit]) -> String {
    let all: Vec<String> = units
        .iter()
        .map(|u| [&*u.field, &*u.words()].join("\t"))
        .collect();
    let hash = crate::util::sha256_hex(all.join("\n").as_bytes());
    hash.chars().take(PIN).collect()
}

/// Which units of a text a line names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Which {
    Numbers(BTreeSet<usize>),
    Field(String),
    All,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    pub which: Which,
}

impl Named {
    /// The numbers it stands for in this text, or nothing when it names a unit or a field that the text does not have.
    pub fn numbers(&self, units: &[Unit]) -> Option<BTreeSet<usize>> {
        let of: BTreeSet<usize> = match &self.which {
            Which::Numbers(n) => n.clone(),
            Which::Field(name) => {
                let of_field = units.iter().filter(|u| u.field == *name);
                of_field.map(|u| u.n).collect()
            }
            Which::All => units.iter().map(|u| u.n).collect(),
        };
        let there = of.iter().all(|n| (1..=units.len()).contains(n));
        (there && !of.is_empty()).then_some(of)
    }
}

/// A line of a new record with what it stands for: its sentence, or a numbered condition.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// The words without the units.
    pub words: String,
    pub named: Vec<Named>,
    /// The approved text that replaced those units.
    pub by: Vec<String>,
    /// What stands in brackets at its end and cannot be read.
    pub unread: Vec<String>,
}

/// The sentence of an item, and then each of its lines that has no name, in their order.
pub fn lines_of(item: &Item) -> Vec<Line> {
    let own = item.parts.iter().filter(|(name, _)| name.is_empty());
    let all = std::iter::once(&item.sentence).chain(own.map(|(_, text)| text));
    all.map(|text| line_of(text)).collect()
}

/// The lines of an item that name no unit, in one that names units in others: they rest on none of the approved texts.
pub fn added(item: &Item) -> Vec<String> {
    let lines = lines_of(item);
    let (old, new): (Vec<Line>, Vec<Line>) = lines.into_iter().partition(|l| !l.named.is_empty());
    let new = new.into_iter().filter(|_| !old.is_empty());
    new.map(|l| l.words).collect()
}

fn line_of(text: &str) -> Line {
    let mut out = Line::default();
    let mut left = text.trim();
    while let Some((before, inside)) = left.strip_suffix(']').and_then(|x| x.rsplit_once('[')) {
        match (inside.strip_prefix("by "), named(inside)) {
            (Some(id), _) if !id.trim().is_empty() => out.by.insert(0, id.trim().to_string()),
            (None, Some(named)) => out.named.insert(0, named),
            _ => out.unread.insert(0, inside.to_string()),
        }
        left = before.trim_end();
    }
    out.words = left.to_string();
    out
}

/// What `D-3 2, 4-5`, `D-3 field why` or `D-3 all` names.
pub fn named(inside: &str) -> Option<Named> {
    let (id, which) = inside.trim().split_once(char::is_whitespace)?;
    let which = which.trim();
    let which = match which.strip_prefix("field ") {
        Some(name) => Which::Field(name.trim().to_string()),
        None if which == "all" => Which::All,
        None => Which::Numbers(numbers(which)?),
    };
    Some(Named {
        id: id.to_string(),
        which,
    })
}

/// The most units that one range may name. No approved text has as many.
const MOST: usize = 100_000;

/// `3`, `3-4` or `3, 5-7`.
fn numbers(text: &str) -> Option<BTreeSet<usize>> {
    let mut out = BTreeSet::new();
    for piece in text.split(',') {
        let read = |x: &str| x.trim().parse::<usize>().ok();
        let (from, to) = match piece.split_once('-') {
            Some((from, to)) => (read(from)?, read(to)?),
            None => (read(piece)?, read(piece)?),
        };
        if from == 0 || to < from || to > MOST {
            return None;
        }
        out.extend(from..=to);
    }
    Some(out)
}

/// The pins that an item holds, each as the old id and the pin. An entry that is no such pair has no pin.
pub fn pins(item: &Item) -> Vec<(String, String)> {
    let parts = item.parts.iter().filter(|(name, _)| name == PINS);
    let entries = parts.flat_map(|(_, text)| text.split([',', '\n']));
    let entries = entries.map(str::trim).filter(|x| !x.is_empty());
    let pair = |x: &str| {
        let (id, pin) = x.split_once(char::is_whitespace).unwrap_or((x, ""));
        (id.to_string(), pin.trim().to_string())
    };
    entries.map(pair).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::page::parse;
    use serde_json::json;

    fn old(record: Value) -> Approved {
        Approved {
            id: "R-1".into(),
            title: "Its title".into(),
            record: Some(record),
            ..Approved::default()
        }
    }

    fn shown(old: &Approved) -> Vec<(usize, String, String)> {
        let all = units(old).into_iter();
        all.map(|u| (u.n, u.field.clone(), u.words())).collect()
    }

    #[test]
    fn each_sentence_and_each_entry_is_a_unit_with_its_field_and_no_word_is_lost() {
        let record = json!({"id": "R-1", "kind": "requirement", "title": "The  letter",
            "text": "It goes out at 9. Never at night,\nnot even once.\n\nAsk Dr. Smith.",
            "acceptance": ["One a day.", "Never two. Never three.", "It must never:\n- ring\n- blink", ""],
            "states": [{"says": ["a", "b"], "name": "empty"}], "n": 3, "gone": null});
        let all = shown(&old(record));
        let of = |n: usize, field: &str, text: &str| (n, field.to_string(), text.to_string());
        let expected = [
            of(1, "title", "The letter"),
            of(2, "acceptance", "1. One a day."),
            of(3, "acceptance", "2. Never two."),
            of(4, "acceptance", "Never three."),
            of(5, "acceptance", "3. It must never:"),
            of(6, "acceptance", "3. It must never: - ring"),
            of(7, "acceptance", "3. It must never: - blink"),
            of(8, "acceptance", "4."),
            of(9, "n", "3"),
            of(10, "states", "1. name: empty"),
            of(11, "states", "1. says: 1. a"),
            of(12, "states", "1. says: 2. b"),
            of(13, "text", "It goes out at 9."),
            of(14, "text", "Never at night, not even once."),
            of(15, "text", "Ask Dr. Smith."),
        ];
        assert_eq!(all, expected);
        // A title that is no text is not lost.
        let odd = shown(&old(json!({"title": 7})));
        assert_eq!(odd, [of(1, "title", "Its title"), of(2, "title", "7")]);
        // A text that is only text, and a log that holds none.
        let bare = shown(&old(json!("Only this. And that.")));
        assert_eq!(
            bare[1..],
            [of(2, "text", "Only this."), of(3, "text", "And that.")]
        );
        let mut none = old(json!(""));
        none.record = None;
        assert!(units(&none).is_empty());
    }

    #[test]
    fn a_unit_that_is_only_an_id_is_told_with_the_title_behind_it() {
        let first = old(
            json!({"title": "T", "links": ["R-2", "X-9", "R-3"], "protects": "R-2.", "covers": "R-2, R-4", "mixed": "R-2 and R-4", "text": "As said in R-2"}),
        );
        let other = |id: &str, title: &str| Approved {
            id: id.into(),
            title: title.into(),
            ..Approved::default()
        };
        let facts = Facts {
            approved: vec![
                first.clone(),
                other("R-2", "The gift"),
                other("R-3", " "),
                other("R-4", "The card"),
            ],
            ..Facts::default()
        };
        let all = titled(&first, &facts);
        let told: Vec<String> = all.iter().map(Unit::told).collect();
        let expected = [
            "T",
            "R-2, R-4 (R-2: \"The gift\", R-4: \"The card\")",
            "1. R-2 (\"The gift\")",
            "2. X-9",
            "3. R-3",
            "R-2 and R-4",
            "R-2. (\"The gift\")",
            "As said in R-2",
        ];
        assert_eq!(told, expected);
        // The title is no part of the approved text: the pin and what a program reads stay as they are.
        assert_eq!(pin(&all), pin(&units(&first)));
        assert_eq!(json!(all), json!(units(&first)));
    }

    /// A line of an approved text that looks like a head line of a page is a unit like any other.
    #[test]
    fn a_line_with_the_key_of_a_head_line_is_a_unit() {
        let text = "# Letters\napprove: Nobody approves a letter twice.\nchanges: None after noon.\ndate: The day of the visit.\n\n## One\ndate: Never a Sunday.\n";
        for record in [json!(text), json!({"text": text})] {
            let all = shown(&old(record));
            let all: Vec<&str> = all.iter().map(|(_, _, words)| words.as_str()).collect();
            let all = all.join(" / ");
            for line in [
                "approve: Nobody approves a letter twice.",
                "changes: None after noon.",
                "date: The day of the visit.",
                "date: Never a Sunday.",
            ] {
                assert!(all.contains(line), "{line}: {all}");
            }
        }
        // As fields of a record too.
        let record = json!({"title": "T", "approve": "Nobody twice.", "date": "The day of the visit.", "changes": ["None after noon."]});
        assert_eq!(shown(&old(record)).len(), 4);
    }

    #[test]
    fn a_unit_keeps_the_names_and_the_line_above_it() {
        let record = json!({"scope": {"in": "Letters.", "out": {"cards": "Refunds by card.", "gifts": ["By mail.", "By hand. Or fax."]}}});
        let all = shown(&old(record));
        let words: Vec<&str> = all[1..].iter().map(|(_, _, w)| w.as_str()).collect();
        let expected = [
            "in: Letters.",
            "out: cards: Refunds by card.",
            "out: gifts: 1. By mail.",
            "out: gifts: 2. By hand.",
            "out: gifts: Or fax.",
        ];
        assert_eq!(words, expected);
    }

    #[test]
    fn a_name_with_nothing_under_it_is_a_unit() {
        let record = json!({"screens": {"home": "Shown.", "login": " ", "offline": null, "pay": [], "more": {"x": {}}}, "why": ""});
        let all = shown(&old(record));
        let words: Vec<&str> = all[1..].iter().map(|(_, _, w)| w.as_str()).collect();
        assert_eq!(
            words,
            ["home: Shown.", "login:", "more: x:", "offline:", "pay:"]
        );
    }

    /// The units of a value, each with what stands above it.
    fn under(value: Value) -> Vec<String> {
        let all = units(&old(json!({"text": value}))).into_iter().skip(1);
        all.map(|u| {
            u.under
                .into_iter()
                .chain([u.text])
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .collect()
    }

    #[test]
    fn a_line_leads_in_to_its_list_and_no_further() {
        for (text, expected) in [
            (
                "Good day. It must never:\n- ring\n- blink\n  at night\n\nIt may sing.",
                "Good day.; It must never:; It must never: | - ring; It must never: | - blink at night; It may sing.",
            ),
            ("Never:\n\n* ring\n\n* blink\nGo on.", "Never:; Never: | * ring; Never: | * blink Go on."),
            // Without a full stop or a mark nobody can tell where one ends.
            ("Never:\nring\nblink\n\nIt may sing.", "Never:; Never: | ring blink; It may sing."),
            (
                "1. Never:\n   - ring\n2. It sings.\n3. Always:\n   1. hum\n4. Rest.",
                "1. Never:; 1. Never: | - ring; 2. It sings.; 3. Always:; 3. Always: | 1. hum; 4. Rest.",
            ),
            // The outer line still stands above when an inner list ends.
            (
                "It must never:\n1. ring:\n   - by day\n2. sing\n3. send mail\n\nIt rests.",
                "It must never:; It must never: | 1. ring:; It must never: | 1. ring: | - by day; It must never: | 2. sing; It must never: | 3. send mail; It rests.",
            ),
            ("Never:\n- ring:\n- blink", "Never:; Never: | - ring:; Never: | - blink"),
            (
                "Never:\n- a:\n  - b:\n    - c\n- d",
                "Never:; Never: | - a:; Never: | - a: | - b:; Never: | - a: | - b: | - c; Never: | - d",
            ),
            (
                "- hum\nIt must never:\n- ring\n- sing",
                "- hum It must never:; - hum It must never: | - ring; - hum It must never: | - sing",
            ),
            // Paragraphs below a line that stands alone.
            (
                "**It must never:**\n\nring\n\n- blink\n\nsing",
                "**It must never:**; **It must never:** | ring; **It must never:** | ring | - blink; **It must never:** | sing",
            ),
            (
                "Never do this:\n\nSend mail at night.\n\nCall by day.",
                "Never do this:; Never do this: | Send mail at night.; Never do this: | Call by day.",
            ),
            (
                "Never.\n\nThese things are\nnot meant.\n- ring\n- blink\n\nIt rests.",
                "Never.; These things are not meant.; These things are not meant. | - ring; These things are not meant. | - blink; It rests.",
            ),
            (
                "- Not on\n  Sundays\n  - ring\n- Always\nby day\n- sing",
                "- Not on Sundays; - Not on Sundays | - ring; - Always by day; - sing",
            ),
            (
                "# Out\nCards.\n## By mail\n- ring\n\nLetters.\n# In\nGifts.",
                "# Out; # Out | Cards.; # Out | ## By mail; # Out | ## By mail | - ring; # Out | ## By mail | Letters.; # In; # In | Gifts.",
            ),
        ] {
            assert_eq!(under(json!(text)).join("; "), expected, "{text}");
        }
    }

    #[test]
    fn an_entry_leads_in_to_the_entries_after_it_and_to_its_own_lines() {
        let list = json!(["Sing.", "It must never:", "ring", {"by": "day"}]);
        let lead = "2. It must never:";
        let expected = [
            "1. Sing.",
            lead,
            &format!("{lead} | 3. ring"),
            &format!("{lead} | 4. | by: | day"),
        ];
        assert_eq!(under(list), expected);
        let expected = [
            "1. Never:",
            "1. Never: | Send mail.",
            "1. Never: | Call.",
            "2. Sing.",
        ];
        assert_eq!(
            under(json!(["\nNever:\n\nSend mail.\n\nCall.", "Sing."])),
            expected
        );
    }

    #[test]
    fn a_pin_changes_with_a_word_a_field_and_a_cut_and_not_with_the_order_of_the_fields() {
        let of = |text: &str| pin(&units(&old(serde_json::from_str(text).unwrap())));
        let one = of(r#"{"a": "One. Two.", "b": "Three."}"#);
        assert_eq!(one.len(), 8);
        assert_eq!(one, of(r#"{"b": "Three.", "a": "One.  Two."}"#));
        for other in [
            r#"{"a": "One. Four.", "b": "Three."}"#,
            r#"{"a": "One, Two.", "b": "Three."}"#,
            r#"{"a": "One. Two.", "c": "Three."}"#,
        ] {
            assert_ne!(one, of(other), "{other}");
        }
        // The same words, cut in another way.
        let mut cut = units(&old(json!({"a": "One. Two."})));
        let whole = pin(&cut);
        let last = cut.pop().unwrap();
        cut.last_mut().unwrap().text += &format!(" {}", last.text);
        assert_ne!(pin(&cut), whole);
    }

    const ITEM: &str = "# D\n\n## P\n\n- N-4 | promise | A reminder goes out once. [R-12 1-2]\n  1. At 9 [or later], in their zone. [R-12 3] [D-3 2, 4-5]\n  2. Never at night. [R-12 field acceptance] [by A-3]\n  3. It says so. [see below]\n  more: Nothing [R-12 9]\n  pins: R-12 1f0c9a2e, D-3 77ab01cd\n    idea.md 01234567\n  see: N-9\n";

    #[test]
    fn a_line_names_the_units_at_its_end() {
        let page = parse("d.md", ITEM).unwrap();
        let item = &page.items[0];
        let lines = lines_of(item);
        assert_eq!(lines.len(), 4, "{lines:?}");
        let of = |id: &str, n: &[usize]| Named {
            id: id.into(),
            which: Which::Numbers(n.iter().copied().collect()),
        };
        assert_eq!(lines[0].words, "A reminder goes out once.");
        assert_eq!(lines[0].named, [of("R-12", &[1, 2])]);
        assert_eq!(lines[1].words, "1. At 9 [or later], in their zone.");
        assert_eq!(lines[1].named, [of("R-12", &[3]), of("D-3", &[2, 4, 5])]);
        assert_eq!(lines[2].named[0].which, Which::Field("acceptance".into()));
        assert_eq!(lines[2].by, ["A-3"]);
        assert_eq!(lines[3].unread, ["see below"]);
        let pins = pins(item);
        assert_eq!(pins.len(), 3);
        assert_eq!(pins[2], ("idea.md".to_string(), "01234567".to_string()));
    }

    #[test]
    fn a_line_names_only_units_that_the_text_has() {
        let units = units(&old(json!({"a": "One. Two.", "b": "Three."})));
        let of = |inside: &str| named(inside).and_then(|n| n.numbers(&units));
        let set = |n: &[usize]| Some(n.iter().copied().collect::<BTreeSet<usize>>());
        assert_eq!(of("R-1 all"), set(&[1, 2, 3, 4]));
        assert_eq!(of("R-1 field a"), set(&[2, 3]));
        assert_eq!(of("R-1 4, 1-2"), set(&[1, 2, 4]));
        for bad in [
            "R-1",
            "R-1 5",
            "R-1 0",
            "R-1 3-2",
            "R-1 field c",
            "R-1 x",
            "R-1 1-",
            "R-1 1-999999999999",
        ] {
            assert_eq!(of(bad), None, "{bad}");
        }
    }
}

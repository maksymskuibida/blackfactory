//! The first of the two readings that a promise needs. Its reader does not see which units a line names: they get the words of
//! each line and all numbered units of the approved texts that the promise names, and write down which units each line
//! keeps. The engine holds that against the brackets. The promise fails when a unit that it names is kept by no line for this
//! reader, or when a line keeps no unit and the promise does not say that a part of it is new. A unit on another line than the
//! brackets say is shown to the second reader, who comes after this one.
//!
//! In the reader's file:
//!
//! ```text
//! - N-4 | units | One sentence on what was hard to place.
//!   mark: 0123456789ab
//!   line: 0 | D-12 1
//!   line: 1 | D-12 3-4; R-2 1
//!   line: 2 | none
//! ```

use super::check::says_new_in;
use super::coverage::ranges;
use super::pairs::Texts;
use super::readback::Read;
use super::units::{named, Named, PINS, SEE};
use crate::strings::{clean, t};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The kind of a verdict that gives units to lines, and the part of it that holds a line.
pub const KIND: &str = "units";
pub const LINE: &str = "line";

/// What a reader writes for a line that keeps no unit.
const NONE: &str = "none";

/// Units of approved texts: the old id and the number.
pub type Units = BTreeSet<(String, usize)>;

/// The units that a reader gave to a line. The sentence of the promise is line 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    pub line: usize,
    pub named: Vec<Named>,
}

/// What `1 | D-12 3-4; R-2 1` or `2 | none` gives.
pub fn given(text: &str) -> Option<Given> {
    let (line, units) = text.split_once('|')?;
    let units = units.trim();
    let of = match units == NONE {
        true => Some(Vec::new()),
        false => units.split(';').map(|x| named(x.trim())).collect(),
    };
    Some(Given {
        line: line.trim().parse().ok()?,
        named: of?,
    })
}

/// Whether an item is read this way: a promise that names units. One that is new has nothing to compare.
pub fn is_for(item: &Read) -> bool {
    item.promise && !item.units().is_empty()
}

/// The ids of the approved texts that the item names units of, in the order of the old run.
fn records(item: &Read) -> Vec<&str> {
    let named: BTreeSet<&str> = item.units().into_iter().map(|(id, _)| &**id).collect();
    let mut out: Vec<&str> = Vec::new();
    for s in &item.sources {
        if named.contains(s.id.as_str()) && !out.contains(&s.id.as_str()) {
            out.push(&s.id);
        }
    }
    out
}

/// The named parts of an item that say something of it and nothing of the units.
fn parts(item: &Read) -> impl Iterator<Item = &(String, String)> {
    let hidden = ["", PINS, SEE];
    let all = item.parts.iter();
    all.filter(move |(name, _)| !hidden.contains(&name.as_str()))
}

/// The item for a reader who is not to see its brackets.
pub fn text(item: &Read, texts: &Texts) -> String {
    let mut out = vec![
        t("oldrun.blind.item", &[("id", &item.id)]),
        t("oldrun.readback.mark", &[("mark", &item.mark)]),
    ];
    for (n, line) in item.conditions.iter().enumerate() {
        let of = [("n", &*n.to_string()), ("words", &line.words)];
        out.push(t("oldrun.blind.line", &of));
    }
    for (name, text) in parts(item) {
        let of = [
            ("by", "  "),
            ("name", name.as_str()),
            ("text", &clean(text)),
        ];
        out.push(t("oldrun.readback.part", &of));
    }
    for id in records(item) {
        out.push(t("oldrun.blind.record", &[("id", id)]));
        for u in texts.get(id).into_iter().flat_map(|old| &old.units) {
            let of = [
                ("n", &*u.n.to_string()),
                ("field", &u.field),
                ("text", &u.words()),
            ];
            out.push(t("oldrun.readback.unit", &of));
        }
    }
    out.join("\n")
}

/// The same for a program.
pub fn json(item: &Read, texts: &Texts) -> Value {
    let words: Vec<&String> = item.conditions.iter().map(|c| &c.words).collect();
    let records = records(item).into_iter();
    let records: BTreeMap<&str, _> = records
        .filter_map(|id| Some((id, &texts.get(id)?.units)))
        .collect();
    let parts: Vec<_> = parts(item).collect();
    json!({"id": item.id, "mark": item.mark, "lines": words, "parts": parts, "records": records})
}

/// The units for each line of the item, or what is wrong with the reader's lines.
fn read(item: &Read, texts: &Texts, given: &[Given]) -> Result<Vec<Units>, Vec<String>> {
    let id = item.id.as_str();
    let mut wrong = Vec::new();
    let mut out: BTreeMap<usize, Units> = BTreeMap::new();
    let there = records(item);
    for g in given {
        let line = g.line.to_string();
        if g.line >= item.conditions.len() || out.contains_key(&g.line) {
            let of = [("id", id), ("line", &*line)];
            wrong.push(t("oldrun.blind.no_line", &of));
            continue;
        }
        let of_line = out.entry(g.line).or_default();
        for named in &g.named {
            let old = texts.get(&named.id).filter(|_| there.contains(&&*named.id));
            match old.and_then(|old| named.numbers(&old.units)) {
                Some(n) => of_line.extend(n.into_iter().map(|n| (named.id.clone(), n))),
                None => {
                    let of = [("id", id), ("line", &*line), ("of", &named.id)];
                    wrong.push(t("oldrun.blind.no_unit", &of));
                }
            }
        }
    }
    let left = (0..item.conditions.len()).filter(|n| !out.contains_key(n));
    let left: Vec<String> = left.map(|n| n.to_string()).collect();
    if !left.is_empty() {
        let of = [("id", id), ("lines", &*left.join(", "))];
        wrong.push(t("oldrun.blind.unsaid", &of));
    }
    match wrong.is_empty() {
        true => Ok(out.into_values().collect()),
        false => Err(wrong),
    }
}

/// Units as a person reads them: `D-12 3-4; R-2 1`.
fn shown<'a>(units: impl Iterator<Item = &'a (String, usize)>) -> String {
    let mut by_id: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for (id, n) in units {
        by_id.entry(id).or_default().insert(*n);
    }
    let all = by_id.iter().map(|(id, n)| [id, &*ranges(n)].join(" "));
    all.collect::<Vec<_>>().join("; ")
}

/// What a reader gave to the lines, and what of it fails the promise, in sentences.
pub struct Compared {
    pub lines: Vec<Units>,
    pub faults: Vec<String>,
}

/// Hold what the reader gave against the brackets.
pub fn compare(item: &Read, texts: &Texts, given: &[Given]) -> Result<Compared, Vec<String>> {
    let lines = read(item, texts, given)?;
    let theirs: BTreeSet<&(String, usize)> = lines.iter().flatten().collect();
    let named = item.units();
    let mut faults = Vec::new();
    let lost = shown(named.difference(&theirs).copied());
    if !lost.is_empty() {
        faults.push(t("oldrun.blind.lost", &[("units", &lost)]));
    }
    let new = says_new_in(&item.parts);
    // A sentence that names no unit may only sum up the lines below it, and the second reader is told to compare that.
    let sums_up = |n: usize| n == 0 && item.conditions[0].units.is_empty();
    let bare = lines.iter().enumerate();
    let bare = bare.filter(|(n, l)| l.is_empty() && !new && !sums_up(*n));
    for (n, _) in bare {
        faults.push(t("oldrun.blind.bare", &[("line", &n.to_string())]));
    }
    Ok(Compared { lines, faults })
}

/// The lines for which the reader gave other units than the brackets name, in sentences for the second reader.
pub fn elsewhere(item: &Read, lines: &[Units]) -> Vec<String> {
    let none = || t("oldrun.blind.none", &[]);
    let say = |units: &Units| match units.is_empty() {
        true => none(),
        false => shown(units.iter()),
    };
    let both = item.conditions.iter().zip(lines).enumerate();
    let other = both.filter(|(_, (line, theirs))| line.units != **theirs);
    let told = other.map(|(n, (line, theirs))| {
        let (n, named, given) = (n.to_string(), say(&line.units), say(theirs));
        let of = [("line", &*n), ("named", &*named), ("given", &*given)];
        t("oldrun.blind.elsewhere", &of)
    });
    told.collect()
}

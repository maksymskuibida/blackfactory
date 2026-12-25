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
use super::plan_fields::is_of_plan;
use super::readback::Read;
use super::units::{named, Named, Unit, Which, PINS, SEE};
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

/// The units of these texts that the reader sees, by the id of the text. A field that only served the plan is left out, so that
/// nobody compares links with sentences. Where a line names a unit of one, the whole field is shown.
fn printed<'a>(item: &Read, texts: &'a Texts) -> BTreeMap<&'a str, Vec<&'a Unit>> {
    let named = item.units();
    let of = |id: &str| {
        let (id, old) = texts.get_key_value(id)?;
        let is_named = |u: &&Unit| named.contains(&(id.clone(), u.n));
        let fields: BTreeSet<&str> = old
            .units
            .iter()
            .filter(is_named)
            .map(|u| &*u.field)
            .collect();
        let shown = old.units.iter();
        let shown = shown.filter(|u| !is_of_plan(u) || fields.contains(&*u.field));
        Some((id.as_str(), shown.collect()))
    };
    records(item).into_iter().filter_map(of).collect()
}

/// The lines that stand over a promise without the units that other items name there: with each text split between a promise and an
/// item over it, they would say which units the promise does not name. A bracket can go on in the next line.
fn without_units(lines: &[String], texts: &Texts) -> Vec<String> {
    let hidden = |inside: &str| {
        // Only units, and only of the approved texts: whatever else a bracket says is shown.
        let mut words = inside.split_whitespace().peekable();
        let is_by = words.next_if_eq(&"by").is_some();
        let is_text = words.next().is_some_and(|id| texts.contains_key(id));
        let numbers = |w: &str| w.chars().all(|c| c.is_ascii_digit() || ",-".contains(c));
        let is_field = |w: &[&str]| w.len() == 2 && w[0] == "field" && !w[1].contains(':');
        let rest: Vec<&str> = words.collect();
        let is_units = rest.iter().all(|w| numbers(w)) || rest == ["all"] || is_field(&rest);
        is_text && if is_by { rest.is_empty() } else { is_units }
    };
    let is_part = |line: &&String| {
        let (name, rest) = line.split_once(':').unwrap_or_default();
        // An id has a number behind a dash, and a pin is a hash.
        let is_id = |w: &str| {
            let number = w.rsplit_once('-').map_or("", |(_, n)| n);
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
        };
        let is_pin = |w: &str| w.len() >= 6 && w.bytes().all(|b| b.is_ascii_hexdigit());
        let mut words = rest.split_whitespace().map(|w| w.trim_end_matches(','));
        [PINS, SEE].contains(&name) && words.all(|w| is_id(w) || is_pin(w) || texts.contains_key(w))
    };
    let all: Vec<&str> = lines
        .iter()
        .filter(|x| !is_part(x))
        .map(String::as_str)
        .collect();
    let all = all.join("\n");
    let (mut out, mut left) = (String::new(), all.as_str());
    while let Some((before, after)) = left.split_once('[') {
        out.push_str(before);
        left = match after.split_once(']').filter(|(inside, _)| hidden(inside)) {
            Some((_, rest)) => {
                out.truncate(out.trim_end_matches(' ').len());
                rest
            }
            None => {
                out.push('[');
                after
            }
        };
    }
    out.push_str(left);
    let lines = out.lines().filter(|x| !x.trim().is_empty());
    lines.map(str::to_string).collect()
}

/// The item for a reader who is not to see its brackets. `last` is the promise that was printed last.
pub fn text(item: &Read, last: Option<&Read>, texts: &Texts) -> String {
    let mut out = vec![
        t("oldrun.blind.item", &[("id", &item.id)]),
        t("oldrun.readback.mark", &[("mark", &item.mark)]),
    ];
    out.extend(item.told_kind());
    out.extend(item.told_above(last, &|lines| without_units(lines, texts)));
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
    out.extend(item.picks.iter().map(|p| p.words.clone()));
    let printed = printed(item, texts);
    for id in records(item) {
        let at = texts.get(id).map(|old| old.at.as_str());
        let at = at.filter(|at| !at.is_empty()).map(str::to_string);
        let at = at.unwrap_or_else(|| t("oldrun.readback.undated", &[]));
        out.push(t("oldrun.blind.record", &[("id", id), ("at", &at)]));
        for u in printed.get(id).into_iter().flatten() {
            let of = [
                ("n", &*u.n.to_string()),
                ("field", &u.field),
                ("text", &u.told()),
            ];
            out.push(t("oldrun.readback.unit", &of));
        }
    }
    out.join("\n")
}

/// The same for a program.
pub fn json(item: &Read, texts: &Texts) -> Value {
    let words: Vec<&String> = item.conditions.iter().map(|c| &c.words).collect();
    let records = printed(item, texts);
    let parts: Vec<_> = parts(item).collect();
    let picks: Vec<&String> = item.picks.iter().map(|p| &p.words).collect();
    json!({"id": item.id, "kind": item.kind, "mark": item.mark, "lines": words, "parts": parts, "above": without_units(&item.above, texts), "beside": without_units(&item.beside, texts), "picks": picks, "records": records})
}

/// The units for each line of the item, or what is wrong with the reader's lines.
fn read(item: &Read, texts: &Texts, given: &[Given]) -> Result<Vec<Units>, Vec<String>> {
    let id = item.id.as_str();
    let mut wrong = Vec::new();
    let mut out: BTreeMap<usize, Units> = BTreeMap::new();
    let printed = printed(item, texts);
    for g in given {
        let line = g.line.to_string();
        if g.line >= item.conditions.len() || out.contains_key(&g.line) {
            let of = [("id", id), ("line", &*line)];
            wrong.push(t("oldrun.blind.no_line", &of));
            continue;
        }
        let of_line = out.entry(g.line).or_default();
        for named in &g.named {
            let there: Option<BTreeSet<usize>> = printed
                .get(&*named.id)
                .map(|all| all.iter().map(|u| u.n).collect());
            let units = texts.get(&named.id).map(|old| old.units.as_slice());
            let numbers = named.numbers(units.unwrap_or_default());
            let numbers = numbers.zip(there).and_then(|(n, there)| match named.which {
                Which::All => Some(there),
                _ => n.is_subset(&there).then_some(n),
            });
            match numbers {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::page::parse;
    use crate::oldrun::facts::{Approved, Facts};
    use crate::oldrun::pairs::approved_texts;
    use crate::oldrun::readback::items;

    #[test]
    fn a_field_of_the_old_plan_is_shown_only_where_a_line_names_it() {
        let record =
            json!({"title": "T", "label": "high", "links": ["D-1", "D-2"], "text": "One."});
        let old = Approved {
            id: "R-1".into(),
            kind: "requirement".into(),
            record: Some(record),
            ..Approved::default()
        };
        let facts = Facts {
            approved: vec![old],
            ..Facts::default()
        };
        let texts = approved_texts(&facts);
        let of = |units: &str| {
            let page = format!("# D\n\n## P\n\n- N-1 | promise | One. {units}\n");
            items(&facts, &[parse("d.md", &page).unwrap()], &[]).remove(0)
        };
        let gives = |item: &Read, line: &str| compare(item, &texts, &[given(line).unwrap()]);
        // The units are: 1 title, 2 label, 3 and 4 links, 5 text.
        let plain = of("[R-1 1, 5]");
        let said = text(&plain, None, &texts);
        assert!(
            said.contains("[text] One.") && !said.contains("[links]") && !said.contains("[label]"),
            "{said}"
        );
        assert!(!json(&plain, &texts).to_string().contains("links"));
        assert_eq!(gives(&plain, "0 | R-1 all").unwrap().lines[0].len(), 2);
        assert!(
            gives(&plain, "0 | R-1 1-5").is_err(),
            "it names what was not shown"
        );
        // The whole field is shown, so that nobody sees which unit of it is named.
        let named = of("[R-1 1, 4-5]");
        let said = text(&named, None, &texts);
        assert!(
            said.matches("[links]").count() == 2 && !said.contains("[label]"),
            "{said}"
        );
        assert!(gives(&named, "0 | R-1 1, 4-5").unwrap().faults.is_empty());
        assert_eq!(gives(&named, "0 | R-1 1, 5").unwrap().faults.len(), 1);
    }

    #[test]
    fn a_unit_that_is_only_an_id_is_shown_with_the_title_of_its_record() {
        let old = |id: &str, record: Value| Approved {
            id: id.into(),
            title: record["title"].as_str().unwrap_or_default().into(),
            kind: "requirement".into(),
            record: Some(record),
            ..Approved::default()
        };
        let first = json!({"title": "T", "protects": "R-2", "text": "As R-2 says."});
        let facts = Facts {
            approved: vec![old("R-1", first), old("R-2", json!({"title": "The gift"}))],
            ..Facts::default()
        };
        let page = "# D\n\n## P\n\n- N-1 | promise | It keeps the gift safe. [R-1 all]\n";
        let item = items(&facts, &[parse("d.md", page).unwrap()], &[]).remove(0);
        let said = text(&item, None, &approved_texts(&facts));
        assert!(
            said.contains("[protects] R-2 (\"The gift\")") && said.contains("[text] As R-2 says."),
            "{said}"
        );
    }
}

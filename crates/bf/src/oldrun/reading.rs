//! The readings of a migration: what readers who did not write it said of each item against its sources.
//!
//! The check of a migration counts ids. Whether a promise still says what its sources say, somebody has to read, and
//! this module holds what they found: a verdict for each item, tied to the text of the item and of its sources. An
//! edit of either makes the item unread again. The lines lie in the log of the new intent, never in the old one.
//! This module is pure: it decides nothing about who may read ([`crate::cli`] asks the guard for the caller).

use super::blind;
use super::kept::Why;
use super::pairs::{is_contradiction, Texts, CONTRADICTION};
use super::readback::{Condition, Read, Source};
use super::sentences::says_anew;
use super::units::{named, Which};
use crate::flow::page::Page;
use crate::flowcmd::events::{CLEARED, DECISION_ADDED, FAILS, GATE_OPENED};
pub use crate::log::kinds::oldrun::{READING_ASKED as ASKED, READING_RECORDED as RECORDED};
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The field of a clearing that lets an item go which left the reading.
pub const GONE: &str = "gone";

/// How many characters a reader copies.
const MARK: usize = 12;

/// The part of a verdict that names the texts it is about.
pub const MARK_PART: &str = "mark";

/// The fingerprint of an item with everything its reading rests on: its own text, and the units and other sources it names.
/// No other item counts: the check wants every unit named somewhere, so a condition that one promise leaves out is not lost
/// in another. Neither does the part that points at other items, nor the pins, which only number the units.
pub fn fingerprint(item: &Read) -> String {
    let mut sources: Vec<Value> = item.sources.iter().map(lasting).collect();
    sources.sort_by_key(Value::to_string);
    let beside = [super::units::SEE, super::units::PINS];
    let parts = item.parts.iter();
    let own: Vec<_> = parts
        .filter(|(name, _)| !beside.contains(&name.as_str()))
        .collect();
    let all = json!({"id": item.id, "kind": item.kind, "sentence": item.sentence, "parts": own,
        "not_carried": item.not_carried, "sources": sources,
        "overruled": item.overruled, "messages": item.messages});
    crate::util::sha256_hex(all.to_string().as_bytes())
}

/// What of a source counts for the fingerprint: its text, and not which approval it came with. What the human picked
/// in an answer stands only in the question's record, which may be removed once everything is read, so an answer
/// counts here by the words and the time that the log holds, and by [`answers`] while its record is there.
fn lasting(s: &Source) -> Value {
    let record = match (s.approved.as_str(), &s.record) {
        ("answer", record) => json!({"at": s.at, "words": record.as_ref().map(|r| &r["words"])}),
        (_, record) => json!(record),
    };
    let title = if s.approved == "answer" { "" } else { &s.title };
    json!({"id": s.id, "kind": s.kind, "approved": s.approved, "title": title, "removed": s.removed,
        "record": record, "units": s.units})
}

/// The lines that nobody has to compare.
fn proven(item: &Read) -> BTreeSet<usize> {
    let lines = item.conditions.iter().enumerate();
    lines.filter(|(_, c)| c.proven).map(|(n, _)| n).collect()
}

/// The lines that a contradiction has a reader judge, and that would be proven without it.
fn disputed(item: &Read) -> BTreeSet<usize> {
    let of = |c: &Condition| c.kept && c.left == Some(Why::Disputed);
    let lines = item.conditions.iter().enumerate();
    lines.filter(|(_, c)| of(c)).map(|(n, _)| n).collect()
}

/// The hash of each answer among the sources as its question's record shows it, by the question. One whose record is
/// gone is left out: gone is not changed.
pub fn answers(item: &Read) -> BTreeMap<String, String> {
    let there = item
        .sources
        .iter()
        .filter(|s| s.approved == "answer" && !s.record_missing);
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for s in there {
        // An answer that was changed has a source for each time.
        let all = out.entry(s.id.clone()).or_default();
        *all = crate::util::sha256_hex(format!("{all}{}", json!(s.record)).as_bytes());
    }
    out
}

/// The hash of what stands over a promise in its file, and beside it. The lines themselves can be many, and would stand in the log with each verdict.
fn over(item: &Read) -> Option<String> {
    let lines = item.judged_above()?;
    // A verdict from before the lines beside a promise were read stands where there are none.
    let all = match item.beside.is_empty() {
        true => json!(lines),
        false => json!([lines, item.beside]),
    };
    Some(crate::util::sha256_hex(all.to_string().as_bytes()))
}

/// What the read-back prints for the texts of an item, and a verdict names: a hash of all that a reader sees, also of what the
/// reader without the brackets gave elsewhere. So nobody passes a promise from a read-back that did not show that yet.
pub fn mark(item: &Read) -> String {
    let picks: Vec<&String> = item.picks.iter().map(|p| &p.words).collect();
    let all = json!([
        fingerprint(item),
        answers(item),
        item.elsewhere,
        picks,
        over(item)
    ]);
    let hash = crate::util::sha256_hex(all.to_string().as_bytes());
    hash.chars().take(MARK).collect()
}

/// What was said of one item, in the order of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Passed,
    /// With the reader's sentence.
    Failed(String),
    /// The main session let the item stand although readers failed it: the id of its entry on the human's list, and
    /// the names of the readings it answers.
    Cleared(String, BTreeSet<String>),
}

/// One verdict, or the clearing of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub id: String,
    pub fp: String,
    /// The answers as their reader saw them ([`answers`]).
    pub answers: BTreeMap<String, String>,
    /// The name of the reading. Empty for a clearing.
    pub reading: String,
    /// The session or agent that read. Empty for a clearing.
    pub by: String,
    /// The units that the item named when it was read.
    pub units: BTreeSet<(String, usize)>,
    /// The reader gave the units to the lines without seeing which ones they name ([`blind`]).
    pub blind: bool,
    /// The units that such a reader gave to each line.
    pub lines: Vec<blind::Units>,
    /// The lines that the reader was told are proven, so that they compared the others.
    pub trusted: BTreeSet<usize>,
    /// The hash of what stood over the promise in its file ([`over`]). None for another item, and in a log from before that was read.
    pub above: Option<String>,
    pub what: What,
}

impl Verdict {
    /// Whether it was given with the same lines over the item as now, which can turn its own around.
    fn is_under(&self, item: &Read) -> bool {
        self.above.is_none() || self.above == over(item)
    }
}

/// The verdicts on the run in the lines of the new intent's log with what cleared them, oldest first. A clearing whose
/// entry the human asked to redo (`redo`) clears nothing any more, also once somebody called the entry redone: then the
/// item was mended, or it needs another clearing that the human sees.
pub fn verdicts(lines: &[Value], run: &str, redo: &BTreeSet<String>) -> Vec<Verdict> {
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let names = |v: &Value| -> BTreeSet<String> {
        let all = v.as_array().into_iter().flatten();
        all.filter_map(|x| x.as_str().map(str::to_string)).collect()
    };
    let hashes = |v: &Value| -> BTreeMap<String, String> {
        let all = v.as_object().into_iter().flatten();
        all.filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string())))
            .collect()
    };
    let mut out = Vec::new();
    for line in lines {
        if line["kind"] == RECORDED && line["run"] == run {
            for item in line["items"].as_array().into_iter().flatten() {
                out.push(Verdict {
                    id: text(item, "id"),
                    fp: text(item, "fp"),
                    answers: hashes(&item["answers"]),
                    reading: text(line, "reading"),
                    by: text(line, "by"),
                    units: serde_json::from_value(item["units"].clone()).unwrap_or_default(),
                    blind: item["blind"] == true,
                    lines: serde_json::from_value(item["lines"].clone()).unwrap_or_default(),
                    trusted: serde_json::from_value(item["trusted"].clone()).unwrap_or_default(),
                    above: item["above"].as_str().map(str::to_string),
                    what: match item["pass"] == true {
                        true => What::Passed,
                        false => What::Failed(text(item, "said")),
                    },
                });
            }
        }
        let cleared = &line[CLEARED];
        let taken_back = redo.contains(&text(line, "id"));
        if line["kind"] == DECISION_ADDED && cleared["run"] == run && !taken_back {
            out.push(Verdict {
                id: text(cleared, "id"),
                fp: text(cleared, "fp"),
                answers: BTreeMap::new(),
                reading: String::new(),
                by: String::new(),
                units: BTreeSet::new(),
                blind: false,
                lines: Vec::new(),
                trusted: BTreeSet::new(),
                above: None,
                what: What::Cleared(text(line, "id"), names(&cleared[FAILS])),
            });
        }
    }
    out
}

/// An item that somebody had to read once, and that is not among the items to read now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub id: String,
    /// The file and the line where it stands, for one that is still there and names nothing of the old run any more.
    pub place: Option<(String, usize)>,
    /// What readers said when they failed its last text, where nothing cleared that.
    pub said: String,
    /// It is the entry of a contradiction, which nobody reads and a gate has shown to the human.
    pub pair: bool,
}

/// The entries of contradictions in these files.
pub fn pairs_in(pages: &[Page]) -> BTreeSet<String> {
    let items = pages.iter().flat_map(|p| &p.items);
    let entries = items.filter(|i| is_contradiction(i));
    entries.map(|i| i.id.clone()).collect()
}

/// Where each item of the files stands, by its id.
pub fn places(pages: &[Page]) -> BTreeMap<String, (String, usize)> {
    let all = pages.iter().flat_map(|p| {
        let of = |i: &crate::flow::page::Item| (i.id.clone(), (p.file.clone(), i.line));
        p.items.iter().map(of)
    });
    all.collect()
}

/// The items that left the reading, in the order in which they came into it: each one that an ask counted or a reader
/// judged, and that is not among `items`. An edit can take an item out of what has to be read, also one that a reader
/// failed, so the check names each of them and why. The entry of a contradiction that a gate has shown is one of them when it is
/// not among `pairs`: the human may have answered it.
pub fn left(
    lines: &[Value],
    run: &str,
    verdicts: &[Verdict],
    items: &[Read],
    there: &BTreeMap<String, (String, usize)>,
    pairs: &BTreeSet<String>,
) -> Vec<Left> {
    let mut seen: BTreeSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
    seen.extend(pairs.iter().map(String::as_str));
    let gone = let_go(lines, run, verdicts);
    seen.extend(gone.iter().map(String::as_str));
    let mut out = Vec::new();
    for line in lines {
        for id in named_in(line, run) {
            if !seen.insert(id) {
                continue;
            }
            let of_item = || verdicts.iter().filter(|v| v.id == id);
            let last = of_item().rev().find(|v| !v.reading.is_empty());
            let of_text: Vec<&Verdict> = of_item()
                .filter(|v| {
                    last.is_some_and(|l| l.fp == v.fp && [&None, &l.above].contains(&&v.above))
                })
                .collect();
            let said: Vec<&str> = open_fails(&of_text).iter().map(|(_, said)| *said).collect();
            out.push(Left {
                id: id.to_string(),
                place: there.get(id).cloned(),
                said: said.join(" "),
                pair: line["kind"] == GATE_OPENED,
            });
        }
    }
    out
}

/// The ids that a line of an ask or of a reader of this run names, and the contradictions that a gate has shown.
fn named_in<'a>(line: &'a Value, run: &str) -> impl Iterator<Item = &'a str> {
    let ids = match line["kind"].as_str() {
        Some(ASKED) if line["run"] == run => line["ids"].as_array(),
        Some(RECORDED) if line["run"] == run => line["items"].as_array(),
        Some(GATE_OPENED) => line["also"].as_array(),
        _ => None,
    };
    let is_gate = line["kind"] == GATE_OPENED;
    let ids = ids.into_iter().flatten();
    let ids = ids.filter(move |x| !is_gate || x["kind"] == CONTRADICTION);
    ids.filter_map(|x| x.as_str().or_else(|| x["id"].as_str()))
}

/// The items that the main session let go, and that nobody had to read or judged since then. `verdicts` leaves out a clearing
/// that the human took back.
fn let_go(lines: &[Value], run: &str, verdicts: &[Verdict]) -> BTreeSet<String> {
    let stands = |entry: &str| {
        let mut all = verdicts.iter();
        all.any(|v| matches!(&v.what, What::Cleared(own, _) if own == entry))
    };
    let mut out = BTreeSet::new();
    for line in lines {
        let cleared = &line[CLEARED];
        named_in(line, run).for_each(|id| {
            out.remove(id);
        });
        if line["kind"] == DECISION_ADDED
            && cleared["run"] == run
            && cleared[GONE] == true
            && line["id"].as_str().is_some_and(stands)
        {
            out.extend(cleared["id"].as_str().map(str::to_string));
        }
    }
    out
}

/// The names of the readings that a clearing among these verdicts answers.
fn answered<'a>(of_text: &[&'a Verdict]) -> BTreeSet<&'a String> {
    let fails = of_text.iter().filter_map(|v| match &v.what {
        What::Cleared(_, fails) => Some(fails),
        _ => None,
    });
    fails.flatten().collect()
}

/// The fails among these verdicts on one text that no clearing answers: the name of the reading and what it said.
fn open_fails<'a>(of_text: &[&'a Verdict]) -> Vec<(&'a str, &'a str)> {
    let answered = answered(of_text);
    let open = of_text.iter().filter(|v| !answered.contains(&v.reading));
    open.filter_map(|v| match &v.what {
        What::Failed(said) => Some((v.reading.as_str(), said.as_str())),
        _ => None,
    })
    .collect()
}

/// How the readings of a migration stand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Readings {
    pub needed: usize,
    pub passed: usize,
    /// Each failed item with what its readers said.
    pub failed: Vec<(String, String)>,
    /// The names of the readings that failed each of those items and that nothing has cleared.
    pub fails: BTreeMap<String, Vec<String>>,
    pub unread: Vec<String>,
    /// Items that one reader passed and that still need the one who gives the words for each unit.
    pub once: Vec<String>,
    /// Those that still need the one who gives the units without seeing the brackets.
    pub blind: Vec<String>,
    /// Items whose "fail" the main session cleared, each with the entry on the human's list.
    pub cleared: Vec<(String, String)>,
    /// The items that had to be read once and have not to be now, and that the main session has not let go. They hold up the
    /// end of the move.
    pub left: Vec<Left>,
}

/// Who passed one text of an item: those who gave the words for each unit, and those who gave the units without seeing the
/// brackets.
#[derive(Default)]
struct Passes<'a> {
    words: BTreeSet<&'a str>,
    blind: BTreeSet<&'a str>,
}

impl<'a> Passes<'a> {
    /// A fail without the brackets that the main session cleared counts as that reading: the next reader would find the same,
    /// and the human sees the entry.
    fn of(of_text: &[&'a Verdict]) -> Passes<'a> {
        let answered = answered(of_text);
        let mut out = Passes::default();
        let counts = |v: &&&Verdict| match &v.what {
            What::Passed => true,
            What::Failed(_) => v.blind && answered.contains(&v.reading),
            What::Cleared(..) => false,
        };
        for v in of_text.iter().filter(counts) {
            match v.blind {
                true => out.blind.insert(&v.by),
                false => out.words.insert(&v.by),
            };
        }
        out
    }

    /// Whether two readers passed the text, each their own way. A promise that names no unit has nothing to give without
    /// the brackets, so there both read alike.
    fn both(&self, item: &Read) -> bool {
        match blind::is_for(item) {
            true => self.words.iter().any(|w| self.blind.iter().any(|b| b != w)),
            false => self.words.len() >= 2,
        }
    }
}

/// Whether two readers have to pass a promise as it is now. It needs two until two passed one text of it, and one for each later
/// text that names no unit which that text did not name: the first round finds what one reader overlooks, and a mend
/// changes little.
fn is_first_round(item: &Read, verdicts: &[Verdict]) -> bool {
    // Two readers who saw the promise under other headings did not read the same.
    let mut texts: BTreeMap<_, Vec<&Verdict>> = BTreeMap::new();
    let of_item = verdicts.iter().filter(|v| v.id == item.id);
    let (cleared, read): (Vec<&Verdict>, Vec<&Verdict>) =
        of_item.partition(|v| matches!(v.what, What::Cleared(..)));
    for v in read {
        texts.entry((&v.fp, &v.above)).or_default().push(v);
    }
    // A clearing names the readings it answers, and not what stood over the item.
    for ((fp, _), of_text) in &mut texts {
        of_text.extend(cleared.iter().filter(|v| v.fp == **fp));
    }
    let knew = |v: &Verdict| item.units().into_iter().all(|u| v.units.contains(u));
    let read = |of_text: &Vec<&Verdict>| {
        let knew = of_text.iter().any(|v| v.what == What::Passed && knew(v));
        knew && Passes::of(of_text).both(item)
    };
    item.promise && !texts.values().any(read)
}

/// Hold the verdicts against the items as they are now, and note on each item how it stands. Only what was said of the
/// present text counts. A "fail" stays until the text changes or the main session clears it: no "pass" of another
/// reader takes it away. A clearing answers the fails it names and no other, so one that came from another machine later
/// still stands. A cleared item still needs a reader who passed it, before or after.
pub fn stand(items: &mut [Read], verdicts: &[Verdict]) -> Readings {
    let mut out = Readings {
        needed: items.len(),
        ..Readings::default()
    };
    for item in items {
        let fp = fingerprint(item);
        let now = answers(item);
        let as_seen = |v: &Verdict| {
            let cleared = matches!(v.what, What::Cleared(..));
            // A contradiction that was entered after the reading is about lines that nobody compared.
            let is_whole = v.what != What::Passed || v.trusted.is_disjoint(&disputed(item));
            let same = now.iter().all(|(id, hash)| v.answers.get(id) == Some(hash));
            cleared || (is_whole && same && v.is_under(item))
        };
        let of_text: Vec<&Verdict> = verdicts
            .iter()
            .filter(|v| v.id == item.id && v.fp == fp && as_seen(v))
            .collect();
        for v in &of_text {
            if let What::Cleared(entry, _) = &v.what {
                out.cleared.push((item.id.clone(), entry.clone()));
            }
        }
        let passed = Passes::of(&of_text);
        let first_round = is_first_round(item, verdicts);
        let enough = match first_round {
            true => passed.both(item),
            false => !passed.words.is_empty(),
        };
        let given = of_text.iter().filter(|v| v.blind);
        item.elsewhere = given
            .flat_map(|v| blind::elsewhere(item, &v.lines))
            .collect();
        item.mark = mark(item);
        let mut fails = Vec::new();
        for (reading, said) in open_fails(&of_text) {
            fails.push(said);
            let of_item = out.fails.entry(item.id.clone()).or_default();
            of_item.push(reading.to_string());
        }
        let is_open = fails.is_empty() && !enough;
        // A promise without units is read alike by two, so one who sees the brackets is missing there in any case.
        item.waits = super::readback::Waits {
            blind: is_open && first_round && blind::is_for(item) && passed.blind.is_empty(),
            words: is_open && (passed.words.is_empty() || !blind::is_for(item)),
        };
        item.reading = if !fails.is_empty() {
            out.failed.push((item.id.clone(), fails.join(" ")));
            "failed"
        } else if enough {
            out.passed += 1;
            "passed"
        } else if !passed.words.is_empty() && blind::is_for(item) {
            out.blind.push(item.id.clone());
            "once"
        } else if !(passed.words.is_empty() && passed.blind.is_empty()) {
            out.once.push(item.id.clone());
            "once"
        } else {
            out.unread.push(item.id.clone());
            "unread"
        }
        .to_string();
    }
    out
}

impl Readings {
    pub fn complete(&self) -> bool {
        self.failed.is_empty() && self.unread.is_empty() && self.half_read() == 0
    }

    /// How many items one reader passed and wait for the other one.
    pub fn half_read(&self) -> usize {
        self.once.len() + self.blind.len()
    }

    pub fn json(&self) -> Value {
        let failed: Vec<&String> = self.failed.iter().map(|(id, _)| id).collect();
        let cleared = self.cleared.iter();
        let cleared: Vec<Value> = cleared
            .map(|(id, entry)| json!({"id": id, "entry": entry}))
            .collect();
        let left = self.left.iter().map(|x| {
            let place = x.place.as_ref();
            json!({"id": x.id, "file": place.map(|(file, _)| file), "line": place.map(|(_, line)| line),
                "failed": !x.said.is_empty()})
        });
        json!({"needed": self.needed, "passed": self.passed, "failed": failed, "unread": self.unread, "once": self.once, "blind": self.blind,
            "cleared": cleared, "left": left.collect::<Vec<_>>()})
    }

    /// The counts, as one line for a person.
    pub fn sum(&self) -> String {
        t(
            "oldrun.reading.sum",
            &[
                ("needed", &self.needed.to_string()),
                ("passed", &self.passed.to_string()),
                ("failed", &self.failed.len().to_string()),
                ("unread", &self.unread.len().to_string()),
            ],
        )
    }

    /// The counts and whose step is next, as lines for a person.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![self.sum()];
        for (id, said) in &self.failed {
            out.push(t("oldrun.reading.failed", &[("id", id), ("said", said)]));
        }
        if !self.unread.is_empty() {
            let ids = self.unread.join(", ");
            out.push(t("oldrun.reading.unread", &[("ids", &ids)]));
        }
        if !self.once.is_empty() {
            let ids = self.once.join(", ");
            out.push(t("oldrun.reading.once", &[("ids", &ids)]));
        }
        if !self.blind.is_empty() {
            let ids = self.blind.join(", ");
            out.push(t("oldrun.reading.blind", &[("ids", &ids)]));
        }
        for (id, entry) in &self.cleared {
            out.push(t("oldrun.reading.cleared", &[("id", id), ("entry", entry)]));
        }
        out.extend(self.left_lines());
        out
    }

    /// Which items left the reading, and why: a line for each that a reader had failed or that still stands in the
    /// files, and one for all that were deleted.
    pub fn left_lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut gone = Vec::new();
        for x in &self.left {
            if x.pair {
                out.push(t("oldrun.reading.left.pair", &[("id", &x.id)]));
                continue;
            }
            let why = match &x.place {
                Some((file, line)) => t(
                    "oldrun.reading.left.no_source",
                    &[("file", file), ("line", &line.to_string())],
                ),
                None if x.said.is_empty() => {
                    gone.push(x.id.as_str());
                    continue;
                }
                None => t("oldrun.reading.left.deleted", &[]),
            };
            let key = match x.said.is_empty() {
                true => "oldrun.reading.left.item",
                false => "oldrun.reading.left.failed",
            };
            out.push(t(key, &[("id", &x.id), ("why", &why), ("said", &x.said)]));
        }
        if !gone.is_empty() {
            out.push(t("oldrun.reading.left.gone", &[("ids", &gone.join(", "))]));
        }
        out
    }
}

/// Why the verdicts of a file cannot be taken: none of them is recorded then.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unfit {
    /// Ids that nobody has to read, or that are not there.
    pub unknown: Vec<String>,
    /// Ids whose verdict names no mark, or the mark of another text.
    pub other_text: Vec<String>,
    /// Ids that this reader read the other way before: two readers have to do that.
    pub other_way: Vec<String>,
    /// Ids of which this reader judged an earlier text: a later round wants a fresh one.
    pub read_before: Vec<String>,
    /// Promises that nobody has read without the brackets yet. That reader comes first, because the second one is shown what
    /// they gave to another line.
    pub too_early: Vec<String>,
    /// What is wrong with the words that a pass quotes, in words.
    pub words: Vec<String>,
}

/// One verdict as the reader's file has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub id: String,
    pub pass: bool,
    pub sentence: String,
    pub mark: String,
    /// For the units that the item names, the words of the item that keep them.
    pub keeps: Vec<Keeps>,
    /// The units that the reader gave to each line, when they read without the brackets.
    pub blind: Option<Vec<blind::Given>>,
}

/// The units that a verdict names in one line: `D-12 3 | words of the promise`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keeps {
    pub id: String,
    pub numbers: BTreeSet<usize>,
    pub words: String,
}

pub fn keeps(line: &str) -> Option<Keeps> {
    let (units, words) = line.split_once('|')?;
    // By numbers only, so that the reader goes through the units one by one.
    let named = named(units.trim())?;
    let Which::Numbers(numbers) = named.which else {
        return None;
    };
    Some(Keeps {
        id: named.id,
        numbers,
        words: words.trim().to_string(),
    })
}

/// What is wrong with the words that a pass gives for the units that a promise names: for each unit they are whole sentences
/// of a line that names it. A reader who compared by a script cannot say which words keep a unit.
fn wrong_words(item: &Read, said: &Said) -> Vec<String> {
    let id = item.id.as_str();
    // A line that is the approved words themselves keeps its units, and nobody has to say how.
    let others = item.conditions.iter().filter(|c| !c.proven);
    let mut left: BTreeSet<&(String, usize)> = others.flat_map(|c| &c.units).collect();
    let mut out = Vec::new();
    for k in &said.keeps {
        let of = |u: &(String, usize)| u.0 == k.id && k.numbers.contains(&u.1);
        let theirs: Vec<&(String, usize)> = item.units().into_iter().filter(|u| of(u)).collect();
        if theirs.len() < k.numbers.len() {
            let of = [("id", id), ("of", &k.id), ("words", &k.words)];
            out.push(t("oldrun.reading.words.foreign", &of));
            continue;
        }
        let there = |u: &(String, usize)| {
            let mut lines = item.conditions.iter().filter(|c| c.units.contains(u));
            lines.any(|c| says_anew(&c.words, &k.words))
        };
        for u in theirs {
            left.remove(u);
            if !there(u) {
                let unit = shown([u]);
                let of = [("id", id), ("unit", &unit), ("words", &k.words)];
                out.push(t("oldrun.reading.words.not_there", &of));
            }
        }
    }
    if !left.is_empty() {
        let of = [("id", id), ("units", &shown(left))];
        out.push(t("oldrun.reading.words.none", &of));
    }
    out
}

/// Units as a person reads them: `D-12 3, D-12 4`.
fn shown<'a>(units: impl IntoIterator<Item = &'a (String, usize)>) -> String {
    let all = units.into_iter().map(|(id, n)| format!("{id} {n}"));
    all.collect::<Vec<_>>().join(", ")
}

/// The `items` of the line that records these verdicts, or what is wrong with them.
pub fn recorded(
    items: &[Read],
    said: &[Said],
    texts: &Texts,
    by: &str,
    verdicts: &[Verdict],
) -> Result<Vec<Value>, Box<Unfit>> {
    let mut unfit = Unfit::default();
    let mut out = Vec::new();
    for v in said {
        let Some(item) = items.iter().find(|i| i.id == v.id) else {
            unfit.unknown.push(v.id.clone());
            continue;
        };
        if v.mark != item.mark {
            unfit.other_text.push(v.id.clone());
            continue;
        }
        let fp = fingerprint(item);
        if verdicts
            .iter()
            .any(|x| x.id == v.id && x.by == by && (x.fp != fp || !x.is_under(item)))
        {
            unfit.read_before.push(v.id.clone());
            continue;
        }
        let way = |x: &&Verdict| x.id == v.id && x.by == by && x.blind != v.blind.is_some();
        if verdicts.iter().any(|x| way(&x)) {
            unfit.other_way.push(v.id.clone());
            continue;
        }
        if let Some(given) = &v.blind {
            if !blind::is_for(item) {
                unfit.unknown.push(v.id.clone());
                continue;
            }
            match blind::compare(item, texts, given) {
                Err(wrong) => unfit.words.extend(wrong),
                Ok(compared) => {
                    let differs = compared.faults.join(" ");
                    let said = match differs.is_empty() {
                        true => v.sentence.clone(),
                        false => t(
                            "oldrun.blind.differs",
                            &[("what", &differs), ("said", &v.sentence)],
                        ),
                    };
                    out.push(
                        json!({"id": v.id, "pass": differs.is_empty(), "said": said, "fp": fp,
                        "answers": answers(item), "units": item.units(), "blind": true, "lines": compared.lines, "above": over(item)}),
                    );
                }
            }
            continue;
        }
        let blind_read = |x: &Verdict| x.id == v.id && x.fp == fp && x.blind && x.is_under(item);
        if v.pass
            && blind::is_for(item)
            && is_first_round(item, verdicts)
            && !verdicts.iter().any(blind_read)
        {
            unfit.too_early.push(v.id.clone());
            continue;
        }
        if v.pass && item.promise {
            unfit.words.extend(wrong_words(item, v));
        }
        let words: Vec<&str> = v.keeps.iter().map(|k| k.words.as_str()).collect();
        out.push(
            json!({"id": v.id, "pass": v.pass, "said": v.sentence, "fp": fp,
            "answers": answers(item), "units": item.units(), "words": words, "trusted": proven(item), "above": over(item)}),
        );
    }
    match unfit == Unfit::default() {
        true => Ok(out),
        false => Err(Box::new(unfit)),
    }
}

/// The items of each part that the last ask gave out: for the readers who do not see the brackets, or for the others. Nothing
/// when nobody asked. They stay as they are until the next ask, whatever is recorded or edited meanwhile.
pub fn parts_asked(lines: &[Value], run: &str, blind: bool) -> Option<Vec<Vec<String>>> {
    let mut asked = lines.iter().rev();
    let last = asked.find(|l| l["kind"] == ASKED && l["run"] == run)?;
    let parts = &last[parts_field(blind)];
    serde_json::from_value(parts.clone()).ok()
}

/// The field of an ask that holds its parts.
pub fn parts_field(blind: bool) -> &'static str {
    match blind {
        true => "blind_parts",
        false => "parts",
    }
}

/// Everybody who asked for a reading of the run.
pub fn askers<'a>(lines: &'a [Value], run: &str) -> BTreeSet<&'a str> {
    let asked = lines
        .iter()
        .filter(|l| l["kind"] == ASKED && l["run"] == run);
    asked.filter_map(|l| l["asker"].as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, sentence: &str, source: &str) -> Read {
        let mut item = Read {
            file: "design.md".into(),
            line: 1,
            id: id.into(),
            kind: "answer".into(),
            sentence: sentence.into(),
            parts: vec![("from".into(), "R-1".into())],
            promise: false,
            not_carried: false,
            mark: String::new(),
            reading: String::new(),
            sources_count: 1,
            sources: vec![Source {
                id: "R-1".into(),
                kind: "requirement".into(),
                title: "One".into(),
                approved: "human".into(),
                by: "gate:g1".into(),
                seq: 3,
                at: "2026-12-01".into(),
                removed: false,
                record_missing: false,
                record: Some(json!({"text": source})),
                units: Vec::new(),
                beside: Vec::new(),
            }],
            overruled: Vec::new(),
            picks: Vec::new(),
            above: Vec::new(),
            beside: Vec::new(),
            elsewhere: Vec::new(),
            messages: Vec::new(),
            waits: Default::default(),
            conditions: Vec::new(),
        };
        item.mark = mark(&item);
        item
    }

    fn line(item: &Read, pass: bool) -> Value {
        let said = Said {
            id: item.id.clone(),
            pass,
            sentence: "Seen.".into(),
            mark: item.mark.clone(),
            keeps: Vec::new(),
            blind: None,
        };
        let items = recorded(
            std::slice::from_ref(item),
            &[said],
            &Texts::new(),
            "s/1",
            &[],
        )
        .unwrap();
        json!({"kind": RECORDED, "run": "a/b", "reading": if pass { "p" } else { "f" }, "by": "s/1", "items": items})
    }

    fn reading(item: &Read, lines: &[Value]) -> String {
        let mut items = [item.clone()];
        stand(&mut items, &verdicts(lines, "a/b", &BTreeSet::new()));
        items[0].reading.clone()
    }

    #[test]
    fn a_verdict_counts_for_the_text_it_was_given_on_and_a_fail_stays_until_it_is_cleared() {
        let one = item("N-1", "One.", "never at night");
        assert_eq!(reading(&one, &[]), "unread");
        let (failed, passed) = (line(&one, false), line(&one, true));
        assert_eq!(reading(&one, std::slice::from_ref(&passed)), "passed");
        assert_eq!(reading(&one, &[passed.clone(), failed.clone()]), "failed");
        // Another reader's pass does not take a fail away, and a clearing does, but it passes nothing.
        assert_eq!(reading(&one, &[failed.clone(), passed.clone()]), "failed");
        let cleared = |fp: &str| json!({"kind": DECISION_ADDED, "id": "D-4", CLEARED: {"run": "a/b", "id": "N-1", "fp": fp, FAILS: ["f"]}});
        let clear = cleared(&fingerprint(&one));
        assert_eq!(reading(&one, &[failed.clone(), clear.clone()]), "unread");
        for lines in [
            [failed.clone(), clear.clone(), passed.clone()],
            [passed.clone(), failed.clone(), clear.clone()],
        ] {
            let stood = stand(
                &mut [one.clone()],
                &verdicts(&lines, "a/b", &BTreeSet::new()),
            );
            assert!(stood.complete(), "{stood:?}");
            assert_eq!(stood.cleared, [("N-1".to_string(), "D-4".to_string())]);
        }
        // The human asks to redo the entry, and the fail counts again.
        let lines = [failed.clone(), clear.clone(), passed.clone()];
        let redo = BTreeSet::from(["D-4".to_string()]);
        let stood = stand(&mut [one.clone()], &verdicts(&lines, "a/b", &redo));
        assert!(
            stood.failed.len() == 1 && stood.cleared.is_empty(),
            "{stood:?}"
        );
        // A clearing answers the fails it names, wherever a sync puts them, and no other. One of another text clears
        // nothing.
        assert_eq!(
            reading(&one, &[passed.clone(), clear.clone(), failed.clone()]),
            "passed"
        );
        let mut another = failed.clone();
        another["reading"] = json!("g");
        assert_eq!(reading(&one, &[passed.clone(), another, clear]), "failed");
        assert_eq!(reading(&one, &[failed, cleared("other")]), "failed");
        // Another text of the item or of its source, and another run.
        for other in [
            item("N-1", "Two.", "never at night"),
            item("N-1", "One.", "at night"),
        ] {
            assert_eq!(reading(&other, std::slice::from_ref(&passed)), "unread");
        }
        assert!(verdicts(&[passed], "a/c", &BTreeSet::new()).is_empty());
    }

    #[test]
    fn an_item_that_leaves_the_reading_is_named_with_why_and_what_a_reader_said_last() {
        let ids = ["N-1", "N-2", "N-3", "N-4", "N-5"];
        let all = ids.map(|id| item(id, "One.", "never at night"));
        let asked = json!({"kind": ASKED, "run": "a/b", "ids": ids});
        let other = json!({"kind": ASKED, "run": "a/c", "ids": ["N-9"]});
        // N-2 was failed, N-3 failed and mended, N-4 failed and cleared. N-6 was read, and no ask names it.
        let mended = item("N-3", "Two.", "never at night");
        let late = item("N-6", "One.", "never at night");
        let clear = json!({"kind": DECISION_ADDED, "id": "D-4",
            CLEARED: {"run": "a/b", "id": "N-4", "fp": fingerprint(&all[3]), FAILS: ["f"]}});
        let lines = [
            asked,
            other,
            line(&all[1], false),
            line(&all[2], false),
            line(&mended, true),
            line(&all[3], false),
            clear,
            line(&late, false),
        ];
        let verdicts = verdicts(&lines, "a/b", &BTreeSet::new());
        let now = [all[0].clone()];
        let there = BTreeMap::from([("N-2".to_string(), ("ledger.md".to_string(), 7))]);
        let left = left(&lines, "a/b", &verdicts, &now, &there, &BTreeSet::new());
        let of = |id: &str, place: Option<(&str, usize)>, said: &str| Left {
            id: id.into(),
            place: place.map(|(file, line)| (file.into(), line)),
            said: said.into(),
            pair: false,
        };
        let expected = [
            of("N-2", Some(("ledger.md", 7)), "Seen."),
            of("N-3", None, ""),
            of("N-4", None, ""),
            of("N-5", None, ""),
            of("N-6", None, "Seen."),
        ];
        assert_eq!(left, expected);
        let readings = Readings {
            left,
            ..Readings::default()
        };
        let said = readings.lines();
        assert_eq!(said.len(), 4, "{said:?}");
        assert!(
            said[1].contains("N-2")
                && said[1].contains("ledger.md, line 7")
                && said[1].contains("Seen.")
        );
        assert!(
            said[2].contains("N-6") && said[2].contains("Seen."),
            "{said:?}"
        );
        assert!(said[3].contains("N-3, N-4, N-5"), "{said:?}");
    }

    #[test]
    fn an_approval_that_changed_no_text_leaves_a_reading_as_it_was() {
        let one = item("N-1", "One.", "never at night");
        let mut again = one.clone();
        again.sources[0].by = "amend:A-9".into();
        again.sources[0].seq = 90;
        again.sources[0].at = "2026-12-09".into();
        assert_eq!(fingerprint(&one), fingerprint(&again));
    }

    #[test]
    fn an_answer_stays_read_when_the_record_of_its_question_is_removed() {
        let mut there = item("L-1", "Three.", "");
        let source = &mut there.sources[0];
        source.approved = "answer".into();
        source.title = "How many?".into();
        source.record = Some(json!({"question": "How many?", "chosen": ["Three"], "words": "b"}));
        let mut gone = there.clone();
        gone.sources[0].title = String::new();
        gone.sources[0].record_missing = true;
        gone.sources[0].record = Some(json!({"words": "b"}));
        assert_eq!(fingerprint(&there), fingerprint(&gone));
        // A record that says something else is not gone: the answer has to be read again.
        let mut changed = there.clone();
        changed.sources[0].record =
            Some(json!({"question": "How many?", "chosen": ["Two"], "words": "b"}));
        assert_ne!(mark(&there), mark(&changed));
        there.mark = mark(&there);
        let lines = [line(&there, true)];
        for (now, reads) in [(&there, "passed"), (&gone, "passed"), (&changed, "unread")] {
            assert_eq!(reading(now, &lines), reads);
        }
        // Read while the record was gone, and it is there again.
        gone.mark = mark(&gone);
        assert_eq!(reading(&there, &[line(&gone, true)]), "unread");
        gone.sources[0].record = Some(json!({"words": "c"}));
        assert_ne!(fingerprint(&there), fingerprint(&gone));
    }

    #[test]
    fn a_verdict_on_another_text_or_on_no_item_is_not_taken() {
        let one = item("N-1", "One.", "never at night");
        let said = |id: &str, mark: &str| Said {
            id: id.into(),
            pass: true,
            sentence: "Seen.".into(),
            mark: mark.into(),
            keeps: Vec::new(),
            blind: None,
        };
        let all = [
            said("N-1", ""),
            said("N-9", &one.mark),
            said("N-1", &one.mark),
        ];
        let unfit = recorded(&[one], &all, &Texts::new(), "s/1", &[]).unwrap_err();
        assert_eq!(
            (unfit.unknown, unfit.other_text),
            (vec!["N-9".to_string()], vec!["N-1".to_string()])
        );
    }

    /// A promise with two conditions on units of their own.
    fn promise(sentence: &str) -> Read {
        let mut item = item("N-1", sentence, "never at night");
        item.promise = true;
        let line = |words: &str, units: &[usize]| Condition {
            words: words.into(),
            units: units.iter().map(|n| ("R-1".to_string(), *n)).collect(),
            ..Condition::default()
        };
        item.conditions = vec![
            line(sentence, &[]),
            line("1. It is sent at nine. Once.", &[1, 2]),
            line("2. Never at night.", &[3]),
        ];
        item.mark = mark(&item);
        item
    }

    fn passes(item: &Read, keeps: &[&str]) -> Said {
        Said {
            id: item.id.clone(),
            pass: true,
            sentence: "Seen.".into(),
            mark: item.mark.clone(),
            keeps: keeps.iter().map(|l| super::keeps(l).unwrap()).collect(),
            blind: None,
        }
    }

    const KEEPS: [&str; 2] = ["R-1 1-2 | It is sent at nine.", "R-1 3 | Never at night."];

    /// What the reader without the brackets left behind who came first.
    fn after_blind(item: &Read) -> Vec<Verdict> {
        vec![Verdict {
            id: item.id.clone(),
            fp: fingerprint(item),
            answers: BTreeMap::new(),
            reading: "0".into(),
            by: "s/0".into(),
            units: BTreeSet::new(),
            blind: true,
            lines: Vec::new(),
            trusted: BTreeSet::new(),
            above: None,
            what: What::Passed,
        }]
    }

    /// The line of a reader who passes the promise.
    fn passed_by(item: &Read, by: &str) -> Value {
        let items = recorded(
            std::slice::from_ref(item),
            &[passes(item, &KEEPS)],
            &Texts::new(),
            by,
            &after_blind(item),
        )
        .unwrap();
        json!({"kind": RECORDED, "run": "a/b", "reading": by, "by": by, "items": items})
    }

    /// The approved text that the promise names, with one unit that it does not name.
    fn texts() -> Texts {
        let unit = |n: usize| super::super::units::Unit {
            n,
            field: "text".into(),
            under: Default::default(),
            text: format!("Unit {n}."),
            names: Vec::new(),
            numbered: false,
        };
        let old = super::super::pairs::Old {
            units: (1..=4).map(unit).collect(),
            ..Default::default()
        };
        Texts::from([("R-1".to_string(), old)])
    }

    fn gives(item: &Read, lines: &[&str]) -> Said {
        Said {
            pass: false,
            blind: Some(lines.iter().map(|l| blind::given(l).unwrap()).collect()),
            ..passes(item, &[])
        }
    }

    const GIVEN: [&str; 3] = ["0 | none", "1 | R-1 1-2", "2 | R-1 3"];

    /// The line of a reader who gives units to the lines of the promise.
    fn given_by(item: &Read, by: &str, lines: &[&str]) -> Value {
        let said = [gives(item, lines)];
        let items = recorded(std::slice::from_ref(item), &said, &texts(), by, &[]).unwrap();
        json!({"kind": RECORDED, "run": "a/b", "reading": by, "by": by, "items": items})
    }

    #[test]
    fn another_heading_makes_a_promise_unread_and_two_readings_under_two_headings_are_not_both_ways(
    ) {
        let mut old = promise("One.");
        old.above = vec!["## Promises".to_string()];
        let mut new = old.clone();
        new.above = vec![
            "# What we decided against".to_string(),
            "## Promises".to_string(),
        ];
        new.mark = mark(&new);
        let (words, blind) = (passed_by(&old, "s/a"), given_by(&old, "s/b", &GIVEN));
        let both = [blind.clone(), words];
        assert_eq!(
            (reading(&old, &both), reading(&new, &both)),
            ("passed".into(), "unread".into())
        );
        // After both ways one reader is enough, as after an edit, and one who read it under the other heading is refused.
        let later = [both.to_vec(), vec![passed_by(&new, "s/c")]].concat();
        assert_eq!(reading(&new, &later), "passed");
        let all = verdicts(&both, "a/b", &BTreeSet::new());
        let again = recorded(
            std::slice::from_ref(&new),
            &[gives(&new, &GIVEN)],
            &texts(),
            "s/b",
            &all,
        );
        assert_eq!(again.unwrap_err().read_before, ["N-1"]);
        assert_ne!(reading(&new, &[blind, passed_by(&new, "s/c")]), "passed");
        // A fail without the brackets that was cleared counts as that reading, so one reader is enough for the next text.
        let fail = given_by(&old, "s/b", &["0 | none", "1 | none", "2 | none"]);
        assert_eq!(fail["items"][0]["pass"], false);
        let clear = json!({"kind": DECISION_ADDED, "id": "D-4", CLEARED: {"run": "a/b", "id": "N-1", "fp": fingerprint(&old), FAILS: ["s/b"]}});
        let mended = [fail, clear, passed_by(&old, "s/a"), passed_by(&new, "s/c")];
        assert_eq!(reading(&new, &mended), "passed");
        // A verdict of a log from before headings were read stands.
        let mut before = both.clone();
        for line in &mut before {
            line["items"][0].as_object_mut().unwrap().remove("above");
        }
        assert_eq!(reading(&new, &before), "passed");
    }

    #[test]
    fn a_promise_is_read_in_two_ways_first_and_in_one_way_for_each_later_text() {
        let (one, two) = (promise("One."), promise("Two."));
        let (a, b) = (passed_by(&one, "s/a"), given_by(&one, "s/b", &GIVEN));
        let stood = |lines: &[Value]| {
            let all = verdicts(lines, "a/b", &BTreeSet::new());
            stand(&mut [one.clone()], &all)
        };
        let half = stood(std::slice::from_ref(&a));
        assert!(!half.complete() && half.blind == ["N-1"], "{half:?}");
        assert!(half.lines()[1].contains("--blind") && half.lines()[1].contains("N-1"));
        let half = stood(std::slice::from_ref(&b));
        assert!(!half.complete() && half.once == ["N-1"], "{half:?}");
        // Two who read the same way are not enough, and neither is one who read both ways.
        let same = [passed_by(&one, "s/c"), given_by(&one, "s/a", &GIVEN)];
        for second in same {
            assert_eq!(reading(&one, &[a.clone(), second]), "once");
        }
        assert_eq!(reading(&one, &[a.clone(), b.clone()]), "passed");
        // The mended text: one reader is enough only after two passed an earlier one.
        assert_eq!(reading(&two, &[a.clone(), b.clone()]), "unread");
        let c = passed_by(&two, "s/c");
        assert_eq!(reading(&two, &[a.clone(), b.clone(), c.clone()]), "passed");
        let blind = given_by(&two, "s/c", &GIVEN);
        assert_eq!(reading(&two, &[a.clone(), b.clone(), blind]), "once");
        assert_eq!(reading(&two, &[a.clone(), c.clone()]), "once");
        let (fail_a, fail_b) = (line(&one, false), line(&one, false));
        assert_eq!(reading(&two, &[fail_a, fail_b, c]), "once");
        // The one who reads without the brackets comes first, and the next one is shown what they gave elsewhere.
        let all = [passes(&one, &KEEPS)];
        let early = recorded(std::slice::from_ref(&one), &all, &texts(), "s/c", &[]);
        assert_eq!(early.unwrap_err().too_early, ["N-1"]);
        let moved = given_by(&one, "s/b", &[GIVEN[0], "1 | R-1 1-3", GIVEN[2]]);
        let mut shown = [one.clone()];
        stand(&mut shown, &verdicts(&[moved], "a/b", &BTreeSet::new()));
        assert_eq!(shown[0].elsewhere.len(), 1);
        assert!(shown[0].elsewhere[0].contains("line 1: its brackets name R-1 1-2, and"));
        // A read-back from before that does not count.
        assert_ne!(shown[0].mark, one.mark);
        let unfit = recorded(
            &shown,
            &[passes(&one, &KEEPS)],
            &texts(),
            "s/c",
            &after_blind(&one),
        );
        assert_eq!(unfit.unwrap_err().other_text, ["N-1"]);
        // A unit that the earlier text did not name is new, and needs two again.
        let mut wider = promise("Two.");
        wider.conditions[2].units.insert(("R-1".into(), 4));
        let mut said = passes(&wider, &KEEPS);
        said.keeps
            .push(super::keeps("R-1 4 | Never at night.").unwrap());
        let items = recorded(
            &[wider.clone()],
            &[said],
            &texts(),
            "s/c",
            &after_blind(&wider),
        )
        .unwrap();
        let c =
            json!({"kind": RECORDED, "run": "a/b", "reading": "c", "by": "s/c", "items": items});
        assert_eq!(reading(&wider, &[a.clone(), b, c]), "once");
        // A promise that names no unit has nothing to give without the brackets.
        let mut new = promise("Three.");
        new.conditions.truncate(1);
        let of_new = |by: &str| {
            let mut v = passed_by(&one, by);
            v["items"][0]["fp"] = json!(fingerprint(&new));
            v["items"][0]["units"] = json!([]);
            v
        };
        assert_eq!(reading(&new, &[of_new("s/a")]), "once");
        assert_eq!(reading(&new, &[of_new("s/a"), of_new("s/b")]), "passed");
        let given = [gives(&new, &["0 | none"])];
        let unfit = recorded(&[new], &given, &texts(), "s/a", &[]).unwrap_err();
        assert_eq!(unfit.unknown, ["N-1"]);
        // Nobody reads one item in both ways.
        let before = verdicts(std::slice::from_ref(&a), "a/b", &BTreeSet::new());
        let given = [gives(&one, &GIVEN)];
        let unfit = recorded(&[one], &given, &texts(), "s/a", &before).unwrap_err();
        assert_eq!(unfit.other_way, ["N-1"]);
        // Whoever read the earlier text is no fresh reader.
        let before = verdicts(&[a], "a/b", &BTreeSet::new());
        let unfit = recorded(
            std::slice::from_ref(&two),
            &[passes(&two, &KEEPS)],
            &texts(),
            "s/a",
            &before,
        )
        .unwrap_err();
        assert_eq!(unfit.read_before, ["N-1"]);
        assert!(recorded(
            std::slice::from_ref(&two),
            &[passes(&two, &KEEPS)],
            &texts(),
            "s/c",
            &after_blind(&two)
        )
        .is_ok());
    }

    #[test]
    fn units_given_without_the_brackets_fail_the_promise_where_they_differ() {
        let one = promise("The letter goes out.");
        let said = |lines: &[&str]| {
            let given = [gives(&one, lines)];
            match recorded(std::slice::from_ref(&one), &given, &texts(), "s/b", &[]) {
                Ok(items) => (items[0]["pass"] == true, items[0]["said"].to_string()),
                Err(unfit) => (false, unfit.words.join(" ")),
            }
        };
        assert_eq!(said(&GIVEN), (true, "\"Seen.\"".to_string()));
        for (lines, says) in [
            // Given to no line, and a line that keeps nothing.
            (
                [GIVEN[0], GIVEN[1], "2 | none"],
                &["differs", "names R-1 3,", "Line 2 keeps none", "Seen."][..],
            ),
            (
                [GIVEN[0], "1 | R-1 1-3", "2 | none"],
                &["Line 2 keeps none"],
            ),
            // Lines that cannot be compared are not recorded.
            (
                [GIVEN[0], GIVEN[1], GIVEN[1]],
                &[
                    "line 1 is not there, or is given twice",
                    "nothing is said of line 2",
                ],
            ),
            ([GIVEN[0], GIVEN[1], "3 | R-1 3"], &["line 3 is not there"]),
            ([GIVEN[0], GIVEN[1], "2 | R-1 5"], &["does not print"]),
            ([GIVEN[0], GIVEN[1], "2 | R-2 1"], &["units of R-2"]),
        ] {
            let (passed, what) = said(&lines);
            assert!(
                !passed && says.iter().all(|x| what.contains(x)),
                "{lines:?}: {what}"
            );
        }
        assert!(blind::given("1 | nothing").is_none() && blind::given("R-1 3").is_none());
        // A unit on another line, one more on it, and a sentence that is given one, are for the second reader.
        for lines in [
            ["0 | R-1 3", GIVEN[1], "2 | R-1 3-4"],
            [GIVEN[0], "1 | R-1 2-3", "2 | R-1 1"],
        ] {
            assert!(said(&lines).0, "{lines:?}");
        }
        // The reader does not see what the brackets name.
        let shown = blind::text(&one, None, &texts());
        assert!(
            shown.contains("line 2: 2. Never at night.") && shown.contains("4 [text] Unit 4."),
            "{shown}"
        );
        assert!(!shown.contains("[R-1"), "{shown}");
    }

    #[test]
    fn a_pass_says_for_each_unit_which_whole_sentence_of_its_condition_keeps_it() {
        let one = promise("The letter goes out.");
        let wrong = |keeps: &[&str]| {
            let all = recorded(
                std::slice::from_ref(&one),
                &[passes(&one, keeps)],
                &texts(),
                "s/a",
                &after_blind(&one),
            );
            all.map_or_else(|unfit| unfit.words.join(" "), |_| String::new())
        };
        assert_eq!(wrong(&KEEPS), "");
        assert_eq!(
            wrong(&["R-1 1 | It is sent at nine.", "R-1 2 | Once.", KEEPS[1]]),
            ""
        );
        for (keeps, says) in [
            (&KEEPS[..1], "no words are given for R-1 3"),
            (&["R-1 1-2 | It is sent at ten.", KEEPS[1]], "for R-1 1"),
            // A piece of a sentence, the words of another condition or of the sentence of the item.
            (&[KEEPS[0], "R-1 3 | at night."], "for R-1 3"),
            (&["R-1 1-3 | It is sent at nine."], "for R-1 3"),
            (&["R-1 1-3 | The letter goes out."], "for R-1 1"),
            (&[KEEPS[0], "R-1 3 | Once. Never at night."], "for R-1 3"),
            (
                &[KEEPS[0], KEEPS[1], "R-2 1 | Never at night."],
                "does not name",
            ),
            (&["R-1 1-4 | Never at night."], "does not name"),
        ] {
            assert!(
                wrong(keeps).contains(says),
                "{keeps:?} {says}: {}",
                wrong(keeps)
            );
        }
        // A line that is the approved words themselves needs none.
        let mut kept = one.clone();
        kept.conditions[2].proven = true;
        let said = [passes(&kept, &KEEPS[..1])];
        assert!(recorded(&[kept], &said, &texts(), "s/a", &after_blind(&one)).is_ok());
        // What the reader did not compare counts no more once a contradiction is about it.
        let mut kept = one.clone();
        kept.conditions[2].kept = true;
        kept.conditions[2].proven = true;
        let read = |keeps: &[&str], item: &Read| {
            let said = [passes(item, keeps)];
            let items = recorded(
                std::slice::from_ref(item),
                &said,
                &texts(),
                "s/a",
                &after_blind(item),
            )
            .unwrap();
            let line = json!({"kind": RECORDED, "run": "a/b", "reading": "a", "by": "s/a", "items": items});
            [given_by(item, "s/b", &GIVEN), line]
        };
        let (short, mut disputed) = (read(&KEEPS[..1], &kept), kept.clone());
        assert_eq!(reading(&kept, &short), "passed");
        disputed.conditions[2].proven = false;
        disputed.conditions[2].left = Some(Why::Disputed);
        assert_ne!(reading(&disputed, &short), "passed");
        let whole = read(&KEEPS, &disputed);
        assert_eq!(reading(&disputed, &whole), "passed");
        // Also when another line of the same promise was proven then, and one after the other is disputed.
        let mut mixed = disputed.clone();
        (mixed.conditions[1].kept, mixed.conditions[1].proven) = (true, true);
        let of_mixed = read(&KEEPS[1..], &mixed);
        assert_eq!(reading(&mixed, &of_mixed), "passed");
        mixed.conditions[1].proven = false;
        mixed.conditions[1].left = Some(Why::Disputed);
        assert_ne!(reading(&mixed, &of_mixed), "passed");
        // And a contradiction that is gone makes nothing unread.
        assert_eq!(reading(&kept, &whole), "passed");
        // When a rewritten line names the same unit too, that one needs its words.
        let mut both = one.clone();
        both.conditions[2].proven = true;
        both.conditions[1].units.insert(("R-1".into(), 3));
        let said = [passes(&both, &KEEPS[..1])];
        let unfit = recorded(&[both.clone()], &said, &texts(), "s/a", &after_blind(&both));
        assert!(unfit.unwrap_err().words[0].contains("R-1 3"));
        // A fail needs no words, and a line that names no unit is none.
        let fail = Said {
            pass: false,
            ..passes(&one, &[])
        };
        assert!(recorded(std::slice::from_ref(&one), &[fail], &texts(), "s/a", &[]).is_ok());
        assert!(super::keeps("R-1 | words of it").is_none() && super::keeps("R-1 1").is_none());
        assert!(super::keeps("R-1 all | Once.").is_none());
    }

    #[test]
    fn an_item_that_was_let_go_counts_again_when_it_came_back_and_left_once_more() {
        let asked = json!({"kind": ASKED, "run": "a/b", "ids": ["N-1"]});
        let gone = json!({"kind": DECISION_ADDED, "id": "D-1", CLEARED: {"run": "a/b", "id": "N-1", GONE: true}});
        let missing = |lines: &[Value], redo: &[&str]| {
            let redo = redo.iter().map(|x| x.to_string()).collect();
            let all = verdicts(lines, "a/b", &redo);
            left(lines, "a/b", &all, &[], &BTreeMap::new(), &BTreeSet::new()).len()
        };
        assert_eq!(missing(std::slice::from_ref(&asked), &[]), 1);
        assert_eq!(missing(&[asked.clone(), gone.clone()], &[]), 0);
        assert_eq!(missing(&[asked.clone(), gone.clone()], &["D-1"]), 1);
        assert_eq!(missing(&[asked.clone(), gone, asked], &[]), 1);
    }
}

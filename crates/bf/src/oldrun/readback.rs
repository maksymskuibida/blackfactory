//! The new files read back: each item of a move beside the words of the old run that it stands on. The check sees that every
//! unit of an approved text is named somewhere. Whether the words beside it still say the same is for a reader to
//! judge, and this puts both in one place for them. It decides nothing and changes nothing. The items it gives are the
//! ones a reader has to judge ([`super::reading`]): every promise, every id that is not carried, and every other item
//! that stands on something of the old run. An item is read by itself: what another one says is no part of it.

use super::check::{kept, p_section_is_not_carried};
use super::coverage::ranges;
use super::facts::{Dropped, Facts, Text, IDEA_FILE};
use super::keeping::{finding_id, named_in_from};
use super::kept::{self, Why};
use super::pairs::{is_contradiction, Pick, Said, Texts};
use super::units::{self, lines_of, Unit};
use crate::flow::above::{Kind as LooseKind, Loose};
use crate::flow::page::{Item, Page, PROMISE_KIND};
use crate::strings::{clean, t};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One old id that an item stands on, as the old run has it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Source {
    pub id: String,
    pub kind: String,
    pub title: String,
    /// `human`, `judge` (a change the human did not approve), `dropped` (approved once and left out later, with the
    /// last text the human approved), `dropped_judge` (the same, with a later text of the judge),
    /// `answer` (the human answered this question), `rule` (`by` says what became of it), `by_hand` (`by` names the old rule file
    /// it stands in, and no log does), `unread` (it cannot be read) or `unknown` (the old
    /// run has nothing of that id).
    pub approved: String,
    /// The gate round or the amendment that approved it, or that left it out. For a rule: `accepted`,
    /// `declined`, `retired` or `proposed`.
    pub by: String,
    /// The line of the old log that approved it, for an approved text.
    pub seq: u64,
    pub at: String,
    pub removed: bool,
    /// The record of an answered question is gone, so what was asked and picked is not in `record`.
    pub record_missing: bool,
    /// The record as approved, or what the human said in an answer or of a rule. Absent where the log holds
    /// none, and where `units` says which part of it the item names.
    pub record: Option<Value>,
    /// The units of the approved text that the item names. Empty for a source that is given whole.
    pub units: Vec<Unit>,
    /// The other units of the same fields. They are shown and not judged, so no mark depends on them.
    pub beside: Vec<Unit>,
}

/// A new item and what it stands on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Read {
    pub file: String,
    pub line: usize,
    pub id: String,
    pub kind: String,
    pub sentence: String,
    pub parts: Vec<(String, String)>,
    pub promise: bool,
    /// The item says why an old id is not carried.
    pub not_carried: bool,
    /// The mark of the item's text and the texts of its sources, which a reader's verdict names.
    pub mark: String,
    /// How its reading stands: `passed`, `failed` or `unread`. Empty until somebody looked.
    pub reading: String,
    pub sources_count: usize,
    pub sources: Vec<Source>,
    /// Its sentence and its numbered lines, each with the units of the approved texts that it keeps.
    pub conditions: Vec<Condition>,
    /// The picks of the human that went against the text this promise was written to. They count for the fingerprint, and the
    /// readers are told by `picks`.
    pub overruled: Vec<String>,
    /// What stands over it in its file, as written: that can turn its words around.
    pub above: Vec<String>,
    /// What stands nearest to it in its file and belongs to no promise, but for the items that are read or picked by themselves.
    pub beside: Vec<String>,
    /// Which text holds where two that it draws on contradict each other.
    pub picks: Vec<Pick>,
    /// Where the reader who did not see the brackets gave other units to a line than they name, in words. Empty until
    /// somebody looked.
    pub elsewhere: Vec<String>,
    /// The whole messages of the human that let the claim of this entry go.
    pub messages: Vec<String>,
    /// Which readers it still waits for. Nobody, until somebody looked.
    pub waits: Waits,
}

/// The readers that an item waits for: one who gives the units without seeing the brackets, and one who sees them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Waits {
    pub blind: bool,
    pub words: bool,
}

/// A line of an item with the units it names: the old id and the number.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Condition {
    pub words: String,
    pub units: BTreeSet<(String, usize)>,
    /// It is the words of these units themselves ([`kept`]).
    pub kept: bool,
    /// Why a reader judges it all the same, also when a contradiction quotes one of these units or the one beside it.
    pub left: Option<Why>,
    /// It is kept, and nobody has to judge it.
    pub proven: bool,
}

/// The lines of an item with the units they name, for the read-back and for the page of a gate. `disputed` are the units that a contradiction leaves to a reader
/// ([`super::pairs::disputed`]).
pub fn conditions(
    texts: &Texts,
    item: &Item,
    disputed: &BTreeSet<(String, usize)>,
) -> Vec<Condition> {
    let lines = kept::lines(item, texts);
    let lines = lines.into_iter().map(|line| {
        let is_disputed = !line.units.is_disjoint(disputed);
        let left = line.left.or(is_disputed.then_some(Why::Disputed));
        Condition {
            proven: line.kept && left.is_none(),
            kept: line.kept,
            left,
            words: line.words,
            units: line.units,
        }
    });
    lines.collect()
}

/// The promises and the items that stand on something of the old run, in the order of the files. `only` names the items to give, or none for all.
/// What the human said is left out, so this is for whoever has no log of the new intent.
pub fn items(facts: &Facts, pages: &[Page], only: &[String]) -> Vec<Read> {
    items_told(facts, pages, only, &|_, _| None)
}

/// The same with the whole messages of the human that a pick or a claim that goes rests on.
pub fn items_told(facts: &Facts, pages: &[Page], only: &[String], said: Said) -> Vec<Read> {
    let texts = super::pairs::approved_texts(facts);
    let all: Vec<&Page> = pages.iter().collect();
    let overruled = super::pairs::overruled(&texts, &all, said);
    let entries = super::pairs::entries(&all, said);
    let disputed = super::pairs::disputed(&texts, &entries);
    let told = super::pairs::picks(&texts, &entries);
    let ways_out = super::coverage::look(facts, &all, said).ways_out;
    let mut out = Vec::new();
    for p in pages {
        let promises: BTreeSet<usize> = p.promises().iter().map(|i| i.line).collect();
        let has_reader = |i: &Item| is_contradiction(i) || read(facts, p, i, false).is_some();
        let of_others = p.items.iter().filter(|i| !promises.contains(&i.line));
        let with_reader = of_others.filter(|i| has_reader(i));
        let with_reader: BTreeSet<&str> = with_reader.map(|i| i.id.as_str()).collect();
        let asked = p.items.iter();
        for i in asked.filter(|i| only.is_empty() || only.contains(&i.id)) {
            let Some(mut item) = read(facts, p, i, promises.contains(&i.line)) else {
                continue;
            };
            item.conditions = conditions(&texts, i, &disputed);
            let is_loose = |x: &&Loose| matches!(&x.kind, LooseKind::Item(id) if !with_reader.contains(id.as_str()));
            let beside = i.beside.iter().filter(is_loose);
            item.beside = beside.map(|x| x.text.to_string()).collect();
            if item.promise || item.not_carried {
                // By the text and not by the unit: that would tell which units the promise names.
                let ids: BTreeSet<&String> = item.sources.iter().map(|s| &s.id).collect();
                let of_these =
                    |p: &&Pick| ids.contains(&p.id) || p.of.iter().any(|x| ids.contains(x));
                item.picks = told.iter().filter(of_these).cloned().collect();
                in_order_of(&item.picks, &mut item.sources);
            }
            if item.promise {
                // A text that the item names no units of, and that it is given whole, counts with each unit.
                let named = item.units();
                let whole = |id: &str| {
                    item.sources
                        .iter()
                        .any(|s| s.id == id && s.units.is_empty())
                };
                let of = overruled.iter();
                let of = of.filter(|(unit, _)| named.contains(unit) || whole(&unit.0));
                let picks: BTreeSet<String> = of.flat_map(|(_, picks)| picks).cloned().collect();
                item.overruled = picks.into_iter().collect();
                // The entry of a contradiction is told above, and it is no id of the old run.
                item.sources
                    .retain(|s| !overruled.contains_key(&(s.id.clone(), 0)));
                let ids: BTreeSet<&String> = item.sources.iter().map(|s| &s.id).collect();
                item.sources_count = ids.len();
            }
            if item.not_carried {
                let theirs = ways_out.iter().filter(|w| w.id == item.id);
                let messages: BTreeSet<&String> = theirs.map(|w| &w.message).collect();
                item.messages = messages.into_iter().cloned().collect();
            }
            out.push(item);
        }
    }
    for item in &mut out {
        item.mark = super::reading::mark(item);
    }
    out
}

/// The units that an item names, each approved text once with all of them in the order of the text. What cannot be read of
/// it, the check says.
fn named_units(facts: &Facts, item: &Item) -> Vec<Source> {
    let lines = lines_of(item);
    let mut out: Vec<(&super::facts::Approved, Vec<Unit>, BTreeSet<usize>)> = Vec::new();
    for named in lines.iter().flat_map(|l| &l.named) {
        let at = out.iter().position(|(a, ..)| a.id == named.id);
        let at = at.or_else(|| {
            let a = facts.approved.iter().find(|a| a.id == named.id)?;
            out.push((a, units::titled(a, facts), BTreeSet::new()));
            Some(out.len() - 1)
        });
        if let Some((_, units, numbers)) = at.map(|at| &mut out[at]) {
            numbers.extend(named.numbers(units).unwrap_or_default());
        }
    }
    let source = |(a, units, numbers): (&super::facts::Approved, Vec<Unit>, BTreeSet<usize>)| {
        let shown = units::in_fields(&units, &numbers).into_iter().cloned();
        let (units, beside): (Vec<Unit>, Vec<Unit>) = shown.partition(|u| numbers.contains(&u.n));
        (!units.is_empty()).then(|| Source {
            record: None,
            units,
            beside,
            ..approved(a)
        })
    };
    out.into_iter().filter_map(source).collect()
}

/// Put the two texts of each entry into its order. The others stay in the order of their approval.
fn in_order_of(picks: &[Pick], sources: &mut Vec<Source>) {
    for [one, other] in picks.iter().map(|p| &p.of).filter(|[a, b]| a != b) {
        let at = |id: &String| sources.iter().position(|s| &s.id == id);
        if let (Some(first), Some(second)) = (at(one), at(other)) {
            if first > second {
                let (these, mut rest): (Vec<Source>, Vec<Source>) =
                    sources.drain(..).partition(|s| &s.id == one);
                let before = rest.iter().position(|s| &s.id == other).unwrap_or(0);
                rest.splice(before..before, these);
                *sources = rest;
            }
        }
    }
}

/// An item with what it stands on.
fn read(facts: &Facts, page: &Page, item: &Item, promise: bool) -> Option<Read> {
    let not_carried = p_section_is_not_carried(&item.section);
    let mut ids = named_in_from(facts, item);
    if not_carried {
        ids.insert(0, item.id.clone());
    }
    ids.extend(kept(facts, item));
    // The text that replaced one is given whole, or nobody could judge that reason.
    ids.extend(lines_of(item).into_iter().flat_map(|l| l.by));
    let named = named_units(facts, item);
    let mut seen = BTreeSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    if ids.is_empty() && named.is_empty() && !promise {
        return None;
    }
    // An approved text of which the item names units is not given whole too. What else the old run has of that id stays: the
    // human's answer to an approved question has the id of the question.
    let in_units = |id: &String| named.iter().any(|s| s.id == *id);
    let sources_count = named.len() + ids.iter().filter(|id| !in_units(id)).count();
    let whole = ids.iter().flat_map(|id| sources(facts, id));
    let whole = whole.filter(|s| !(s.approved == "human" && in_units(&s.id)));
    let whole: Vec<Source> = whole.collect();
    let mut sources: Vec<Source> = named.into_iter().chain(whole).collect();
    // In the order in which the old run got them, so that of two that contradict each other the later one is the lower
    // one. The lines of the old log are counted. A rule may lie in another log, so its time says where it goes. What has
    // neither comes last.
    let place = |s: &Source| match (s.seq, s.at.as_str()) {
        (0, "") => (u64::MAX, true),
        (0, at) => (last_line_before(facts, at), true),
        (seq, _) => (seq, false),
    };
    sources.sort_by_key(place);
    let read = Read {
        file: page.file.clone(),
        line: item.line,
        id: item.id.clone(),
        kind: item.kind.clone(),
        sentence: item.sentence.clone(),
        parts: item.parts.clone(),
        promise,
        not_carried,
        mark: String::new(),
        reading: String::new(),
        sources_count,
        sources,
        conditions: Vec::new(),
        overruled: Vec::new(),
        picks: Vec::new(),
        above: item.above.iter().map(|x| x.to_string()).collect(),
        beside: Vec::new(),
        elsewhere: Vec::new(),
        messages: Vec::new(),
        waits: Waits::default(),
    };
    Some(read)
}

/// What is still open in the old run under this id: a finding of the human, an amendment, or a unit in flight or parked.
fn open(facts: &Facts, id: &str) -> Vec<Source> {
    let source = |approved: &str, title: &str, by: &str, at: &str, record: Value| Source {
        id: id.to_string(),
        kind: String::new(),
        title: title.to_string(),
        approved: approved.to_string(),
        by: by.to_string(),
        seq: 0,
        at: at.to_string(),
        removed: false,
        record_missing: false,
        record: said(record),
        units: Vec::new(),
        beside: Vec::new(),
    };
    let findings = facts.findings.iter().filter(|f| finding_id(f) == id);
    let findings = findings.map(|f| {
        let record = json!({"wording": f.wording, "quote": f.quote, "severity": f.severity, "reason": f.reason});
        source("finding", "", &f.state, "", record)
    });
    let open = facts.amendments.iter().filter(|a| a.amend == id);
    let open = open.map(|a| {
        let record = json!({"ids": a.ids, "pending": a.pending});
        source("amendment", &a.title, &a.state, &a.opened_at, record)
    });
    let units = |all: &[super::facts::Unit], state: &str| -> Vec<Source> {
        let of = all.iter().filter(|u| u.unit == id);
        let of = of.map(|u| {
            let record = json!({"checkpoint": u.checkpoint, "repo": u.repo, "branch": u.branch, "path": u.path, "reason": u.reason});
            source(state, "", "", &u.at, record)
        });
        of.collect()
    };
    let parked = units(&facts.units.parked, "parked");
    let running = units(&facts.units.started_not_landed, "in_flight");
    findings.chain(open).chain(parked).chain(running).collect()
}

/// The last line of the old log that these facts know from before this time.
fn last_line_before(facts: &Facts, at: &str) -> u64 {
    let approved = facts.approved.iter().map(|a| (a.at.as_str(), a.seq));
    let answers = facts.answers.iter().map(|a| (a.at.as_str(), a.seq));
    let judged = facts
        .changed_by_judge
        .iter()
        .map(|c| (c.at.as_str(), c.seq));
    let all = approved.chain(answers).chain(judged);
    let before = all.filter(|(other, _)| *other <= at).map(|(_, seq)| seq);
    before.max().unwrap_or(0)
}

/// What of the old logs and files cannot be read, for the reader of the items: the newest text of an id may be there.
pub fn damaged(facts: &Facts) -> Vec<String> {
    let lines = facts.unread.iter().map(super::check::unread_line);
    lines
        .map(|what| t("oldrun.readback.damaged", &[("what", &what)]))
        .collect()
}

/// The text of an id as the human approved it last.
fn approved(a: &super::facts::Approved) -> Source {
    Source {
        id: a.id.clone(),
        kind: a.kind.clone(),
        title: a.title.clone(),
        approved: "human".into(),
        by: a.source.clone(),
        seq: a.seq,
        at: a.at.clone(),
        removed: false,
        record_missing: false,
        record: a.record.clone(),
        units: Vec::new(),
        beside: Vec::new(),
    }
}

/// What the old run holds of an id: the human's entry, and beside it a later change of the judge, each answer
/// to a question of that id and each rule of that id.
fn sources(facts: &Facts, id: &str) -> Vec<Source> {
    let mut out = Vec::new();
    out.extend(facts.approved.iter().find(|a| a.id == id).map(approved));
    if let Some(d) = facts.dropped.iter().find(|d| d.id == id) {
        out.extend(left_out(facts, d));
    }
    if let Some(c) = facts.changed_by_judge.iter().find(|c| c.id == id) {
        out.push(Source {
            id: c.id.clone(),
            kind: c.kind.clone(),
            title: c.title.clone(),
            approved: "judge".into(),
            by: format!("amend:{}", c.amend),
            seq: c.seq,
            at: c.at.clone(),
            removed: c.removed,
            record_missing: false,
            record: c.record.clone(),
            units: Vec::new(),
            beside: Vec::new(),
        });
    }
    for a in facts.answers.iter().filter(|a| a.question == id) {
        let shown = super::questions::shown(facts, a);
        out.push(Source {
            id: a.question.clone(),
            kind: "question".into(),
            title: a.title.clone(),
            approved: "answer".into(),
            by: String::new(),
            seq: a.seq,
            at: a.at.clone(),
            removed: false,
            record_missing: a.record_missing,
            record: (!shown.is_empty()).then_some(Value::Object(shown)),
            units: Vec::new(),
            beside: Vec::new(),
        });
    }
    for r in facts.rules.iter().filter(|r| r.id == id) {
        out.push(Source {
            id: r.id.clone(),
            kind: "rule".into(),
            title: String::new(),
            approved: "rule".into(),
            by: r.how.clone(),
            seq: 0,
            at: r.at.clone(),
            removed: false,
            record_missing: false,
            record: said(json!({"text": r.text, "quote": r.quote, "words": r.words,
                                "from_quote": r.from_quote, "from_words": r.from_words})),
            units: Vec::new(),
            beside: Vec::new(),
        });
    }
    for x in facts.by_hand.iter().filter(|x| x.id == id) {
        out.push(Source {
            id: x.id.clone(),
            kind: "rule".into(),
            title: String::new(),
            approved: "by_hand".into(),
            by: x.file.clone(),
            seq: 0,
            at: String::new(),
            removed: false,
            record_missing: false,
            record: said(json!({"under": x.under.join(" > "), "text": x.words})),
            units: Vec::new(),
            beside: Vec::new(),
        });
    }
    for x in facts.unread.iter().filter(|x| x.id == id) {
        out.push(Source {
            id: x.id.clone(),
            kind: String::new(),
            title: super::check::unread_line(x),
            approved: "unread".into(),
            by: x.place.clone(),
            seq: 0,
            at: String::new(),
            removed: false,
            record_missing: false,
            record: None,
            units: Vec::new(),
            beside: Vec::new(),
        });
    }
    out.extend(open(facts, id));
    if out.is_empty() {
        out.push(Source {
            id: id.to_string(),
            kind: String::new(),
            title: String::new(),
            approved: "unknown".into(),
            by: String::new(),
            seq: 0,
            at: String::new(),
            removed: false,
            record_missing: false,
            record: None,
            units: Vec::new(),
            beside: Vec::new(),
        });
    }
    out
}

/// An id that the human left out later stands with the text it had, or a promise on it cannot be judged: the last one
/// the human approved, and after it one of the judge that came later. A later text that stands as a change of the
/// judge is left to that source.
fn left_out(facts: &Facts, d: &Dropped) -> Vec<Source> {
    let there = || d.texts.iter().rev().filter(|t| !t.removed);
    let theirs = there().find(|t| t.by != "judge");
    let changed = facts.changed_by_judge.iter().any(|c| c.id == d.id);
    let later = there().next().filter(|t| t.by == "judge" && !changed);
    let source = |approved: &str, text: Option<&Text>| {
        let record = text.and_then(|t| t.record.clone());
        let title = record.as_ref().and_then(|r| r["title"].as_str());
        Source {
            id: d.id.clone(),
            kind: d.kind.clone(),
            title: title.unwrap_or(&d.title).to_string(),
            approved: approved.into(),
            by: d.left_out_by.clone(),
            seq: text.map_or(d.seq, |t| t.seq),
            at: text.map_or_else(String::new, |t| t.at.clone()),
            removed: false,
            record_missing: false,
            record,
            units: Vec::new(),
            beside: Vec::new(),
        }
    };
    let mut out: Vec<Source> = theirs
        .map(|t| source("dropped", Some(t)))
        .into_iter()
        .collect();
    out.extend(later.map(|t| source("dropped_judge", Some(t))));
    if out.is_empty() {
        out.push(source("dropped", None));
    }
    out
}

/// The fields that hold something, or nothing when none does.
fn said(mut fields: Value) -> Option<Value> {
    let map = fields.as_object_mut()?;
    map.retain(|_, v| *v != json!("") && *v != json!([]));
    (!map.is_empty()).then_some(fields)
}

/// The promise that was printed last, or the first of those before it with the same lines over them: there the lines are printed.
pub fn last_promise(printed: &[Read]) -> Option<&Read> {
    let mut before = printed.iter().rev().filter(|i| i.promise);
    let last = before.next()?;
    let same = before.take_while(|i| i.above == last.above);
    Some(same.last().unwrap_or(last))
}

/// The items as text. The sources of an id are printed once, and an item further down says where they stand.
pub fn text(items: &[Read]) -> String {
    let mut shown = BTreeMap::new();
    let texts: Vec<String> = items
        .iter()
        .enumerate()
        .map(|(n, i)| {
            let lines = i.lines_after(&shown, last_promise(&items[..n]));
            for s in i.sources.iter().filter(|s| s.units.is_empty()) {
                let source = (s.id.clone(), s.approved.clone());
                shown.entry(source).or_insert_with(|| i.id.clone());
            }
            lines.join("\n")
        })
        .collect();
    texts.join("\n\n")
}

/// The most text that one part holds, in bytes, unless one item alone is longer: what an agent reads in one go.
const PART: usize = 30_000;

/// The items split for their readers, whole and in their order: each part takes items until the next one would make it
/// too long. A source that items of two parts share is printed in both.
pub fn split(items: Vec<Read>) -> Vec<Vec<Read>> {
    split_by(items, &text)
}

/// The same for items that are printed another way.
pub fn split_by(items: Vec<Read>, text: &dyn Fn(&[Read]) -> String) -> Vec<Vec<Read>> {
    let mut out: Vec<Vec<Read>> = vec![Vec::new()];
    for item in items {
        let part = out.last_mut().expect("there is a first part");
        part.push(item);
        if part.len() > 1 && text(part).len() > PART {
            let next = part.pop().into_iter().collect();
            out.push(next);
        }
    }
    out
}

impl Read {
    /// The units of the approved texts that the item names.
    pub fn units(&self) -> BTreeSet<&(String, usize)> {
        self.conditions.iter().flat_map(|c| &c.units).collect()
    }

    /// Which lines of a promise are the approved words themselves, and which ones a reader compares with their units.
    fn lines_to_judge(&self) -> Vec<String> {
        if !self.promise || self.units().is_empty() {
            return Vec::new();
        }
        let of = |which: &dyn Fn(&Condition) -> bool| -> BTreeSet<usize> {
            let all = self.conditions.iter().enumerate();
            all.filter(|(_, c)| which(c)).map(|(n, _)| n).collect()
        };
        let proven = of(&|c| c.proven);
        let rewritten = of(&|c| !c.kept && !c.units.is_empty());
        let left = Why::ALL.map(|why| {
            let lines = of(&|c| c.kept && c.left == Some(why));
            ("oldrun.readback.lines.kept", lines, why.said())
        });
        let mut all = vec![("oldrun.readback.lines.proven", proven, String::new())];
        all.extend(left);
        all.push(("oldrun.readback.lines.rewritten", rewritten, String::new()));
        let some = all.into_iter().filter(|(_, lines, _)| !lines.is_empty());
        some.map(|(key, lines, why)| t(key, &[("lines", &ranges(&lines)), ("why", &why)]))
            .collect()
    }

    /// What stands over the item and a reader judges with it. Only a promise has that.
    pub fn judged_above(&self) -> Option<&Vec<String>> {
        self.promise.then_some(&self.above)
    }

    /// The kind of a promise that is not called one, because it is a free text that the page shows.
    pub fn told_kind(&self) -> Option<String> {
        let is_free = self.promise && !self.kind.eq_ignore_ascii_case(PROMISE_KIND);
        is_free.then(|| t("oldrun.readback.kind", &[("kind", &self.kind)]))
    }

    /// These lines for a reader, in the form that `show` gives them, and those beside the item. `last` is the promise that was printed last: the lines that stand
    /// over both are named and not repeated.
    pub fn told_above(
        &self,
        last: Option<&Read>,
        show: &dyn Fn(&[String]) -> Vec<String>,
    ) -> Vec<String> {
        let line = |x: &String| t("oldrun.readback.above.line", &[("text", &clean(x))]);
        let beside = Some(show(&self.beside)).filter(|x| self.promise && !x.is_empty());
        let beside = beside.into_iter().flat_map(|lines| {
            let head = t("oldrun.readback.beside", &[]);
            [head]
                .into_iter()
                .chain(lines.iter().map(line).collect::<Vec<_>>())
        });
        let Some(above) = self.judged_above().filter(|x| !x.is_empty()) else {
            return beside.collect();
        };
        let last = last.filter(|x| !x.above.is_empty() && above.starts_with(&x.above));
        let (head, more) = match last {
            None => (t("oldrun.readback.above", &[]), &above[..]),
            Some(last) => {
                let more = &above[last.above.len()..];
                let key = match more.is_empty() {
                    true => "oldrun.readback.above.same",
                    false => "oldrun.readback.above.more",
                };
                (t(key, &[("id", &last.id)]), more)
            }
        };
        [head]
            .into_iter()
            .chain(show(more).iter().map(line))
            .chain(beside)
            .collect()
    }

    /// The item as lines of text: its own words, then those of each source.
    pub fn lines(&self) -> Vec<String> {
        self.lines_after(&BTreeMap::new(), None)
    }

    /// The same, with one line for the sources that an item above has shown: the id, and that item. The units of
    /// a text are always printed, because two items name others of them. One id can be two sources, such as a question and
    /// its answer, so each is told by its kind too.
    fn lines_after(
        &self,
        shown: &BTreeMap<(String, String), String>,
        last: Option<&Read>,
    ) -> Vec<String> {
        let head = if self.not_carried {
            "oldrun.readback.item.not_carried"
        } else {
            "oldrun.readback.item"
        };
        let mut out = vec![t(
            head,
            &[
                ("id", &self.id),
                ("file", &self.file),
                ("line", &self.line.to_string()),
                ("sentence", &self.sentence),
            ],
        )];
        out.extend(part_lines(&self.parts, "  "));
        out.extend(self.told_kind());
        out.extend(self.told_above(last, &|lines| lines.to_vec()));
        out.push(t("oldrun.readback.mark", &[("mark", &self.mark)]));
        if self.promise {
            let from = self.parts.iter().filter(|(name, _)| name == "from");
            let from: Vec<&str> = from
                .flat_map(|(_, text)| text.split(|c: char| c == ',' || c.is_whitespace()))
                .map(|w| w.trim_end_matches('.'))
                .filter(|w| !w.is_empty())
                .collect();
            let new = from.iter().any(|w| w.eq_ignore_ascii_case("new"));
            match (new, from.len()) {
                (_, 0) if !self.sources.is_empty() => {}
                (_, 0) => out.push(t("oldrun.readback.no_from", &[])),
                (true, 1) => out.push(t("oldrun.readback.from_new", &[])),
                (true, _) => out.push(t("oldrun.readback.new_too", &[])),
                (false, _) => {}
            }
            let old = !self.units().is_empty();
            let added = self.conditions.iter();
            let added = added.filter(|c| new && old && c.units.is_empty());
            for c in added {
                out.push(t("oldrun.readback.added", &[("words", &c.words)]));
            }
        }
        // The check lets a sentence name no unit, because the lines below it may say all of it.
        let bare = self.conditions.first().is_some_and(|c| c.units.is_empty());
        if self.promise && bare && !self.units().is_empty() {
            out.push(t("oldrun.readback.bare", &[]));
        }
        if self.waits.blind {
            out.push(t("oldrun.readback.blind_first", &[]));
        }
        out.extend(self.lines_to_judge());
        out.extend(self.elsewhere.iter().cloned());
        out.extend(self.picks.iter().map(|p| p.words.clone()));
        let whole = |m: &String| t("oldrun.readback.message", &[("message", m)]);
        out.extend(self.messages.iter().map(whole));
        let mut above = BTreeSet::new();
        for s in &self.sources {
            let source = (s.id.clone(), s.approved.clone());
            match shown.get(&source).filter(|_| s.units.is_empty()) {
                None => out.extend(s.lines()),
                Some(item) if above.insert((s.id.clone(), item)) => out.push(t(
                    "oldrun.readback.source.above",
                    &[("id", &s.id), ("item", item)],
                )),
                Some(_) => {}
            }
        }
        out
    }
}

/// The parts of an item, each line of them set in by `by`.
fn part_lines(parts: &[(String, String)], by: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (name, text) in parts {
        let mut lines = text.lines();
        let first = clean(lines.next().unwrap_or(""));
        out.push(match name.is_empty() {
            true => format!("{by}{first}"),
            false => {
                let of = [
                    ("by", by),
                    ("name", name.as_str()),
                    ("text", first.as_str()),
                ];
                t("oldrun.readback.part", &of)
            }
        });
        out.extend(lines.map(|l| format!("{by}  {}", clean(l))));
    }
    out
}

impl Source {
    fn lines(&self) -> Vec<String> {
        let key = match self.approved.as_str() {
            "human" if self.by.starts_with("amend:") => "oldrun.readback.source.amended",
            "human" => "oldrun.readback.source",
            "dropped" => "oldrun.readback.source.dropped",
            "dropped_judge" => "oldrun.readback.source.dropped_judged",
            "judge" if self.removed => "oldrun.readback.source.judged_removed",
            "judge" => "oldrun.readback.source.judged",
            "answer" => "oldrun.readback.source.answer",
            "rule" => "oldrun.readback.source.rule",
            "by_hand" => "oldrun.readback.source.by_hand",
            "unread" => "oldrun.readback.source.unread",
            "finding" => "oldrun.readback.source.finding",
            "amendment" => "oldrun.readback.source.amendment",
            "parked" => "oldrun.readback.source.parked",
            "in_flight" => "oldrun.readback.source.in_flight",
            _ => "oldrun.readback.source.unknown",
        };
        let at = match self.at.is_empty() {
            true => t("oldrun.readback.undated", &[]),
            false => self.at.clone(),
        };
        let mut out = vec![t(
            key,
            &[
                ("id", &self.id),
                ("kind", &self.kind),
                ("by", &self.by),
                ("title", &self.title),
                ("at", &at),
            ],
        )];
        let named = self.units.iter().map(|u| (u, "oldrun.readback.unit"));
        let beside = self
            .beside
            .iter()
            .map(|u| (u, "oldrun.readback.unit.beside"));
        let mut all: Vec<(&Unit, &str)> = named.chain(beside).collect();
        all.sort_by_key(|(u, _)| u.n);
        if !self.beside.is_empty() {
            out.push(t("oldrun.readback.unit.told_apart", &[]));
        }
        for (u, key) in all {
            let n = u.n.to_string();
            let of = [("n", n.as_str()), ("field", &u.field), ("text", &u.told())];
            out.push(t(key, &of));
        }
        match &self.record {
            _ if !self.units.is_empty() => {}
            // The id, the kind and the title stand in the line above.
            Some(Value::Object(record)) => {
                for (name, value) in record {
                    if matches!(name.as_str(), "id" | "kind" | "title") {
                        continue;
                    }
                    field(&mut out, name, value);
                }
            }
            Some(other) => field(&mut out, "record", other),
            // Git may hold only other texts of the idea file, so nobody is sent to read it "as it was then".
            None if self.id == IDEA_FILE
                && (self.approved == "dropped"
                    || (self.approved == "human" && !self.at.is_empty())) =>
            {
                out.push(t("oldrun.readback.source.no_idea", &[]))
            }
            None if self.id == IDEA_FILE
                && (self.approved == "dropped_judge"
                    || (self.approved == "judge" && !self.removed)) =>
            {
                out.push(t("oldrun.readback.source.no_idea_judged", &[]))
            }
            None if matches!(
                self.approved.as_str(),
                "human" | "dropped" | "dropped_judge"
            ) || (self.approved == "judge" && !self.removed) =>
            {
                out.push(t("oldrun.readback.source.no_text", &[("at", &self.at)]))
            }
            None if matches!(self.approved.as_str(), "answer" | "rule") => {
                out.push(t("oldrun.readback.source.no_words", &[]))
            }
            None => {}
        }
        if self.record_missing {
            out.push(t("oldrun.readback.source.no_question", &[("id", &self.id)]));
        }
        out
    }
}

/// A field of a record, with every line of its text on a line of its own.
fn field(out: &mut Vec<String>, name: &str, value: &Value) {
    let text = words(value);
    let mut lines = text.lines();
    out.push(t(
        "oldrun.readback.source.field",
        &[("name", name), ("text", lines.next().unwrap_or(""))],
    ));
    out.extend(lines.map(|l| format!("         {}", clean(l))));
}

/// The value of a field as a person reads it: text as it stands, and a list one entry to a line, because each
/// entry is a condition of its own.
fn words(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(list) => list.iter().map(|x| format!("\n* {}", words(x))).collect(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::page::parse;
    use crate::oldrun::facts;
    use std::io::Cursor;

    fn old() -> Facts {
        let rec = json!({"id": "R-1", "kind": "requirement", "title": "Send the letter",
                         "text": "Only on weekdays.\nNot on a holiday.", "limits": ["at most 3 a day", "never at night"]});
        let two = |t: &str| json!({"id": "R-2", "kind": "requirement", "title": t});
        let events = [
            json!({"kind": "gate.open", "gate": "g1", "gate_kind": "requirements",
                   "snapshot": {"R-1": {"h": "a", "rec": rec}, "R-2": {"h": "b", "rec": two("Two")},
                                "R-3": {"h": "c", "title": "Three"}, "idea.md": {"h": "d", "title": "Idea"}}}),
            json!({"kind": "gate.approve", "gate": "g1", "quote": "ok"}),
            json!({"kind": "amend.approve", "amend": "A-1", "content": {"R-3": {"h": "missing"}}}),
            json!({"kind": "amend.approve", "amend": "A-2", "by": "judge",
                   "content": {"R-2": {"h": "e", "rec": two("Two, judged")}}}),
        ];
        let text: String = events.iter().map(|e| format!("{e}\n")).collect();
        facts::read("x/y", Cursor::new(text), None::<Cursor<Vec<u8>>>, "y")
    }

    fn page() -> Page {
        parse(
            "design.md",
            "# D\n\n## Promises\n\n- N-1 | promise | A letter is sent.\n  from: R-1, R-2\n  more: On weekdays.\n  free words\n- N-2 | promise | New.\n  from: new\n- N-3 | promise | The idea.\n  from: idea.md, R-9\n\n## Not carried\n\n- R-3 | dropped | No longer wanted.\n",
        )
        .unwrap()
    }

    #[test]
    fn each_item_stands_beside_every_condition_of_its_sources() {
        let read = items(&old(), &[page()], &[]);
        let ids: Vec<&str> = read.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            ["N-1", "N-2", "N-3", "R-3"],
            "every promise is read back, a new one too"
        );
        let first = read[0].lines().join("\n");
        let limits: Vec<&str> = first.lines().filter(|l| l.contains("* ")).collect();
        assert_eq!(
            limits.len(),
            2,
            "each entry of a list has its own line: {first}"
        );
        for words in [
            "N-1 (design.md, line 5): A letter is sent.",
            "more: On weekdays.",
            "free words",
            "R-1 (requirement), approved by gate:g1, at no known time: Send the letter",
            "text: Only on weekdays.\n         Not on a holiday.",
            "* at most 3 a day",
            "* never at night",
            "R-2 (requirement), approved by gate:g1, at no known time: Two",
            "changed by the judge in amend:A-2, at no known time, NOT BY THE HUMAN: Two, judged",
        ] {
            assert!(first.contains(words), "{words}\n{first}");
        }
    }

    #[test]
    fn no_part_is_empty_or_too_long_unless_one_item_is() {
        let one = items(&old(), &[page()], &["N-1".into()]).remove(0);
        let with = |n: usize| {
            let mut item = one.clone();
            item.id = format!("N-{n}");
            for (i, s) in item.sources.iter_mut().enumerate() {
                // Every item has a source of its own and one that all share, and one item is longer than a part.
                s.id = if i == 0 {
                    "R-0".into()
                } else {
                    format!("R-{n}-{i}")
                };
                let long = if n == 7 { PART * 2 } else { PART / 8 };
                s.record = Some(json!({"text": "x".repeat(long)}));
            }
            item
        };
        let all: Vec<Read> = (0..20).map(with).collect();
        let parts = split(all.clone());
        assert!(parts.iter().all(|p| !p.is_empty()));
        let long: Vec<&Vec<Read>> = parts.iter().filter(|p| text(p).len() > PART).collect();
        assert!(long.len() == 1 && long[0].len() == 1 && long[0][0].id == "N-7");
        assert_eq!(parts.concat(), all, "every item is in one part");
        assert_eq!(split(Vec::new()).len(), 1);
    }

    #[test]
    fn an_item_stands_beside_the_units_it_names_and_no_other_item_changes_its_mark() {
        let text = "# D\n\n## Promises\n\n- N-1 | promise | On weekdays. [R-1 4]\n  1. Three a day. [R-1 2]\n  pins: R-1 0\n  see: N-2\n- N-2 | promise | Two.\n  from: R-2\n\n\
            ## Not carried\n\n- R-1 | partial | Gone. [R-1 3, 5] [by R-2]\n";
        let read = |f: &Facts, text: &str, id: &str| {
            items(f, &[parse("d.md", text).unwrap()], &[id.into()]).remove(0)
        };
        let f = old();
        let one = read(&f, text, "N-1");
        let numbers: Vec<usize> = one.sources[0].units.iter().map(|u| u.n).collect();
        assert_eq!((one.sources.len(), numbers), (1, vec![2, 4]));
        let said = one.lines().join("\n");
        for part in [
            "2 [limits] 1. at most 3 a day",
            "4 [text] Only on weekdays.",
            "approved by gate:g1",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert!(!said.contains("only the hash"), "{said}");
        // The others of the same fields stand beside them, told apart.
        for part in [
            "     > 4 [text] Only on weekdays.",
            "\n       5 [text] Not on a holiday.",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
        // A unit that is only an id is shown with the title of its record, and the mark does not depend on that.
        let mut linked = old();
        linked.approved[0].record = Some(json!({"title": "T", "links": ["R-2"]}));
        let text_of_link = text.replace("[R-1 2]", "[R-1 field links]");
        let with_title = read(&linked, &text_of_link, "N-1");
        let words = with_title.lines().join("\n");
        assert!(words.contains("> 2 [links] 1. R-2 (\"Two\")"), "{words}");
        let two = linked.approved.iter_mut().find(|a| a.id == "R-2");
        two.unwrap().title = "Another".into();
        assert_eq!(read(&linked, &text_of_link, "N-1").mark, with_title.mark);
        // What replaced a text is shown whole beside the units that go.
        let gone = read(&f, text, "R-1").lines().join("\n");
        assert!(
            gone.contains("5 [text] Not on a holiday.") && gone.contains("Two, judged"),
            "{gone}"
        );
        for other in [
            text.replace("Two.", "Three."),
            text.replace("- N-2 | promise | Two.\n  from: R-2\n", ""),
            text.replace("## Not", "- N-3 | promise | Four. [R-1 2]\n\n## Not"),
            text.replace("  see: N-2\n", ""),
            text.replace("R-1 0", "R-1 1"),
        ] {
            assert_ne!(other, text);
            assert_eq!(read(&f, &other, "N-1").mark, one.mark, "{other}");
        }
        for other in [
            text.replace("On weekdays", "On most days"),
            text.replace("Three a day", "Four a day"),
            text.replace("[R-1 2]", "[R-1 2, 5]"),
        ] {
            assert_ne!(read(&f, &other, "N-1").mark, one.mark, "{other}");
        }
        // Another word in a unit that it names counts, and one in another unit does not.
        for (from, to, same) in [
            ("never at night", "seldom", true),
            ("at most 3", "at most 4", false),
        ] {
            let mut f = old();
            let record = f.approved[0].record.as_ref().unwrap().to_string();
            f.approved[0].record = Some(serde_json::from_str(&record.replace(from, to)).unwrap());
            assert_eq!(read(&f, text, "N-1").mark == one.mark, same, "{to}");
        }
    }

    #[test]
    fn only_a_source_that_was_printed_whole_is_said_to_stand_above() {
        let mut f = old();
        f.changed_by_judge.retain(|c| c.id != "R-1");
        let answer = facts::Answer {
            question: "R-1".into(),
            words: "yes".into(),
            ..Default::default()
        };
        f.answers.push(answer);
        // The first item has units of the text and the whole answer, the second has both whole, and the third repeats it.
        let page = "# D\n\n## P\n\n- N-1 | promise | One. [R-1 2]\n- N-2 | note | Two.\n  from: R-1\n- N-3 | note | Three.\n  from: R-1\n";
        let mut read = items(&f, &[parse("d.md", page).unwrap()], &[]);
        let whole = |at: usize| {
            let mut item = items(
                &f,
                &[parse("d.md", &page.replace("| note |", "| promise |")).unwrap()],
                &[],
            )[at]
                .clone();
            item.sources.iter_mut().for_each(|s| s.units.clear());
            item
        };
        read[0].sources.extend(
            whole(1)
                .sources
                .into_iter()
                .filter(|s| s.approved == "answer"),
        );
        read.truncate(1);
        read.extend([whole(1), whole(2)]);
        let said = text(&read);
        let of = |id: &str| {
            said.split("\n\n")
                .find(|x| x.contains(&format!("{id} (")))
                .unwrap()
        };
        assert!(of("N-2").contains("Not on a holiday"), "{said}");
        assert!(of("N-2").contains("R-1: printed above, with N-1"), "{said}");
        assert_eq!(of("N-3").matches("printed above").count(), 2, "{said}");
        assert!(!of("N-3").contains("Not on a holiday"), "{said}");
    }

    #[test]
    fn answers_and_rules_stand_among_the_approved_texts_in_the_order_the_run_got_them() {
        let mut f = old();
        for (at, a) in f.approved.iter_mut().enumerate() {
            a.seq = 10 * (at as u64 + 1);
            a.at = format!("2026-12-0{}", at + 1);
        }
        f.answers.push(facts::Answer {
            question: "Q-1".into(),
            seq: 15,
            at: "2026-12-01T9".into(),
            words: "yes".into(),
            ..Default::default()
        });
        for (id, at) in [("P-1", "2026-12-01T5"), ("P-2", "2026-12-08"), ("P-3", "")] {
            f.rules.push(facts::Rule {
                id: id.into(),
                how: "declined".into(),
                at: at.into(),
                ..Default::default()
            });
        }
        let text = "# D\n\n## P\n\n- N-1 | promise | One.\n  from: P-3, P-2, Q-1, R-2, R-1, P-1\n";
        let mut f2 = f.clone();
        f2.changed_by_judge.clear();
        let read = items(&f2, &[parse("d.md", text).unwrap()], &[]);
        let order: Vec<&str> = read[0].sources.iter().map(|s| s.id.as_str()).collect();
        let (one, two) = (
            f2.approved.iter().find(|a| a.id == "R-1").unwrap().seq,
            f2.approved.iter().find(|a| a.id == "R-2").unwrap().seq,
        );
        assert_eq!((one, two), (10, 20));
        assert_eq!(order, ["R-1", "P-1", "Q-1", "R-2", "P-2", "P-3"]);
        assert!(read[0].lines().join("\n").contains("2026-12-01T9"));
    }

    #[test]
    fn a_source_with_no_text_says_where_the_text_is_and_an_unknown_one_says_so() {
        let read = items(&old(), &[page()], &["N-3".into(), "R-3".into()]);
        assert_eq!(read.len(), 2);
        let three = read[0].lines().join("\n");
        assert!(three.contains("only the hash"), "{three}");
        assert!(
            three.contains("R-9: the old run never approved it"),
            "{three}"
        );
        let gone = read[1].lines().join("\n");
        assert!(gone.contains("R-3 is not carried"), "{gone}");
        assert!(gone.contains("amend:A-1 left it out later"), "{gone}");
    }

    #[test]
    fn an_answer_and_a_rule_stand_with_what_the_human_said_and_not_as_never_approved() {
        let mut f = old();
        f.answers.push(facts::Answer {
            question: "Q-1".into(),
            title: "How many decimals?".into(),
            choice: "b".into(),
            chosen: vec!["Three".into()],
            note: "For a kitchen scale.".into(),
            words: "b".into(),
            ..Default::default()
        });
        for (id, how) in [("P-1", "accepted"), ("P-2", "declined")] {
            f.rules.push(facts::Rule {
                id: id.into(),
                how: how.into(),
                text: format!("Text of {id}"),
                words: "as I said".into(),
                ..Default::default()
            });
        }
        let page = parse(
            "ledger.md",
            "# L\n\n## Kept\n\n- L-1 | answer | Three decimals.\n  from: Q-1\n- L-2 | rule | Both.\n  from: P-1, P-2, P-3\n",
        )
        .unwrap();
        let read = items(&f, &[page], &[]);
        let answer = read[0].lines().join("\n");
        for words in [
            "Q-1, a question the human answered, at no known time.",
            "question: How many decimals?",
            "* Three",
            "note: For a kitchen scale.",
            "words: b",
        ] {
            assert!(answer.contains(words), "{words}\n{answer}");
        }
        assert!(!answer.contains("never approved"), "{answer}");
        assert!(
            !answer.contains("other:") && !answer.contains("choice:"),
            "{answer}"
        );
        let rules = read[1].lines().join("\n");
        for words in [
            "P-1, a rule that was accepted in the old run, at no known time.",
            "text: Text of P-1",
            "P-2, a rule that was declined in the old run, at no known time.",
            "words: as I said",
            "P-3: the old run never approved it",
        ] {
            assert!(rules.contains(words), "{words}\n{rules}");
        }
        assert_eq!(rules.matches("never approved").count(), 1, "{rules}");
    }

    #[test]
    fn a_record_the_judge_removed_is_said_as_that() {
        let mut f = old();
        f.changed_by_judge[0].removed = true;
        f.changed_by_judge[0].record = None;
        let read = items(&f, &[page()], &["N-1".into()]);
        let text = read[0].lines().join("\n");
        assert!(text.contains("removed by the judge in amend:A-2"), "{text}");
        assert!(!text.contains("only the hash"), "{text}");
    }

    #[test]
    fn a_source_that_was_left_out_later_stands_with_its_text() {
        let round = |n: u64, snapshot: Value| {
            [
                json!({"kind": "gate.open", "gate": format!("g{n}"), "gate_kind": "requirements", "round": n,
                       "snapshot": snapshot}),
                json!({"kind": "gate.approve", "gate": format!("g{n}"), "quote": "ok"}),
            ]
        };
        let rec =
            |text: &str| json!({"id": "R-1", "kind": "requirement", "title": "Send", "text": text});
        let other = json!({"h": "b", "rec": {"id": "R-2", "kind": "requirement", "title": "Two"}});
        let first = round(
            1,
            json!({"R-1": {"h": "a", "rec": rec("Never at night.")}, "R-2": other}),
        );
        let judged = json!({"kind": "amend.approve", "amend": "A-1", "by": "judge",
                            "content": {"R-1": {"h": "j", "rec": rec("Now and then.")}}});
        let second = round(2, json!({"R-2": other}));
        let read = |events: Vec<&Value>| {
            let text: String = events.iter().map(|e| format!("{e}\n")).collect();
            let facts = facts::read("x/y", Cursor::new(text), None::<Cursor<Vec<u8>>>, "y");
            let page = parse(
                "d.md",
                "# D\n\n## Promises\n\n- N-1 | promise | One.\n  from: R-1\n",
            )
            .unwrap();
            items(&facts, &[page], &[]).remove(0)
        };
        let plain = read(first.iter().chain(&second).collect());
        let said = plain.lines().join("\n");
        assert!(
            said.contains("left it out later") && said.contains("text: Never at night."),
            "{said}"
        );
        // The judge's text is shown as theirs, and does not take the place of the human's.
        let both = read(first.iter().chain([&judged]).chain(&second).collect());
        let said = both.lines().join("\n");
        let human = said.find("text: Never at night.").expect(&said);
        let judge = said.find("NOT BY THE HUMAN").expect(&said);
        assert!(human < judge && judge < said.find("text: Now and then.").expect(&said));
        assert_ne!(both.mark, plain.mark);
    }

    #[test]
    fn a_reader_is_told_which_lines_are_the_approved_words() {
        let rec = json!({"id": "R-1", "kind": "requirement", "title": "The letter", "text": "It goes out at 9. It is short. It is blue."});
        let events = [
            json!({"kind": "gate.open", "gate": "g1", "gate_kind": "requirements", "snapshot": {"R-1": {"h": "a", "rec": rec}}}),
            json!({"kind": "gate.approve", "gate": "g1", "quote": "ok"}),
        ];
        let text: String = events.iter().map(|e| format!("{e}\n")).collect();
        let facts = facts::read("x/y", Cursor::new(text), None::<Cursor<Vec<u8>>>, "y");
        let own = "# D\n\n## Promises\n\n- N-1 | promise | The letter [R-1 1]\n  1. It goes out at 9. [R-1 2]\n  2. It is brief. [R-1 3]\n  3. It is blue. [R-1 4]\n";
        let said = |more: &str| {
            let page = parse("d.md", &[own, more].concat()).unwrap();
            let all = items(&facts, &[page], &[]);
            all[0].lines().join("\n")
        };
        let one = said("");
        assert!(
            one.contains("compare with their units: line 0-1, 3."),
            "{one}"
        );
        assert!(
            one.contains("compare each with its units: line 2."),
            "{one}"
        );
        assert!(!one.contains("still to be judged"), "{one}");
        // Once a contradiction quotes a unit, a reader judges the line that names it and the one with the unit beside it. The
        // title stands in a field of its own.
        let entry = "\n## Contradictions\n\n- X-1 | contradiction | Blue or not.\n  one: R-1, 2026-01-01\n    It is blue.\n  other: R-2, 2026-01-02\n    It is red.\n  proposal: R-1 holds.\n";
        let two = said(entry);
        assert!(
            two.contains("still to be judged where they stand: line 3. A contradiction quotes"),
            "{two}"
        );
        assert!(two.contains("with their units: line 0-1."), "{two}");
        let first = entry.replace("It is blue.", "It goes out at 9.");
        let first = said(&first);
        assert!(first.contains("where they stand: line 1."), "{first}");
        assert!(first.contains("with their units: line 0, 3."), "{first}");
        // The sentence that lies between is the rewritten line, and what stands beside it is judged from both sides.
        let brief = said(&entry.replace("It is blue.", "It is short."));
        assert!(brief.contains("where they stand: line 1, 3."), "{brief}");
        // A quote that stands nowhere says nothing of its place, so the whole text is left to the reader.
        let nowhere = said(&entry.replace("It is blue.", "It is green."));
        assert!(
            nowhere.contains("where they stand: line 0-1, 3."),
            "{nowhere}"
        );
        // A line away from the sentence before it is kept, and judged.
        let own = own.replace("  2. It is brief. [R-1 3]\n", "");
        let page = parse("d.md", &own).unwrap();
        let three = items(&facts, &[page], &[])[0].lines().join("\n");
        assert!(
            three.contains(
                "still to be judged where they stand: line 2. The unit before it in its field"
            ),
            "{three}"
        );
    }

    #[test]
    fn both_readers_are_told_which_text_of_an_entry_holds_also_when_time_decides_it() {
        let rec = |id: &str, text: &str| json!({"h": text, "rec": {"id": id, "kind": "requirement", "title": id, "text": text}});
        // R-1 is the record that was approved last, for its other sentence. The quoted words of R-2 are the younger ones.
        let events = [
            json!({"at": "2026-01-03T08:00:00Z", "kind": "gate.open", "gate": "g1", "gate_kind": "requirements",
                "snapshot": {"R-1": rec("R-1", "It goes at night. It is short."), "R-2": rec("R-2", "It goes.")}}),
            json!({"at": "2026-01-03T08:00:00Z", "kind": "gate.approve", "gate": "g1", "quote": "ok"}),
            json!({"at": "2026-01-04T08:00:00Z", "kind": "amend.approve", "amend": "A-0", "quote": "ok", "content": {"R-2": rec("R-2", "It goes by day.")}}),
            json!({"at": "2026-01-05T08:00:00Z", "kind": "amend.approve", "amend": "A-1", "quote": "ok", "content": {"R-1": rec("R-1", "It goes at night. It is long.")}}),
        ];
        let text: String = events.iter().map(|e| format!("{e}\n")).collect();
        let facts = facts::read("x/y", Cursor::new(text), None::<Cursor<Vec<u8>>>, "y");
        let texts = super::super::pairs::approved_texts(&facts);
        let own = "# D\n\n## Promises\n\n- N-1 | promise | It goes by day. [R-2 2]\n  1. It is long. [R-1 3]\n\n## Not carried\n\n- R-1 | dropped | R-2 says otherwise. [R-1 2] [by R-2]\n";
        let entry = "\n## Contradictions\n\n- X-1 | contradiction | When.\n  one: R-1, 2026-01-03\n    It goes at night.\n  other: R-2, 2026-01-04\n    It goes by day.\n  proposal: R-2 holds, because it is the later one.\n";
        let read = |more: &str| {
            let page = parse("d.md", &[own, more].concat()).unwrap();
            let all = items(&facts, &[page], &[]);
            [
                all[0].lines().join("\n"),
                super::super::blind::text(&all[0], None, &texts),
                all[1].lines().join("\n"),
            ]
        };
        let is_first = |text: &str, one: &str, other: &str| {
            text.find(one).expect(text) < text.find(other).expect(text)
        };
        let told = "X-1: TWO TEXTS CONTRADICT EACH OTHER, and the words approved later hold. This holds: R-2: It goes by day. | This does not: R-1: It goes at night.";
        for said in read(entry) {
            assert_eq!(said.matches(told).count(), 1, "{said}");
        }
        // The two stand in the order of the entry, and without one in the order of their approval.
        let swapped = entry.replace("one: R-1, 2026-01-03\n    It goes at night.\n  other: R-2, 2026-01-04\n    It goes by day.", "one: R-2, 2026-01-04\n    It goes by day.\n  other: R-1, 2026-01-03\n    It goes at night.");
        assert_ne!(swapped, entry);
        let blind = [
            "text of R-1, approved last 2026-01-05",
            "text of R-2, approved last 2026-01-04",
        ];
        for (more, first) in [(entry, 0), (&*swapped, 1), ("", 1)] {
            let [words, without, _] = read(more);
            assert!(
                is_first(
                    &words,
                    ["<- R-1", "<- R-2"][first],
                    ["<- R-1", "<- R-2"][1 - first]
                ),
                "{words}"
            );
            assert!(
                is_first(&without, blind[first], blind[1 - first]),
                "{without}"
            );
        }
    }

    #[test]
    fn an_approved_source_takes_no_title_from_the_judge() {
        let rec = json!({"id": "R-1", "kind": "requirement", "text": "Never at night."});
        let judged = json!({"id": "R-1", "kind": "requirement", "title": "Judged title", "text": "Now and then."});
        let events = [
            json!({"kind": "gate.open", "gate": "g1", "gate_kind": "requirements", "snapshot": {"R-1": {"h": "a", "rec": rec}}}),
            json!({"kind": "gate.approve", "gate": "g1", "quote": "ok"}),
            json!({"kind": "amend.approve", "amend": "A-1", "by": "judge", "content": {"R-1": {"h": "j", "rec": judged}}}),
        ];
        let text: String = events.iter().map(|e| format!("{e}\n")).collect();
        let facts = facts::read("x/y", Cursor::new(text), None::<Cursor<Vec<u8>>>, "y");
        let page = parse(
            "d.md",
            "# D\n\n## Promises\n\n- N-1 | promise | One.\n  from: R-1\n",
        )
        .unwrap();
        let said = items(&facts, &[page], &[]).remove(0).lines().join("\n");
        let theirs = said
            .lines()
            .find(|l| l.contains("approved by gate:g1"))
            .expect(&said);
        assert!(!theirs.contains("Judged title"), "{said}");
    }

    #[test]
    fn an_answer_stands_beside_the_units_of_its_approved_question() {
        let mut f = old();
        f.approved[0].id = "Q-2".into();
        f.answers.push(facts::Answer {
            question: "Q-2".into(),
            words: "always".into(),
            ..Default::default()
        });
        let text = "# L\n\n## K\n\n- L-1 | answer | They picked always. [Q-2 1]\n  from: Q-2\n";
        let read = |f: &Facts| items(f, &[parse("l.md", text).unwrap()], &[]).remove(0);
        let one = read(&f);
        let said = one.lines().join("\n");
        assert!(
            said.contains("1 [title] Send the letter") && said.contains("words: always"),
            "{said}"
        );
        assert!(
            !said.contains("Only on weekdays") && one.sources_count == 1,
            "{said}"
        );
        f.answers[0].words = "never".into();
        assert_ne!(read(&f).mark, one.mark);
    }
}

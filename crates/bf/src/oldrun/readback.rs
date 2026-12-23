//! The new files read back: each item of a migration beside the text the human approved for every old id it
//! stands on. The check of a migration counts ids, so it passes a promise that lost half of its source. Whether
//! the words still say the same is for a reader to judge, and this puts both texts in one place for them. It
//! decides nothing and changes nothing. The items it gives are the ones a reader has to judge ([`super::reading`]):
//! every promise, every id that is not carried, and every other item that stands on something of the old run.

use super::check::{from_ids, kept, p_section_is_not_carried};
use super::facts::Facts;
use crate::flow::page::{Item, Page};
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
    /// `human`, `judge` (a change the human did not approve), `dropped` (approved once and left out later),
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
    /// none.
    pub record: Option<Value>,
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
    /// The other promises and the entries under "Not carried" that stand on one of the same ids. A condition that this
    /// item leaves out may stand there, so its reading rests on their texts too.
    pub beside: Vec<Beside>,
}

/// Another item that stands on an id of this one.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Beside {
    pub id: String,
    pub kind: String,
    pub sentence: String,
    pub parts: Vec<(String, String)>,
    pub not_carried: bool,
    /// The ids both stand on.
    pub on: Vec<String>,
}

/// The promises and the items that stand on something of the old run, in the order of the files. `only` names the items to give, or none for all.
pub fn items(facts: &Facts, pages: &[Page], only: &[String]) -> Vec<Read> {
    let mut all: Vec<(Read, Vec<String>)> = Vec::new();
    for p in pages {
        let promises: BTreeSet<usize> = p.promises().iter().map(|i| i.line).collect();
        let items = p.items.iter();
        all.extend(items.filter_map(|i| read(facts, p, i, promises.contains(&i.line))));
    }
    let mut by_id: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, (item, ids)) in all.iter().enumerate() {
        // Nobody approves an item of the ledger, so what stands only there is lost all the same.
        if item.promise || item.not_carried {
            ids.iter()
                .for_each(|id| by_id.entry(id).or_default().push(at));
        }
    }
    let beside: Vec<Vec<Beside>> = all
        .iter()
        .enumerate()
        .map(|(own, (_, ids))| {
            let mut on: BTreeMap<usize, Vec<String>> = BTreeMap::new();
            for id in ids {
                let others = by_id.get(id.as_str()).into_iter().flatten();
                for at in others.filter(|at| **at != own) {
                    on.entry(*at).or_default().push(id.clone());
                }
            }
            on.into_iter()
                .map(|(at, on)| all[at].0.as_beside(on))
                .collect()
        })
        .collect();
    let mut out = Vec::new();
    for ((mut item, _), beside) in all.into_iter().zip(beside) {
        if only.is_empty() || only.contains(&item.id) {
            item.beside = beside;
            item.mark = super::reading::mark(&item);
            out.push(item);
        }
    }
    out
}

/// An item with what it stands on, and the ids of that.
fn read(facts: &Facts, page: &Page, item: &Item, promise: bool) -> Option<(Read, Vec<String>)> {
    let not_carried = p_section_is_not_carried(&item.section);
    let mut ids = from_ids(item);
    if not_carried {
        ids.insert(0, item.id.clone());
    }
    ids.extend(kept(facts, item));
    let mut seen = BTreeSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    if ids.is_empty() && !promise {
        return None;
    }
    let mut sources: Vec<Source> = ids.iter().flat_map(|id| sources(facts, id)).collect();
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
        sources_count: ids.len(),
        sources,
        beside: Vec::new(),
    };
    Some((read, ids))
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

/// What the old run holds of an id: the human's entry, and beside it a later change of the judge, each answer
/// to a question of that id and each rule of that id.
fn sources(facts: &Facts, id: &str) -> Vec<Source> {
    let mut out = Vec::new();
    if let Some(a) = facts.approved.iter().find(|a| a.id == id) {
        out.push(Source {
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
        });
    }
    if let Some(d) = facts.dropped.iter().find(|d| d.id == id) {
        out.push(Source {
            id: d.id.clone(),
            kind: String::new(),
            title: d.title.clone(),
            approved: "dropped".into(),
            by: d.left_out_by.clone(),
            seq: d.seq,
            at: String::new(),
            removed: false,
            record_missing: false,
            record: None,
        });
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
        });
    }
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
        });
    }
    out
}

/// The fields that hold something, or nothing when none does.
fn said(mut fields: Value) -> Option<Value> {
    let map = fields.as_object_mut()?;
    map.retain(|_, v| *v != json!("") && *v != json!([]));
    (!map.is_empty()).then_some(fields)
}

/// The items as text. The sources of an id are printed once, and an item further down says where they stand.
pub fn text(items: &[Read]) -> String {
    let here: BTreeSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
    let mut shown = BTreeMap::new();
    let texts: Vec<String> = items
        .iter()
        .map(|i| {
            let lines = i.lines_after(&shown, &here);
            for s in &i.sources {
                shown.entry(s.id.clone()).or_insert_with(|| i.id.clone());
            }
            lines.join("\n")
        })
        .collect();
    texts.join("\n\n")
}

/// The most text that one part holds, in bytes, unless one item alone is longer: what an agent reads in one go.
const PART: usize = 90_000;

/// The items split for their readers, whole and in their order: each part takes items until the next one would make it
/// too long. A source that items of two parts share is printed in both.
pub fn split(items: Vec<Read>) -> Vec<Vec<Read>> {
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
    /// The item as lines of text: its own words, then those of each source.
    pub fn lines(&self) -> Vec<String> {
        self.lines_after(&BTreeMap::new(), &BTreeSet::new())
    }

    fn as_beside(&self, on: Vec<String>) -> Beside {
        Beside {
            id: self.id.clone(),
            kind: self.kind.clone(),
            sentence: self.sentence.clone(),
            parts: self.parts.clone(),
            not_carried: self.not_carried,
            on,
        }
    }

    /// The same, with one line for the sources that an item above has shown: the id, and that item. `here` are the items
    /// that are printed with this one.
    fn lines_after(&self, shown: &BTreeMap<String, String>, here: &BTreeSet<&str>) -> Vec<String> {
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
                (_, 0) => out.push(t("oldrun.readback.no_from", &[])),
                (true, 1) => out.push(t("oldrun.readback.from_new", &[])),
                (true, _) => out.push(t("oldrun.readback.new_too", &[])),
                (false, _) => {}
            }
        }
        let mut above = BTreeSet::new();
        for s in &self.sources {
            match shown.get(&s.id) {
                None => out.extend(s.lines()),
                Some(item) if above.insert(&s.id) => out.push(t(
                    "oldrun.readback.source.above",
                    &[("id", &s.id), ("item", item)],
                )),
                Some(_) => {}
            }
        }
        for other in &self.beside {
            let printed = here.contains(other.id.as_str());
            let key = match (other.not_carried, printed) {
                (true, true) => "oldrun.readback.beside.not_carried.here",
                (true, false) => "oldrun.readback.beside.not_carried",
                (false, true) => "oldrun.readback.beside.here",
                (false, false) => "oldrun.readback.beside",
            };
            let on = other.on.join(", ");
            let of = [
                ("id", other.id.as_str()),
                ("on", &on),
                ("sentence", &other.sentence),
            ];
            out.push(t(key, &of));
            if !printed {
                out.extend(part_lines(&other.parts, "       "));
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
            "judge" if self.removed => "oldrun.readback.source.judged_removed",
            "judge" => "oldrun.readback.source.judged",
            "answer" => "oldrun.readback.source.answer",
            "rule" => "oldrun.readback.source.rule",
            "by_hand" => "oldrun.readback.source.by_hand",
            "unread" => "oldrun.readback.source.unread",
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
        match &self.record {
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
            None if self.approved == "human" || (self.approved == "judge" && !self.removed) => {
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
    fn an_item_stands_with_the_other_ones_on_its_sources_but_not_with_those_of_the_ledger() {
        let text = "# D\n\n## Promises\n\n- N-1 | promise | One.\n  from: R-1, R-2\n- N-2 | promise | Two.\n  from: R-2\n  more: Never at night.\n\n\
            ## Not carried\n\n- R-1 | partial | The rest is gone.\n\n## Kept\n\n- L-1 | note | Three.\n  from: R-1\n";
        let read =
            |text: &str| items(&old(), &[parse("d.md", text).unwrap()], &["N-1".into()]).remove(0);
        let one = read(text);
        let beside: Vec<(&str, Vec<&str>)> = one
            .beside
            .iter()
            .map(|b| (b.id.as_str(), b.on.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(beside, [("N-2", vec!["R-2"]), ("R-1", vec!["R-1"])]);
        let said = one.lines().join("\n");
        assert!(
            said.contains("Never at night.") && said.contains("The rest is gone."),
            "{said}"
        );
        // An edit, a removal or another item on one of its sources makes it another reading, and the ledger does not.
        for other in [
            text.replace("Never at night.", "Never."),
            text.replace(
                "- N-2 | promise | Two.\n  from: R-2\n  more: Never at night.\n",
                "",
            ),
            text.replace(
                "## Not carried",
                "- N-3 | promise | Four.\n  from: R-1\n\n## Not carried",
            ),
        ] {
            assert_ne!(read(&other).mark, one.mark, "{other}");
        }
        assert_eq!(read(&text.replace("Three.", "Five.")).mark, one.mark);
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
}

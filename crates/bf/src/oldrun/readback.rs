//! The new files read back: each item of a migration beside the text the human approved for every old id it
//! stands on. The check of a migration counts ids, so it passes a promise that lost half of its source. Whether
//! the words still say the same is for a reader to judge, and this puts both texts in one place for them. It
//! decides nothing and changes nothing.

use super::check::{from_ids, p_section_is_not_carried};
use super::facts::Facts;
use crate::flow::page::{Item, Page};
use crate::strings::{clean, t};
use serde::Serialize;
use serde_json::{json, Value};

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
    pub sentence: String,
    pub parts: Vec<(String, String)>,
    /// The item says why an old id is not carried.
    pub not_carried: bool,
    pub sources: Vec<Source>,
}

/// The items that name an old id, in the order of the files. `only` names the items to give, or none for all.
pub fn items(facts: &Facts, pages: &[Page], only: &[String]) -> Vec<Read> {
    pages
        .iter()
        .flat_map(|p| p.items.iter().map(move |i| (p, i)))
        .filter(|(_, i)| only.is_empty() || only.contains(&i.id))
        .filter_map(|(p, i)| read(facts, p, i))
        .collect()
}

fn read(facts: &Facts, page: &Page, item: &Item) -> Option<Read> {
    let not_carried = p_section_is_not_carried(&item.section);
    let mut ids = from_ids(item);
    if not_carried {
        ids.insert(0, item.id.clone());
    }
    ids.dedup();
    if ids.is_empty() {
        return None;
    }
    Some(Read {
        file: page.file.clone(),
        line: item.line,
        id: item.id.clone(),
        sentence: item.sentence.clone(),
        parts: item.parts.clone(),
        not_carried,
        sources: ids.iter().flat_map(|id| sources(facts, id)).collect(),
    })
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
            at: c.at.clone(),
            removed: c.removed,
            record_missing: false,
            record: c.record.clone(),
        });
    }
    for a in facts.answers.iter().filter(|a| a.question == id) {
        // The key of an option says nothing without its text, and stands in where the text is not known.
        let choice = if a.chosen.is_empty() { &a.choice } else { "" };
        out.push(Source {
            id: a.question.clone(),
            kind: "question".into(),
            title: a.title.clone(),
            approved: "answer".into(),
            by: String::new(),
            at: a.at.clone(),
            removed: false,
            record_missing: a.record_missing,
            record: said(
                json!({"question": a.title, "chosen": a.chosen, "choice": choice, "other": a.other,
                                "note": a.note, "words": a.words}),
            ),
        });
    }
    for r in facts.rules.iter().filter(|r| r.id == id) {
        out.push(Source {
            id: r.id.clone(),
            kind: "rule".into(),
            title: String::new(),
            approved: "rule".into(),
            by: r.how.clone(),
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

impl Read {
    /// The item as lines of text: its own words, then those of each source.
    pub fn lines(&self) -> Vec<String> {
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
        for (name, text) in &self.parts {
            let mut lines = text.lines();
            let first = lines.next().unwrap_or("");
            out.push(if name.is_empty() {
                format!("  {}", clean(first))
            } else {
                t("oldrun.readback.part", &[("name", name), ("text", first)])
            });
            out.extend(lines.map(|l| format!("    {}", clean(l))));
        }
        for s in &self.sources {
            out.extend(s.lines());
        }
        out
    }
}

impl Source {
    fn lines(&self) -> Vec<String> {
        let key = match self.approved.as_str() {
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
        let mut out = vec![t(
            key,
            &[
                ("id", &self.id),
                ("kind", &self.kind),
                ("by", &self.by),
                ("title", &self.title),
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
            ["N-1", "N-3", "R-3"],
            "an item with no old source is not read back"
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
            "R-1 (requirement), approved by gate:g1: Send the letter",
            "text: Only on weekdays.\n         Not on a holiday.",
            "* at most 3 a day",
            "* never at night",
            "R-2 (requirement), approved by gate:g1: Two",
            "changed by the judge in amend:A-2, not by the human: Two, judged",
        ] {
            assert!(first.contains(words), "{words}\n{first}");
        }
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
            "Q-1, a question the human answered.",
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
            "P-1, a rule that was accepted in the old run.",
            "text: Text of P-1",
            "P-2, a rule that was declined in the old run.",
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

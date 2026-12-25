//! Which item of the new files keeps a thing of the old run that is no approved text: an answer, a rule, what cannot be read, a
//! finding of the human that is still work, an open amendment, a change that only the judge approved, and a unit in flight or
//! parked. Only an item that carries the old id as its own does: it is of the kind that belongs to the thing, and its `from:` part
//! names that one and no other of the kind. An id that another item mentions, in its words or in its `from:` part, is a pointer.
//! It would still stand there when the item with the words is gone, so it keeps nothing.
//!
//! ```text
//! - L-7 | finding | The button is dead on a phone. It waits for a fix.
//!   from: K-5 r1.2
//! ```

use super::check::{from_ids, Gap};
use super::facts::{still_work, Facts, Finding, ANSWERED, SETTLED_BY_JUDGE};
use super::units::{lines_of, PINS, SEE};
use crate::flow::page::Item;
use std::collections::BTreeSet;

/// The kind of an item that keeps an answer of the human.
const ANSWER: &str = "answer";

/// The kind of an item that keeps a rule of the old run.
const RULE: &str = "rule";

/// The kind of an item that says what was found of a line or a file that cannot be read.
const UNREAD: &str = "unread";

const FINDING: &str = "finding";
const AMENDMENT: &str = "amendment";
const JUDGED: &str = "judged";
const UNIT: &str = "unit";

/// Whether the item keeps the human's answer to this question.
pub(super) fn keeps_answer(facts: &Facts, item: &Item, question: &str) -> bool {
    let is_answer = |id: &str| facts.answers.iter().any(|a| a.question == id);
    owns(facts, item, ANSWER, question, &is_answer)
}

/// Whether the item keeps this rule of the old run.
pub(super) fn keeps_rule(facts: &Facts, item: &Item, rule: &str) -> bool {
    let is_rule = |id: &str| facts.rules.iter().any(|r| r.id == id);
    owns(facts, item, RULE, rule, &is_rule)
}

/// Whether the item is of this kind and `id` is the one thing of that kind in its `from:` part. With two of them nobody
/// can tell which one is only pointed at, so neither is kept.
fn owns(facts: &Facts, item: &Item, kind: &str, id: &str, is_one: &dyn Fn(&str) -> bool) -> bool {
    let all = named_in_from(facts, item).into_iter();
    let named: BTreeSet<String> = all.filter(|x| is_one(x)).collect();
    item.kind.eq_ignore_ascii_case(kind) && named.len() == 1 && named.contains(id)
}

/// What the old engine calls a finding: its number begins again at each checkpoint.
pub(super) fn finding_id(f: &Finding) -> String {
    [f.checkpoint.as_str(), &f.id].join(" ")
}

/// The ids in the `from:` part of an item. A finding is one id of two words.
pub(super) fn named_in_from(facts: &Facts, item: &Item) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in from_ids(item) {
        let whole = out.last().map(|before| [before.as_str(), &word].join(" "));
        let whole = whole.filter(|id| facts.findings.iter().any(|f| finding_id(f) == *id));
        match whole {
            Some(id) => *out.last_mut().expect("a word before") = id,
            None => out.push(word),
        }
    }
    out
}

/// What is still open in the old run or cannot be read, each with the kind of the item that keeps it, its id, and the gap that
/// it is without one.
fn still_open(facts: &Facts) -> Vec<(&'static str, String, Gap)> {
    let mut out = Vec::new();
    for x in &facts.unread {
        out.push((UNREAD, x.id.clone(), Gap::Unread(x.clone())));
    }
    for f in facts.findings.iter().filter(|f| still_work(&f.state)) {
        let id = finding_id(f);
        let gap = match f.state.as_str() {
            ANSWERED => Gap::FindingAnswered { id: id.clone() },
            SETTLED_BY_JUDGE => Gap::FindingJudged { id: id.clone() },
            _ => Gap::Finding { id: id.clone() },
        };
        out.push((FINDING, id, gap));
    }
    for c in &facts.changed_by_judge {
        let (id, amend) = (c.id.clone(), c.amend.clone());
        out.push((JUDGED, id.clone(), Gap::Judged { id, amend }));
    }
    for a in facts.amendments.iter().filter(|a| a.state == "open") {
        let (id, title) = (a.amend.clone(), a.title.clone());
        out.push((AMENDMENT, id.clone(), Gap::Amendment { id, title }));
    }
    for u in &facts.units.parked {
        let unit = u.unit.clone();
        out.push((UNIT, unit.clone(), Gap::Parked { unit }));
    }
    for u in &facts.units.started_not_landed {
        let unit = u.unit.clone();
        out.push((UNIT, unit.clone(), Gap::InFlight { unit }));
    }
    out
}

/// The gaps of what is still open: a thing that no item keeps, and one whose items hold nothing but ids.
pub(super) fn open_gaps(facts: &Facts, items: &[&Item]) -> Vec<Gap> {
    let all = still_open(facts);
    let gap = |(kind, id, gap): &(&'static str, String, Gap)| {
        let is_one = |x: &str| all.iter().any(|(k, id, _)| k == kind && id == x);
        let by = items.iter().filter(|i| owns(facts, i, kind, id, &is_one));
        let says: Vec<bool> = by.map(|i| holds_words(facts, i)).collect();
        match says.is_empty() {
            true => Some(gap.clone()),
            false => (!says.contains(&true)).then(|| Gap::Bare { id: id.clone() }),
        }
    };
    all.iter().filter_map(gap).collect()
}

/// Whether a promise can rest on this id without naming units: the human said it, and it is no approved text.
pub(super) fn bears(facts: &Facts, id: &str) -> bool {
    facts.answers.iter().any(|a| a.question == id)
        || facts.rules.iter().any(|r| r.id == id)
        || facts.by_hand.iter().any(|x| x.id == id)
}

/// Whether the old run holds something of this id that a `from:` part may name.
pub(super) fn is_known(facts: &Facts, id: &str) -> bool {
    facts.approved.iter().any(|a| a.id == id)
        || facts.answers.iter().any(|a| a.question == id)
        || facts.rules.iter().any(|r| r.id == id)
        || facts.by_hand.iter().any(|x| x.id == id)
        || facts.unread.iter().any(|x| x.id == id)
        || facts.dropped.iter().any(|d| d.id == id)
        || facts.changed_by_judge.iter().any(|c| c.id == id)
        || facts.amendments.iter().any(|a| a.amend == id)
        || facts.findings.iter().any(|f| finding_id(f) == id)
        || is_unit(facts, id)
}

fn is_unit(facts: &Facts, id: &str) -> bool {
    let units = &facts.units;
    let mut open = units.parked.iter().chain(&units.started_not_landed);
    open.any(|u| u.unit == id)
}

/// Whether an item says anything besides ids of the old run.
pub(super) fn holds_words(facts: &Facts, item: &Item) -> bool {
    // The units at the end of a line, and the parts that name ids only, say nothing.
    let of_ids = ["", "from", PINS, SEE];
    let parts = item.parts.iter();
    let parts = parts.filter(|(name, _)| !of_ids.contains(&name.as_str()));
    let lines = lines_of(item).into_iter().map(|l| l.words);
    let texts: Vec<String> = lines.chain(parts.map(|(_, text)| text.clone())).collect();
    let mut words = texts
        .iter()
        .flat_map(|t| t.split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))))
        .map(|w| w.trim_matches(['.', '-', '_']))
        .filter(|w| !w.is_empty());
    let of_finding = |w: &str| {
        let mut all = facts.findings.iter();
        all.any(|f| f.id == w || f.checkpoint == w)
    };
    words.any(|w| !is_known(facts, w) && !of_finding(w))
}

#[cfg(test)]
mod tests {
    use crate::oldrun::check::{run, File, Gap};
    use crate::oldrun::facts::{Answer, Facts, Rule};
    use crate::oldrun::rules::Standing;

    /// Three answers and three rules, one for each word of the human on a rule.
    fn facts() -> Facts {
        let answer = |id: &str| Answer {
            question: id.into(),
            ..Answer::default()
        };
        let rule = |id: &str, how: &str| Rule {
            id: id.into(),
            how: how.into(),
            text: "Ask first.".into(),
            ..Rule::default()
        };
        Facts {
            answers: ["Q-1", "Q-2", "Q-3"].map(answer).into(),
            rules: vec![
                rule("P-1", "accepted"),
                rule("P-2", "declined"),
                rule("P-3", "retired"),
            ],
            ..Facts::default()
        }
    }

    const PROMISE: &str =
        "- N-1 | promise | One.\n  from: Q-1, Q-2, Q-3\n- N-2 | note | As the rule P-2 and Q-1 say.\n  more: The rules P-1 and P-3 too.\n";

    /// Each item points at every other answer and rule in its words, and a promise and a note name them all.
    const ITEMS: [(&str, &str); 6] = [
        (
            "Q-1",
            "- L-1 | answer | Three, as Q-2 and Q-3 say.\n  from: Q-1\n",
        ),
        (
            "Q-2",
            "- L-2 | answer | Blue, after Q-1 and the rule P-1.\n  from: Q-2, P-2\n",
        ),
        (
            "Q-3",
            "- L-3 | answer | Never.\n  from: Q-3\n  more: See Q-1, Q-2 and the rule P-3.\n",
        ),
        (
            "P-1",
            "- L-4 | rule | Accepted: ask first. It goes with P-2 and P-3.\n  from: P-1, Q-1\n",
        ),
        (
            "P-2",
            "- L-5 | rule | Declined: ask first. The answer Q-3 is why.\n  from: P-2\n",
        ),
        (
            "P-3",
            "- L-6 | Rule | Retired: ask first, once P-1 held.\n  from: P-3\n",
        ),
    ];

    fn gaps(records: &str, kept: &str) -> Vec<Gap> {
        let records = format!("# Design\n\n## Promises\n\n{records}");
        let ledger = format!("# Ledger\n\n## Kept\n\n- L-9 | note | Q-1, Q-2, Q-3 and the rules P-1, P-2, P-3 are kept.\n  from: Q-1\n{kept}");
        let file = |name, text, is_record| File {
            name,
            text,
            is_record,
        };
        let files = [
            file("design.md", records.as_str(), true),
            file("../ledger.md", ledger.as_str(), false),
        ];
        let in_force = Standing {
            files: vec![("CLAUDE.md".into(), "- Ask first.\n".into())],
            ..Standing::default()
        };
        run(&facts(), &files, &in_force, &|_, _| None).gaps
    }

    fn lost(id: &str) -> Gap {
        let facts = facts();
        match facts.rules.iter().find(|r| r.id == id) {
            Some(r) => Gap::Rule {
                id: r.id.clone(),
                how: r.how.clone(),
            },
            None => Gap::Answer {
                question: id.into(),
            },
        }
    }

    #[test]
    fn each_answer_and_rule_whose_item_is_deleted_is_a_gap_though_every_other_item_names_it() {
        let all = ITEMS.map(|(_, item)| item).concat();
        assert_eq!(gaps(PROMISE, &all), []);
        for (id, item) in ITEMS {
            assert_eq!(gaps(PROMISE, &all.replace(item, "")), [lost(id)], "{id}");
        }
    }

    #[test]
    fn an_item_of_another_kind_or_with_two_of_a_kind_keeps_nothing() {
        let all = ITEMS.map(|(_, item)| item).concat();
        let first = ITEMS[0].1;
        for other in [
            first.replace("| answer |", "| note |"),
            first.replace("| answer |", "| rule |"),
            first.replace("  from: Q-1\n", ""),
            first
                .replace("- L-1 |", "- Q-1 |")
                .replace("  from: Q-1\n", ""),
            first.replace("from: Q-1", "from: Q-2, Q-1"),
        ] {
            let found = gaps(PROMISE, &all.replace(first, &other));
            assert_eq!(found, [lost("Q-1")], "{other}");
        }
        // The other way round: an item that names a second rule keeps neither of them.
        let two = all.replace("from: P-2\n", "from: P-2, P-1\n");
        assert_eq!(gaps(PROMISE, &two), [lost("P-2")]);
    }
}

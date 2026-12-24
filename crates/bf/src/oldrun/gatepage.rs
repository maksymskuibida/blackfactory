//! What a gate of a moved run shows, and in which order: the contradictions between approved texts, the promises
//! that rest on no approved text, what is not carried, what only the judge approved, the proposed rules, and then the records, each promise with the old words it stands on behind a
//! fold. The page itself is laid out by [`crate::flowcmd::moved`].

use super::check::{from_ids, p_section_is_not_carried, says_new};
use super::coverage::{WayOut, Why};
use super::facts::{Approved, Facts, JudgedChange};
use super::pairs::{self, day, Contradiction, Found, Old, Side, Texts};
use super::plan_fields::Sum;
use super::sentences::collapsed;
use super::units::{added, lines_of, PINS};
use crate::flow::page::{Heading, Item, Page};
use crate::flowcmd::moved::Moved;
use crate::flowcmd::pagedata::{row_id, Entry, Section};
use crate::strings::t;
use std::collections::BTreeSet;

/// What the page is made of besides the records.
pub struct Given<'a> {
    pub facts: &'a Facts,
    /// The approved texts by their old id.
    pub texts: &'a Texts,
    /// The entries of the contradictions.
    pub pairs: &'a Found,
    /// The approved claims that go because the human said so.
    pub ways_out: &'a [WayOut],
    /// What no item names and only served the plan of the old flow.
    pub plan_fields: &'a [Sum],
    /// The old words that an item names, each with a line that says what they are.
    pub old_words: &'a dyn Fn(&Item) -> Vec<(String, String)>,
    /// A record of the old run as text.
    pub text: &'a dyn Fn(&serde_json::Value) -> String,
}

/// The records of a gate in the order of a moved run.
pub fn arrange(given: &Given, pages: &[Page]) -> Moved {
    let mut left: Vec<Page> = pages.to_vec();
    let (mut not_carried, mut new, mut answered) = (Vec::new(), Vec::new(), Vec::new());
    for page in &mut left {
        let promises: BTreeSet<String> = page.promises().iter().map(|i| i.id.clone()).collect();
        for mut item in std::mem::take(&mut page.items) {
            if pairs::is_contradiction(&item) {
                // Its section below is written from what was read of it.
                continue;
            }
            let old = (given.old_words)(&item);
            item.parts.retain(|(name, _)| name != PINS);
            let is_promise = promises.contains(&item.id);
            // A promise that rests on no approved text is new to the human, whatever its section says.
            if is_promise && old.is_empty() {
                match from_ids(&item).is_empty() {
                    true => new.push(item),
                    false => answered.push(item),
                }
                continue;
            }
            // The check lets a line name no unit only where the promise says that a part of it is new.
            let added = match is_promise && says_new(&item) {
                true => added(&item).join("\n"),
                false => String::new(),
            };
            if !added.is_empty() {
                item.parts.push((ADDED.to_string(), added));
            }
            let folds = old
                .into_iter()
                .map(|(name, text)| (FOLD.to_string(), under(name, &text)));
            item.parts.extend(folds);
            // A promise under this heading is a gap, and the page must not call it left out.
            if p_section_is_not_carried(&item.section) && !is_promise {
                // The check found these words in a message, unlike those of a promise.
                let names_units = lines_of(&item).iter().any(|l| !l.named.is_empty());
                for (name, _) in item.parts.iter_mut().filter(|_| names_units) {
                    if name == "said" {
                        *name = FOUND.to_string();
                    }
                }
                not_carried.push(item);
            } else {
                page.items.push(item);
            }
        }
        drop_empty(page);
        rename_ours(page);
    }
    let shown: BTreeSet<&str> = pages
        .iter()
        .flat_map(|p| &p.items)
        .map(|i| i.id.as_str())
        .collect();
    let pairs = given
        .pairs
        .entries
        .iter()
        .filter(|c| shown.contains(c.id.as_str()));
    let pairs = pairs.map(|c| contradiction(c, given.texts)).collect();
    let judged = given.facts.changed_by_judge.iter();
    let judged = judged.map(|c| judged_change(given, c)).collect();
    let parts = [
        section("pairs", pairs),
        section("ways_out", ways_out(given)),
        section("new", new.into_iter().map(as_it_is).collect()),
        section("answered", answered.into_iter().map(as_it_is).collect()),
        section(
            "not_carried",
            not_carried.into_iter().map(as_it_is).collect(),
        ),
        section("judged", judged),
        section(
            "plan_fields",
            given.plan_fields.iter().map(plan_field).collect(),
        ),
    ];
    Moved {
        first: parts.into_iter().flatten().collect(),
        pages: left,
        caution: String::new(),
        labels: LABELS
            .iter()
            .map(|(name, key)| (name.to_string(), t(key, &[])))
            .collect(),
    }
}

/// An item of the records as an entry of a section.
fn as_it_is(i: Item) -> Entry {
    Entry {
        id: i.id,
        kind: i.kind,
        sentence: i.sentence,
        parts: i.parts,
    }
}

/// The titles of the sections that the engine writes on this page.
const OURS: [&str; 9] = [
    "oldrun.gate.plan_fields.title",
    "oldrun.gate.ways_out.title",
    "oldrun.gate.answered.title",
    "oldrun.gate.new.title",
    "oldrun.gate.pairs.title",
    "oldrun.gate.not_carried.title",
    "oldrun.gate.judged.title",
    "flowcmd.page.rules.title",
    "flowcmd.page.open.title",
];

/// A section of the records with a title of the engine gets another one: what stands in it was compared by nobody.
fn rename_ours(page: &mut Page) {
    let ours: Vec<String> = OURS.iter().map(|key| t(key, &[]).to_lowercase()).collect();
    let other = |name: &mut String| {
        if ours.contains(&collapsed(name).to_lowercase()) {
            *name = t("oldrun.gate.of_records", &[("name", name)]);
        }
    };
    page.sections.iter_mut().for_each(|s| other(&mut s.name));
    page.items.iter_mut().for_each(|i| other(&mut i.section));
}

/// The parts of the entries here that are facts on the page, each with the key of its label.
const LABELS: [(&str, &str); 8] = [
    (FOUND, "oldrun.gate.fact.found"),
    (ADDED, "oldrun.gate.fact.added"),
    ("one", "oldrun.gate.fact.one"),
    ("other", "oldrun.gate.fact.other"),
    ("later", "oldrun.gate.fact.later"),
    ("proposal", "oldrun.gate.fact.proposal"),
    ("message", "oldrun.gate.fact.message"),
    ("said", "oldrun.gate.fact.said"),
];

/// Take out the groups and sections that hold nothing any more. One with a note stays, because the note is the records' own.
fn drop_empty(page: &mut Page) {
    let items = &page.items;
    for s in &mut page.sections {
        let name = s.name.clone();
        let holds = |g: &Heading| items.iter().any(|i| i.section == name && i.group == g.name);
        s.groups.retain(|g| holds(g) || !g.note.is_empty());
    }
    let holds = |s: &Heading| items.iter().any(|i| i.section == s.name);
    let says = |s: &Heading| !s.note.is_empty() || !s.groups.is_empty();
    let kept = |s: &Heading| holds(s) || (says(s) && !p_section_is_not_carried(&s.name));
    page.sections.retain(kept);
}

fn section(name: &str, entries: Vec<Entry>) -> Option<Section> {
    let of = |what: &str| t(&["oldrun.gate", name, what].join("."), &[]);
    (!entries.is_empty()).then(|| Section {
        name: of("title"),
        note: of("note"),
        entries,
    })
}

/// The part with words of the human that stand in a message of theirs.
const FOUND: &str = "found";

/// The part with the lines of a promise that rest on nothing approved.
const ADDED: &str = "added";

/// The part that stands behind a fold of its own on the page, named by its first line.
const FOLD: &str = "fold";

/// A line that says what a text is, and the text under it with its own lines.
fn under(line: String, text: &str) -> String {
    [line.as_str(), text].join("\n")
}

fn contradiction(c: &Contradiction, texts: &Texts) -> Entry {
    let side = |s: &Side| {
        let words = pairs::told(texts, s);
        let title = texts.get(&s.id).map_or("", Old::title);
        let of = [
            ("id", s.id.as_str()),
            ("date", &s.date),
            ("words", &words),
            ("title", title),
        ];
        t("oldrun.gate.side", &of)
    };
    let place = |s: &Side| {
        let text = texts.get(&s.id).map(|old| old.in_place(&s.words))?;
        let line = t("oldrun.gate.in_place", &[("id", &s.id)]);
        (!text.is_empty()).then(|| (FOLD.to_string(), under(line, &text)))
    };
    let later = pairs::later(c, texts).map(|id| t("oldrun.gate.later", &[("id", id)]));
    let picked = match (c.picked.is_empty(), c.message.is_some()) {
        (true, _) => t("oldrun.gate.waits", &[("proposed", c.proposed())]),
        (false, true) => t("oldrun.gate.picked", &[("picked", &c.picked)]),
        (false, false) => t("oldrun.gate.unconfirmed", &[("picked", &c.picked)]),
    };
    let parts = [
        ("one", side(&c.one)),
        ("other", side(&c.other)),
        ("later", later.unwrap_or_default()),
        ("proposal", c.proposal.clone()),
        ("state", picked),
        ("message", c.message.clone().unwrap_or_default()),
    ];
    Entry {
        id: c.id.clone(),
        kind: pairs::CONTRADICTION.into(),
        sentence: c.sentence.clone(),
        parts: parts
            .map(|(name, text)| (name.to_string(), text))
            .into_iter()
            .chain([&c.one, &c.other].into_iter().filter_map(place))
            .collect(),
    }
}

/// The approved claims that go on the word of the human, each with that word and the old text. The old text goes by a yes to
/// this page, so they see here what the session took their word for.
fn ways_out(given: &Given) -> Vec<Entry> {
    let one = |(at, way): (usize, &WayOut)| {
        let old = given.texts.get(&way.id);
        let title = old.map_or("", Old::title);
        let (key, entry, by, words) = match &way.why {
            Why::Pick { entry, by } => ("oldrun.gate.ways_out.pick", &**entry, &**by, ""),
            Why::Word(words) => ("oldrun.gate.ways_out.word", "", "", &**words),
        };
        let of = [
            ("id", way.id.as_str()),
            ("title", title),
            ("entry", entry),
            ("by", by),
            ("words", words),
        ];
        let named = [("id", way.id.as_str()), ("title", title)];
        let text = old.map_or(String::new(), |old| old.lines(Some(&way.units)));
        let fold = under(t("oldrun.gate.ways_out.text", &named), &text);
        Entry {
            id: row_id("goes", &[&*way.id, &*(at + 1).to_string()].join("-")),
            kind: "goes".into(),
            sentence: t(key, &of),
            parts: vec![
                ("message".into(), way.message.clone()),
                (FOLD.to_string(), fold),
            ],
        }
    };
    given.ways_out.iter().enumerate().map(one).collect()
}

/// A field that only served the plan of the old flow, with its counts, and what stands in it behind a fold.
fn plan_field(sum: &Sum) -> Entry {
    let line = t("oldrun.gate.plan_fields.values", &[("field", &sum.field)]);
    Entry {
        id: row_id("field", &sum.field),
        kind: "field".into(),
        sentence: sum.line(),
        parts: vec![(FOLD.to_string(), under(line, &sum.values()))],
    }
}

/// A change that only the judge approved, with both texts.
fn judged_change(given: &Given, c: &JudgedChange) -> Entry {
    let approved = given.facts.approved.iter().find(|a| a.id == c.id);
    let of = [
        ("id", c.id.as_str()),
        ("amend", c.amend.as_str()),
        ("date", day(&c.at)),
    ];
    let key = match (c.removed, approved.is_some()) {
        (true, _) => "oldrun.gate.judged.removed",
        (false, true) => "oldrun.gate.judged.changed",
        (false, false) => "oldrun.gate.judged.added",
    };
    let text = |record: &Option<serde_json::Value>| match record {
        Some(record) => (given.text)(record),
        None => t("oldrun.gate.judged.no_text", &[]),
    };
    let theirs = (!c.removed).then(|| text(&c.record));
    let both = [
        (
            "oldrun.gate.judged.yours",
            approved.map(|a| text(&a.record)),
        ),
        ("oldrun.gate.judged.theirs", theirs),
    ];
    let both = both
        .into_iter()
        .filter_map(|(key, text)| Some(under(t(key, &[]), &text?)));
    let verdicts = given.facts.judged.iter().filter(|j| j.subject == c.amend);
    let why: Vec<&str> = verdicts
        .flat_map(|j| &j.reasons)
        .map(String::as_str)
        .collect();
    let mut parts = vec![("why".to_string(), why.join(" "))];
    if c.seen {
        parts.push(("state".into(), t("oldrun.gate.judged.seen", &[])));
    }
    parts.extend(both.map(|text| (FOLD.to_string(), text)));
    Entry {
        id: row_id("judged", &c.id),
        kind: "judged".into(),
        sentence: t(key, &of),
        parts,
    }
}

/// What each approval of the human changed in the text of an id, one fold for each: the lines that went and the lines that came.
/// What the judge approved in between is not told here.
pub fn history(a: &Approved, text: &dyn Fn(&serde_json::Value) -> String) -> Vec<(String, String)> {
    let theirs = a.texts.iter().filter(|x| x.by == "human");
    let theirs: Vec<_> = theirs
        .filter_map(|x| Some((x, text(x.record.as_ref()?))))
        .collect();
    let told = theirs.windows(2).filter_map(|w| {
        let changed = changed_lines(&w[0].1, &w[1].1)?;
        let after = w[1].0;
        let (what, by) = after.source.split_once(':').unwrap_or(("", &after.source));
        let of = [("by", by), ("date", day(&after.at))];
        let key = match what {
            "amend" => "oldrun.gate.history.amend",
            _ => "oldrun.gate.history.gate",
        };
        Some((t(key, &of), changed))
    });
    told.collect()
}

/// The lines that only one of the two texts has, those of the first text first. The number of an entry does not count, because an
/// entry that goes gives the ones below it another. Nothing when no line differs.
fn changed_lines(before: &str, after: &str) -> Option<String> {
    let bare = |line: &str| {
        let numbered = line.split_once(". ");
        let entry = numbered.filter(|(n, _)| n.chars().all(|c| c.is_ascii_digit()));
        entry.map_or(line, |(_, rest)| rest).to_string()
    };
    let lines = |text: &str| -> Vec<String> { text.lines().map(bare).collect() };
    let (was, now) = (lines(before), lines(after));
    let only = |of: &[String], other: &[String]| {
        let gone = of.iter().filter(|l| !other.contains(l));
        gone.cloned().collect::<Vec<_>>().join("\n")
    };
    let sides = [
        ("oldrun.gate.history.was", only(&was, &now)),
        ("oldrun.gate.history.now", only(&now, &was)),
    ];
    let told = sides.into_iter().filter(|(_, text)| !text.is_empty());
    let told: Vec<String> = told.map(|(key, text)| under(t(key, &[]), &text)).collect();
    let same = collapsed(before) == collapsed(after);
    match told.is_empty() {
        true if same => None,
        // Lines that only changed their order, or one of two equal lines that went: both texts say it.
        true => Some(
            [
                under(t("oldrun.gate.history.was", &[]), before),
                under(t("oldrun.gate.history.now", &[]), after),
            ]
            .join("\n"),
        ),
        false => Some(told.join("\n")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::facts::{Judged, Text};
    use super::super::units::Unit;
    use super::*;
    use crate::flow::page::parse;
    use serde_json::{json, Value};

    fn text(v: &Value) -> String {
        v["text"].as_str().unwrap_or("").to_string()
    }

    fn approved(id: &str, texts: &[(&str, &str, &str)]) -> Approved {
        let of = |(source, by, words): &(&str, &str, &str)| Text {
            source: source.to_string(),
            by: by.to_string(),
            at: "2026-02-03T08:00:00Z".into(),
            record: Some(json!({"text": words})),
            ..Text::default()
        };
        let all: Vec<Text> = texts.iter().map(of).collect();
        let last = all.iter().rev().find(|x| x.by == "human").unwrap();
        Approved {
            id: id.into(),
            at: last.at.clone(),
            record: last.record.clone(),
            texts: all.clone(),
            ..Approved::default()
        }
    }

    const FILE: &str = "# D\n\n## Promises\n\n- N-1 | promise | It goes out by day.\n  from: R-2\n- N-5 | promise | It has a stamp.\n  from: new\n\n## Not carried\n\n- R-3 | dropped | Nobody asked.\n- N-9 | promise | Hidden.\n\n## Contradictions\n\n- X-1 | contradiction | Day or night.\n  one: R-1, 2026-02-03\n    At night.\n  other: R-2, 2026-02-03\n    By day.\n  proposal: R-2 holds, because it is shorter.\n";

    fn moved(file: &str, message: Option<&str>) -> Moved {
        let facts = Facts {
            approved: vec![approved(
                "R-1",
                &[
                    ("gate:g1", "human", "Never."),
                    ("amend:A-1", "human", "At night."),
                ],
            )],
            changed_by_judge: vec![JudgedChange {
                id: "R-1".into(),
                amend: "A-2".into(),
                at: "2026-03-04T08:00:00Z".into(),
                record: Some(json!({"text": "At noon."})),
                seen: true,
                ..JudgedChange::default()
            }],
            judged: vec![Judged {
                kind: "amend.judge".into(),
                subject: "A-2".into(),
                verdict: "keep".into(),
                reasons: vec!["It is brighter.".into()],
                seen: false,
                seq: 9,
                at: String::new(),
            }],
            ..Facts::default()
        };
        let old = |id: &str, field: &str, texts: &[&str]| {
            let all = std::iter::once(("title", "Hours")).chain(texts.iter().map(|x| (field, *x)));
            let unit = |(at, (field, text)): (usize, (&str, &str))| Unit {
                n: at + 1,
                field: field.into(),
                under: Vec::new(),
                text: text.into(),
            };
            let old = Old {
                units: all.enumerate().map(unit).collect(),
                at: "2026-02-03T08:00:00Z".into(),
            };
            (id.to_string(), old)
        };
        let texts = Texts::from([
            old("R-1", "not_covered", &["At night.", "Soon."]),
            old("R-2", "text", &["By day."]),
        ]);
        let page = parse("d.md", file).unwrap();
        let against = pairs::Against {
            texts: &texts,
            said: &|_, _| message.map(str::to_string),
        };
        let given = Given {
            facts: &facts,
            texts: &texts,
            pairs: &pairs::look(&against, &[(&page, true)]),
            ways_out: &[],
            plan_fields: &[],
            old_words: &|i| match i.id.as_str() {
                "N-5" => Vec::new(),
                id => vec![(format!("Old words of {id}"), "Old.".to_string())],
            },
            text: &text,
        };
        arrange(&given, &[page])
    }

    fn part<'a>(e: &'a Entry, name: &str) -> &'a str {
        let found = e.parts.iter().find(|(n, _)| n == name);
        found.map_or("", |(_, v)| v)
    }

    #[test]
    fn what_the_human_has_to_look_at_stands_first_and_each_item_has_its_old_words() {
        let m = moved(FILE, None);
        let names: Vec<&str> = m.first.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Contradictions",
                "New promises",
                "Not carried",
                "Decided without you"
            ]
        );
        let x = &m.first[0].entries[0];
        assert_eq!(
            part(x, "one"),
            "R-1 (Hours), approved on 2026-02-03: At night."
        );
        assert_eq!(part(x, FOLD), "Where it stands in R-1\nBeside it, 1 (title): Hours\n2 (not_covered): At night.\nBeside it, 3 (not_covered): Soon.");
        assert!(
            part(x, "state").contains("takes the proposal, R-2"),
            "{}",
            part(x, "state")
        );
        assert_eq!(part(&m.first[2].entries[0], FOLD), "Old words of R-3\nOld.");
        assert_eq!(m.first[1].entries[0].id, "N-5");
        let judged = &m.first[3].entries[0];
        assert!(
            judged.sentence.contains("A-2 on 2026-03-04")
                && part(judged, "state").contains("saw it")
        );
        let folds: Vec<&str> = judged
            .parts
            .iter()
            .filter(|(n, _)| n == FOLD)
            .map(|(_, v)| v.as_str())
            .collect();
        assert!(
            folds[0].ends_with("At night.") && folds[1].ends_with("At noon."),
            "{folds:?}"
        );
        // A promise is never called left out: it stays among the records, under a title that is not the engine's.
        let left: Vec<&str> = m.pages[0]
            .sections
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(left, ["Promises", "Not carried, from the records"]);
        let ids: Vec<&str> = m.pages[0].items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["N-1", "N-9"]);
        assert!(m.pages[0].items[0]
            .parts
            .contains(&(FOLD.to_string(), "Old words of N-1\nOld.".to_string())));
    }

    #[test]
    fn a_section_of_the_records_never_stands_under_a_title_of_the_engine() {
        for title in ["Decided without you", "CONTRADICTIONS", "Open list"] {
            let m = moved(&FILE.replace("## Promises", &format!("## {title}")), None);
            assert_eq!(
                m.pages[0].sections[0].name,
                format!("{title}, from the records")
            );
            assert_eq!(m.pages[0].items[0].section, m.pages[0].sections[0].name);
        }
    }

    #[test]
    fn a_pick_stands_with_the_whole_message_of_the_human_or_as_nobodys() {
        let picked = [FILE, "  picked: R-1\n  said: At night.\n"].concat();
        let m = moved(&picked, Some("For X-1: At night."));
        let x = &m.first[0].entries[0];
        assert!(part(x, "state").starts_with("The session entered R-1 as your pick"));
        assert_eq!(part(x, "message"), "For X-1: At night.");
        let m = moved(&picked, None);
        let x = &m.first[0].entries[0];
        assert!(part(x, "state").contains("finds no message of yours"));
        assert_eq!(part(x, "message"), "");
    }

    #[test]
    fn an_amended_text_has_only_the_lines_that_changed_and_nothing_of_the_judge() {
        let texts = [
            ("gate:g1", "human", "T\n1. One.\n2. Two."),
            ("amend:A-1", "human", "T\n1. Two.\n2. Three."),
            ("amend:A-2", "judge", "No."),
        ];
        let told = history(&approved("R-1", &texts), &text);
        assert_eq!(
            told,
            [(
                "Changed by amendment A-1 on 2026-02-03".to_string(),
                "Before:\nOne.\nAfter:\nThree.".to_string()
            )]
        );
        assert_eq!(changed_lines("T\nOne.", "T\nOne."), None);
        let order = changed_lines("T\nOne.\nTwo.", "T\nTwo.\nOne.").unwrap();
        assert_eq!(order, "Before:\nT\nOne.\nTwo.\nAfter:\nT\nTwo.\nOne.");
    }
}

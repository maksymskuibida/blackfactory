//! The readings of a migration: what readers who did not write it said of each item against its sources.
//!
//! The check of a migration counts ids. Whether a promise still says what its sources say, somebody has to read, and
//! this module holds what they found: a verdict for each item, tied to the text of the item and of its sources. An
//! edit of either makes the item unread again. The lines lie in the log of the new intent, never in the old one.
//! This module is pure: it decides nothing about who may read ([`crate::cli`] asks the guard for the caller).

use super::readback::{Read, Source};
use crate::flowcmd::events::{CLEARED, DECISION_ADDED, FAILS};
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Somebody asked for a reading. `run`, `asker`, `items` (how many there were to read), and the token's hash.
/// No numbers.
pub const ASKED: &str = "oldrun.reading.asked";
/// A reader's verdicts. `run`, `reading` (a name for this line, which a clearing uses), `by`, `agent_type`, and `items`: for each its `id`, `pass`, `said`, `fp`, the
/// fingerprint of the texts that were read, and `answers`, the hash of each answer as it was shown. No numbers: the ids are those of the new files.
pub const RECORDED: &str = "oldrun.reading.recorded";

/// How many characters a reader copies.
const MARK: usize = 12;

/// The part of a verdict that names the texts it is about.
pub const MARK_PART: &str = "mark";

/// The fingerprint of an item with everything its reading rests on: its own text, its sources, and the other items on
/// the same sources, where a condition may stand that this one leaves out.
pub fn fingerprint(item: &Read) -> String {
    let mut sources: Vec<Value> = item.sources.iter().map(lasting).collect();
    sources.sort_by_key(Value::to_string);
    let all = json!({"id": item.id, "kind": item.kind, "sentence": item.sentence, "parts": item.parts,
        "not_carried": item.not_carried, "sources": sources, "beside": item.beside});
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
        "record": record})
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

/// What the read-back prints for the texts of an item, and a verdict names: a hash of all that a reader sees.
pub fn mark(item: &Read) -> String {
    let all = json!([fingerprint(item), answers(item)]);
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
    pub what: What,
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
                what: What::Cleared(text(line, "id"), names(&cleared[FAILS])),
            });
        }
    }
    out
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
    /// Items whose "fail" the main session cleared, each with the entry on the human's list.
    pub cleared: Vec<(String, String)>,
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
            cleared || now.iter().all(|(id, hash)| v.answers.get(id) == Some(hash))
        };
        let of_text: Vec<&Verdict> = verdicts
            .iter()
            .filter(|v| v.id == item.id && v.fp == fp && as_seen(v))
            .collect();
        let mut answered = BTreeSet::new();
        for v in &of_text {
            if let What::Cleared(entry, fails) = &v.what {
                answered.extend(fails);
                out.cleared.push((item.id.clone(), entry.clone()));
            }
        }
        let passed = of_text.iter().any(|v| v.what == What::Passed);
        let mut fails = Vec::new();
        for v in of_text.iter().filter(|v| !answered.contains(&v.reading)) {
            if let What::Failed(said) = &v.what {
                fails.push(said.as_str());
                let of_item = out.fails.entry(item.id.clone()).or_default();
                of_item.push(v.reading.clone());
            }
        }
        item.reading = if !fails.is_empty() {
            out.failed.push((item.id.clone(), fails.join(" ")));
            "failed"
        } else if passed {
            out.passed += 1;
            "passed"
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
        self.failed.is_empty() && self.unread.is_empty()
    }

    pub fn json(&self) -> Value {
        let failed: Vec<&String> = self.failed.iter().map(|(id, _)| id).collect();
        let cleared = self.cleared.iter();
        let cleared: Vec<Value> = cleared
            .map(|(id, entry)| json!({"id": id, "entry": entry}))
            .collect();
        json!({"needed": self.needed, "passed": self.passed, "failed": failed, "unread": self.unread,
            "cleared": cleared})
    }

    /// The counts and whose step is next, as lines for a person.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![t(
            "oldrun.reading.sum",
            &[
                ("needed", &self.needed.to_string()),
                ("passed", &self.passed.to_string()),
                ("failed", &self.failed.len().to_string()),
                ("unread", &self.unread.len().to_string()),
            ],
        )];
        for (id, said) in &self.failed {
            out.push(t("oldrun.reading.failed", &[("id", id), ("said", said)]));
        }
        if !self.unread.is_empty() {
            let ids = self.unread.join(", ");
            out.push(t("oldrun.reading.unread", &[("ids", &ids)]));
        }
        for (id, entry) in &self.cleared {
            out.push(t("oldrun.reading.cleared", &[("id", id), ("entry", entry)]));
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
}

/// One verdict as the reader's file has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub id: String,
    pub pass: bool,
    pub sentence: String,
    pub mark: String,
}

/// The `items` of the line that records these verdicts, or what is wrong with them.
pub fn recorded(items: &[Read], said: &[Said]) -> Result<Vec<Value>, Unfit> {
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
        out.push(
            json!({"id": v.id, "pass": v.pass, "said": v.sentence, "fp": fingerprint(item),
            "answers": answers(item)}),
        );
    }
    match unfit == Unfit::default() {
        true => Ok(out),
        false => Err(unfit),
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
            kind: "promise".into(),
            sentence: sentence.into(),
            parts: vec![("from".into(), "R-1".into())],
            promise: true,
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
            }],
            beside: Vec::new(),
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
        };
        let items = recorded(std::slice::from_ref(item), &[said]).unwrap();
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
        };
        let all = [
            said("N-1", ""),
            said("N-9", &one.mark),
            said("N-1", &one.mark),
        ];
        let unfit = recorded(&[one], &all).unwrap_err();
        assert_eq!(
            (unfit.unknown, unfit.other_text),
            (vec!["N-9".to_string()], vec!["N-1".to_string()])
        );
    }
}

//! What `bf gate open` asks about the old runs that are being moved into the intent in hand, and the words of the human that a
//! pick is checked against.

use super::files::{is_record, texts_of};
use super::{check_cmd, facts_of};
use crate::context::caller::origin::{Recorded, Transcripts};
use crate::flow::page::{Item, Page};
use crate::flowcmd::moved::Moved;
use crate::oldrun::coverage::WayOut;
use crate::oldrun::facts::{Approved, Facts};
use crate::oldrun::gatepage::{arrange, history, pointer, Given, Kind, Lines, Rewritten};
use crate::oldrun::pairs::{approved_texts, day, disputed, Found, Texts};
use crate::oldrun::plan_fields::{self, Sum};
use crate::oldrun::readback::conditions;
use crate::oldrun::rules::Standing;
use crate::oldrun::sentences::{collapsed, says};
use crate::oldrun::{check, detect, moving_here, state, units};
use crate::refusal::{from_key, R};
use crate::state::fold::Turn;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The messages of the human in the log of an intent.
pub(super) struct Said {
    p: Project,
    turns: Vec<Turn>,
}

impl Said {
    /// Those of the intent that `cx` is open on. A session that another one started gets its messages from that one.
    pub(super) fn of(cx: &mut Cx) -> R<Said> {
        let p = cx.project().clone();
        let st = cx.state()?;
        let typed = |t: &&Turn| !t.unsealed && !st.absent_nested.contains(&t.session);
        let turns = st.turns.iter().filter(typed).cloned().collect();
        Ok(Said { p, turns })
    }

    /// The message that holds these words and answers the entry with these ids, as the page shows it: it names one of them, or the
    /// question it was picked for does.
    pub(super) fn answers(&self, words: &str, ids: &[&str]) -> Option<String> {
        let names = |text: &str| ids.iter().any(|id| check::mentions(text, id));
        let fits = |x: &&Turn| names(&x.about()) && says(&x.text, words);
        let fitting: Vec<&Turn> = self.turns.iter().rev().filter(fits).collect();
        let asked = fitting.iter().map(|x| Recorded::of_turn(x));
        let transcripts = Transcripts::of(&self.p).expecting(asked);
        // This is no word that decides: the page only shows it. The transcript of an old run may be gone by now, so a
        // message is left out only when a row says that the human did not type it.
        let is_marked = |x: &Turn| transcripts.marked_untyped(Recorded::of_turn(x)).is_some();
        let found = fitting.into_iter().find(|x| !is_marked(x))?;
        let text = collapsed(&found.text);
        Some(match found.picked {
            false => text,
            true => t(
                "oldrun.gate.message",
                &[("text", &text), ("question", &collapsed(&found.asked))],
            ),
        })
    }
}

/// The old runs that are being moved into one intent, as its gates show them.
pub(crate) struct Move {
    facts: Facts,
    pairs: Found,
    ways_out: Vec<WayOut>,
    plan_fields: Vec<Sum>,
    caution: String,
    /// How many files the records have.
    files: usize,
}

impl Move {
    /// Those of the intent in hand, or nothing when no old run is on its way there. The gate `gate` does not open while the
    /// check of one of them finds a gap, because a yes would cover it.
    pub(crate) fn into(cx: &mut Cx, gate: &str) -> R<Option<Move>> {
        let p = cx.project().clone();
        let records = p.records_dir();
        let mut all: Option<Move> = None;
        for run in moving_here(&p) {
            let Some((space, intent)) = state::split_run(&run) else {
                continue;
            };
            let Some(log) = detect::log_file(&p.root, space, intent) else {
                continue;
            };
            let f = facts_of(cx, &run, space, intent, &log)?;
            let texts = texts_of(&records, &run)?;
            let looked = check_cmd::look(cx, &f, &records.to_string_lossy(), &texts)?;
            let known = all.as_ref().map(|m| approved_texts(&m.facts));
            let twice: Vec<String> = approved_texts(&f)
                .into_keys()
                .filter(|id| known.as_ref().is_some_and(|k| k.contains_key(id)))
                .collect();
            if !looked.ok() || !twice.is_empty() {
                let dir = crate::remote::shown_dir(&records);
                let gaps = looked.gaps().to_string();
                let key = match twice.is_empty() {
                    true => "oldrun.gate.closed",
                    false => "oldrun.gate.twice",
                };
                let ids = twice.join(", ");
                let of = [
                    ("name", gate),
                    ("run", &run),
                    ("dir", &dir),
                    ("gaps", &gaps),
                    ("ids", &ids),
                ];
                return Err(from_key(key, &of));
            }
            // The page would not say what had to be read, or what it has shown before, and is there no more. The end of the move
            // refuses over it, and then the human would have to approve twice.
            if !looked.readings.left.is_empty() {
                let of = [
                    ("name", gate),
                    ("run", run.as_str()),
                    ("dir", &*crate::remote::shown_dir(&records)),
                    ("what", &*looked.readings.left_lines().join(" ")),
                ];
                return Err(from_key("oldrun.gate.left", &of));
            }
            let rules = Standing::of(&p, Some(p.space()))?.waiting(&run, &looked.report.rules);
            if !rules.is_empty() {
                let ids: Vec<&str> = rules.keys().map(String::as_str).collect();
                let of = [
                    ("name", gate),
                    ("run", run.as_str()),
                    ("ids", &ids.join(", ")),
                ];
                return Err(from_key("oldrun.gate.rules", &of));
            }
            let unread = looked.readings.needed - looked.readings.passed;
            let of = [("run", run.as_str()), ("n", &unread.to_string())];
            let caution = match unread {
                0 => String::new(),
                _ => t("oldrun.gate.unread", &of),
            };
            match &mut all {
                None => {
                    all = Some(Move {
                        facts: f,
                        pairs: looked.pairs,
                        ways_out: looked.report.ways_out,
                        plan_fields: looked.report.plan_fields,
                        caution,
                        files: texts
                            .iter()
                            .filter(|(name, _)| is_record(&records, name))
                            .count(),
                    });
                }
                Some(all) => {
                    all.ways_out.extend(looked.report.ways_out);
                    plan_fields::add(&mut all.plan_fields, looked.report.plan_fields);
                    all.facts.approved.extend(f.approved);
                    all.facts.changed_by_judge.extend(f.changed_by_judge);
                    all.facts.judged.extend(f.judged);
                    all.caution = [all.caution.as_str(), &caution]
                        .join(" ")
                        .trim()
                        .to_string();
                }
            }
        }
        Ok(all)
    }

    /// The records in the order of their page.
    pub(crate) fn arrange(&self, pages: &[Page]) -> Moved {
        let texts = approved_texts(&self.facts);
        let given = Given {
            facts: &self.facts,
            texts: &texts,
            pairs: &self.pairs,
            ways_out: &self.ways_out,
            plan_fields: &self.plan_fields,
            old_words: &|item| self.old_words(&texts, item),
            conditions: &self.conditions(&texts, pages),
            lines: self.lines(&texts),
            text: &text_of,
        };
        let of = [
            ("n", &*pages.len().to_string()),
            ("all", &*self.files.to_string()),
        ];
        let some = match pages.len() < self.files {
            true => t("oldrun.gate.some", &of),
            false => String::new(),
        };
        let mut moved = arrange(&given, pages);
        let words = [&moved.caution, &some, &self.caution];
        let words = words.into_iter().filter(|x| !x.is_empty());
        moved.caution = words.map(String::as_str).collect::<Vec<_>>().join("\n");
        moved
    }

    /// Which condition lines of the promises are the approved words.
    fn conditions(&self, texts: &Texts, pages: &[Page]) -> Lines {
        let mut out = Lines::default();
        let disputed = disputed(texts, &self.pairs.entries);
        for item in pages.iter().flat_map(Page::promises) {
            // A line that names no unit is told apart where the promise stands.
            let lines = conditions(texts, item, &disputed).into_iter();
            for line in lines.filter(|l| !l.units.is_empty()) {
                if line.kept {
                    out.kept += 1;
                    out.alone += usize::from(!line.proven);
                    continue;
                }
                out.rewritten.push(Rewritten {
                    promise: item.id.clone(),
                    words: line.words,
                    kind: Kind::of(&line.units, &disputed),
                    units: line.units,
                });
            }
        }
        out
    }

    /// What each approval of the human changed in the text of an id.
    fn changes_of(&self, id: &str) -> Vec<(String, String)> {
        let amended = self.facts.approved.iter().find(|a| a.id == id);
        amended.map(|a| history(a, &text_of)).unwrap_or_default()
    }

    /// Every approved text and each change of it, line by line, by the name that the folds point at them with.
    fn lines(&self, texts: &Texts) -> Vec<(String, Vec<String>)> {
        let mut out = Vec::new();
        for (id, old) in texts {
            out.push((id.clone(), old.all_lines()));
            for (at, (_, text)) in self.changes_of(id).into_iter().enumerate() {
                let lines = text.lines().map(str::to_string).collect();
                out.push((change_name(id, at), lines));
            }
        }
        out
    }

    /// The units that an item names, and of an old id that it names without units the whole text, each with what an amendment
    /// changed.
    fn old_words(&self, texts: &Texts, item: &Item) -> Vec<String> {
        let mut named: BTreeMap<String, Option<BTreeSet<usize>>> = BTreeMap::new();
        for line in units::lines_of(item) {
            for of in &line.named {
                let old = texts.get(&of.id);
                let numbers = old
                    .and_then(|old| of.numbers(&old.units))
                    .unwrap_or_default();
                let all = named
                    .entry(of.id.clone())
                    .or_insert_with(|| Some(BTreeSet::new()));
                all.iter_mut().for_each(|all| all.extend(&numbers));
            }
        }
        for id in check::from_ids(item) {
            named.entry(id).or_insert(None);
        }
        if check::p_section_is_not_carried(&item.section) {
            named.entry(item.id.clone()).or_insert(None);
        }
        let mut out = Vec::new();
        for (id, numbers) in named {
            let Some(old) = texts.get(&id) else {
                continue;
            };
            let of = [
                ("id", id.as_str()),
                ("date", day(&old.at)),
                ("title", old.title()),
            ];
            let none = BTreeSet::new();
            let marks = numbers.as_ref().unwrap_or(&none);
            let shown = old.shown_with(numbers.as_ref());
            let name = t("oldrun.gate.old_text", &of);
            out.push(pointer(&name, &id, marks, &shown));
            let changes = self.changes_of(&id).into_iter().enumerate();
            out.extend(
                changes.map(|(at, (name, _))| pointer(&name, &change_name(&id, at), &none, &none)),
            );
        }
        out
    }
}

/// How the page names the change of a text. No id has a blank in it.
fn change_name(id: &str, at: usize) -> String {
    [id, &*(at + 1).to_string()].join(" ")
}

/// A record of the old run as text, one unit on a line.
fn text_of(record: &Value) -> String {
    let old = Approved {
        record: Some(record.clone()),
        ..Approved::default()
    };
    let lines = units::units(&old).into_iter().map(|u| {
        let of = [("field", u.field.as_str()), ("text", &u.words())];
        t("oldrun.pair.in_place", &of)
    });
    lines.collect::<Vec<_>>().join("\n")
}

//! The lines of an intent's log, read in order into the events that the deciding function takes and the words that a
//! page shows beside them. A line of a kind this engine does not know, or one that lacks what its kind needs, is left
//! out.

use super::flow::{
    acts_in, approved_texts, changes_of, content_from_json, decision_text, gate_kind_of, mode_of,
    put_before, s, strings_of, Asked, Built, Decoded, EntryText, Filed, LastYes, Opened, Pair,
    VerdictText, MANIFEST, PAGE_HASH, REPORT, SHOWS, UNSEALED,
};
use super::rounds::{self, Round};
use super::said::{Again, Said};
use super::snapshot::from_json;
use crate::flow::decide::{
    abandoned_entry, in_ranges, Act, Ev, GateKind, Shown, VerdictKind, VerifyItem,
};
use crate::log::kinds::flow::{CHECKS, OUTSIDE_GIT, SETTLES};
use crate::log::kinds::{Flow, Human, Name, Verify};
use crate::store::accepted::RAW;
use crate::strings::t;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Read the lines of the log in order.
pub fn decode(lines: &[Value]) -> Decoded {
    decode_with(lines, &BTreeSet::new(), &BTreeMap::new())
}

/// The same, with what the fold of the log says: the positions of the `word.recorded` lines whose human turn
/// counted (`State::human_words`; a word line that is not among them is read as not the human's), and the
/// lines that moved the absent flag (`State::absent_moves`).
pub fn decode_with(
    lines: &[Value],
    human_words: &BTreeSet<u64>,
    absent_moves: &BTreeMap<u64, bool>,
) -> Decoded {
    let borders = borders(lines);
    let mut reader = Reader::new(human_words);
    for (at, ev) in lines.iter().enumerate() {
        let seq = seq_of(ev);
        if !borders.is_empty() {
            reader.part(ev, seq, &borders);
        }
        if let Some(&on) = absent_moves.get(&seq) {
            let turn = number(ev, "turn").unwrap_or(0);
            reader.back = (!on).then_some(turn);
            reader.out.events.push(Ev::Absent { on, turn });
        }
        reader.take(at, seq, ev);
    }
    reader.leave_out_old_proof();
    let Reader { mut out, hides, .. } = reader;
    // Whatever a caller adds comes after all of it, and knows it.
    if !hides.is_empty() {
        out.events.push(Ev::Part {
            part: lines.last().map_or(0, seq_of) + 1,
            hides: Vec::new(),
        });
    }
    out
}

fn number(ev: &Value, field: &str) -> Option<u64> {
    ev.get(field).and_then(|n| n.as_u64())
}

fn seq_of(ev: &Value) -> u64 {
    number(ev, "seq").unwrap_or(0)
}

fn is_true(ev: &Value, field: &str) -> bool {
    ev.get(field).and_then(|b| b.as_bool()) == Some(true)
}

/// Each item of a list of objects.
fn items_of<T>(ev: &Value, item: impl Fn(&Value) -> T) -> Vec<T> {
    let items = ev.get("items").and_then(|i| i.as_array());
    items.into_iter().flatten().map(item).collect()
}

/// Where a part of the log begins that a moved line did not know, or ends: the first line of each, and the first
/// line after it. Empty when no line was moved.
fn borders(lines: &[Value]) -> BTreeSet<u64> {
    lines
        .iter()
        .flat_map(put_before)
        .flat_map(|(from, to)| [from, to + 1])
        .collect()
}

/// What is read so far, and what a later line needs of the ones before it.
struct Reader<'a> {
    out: Decoded,
    human_words: &'a BTreeSet<u64>,
    /// The turn whose words ended the absent flag, while no newer message of the human has come: the reminder
    /// to show the list first is for that turn only.
    back: Option<u64>,
    /// The human's messages, each with the question it answers.
    messages: BTreeMap<u64, (&'a str, String)>,
    /// The changes on the page of each gate that has no link yet.
    on_page: BTreeMap<String, Vec<Shown>>,
    /// The text of the policy that the last edit left.
    policy: String,
    /// The position of the newest opening of each gate.
    opened_at: BTreeMap<String, u64>,
    /// The lines of the articles of the newest opening of each gate.
    articles: BTreeMap<String, Vec<u64>>,
    /// The messages that a sync moved, each with the lines it did not know.
    moved: BTreeMap<u64, Vec<(u64, u64)>>,
    /// The lines that the line in hand did not know.
    hides: Vec<(u64, u64)>,
    /// The records of an engine that let a verifier bring its own commands: the place of each among the events, and which
    /// of its items rest on receipts.
    old_records: Vec<(usize, Vec<bool>)>,
    /// How many events there were at the last yes of the human to a final gate.
    final_yes: usize,
    /// The entries about files of an old run that git does not keep, each with its run.
    outside: BTreeMap<String, String>,
}

impl<'a> Reader<'a> {
    fn new(human_words: &'a BTreeSet<u64>) -> Reader<'a> {
        Reader {
            out: Decoded::default(),
            policy: String::new(),
            human_words,
            back: None,
            messages: BTreeMap::new(),
            on_page: BTreeMap::new(),
            opened_at: BTreeMap::new(),
            articles: BTreeMap::new(),
            moved: BTreeMap::new(),
            hides: Vec::new(),
            old_records: Vec::new(),
            final_yes: 0,
            outside: BTreeMap::new(),
        }
    }

    /// Receipts of commands that a verifier brought prove nothing for a final gate that waits. What the human approved on
    /// such a record stays as it is.
    fn leave_out_old_proof(&mut self) {
        for (at, rests) in &self.old_records {
            if *at < self.final_yes {
                continue;
            }
            if let Some(Ev::VerifyRecorded { items, .. }) = self.out.events.get_mut(*at) {
                for (item, _) in items.iter_mut().zip(rests).filter(|(_, rests)| **rests) {
                    item.receipts_ok = false;
                }
            }
        }
    }

    /// Say where a part of the log begins.
    fn part(&mut self, ev: &Value, seq: u64, borders: &BTreeSet<u64>) {
        let now = put_before(ev);
        if borders.contains(&seq) || now != self.hides {
            self.hides = now;
            self.out.events.push(Ev::Part {
                part: seq,
                hides: self.hides.clone(),
            });
        }
    }

    /// Whether the newest opening of a gate is none of the lines given.
    fn is_known(&self, hides: &[(u64, u64)], gate: &str) -> bool {
        let opened = self.opened_at.get(gate);
        !opened.is_some_and(|o| in_ranges(hides, *o))
    }

    fn take(&mut self, at: usize, seq: u64, ev: &'a Value) {
        match Name::of(s(ev, "kind")) {
            Some(Name::Human(kind)) => match kind {
                Human::Turn => self.message(seq, ev),
                Human::TurnRejected
                | Human::MessageUsed
                | Human::HeadAccept
                | Human::AbsentSession
                | Human::AbsentSet
                | Human::AbsentStay
                | Human::AbsentRelease
                | Human::AbsentRefused => {}
            },
            Some(Name::Flow(kind)) => self.flow(kind, at, seq, ev),
            Some(Name::Verify(kind)) => self.verify(kind, ev),
            // The lines of the workspace, of the lead's tools and of older engines decide nothing here.
            Some(
                Name::Spaces(_)
                | Name::Hooks(_)
                | Name::Duties(_)
                | Name::Checks(_)
                | Name::Sync(_)
                | Name::RuleFiles(_)
                | Name::OldRun(_)
                | Name::Past(_),
            )
            | None => {}
        }
    }

    fn message(&mut self, seq: u64, ev: &'a Value) {
        self.out.events.push(Ev::Said { turn: seq });
        let question = crate::words::host::question_of(ev);
        self.messages.insert(seq, (s(ev, "text"), question));
        if !self.hides.is_empty() {
            self.moved.insert(seq, self.hides.clone());
        }
        if let Some(turn) = self.back.filter(|&turn| turn != seq) {
            self.out.events.push(Ev::ReminderGiven { turn });
            self.back = None;
        }
    }

    fn flow(&mut self, kind: Flow, at: usize, seq: u64, ev: &Value) {
        let key = |field: &str| s(ev, field).to_string();
        match kind {
            Flow::Begun => {
                if at == 0 {
                    self.out.start_mode = mode_of(s(ev, "judge_mode"));
                }
            }
            Flow::GateOpened => self.gate_opened(seq, ev),
            Flow::PagePublished => self.page_published(ev),
            Flow::ListShown => self.out.events.push(Ev::Listed {
                changes: changes_of(ev),
                entries: strings_of(ev, "entries"),
            }),
            Flow::ModeSet => {
                if let Some(to) = mode_of(s(ev, "mode")) {
                    self.out.events.push(Ev::ModeSet { to });
                }
            }
            Flow::ChangeFiled => self.out.filed.push(Filed {
                id: key("id"),
                from: key("from"),
                to: key("to"),
                undo: key("undo"),
                cost: key("redo_cost"),
            }),
            Flow::ReminderGiven => {
                if let Some(turn) = number(ev, "turn") {
                    self.out.events.push(Ev::ReminderGiven { turn });
                }
            }
            Flow::WordRecorded => self.word(seq, ev),
            Flow::DecisionAdded => {
                self.out.entries.insert(key("id"), decision_text(ev));
                self.out.events.push(Ev::Decision {
                    id: key("id"),
                    important: is_true(ev, "important"),
                });
                self.about_files(ev);
            }
            Flow::EntryRedone => self.out.events.push(Ev::Redone {
                entry: key("entry"),
            }),
            Flow::PolicyNoticed => {
                // A line of an older engine, or about a very large text, holds the hash alone, which then stands for the text.
                let hash = || [RAW, s(ev, "hash")].concat();
                let now = ev["text"].as_str().map_or_else(hash, str::to_string);
                let was = std::mem::replace(&mut self.policy, now.clone());
                let text = EntryText {
                    kind: "policy".into(),
                    was,
                    now,
                    ..EntryText::default()
                };
                self.out.entries.insert(key("id"), text);
                self.out.events.push(Ev::PolicyEdited { id: key("id") });
            }
            Flow::VerdictAsked => {
                if let Some(seq) = number(ev, "seq") {
                    let pair = |i: &Value| Pair {
                        id: s(i, "id").to_string(),
                        from: s(i, "from").to_string(),
                        to: s(i, "to").to_string(),
                    };
                    self.out.asked.push(Asked {
                        seq,
                        asker: key("asker"),
                        items: items_of(ev, pair),
                    });
                }
            }
            Flow::VerdictGiven => self.verdict(ev),
            Flow::VerdictRefused => {}
            Flow::CleanupAdded => self.out.events.push(Ev::CleanupAdded { key: key("key") }),
            Flow::CleanupRemoved => self.out.events.push(Ev::CleanupRemoved { key: key("key") }),
            Flow::CleanupStays => self.out.events.push(Ev::CleanupStays { key: key("key") }),
        }
    }

    /// An entry about files that git does not keep, or a note that settles such entries of the same run. It settles no
    /// entry about anything else.
    fn about_files(&mut self, ev: &Value) {
        let about = &ev[OUTSIDE_GIT];
        let Some(run) = about["run"].as_str() else {
            return;
        };
        if is_true(ev, "important") {
            self.outside.insert(s(ev, "id").into(), run.into());
            return;
        }
        for entry in strings_of(about, SETTLES) {
            if self.outside.get(&entry).is_some_and(|of| of == run) {
                self.out.events.push(Ev::Settled { entry });
            }
        }
    }

    fn gate_opened(&mut self, seq: u64, ev: &Value) {
        let Some(kind) = gate_kind_of(s(ev, "gate_kind")) else {
            return;
        };
        let snapshot = ev.get("snapshot").map(from_json).unwrap_or_default();
        let gate = s(ev, "gate").to_string();
        self.out.said.remove(&gate);
        self.out.approved_on.remove(&gate);
        self.articles.remove(&gate);
        self.opened_at.insert(gate.clone(), seq);
        // The page of a result is not the next version of the page of a design that had its name.
        let before = self.out.opened.iter().rfind(|o| o.gate == gate);
        if before.is_some_and(|o| (o.kind == GateKind::Final) != (kind == GateKind::Final)) {
            self.out.last_yes.remove(&gate);
        }
        let texts = snapshot.iter().map(|x| (x.id.clone(), x.fp.clone()));
        self.out.events.push(Ev::GateOpened {
            gate: gate.clone(),
            kind,
            snapshot: texts.collect(),
            shown: strings_of(ev, "shown"),
        });
        // The page shows them once it has a link.
        self.on_page.insert(gate.clone(), changes_of(ev));
        self.out.shown_changes.push(changes_of(ev));
        let round = Round::new(seq, &gate, kind, s(ev, "page_data_hash"));
        self.out.rounds.push(round);
        self.out.opened.push(Opened {
            gate,
            kind,
            snapshot,
            page_data_hash: s(ev, "page_data_hash").to_string(),
        });
    }

    fn page_published(&mut self, ev: &Value) {
        let Some(gate) = s(ev, "name").strip_prefix("gate-") else {
            return;
        };
        rounds::link(&mut self.out.rounds, gate, ev);
        let opened = self.out.opened.iter().rev().find(|o| o.gate == gate);
        let is_of_round = opened.is_some_and(|o| o.page_data_hash == s(ev, SHOWS));
        if let Some(seq) = number(ev, "seq").filter(|_| is_of_round && !s(ev, PAGE_HASH).is_empty())
        {
            self.articles.entry(gate.to_string()).or_default().push(seq);
        }
        // The page of an opening that a sync put before this line is another one.
        if self.is_known(&self.hides, gate) {
            let url = s(ev, "url").to_string();
            self.out.urls.insert(gate.to_string(), url);
            match s(ev, PAGE_HASH) {
                "" => self.out.built.remove(gate),
                hash => {
                    let built = Built {
                        page_hash: hash.to_string(),
                        has_report: !s(ev, REPORT).is_empty(),
                    };
                    self.out.built.insert(gate.to_string(), built)
                }
            };
            let changes = self.on_page.remove(gate).unwrap_or_default();
            if !changes.is_empty() {
                // The entries of the page are in the event of its opening.
                let entries = Vec::new();
                self.out.events.push(Ev::Listed { changes, entries });
            }
        }
        let gate = gate.to_string();
        self.out.events.push(Ev::PageLinked { gate });
    }

    fn verdict(&mut self, ev: &Value) {
        let kind = match s(ev, "verdict") {
            "fix" => VerdictKind::Fix,
            "change" => VerdictKind::Change,
            _ => return,
        };
        let key = |field: &str| s(ev, field).to_string();
        self.out.verdicts.push(VerdictText {
            id: key("id"),
            from: key("from"),
            to: key("to"),
            why: key("why"),
            by: key("by"),
        });
        self.out.events.push(Ev::Verdict {
            id: key("id"),
            from: key("from"),
            to: key("to"),
            kind,
            by_judge: is_true(ev, "by_judge"),
        });
    }

    fn word(&mut self, seq: u64, ev: &Value) {
        let Some(turn) = number(ev, "turn") else {
            return;
        };
        let acts = acts_in(ev);
        let human = self.human_words.contains(&seq);
        let gate = acts.iter().find_map(|a| match a {
            Act::ApproveGate { gate, .. } => Some(gate),
            _ => None,
        });
        if let Some((gate, read)) = gate.zip(Again::of_line(ev)) {
            self.out.events.push(read.event(turn, gate));
        }
        let unknown = self.moved.get(&turn).cloned().unwrap_or_default();
        let unknown = [unknown, self.hides.clone()].concat();
        if let Some(gate) = gate.filter(|g| human && self.is_known(&unknown, g)) {
            let (message, question) = self.messages.get(&turn).cloned().unwrap_or_default();
            let said = Said {
                turn,
                quote: s(ev, "quote").to_string(),
                message: message.to_string(),
                question,
                caution: s(ev, "caution").to_string(),
            };
            self.out.said.insert(gate.clone(), said);
            match s(ev, PAGE_HASH) {
                "" => self.out.approved_on.remove(gate),
                hash => {
                    let hash = hash.to_string();
                    self.out.approved_on.insert(gate.clone(), hash)
                }
            };
            let of_round = self.articles.get(gate).into_iter().flatten();
            let had_article = of_round
                .copied()
                .any(|a| a < turn && !in_ranges(&unknown, a));
            let kept = match (s(ev, MANIFEST), s(ev, PAGE_HASH)) {
                // The word of an engine from before names no manifest, also when the round had an article.
                ("", "") if ev.get(MANIFEST).is_none() && !had_article => LastYes::NoArticle,
                ("", _) => LastYes::Lost,
                (hash, _) => LastYes::Kept(hash.to_string()),
            };
            rounds::yes(&mut self.out.rounds, gate, &kept);
            self.out.last_yes.insert(gate.clone(), kept);
            let is_final = |o: &Opened| o.gate == *gate && o.kind == GateKind::Final;
            if self.out.opened.iter().any(is_final) {
                self.final_yes = self.out.events.len();
            }
        }
        if human {
            self.out.approved_texts.extend(approved_texts(ev));
            // A redo the human asked of a line without a seal: the word is what the function reads.
            for a in &acts {
                if let Act::Redo { entries } = a {
                    let own = entries.iter().filter(|e| e.starts_with(UNSEALED));
                    self.out.events.extend(own.map(|id| Ev::Decision {
                        id: id.clone(),
                        important: true,
                    }));
                }
            }
        }
        self.out.events.push(Ev::Word { turn, human, acts });
    }

    fn verify(&mut self, kind: Verify, ev: &Value) {
        let Some(n) = number(ev, "n") else {
            return;
        };
        let content = || content_from_json(&ev["content"]);
        let key = |field: &str| s(ev, field).to_string();
        if kind == Verify::Recorded && ev.get(CHECKS).is_none() {
            let rests = items_of(ev, |i| !strings_of(i, "receipts").is_empty());
            self.old_records.push((self.out.events.len(), rests));
        }
        let event = match kind {
            Verify::Started => Ev::VerifyStarted {
                n,
                asker: key("asker"),
                content: content(),
                set_hash: key("set_hash"),
            },
            Verify::Recorded => Ev::VerifyRecorded {
                n,
                holder: key("holder"),
                holds_token: is_true(ev, "holds_token"),
                content: content(),
                set_hash: key("set_hash"),
                items: items_of(ev, |i| VerifyItem {
                    id: s(i, "id").to_string(),
                    pass: is_true(i, "pass"),
                    receipts_ok: is_true(i, "receipts_ok"),
                }),
            },
            Verify::Abandoned => {
                let text = EntryText {
                    kind: "verification".into(),
                    what: t("verify.abandon.entry", &[("n", &n.to_string())]),
                    why: key("why"),
                    who: key("who"),
                    ..EntryText::default()
                };
                self.out.entries.insert(abandoned_entry(n), text);
                Ev::VerifyAbandoned { n, why: key("why") }
            }
        };
        self.out.events.push(event);
    }
}

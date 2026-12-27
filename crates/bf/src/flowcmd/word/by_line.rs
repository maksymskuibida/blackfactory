//! A message that answers many things, one on each line. A word of refusal or of putting off in the line of one id says nothing
//! of the others: "D-1: keep it", "D-2: not now", "3: B, more of that later".
//!
//! The reading is on the safe side. What stands in no line of its own, what speaks of all of it and what takes an answer back
//! at the end is read as a part of the whole message, by the rule that judges a message of one line ([`super::refusals`]).
//! The words are in the strings under `flowcmd.word.lines`, and the known limits in `docs/engine.md`.

mod about;
mod handed;
mod lines;
mod ranges;

use super::acts::acts_ids;
use super::names::{is_said, shown_as, Names};
use super::refusals::{refusals_in, Against};
use super::WordIn;
use crate::decisions::{first_hit, without};
use crate::flow::decide::{Act, Open, Standing};
use crate::flowcmd::clauses::{clauses_of, phrases};
use crate::policy::HumanPol;
use crate::refusal::{from_key, Fail, R};
use crate::rulefiles::list::{is_proposal, joins};
use crate::standing::openlist::CHANGE_PREFIX;
use crate::strings::t;
use about::{holds, speaks_of_all};
use lines::{is_only_ids, Line};
pub(super) use ranges::spelled;
use std::collections::{BTreeMap, BTreeSet};

/// The ids that a no leaves out of the command, each with the word that stands beside it.
pub(super) type Left = BTreeMap<String, String>;

/// What the lines of a message say.
pub(super) struct Found {
    pub left: Left,
    /// The entries on which the human leaves the decision to the session.
    pub handed: BTreeSet<String>,
    /// Those of them that no line names: "The rest is up to you."
    pub rest: Vec<String>,
    /// The lines that were counted for no entry, as the human wrote them.
    pub uncounted: Vec<String>,
}

/// What the message is read for.
pub(super) struct ByLine<'a> {
    /// The ids that the command agrees to.
    agreed: BTreeSet<String>,
    /// Those of them that it keeps as entries of the list.
    entries: BTreeSet<String>,
    /// The ids that it has redone.
    redo: BTreeSet<String>,
    /// The other open entries, which `--seen` would close.
    closes: BTreeSet<String>,
    /// The open entries about rule files. A no to one of them has a reading of its own.
    rules: BTreeSet<String>,
    /// The command says that the list was seen.
    sees: bool,
    all_ids: &'a BTreeSet<String>,
    names: &'a Names,
    human: &'a HumanPol,
}

/// Whether the no in a line that answers one question or entry is about more than that one.
pub(super) fn speaks_for_more(line: &str, is_last: bool, has_no: &dyn Fn(&str) -> bool) -> bool {
    match line.trim_start().starts_with(|c: char| c.is_ascii_digit()) {
        true => about::is_beyond_point(line, false, is_last, has_no),
        false => about::is_beyond_entry(line, is_last, has_no),
    }
}

/// What stands behind the number of a question.
pub(super) fn answer_in(line: &str) -> &str {
    lines::answer_of(line).1
}

/// A line from the number of its question on: "2: B" of "Question 2: B". None when it starts with no such number.
pub(super) fn question_in(line: &str) -> Option<&str> {
    lines::is_question(line).then(|| line.trim_start_matches(|c: char| !c.is_ascii_digit()))
}

/// The quoted words without the question that ends them, where a line above it answers something. The message is still read as it
/// stands, with the question in it: only the check that an approval is no question looks at the quote alone.
pub(super) fn before_question(quote: &str) -> Option<String> {
    let mut rest = quote.trim();
    while rest.ends_with('?') {
        let end = rest.trim_end_matches('?');
        let at = end.rfind(['.', '!', '?', '\n'])?;
        rest = rest[..=at].trim_end();
    }
    (rest.lines().count() > 1 || quote.trim().lines().count() > rest.lines().count())
        .then(|| rest.to_string())
}

/// Whether the command takes from the message only what is answered id by id. A gate, a looser judge and the absent flag are
/// held to the whole message.
pub(super) fn is_by_id(w: &WordIn) -> bool {
    let none_of_all = w.gate.is_none() && w.turn_down.is_none() && !w.loosen_mode;
    none_of_all && w.absent != Some(true)
}

impl<'a> ByLine<'a> {
    pub(super) fn new(
        acts: &[Act],
        before: &Standing,
        all_ids: &'a BTreeSet<String>,
        names: &'a Names,
        human: &'a HumanPol,
    ) -> ByLine<'a> {
        let (agreed, redo) = acts_ids(acts);
        let open = before.open_list.iter().filter_map(|o| match o {
            Open::Entry(id) if acts.contains(&Act::Seen) => Some(id.clone()),
            _ => None,
        });
        let (rules, closes) = open
            .filter(|id| !agreed.contains(id) && !redo.contains(id))
            .partition(|id| joins(id));
        let kept = acts.iter().filter_map(|a| match a {
            Act::Keep { entries, .. } => Some(entries),
            _ => None,
        });
        ByLine {
            agreed,
            entries: kept.flatten().cloned().collect(),
            redo,
            closes,
            rules,
            sees: acts.contains(&Act::Seen),
            all_ids,
            names,
            human,
        }
    }

    /// What the message says of each id, line by line. None when the message is to be read as a whole: it has one line, it names
    /// nothing that the command would close, or a no in it is about more than the ids of its line.
    /// `written` is the message before its ranges were written out, with the same lines.
    pub(super) fn read(&self, message: &str, written: &str) -> R<Option<Found>> {
        let is_plain = !self.agreed.iter().any(|id| is_proposal(id));
        // `--seen` alone answers every open entry.
        let of = match self.agreed.is_empty() {
            true => &self.closes,
            false => &self.agreed,
        };
        if !is_plain || self.named(of, message).is_empty() {
            return Ok(None);
        }
        let knows = |text: &str| self.all_ids.iter().any(|id| is_said(self.names, text, id));
        let lines = lines::of(message, &knows);
        // A message of one line is read as a whole, but for one that leaves the decision to the session.
        let ids_in = |text: &str| self.ids_in(text);
        if lines.len() < 2 && !lines.iter().any(|l| handed::hands_its_ids(l.text, &ids_in)) {
            return Ok(None);
        }
        let Some(blocks) = self.blocks(&lines)? else {
            return Ok(None);
        };
        let Some(left) = self.left(&blocks)? else {
            return Ok(None);
        };
        let mut answered: BTreeSet<String> = BTreeSet::new();
        let mut handed: BTreeSet<String> = BTreeSet::new();
        let mut counted: BTreeSet<usize> = BTreeSet::new();
        for block in &blocks {
            let ours = self.answered_in(block, &blocks);
            let is_handed = block
                .text
                .lines()
                .any(|l| handed::hands_its_ids(l, &ids_in));
            if is_handed && ours.iter().all(|id| self.is_entry(id)) {
                handed.extend(ours.iter().filter(|id| !left.contains_key(*id)).cloned());
            }
            if !ours.is_empty() || !self.named(&self.redo, &block.text).is_empty() {
                counted.extend(&block.rows);
            }
            answered.extend(ours);
        }
        // One line with a no in it goes back to the reading of the whole.
        if lines.len() < 2 && (handed.is_empty() || !left.is_empty()) {
            return Ok(None);
        }
        if of.iter().all(|id| left.contains_key(id)) {
            let ids: Vec<String> = left
                .keys()
                .map(|id| shown_as(self.names, message, id))
                .collect();
            let word = left.values().next().cloned().unwrap_or_default();
            return Err(refuse_all(&word, &ids));
        }
        // A change of a promise beside a redo needs a word of approval, as in a message of one line.
        let changes = self.agreed.iter().any(|id| !self.entries.contains(id));
        let approves = || first_hit(message, &self.human.approval_words).is_some();
        if changes && !self.redo.is_empty() && !approves() {
            return Ok(None);
        }
        // A no to one entry is no yes to the others.
        let says_seen = || holds(message, "flowcmd.word.seen_words");
        let is_yes = |id: &String| of.contains(id) && !left.contains_key(id);
        if self.agreed.is_empty() && !answered.iter().any(is_yes) && !says_seen() {
            return Ok(None);
        }
        let is_loose = |l: &&Line| !l.has_number && self.ids_in(l.text) == 0;
        let last = lines
            .last()
            .filter(|l| is_loose(l) && handed::hands_the_rest(l.text));
        let ours = self.agreed.iter().chain(&self.closes);
        let unanswered =
            ours.filter(|id| last.is_some() && !answered.contains(*id) && self.is_entry(id));
        let rest: Vec<String> = unanswered.cloned().collect();
        handed.extend(rest.iter().cloned());
        // The line that says that the list was seen, and the one that hands over the rest, were counted.
        if !rest.is_empty() {
            counted.insert(lines.len() - 1);
        }
        let says_seen = |text: &str| self.sees && holds(text, "flowcmd.word.seen_words");
        let written = written.lines().filter(|l| !l.trim().is_empty());
        let uncounted = written
            .enumerate()
            .filter(|(i, text)| !counted.contains(i) && !says_seen(text));
        let uncounted = uncounted.map(|(_, text)| text.to_string()).collect();
        Ok(Some(Found {
            left,
            handed,
            rest,
            uncounted,
        }))
    }

    /// How many of the ids that exist a text names.
    fn ids_in(&self, text: &str) -> usize {
        let named = self
            .all_ids
            .iter()
            .filter(|id| is_said(self.names, text, id));
        named.count()
    }

    /// Whether an id is an entry of the list, and no change of a promise and no rule file.
    fn is_entry(&self, id: &String) -> bool {
        !joins(id) && (self.entries.contains(id) || self.closes.contains(id))
    }

    /// A no that is about more than the ids of its line. With a word of the policy's lists the message is read as a whole, which
    /// knows them. A short no is known here only.
    fn about_more<T>(&self, no: &[Against]) -> R<Option<T>> {
        let signs = || {
            phrases("flowcmd.word.lines.signs")
                .into_iter()
                .chain(["?".to_string()])
        };
        let short: Vec<String> = signs()
            .chain(phrases("flowcmd.word.lines.short_no"))
            .collect();
        let is_short = |a: &Against| {
            let later = handed::hands_over_later(&a.word);
            short.contains(&a.word) || about::skips(&a.word) || later
        };
        match no.iter().all(is_short) {
            true => Err(refuse_all(no.first().map_or("", |a| &a.word), &[])),
            false => Ok(None),
        }
    }

    /// What speaks against a yes in a text. "Change" beside an id that the command agrees to only says what it is about.
    fn against(&self, text: &str) -> Vec<Against> {
        let mut human = self.human.clone();
        let about = |w: &String| ["change", "changes"].contains(&w.to_lowercase().as_str());
        human.refusal_words.retain(|w| !about(w));
        self.against_with(text, &human)
    }

    fn against_with(&self, text: &str, human: &HumanPol) -> Vec<Against> {
        let mut out = refusals_in(text, self.all_ids, self.names, human, false);
        let mut push = |word: &str, text: &str| {
            out.push(Against {
                word: word.to_string(),
                text: text.to_string(),
                asks_change: false,
                refuses_yes: false,
            })
        };
        // "D-1 \u{2717}", and a question where the answer should stand.
        for line in text.lines() {
            let signs = phrases("flowcmd.word.lines.signs");
            if let Some(sign) = signs.iter().find(|s| line.contains(s.as_str())) {
                push(sign, line);
            }
        }
        if let Some(line) = text.lines().find(|l| handed::hands_over_later(l)) {
            push(line.trim(), line);
        }
        if text.trim_end().ends_with('?') {
            let last = text.lines().last().unwrap_or_default();
            push("?", last);
        }
        // "D-1: skip it" holds no word of refusal, and is no yes.
        let short = phrases("flowcmd.word.lines.short_no");
        for clause in clauses_of(text) {
            let word = clause.trim().trim_matches(['-', '*', '_', '|', ' ']);
            let word = word.to_lowercase();
            if short.contains(&word) || about::skips(&word) {
                push(&word, clause);
            }
        }
        out
    }

    fn holds_no(&self, text: &str) -> bool {
        !self.against_with(text, self.human).is_empty()
    }

    /// Whether each line starts an answer: with an id, with a number of its own, or by naming an id that the command answers.
    /// Numbered lines under an answer that ends with a colon, or further in than it, belong to that answer.
    fn starts(&self, lines: &[Line]) -> Vec<bool> {
        let ours = [&self.agreed, &self.closes, &self.redo, &self.rules];
        let mut above: Option<&Line> = None;
        let mut is_sub_list = false;
        let mut out = Vec::new();
        for line in lines {
            let names_ours = ours.iter().any(|of| !self.named(of, line.text).is_empty());
            let is_own = line.has_id || names_ours;
            let is_under = above.is_some_and(|a| line.indent > a.indent) || is_sub_list;
            let starts = is_own || (line.has_number && !is_under);
            is_sub_list = match (starts, line.has_number) {
                (true, _) => is_own && line.text.trim_end().ends_with(':'),
                (false, is_number) => is_sub_list && is_number,
            };
            if starts {
                above = Some(line);
            }
            out.push(starts);
        }
        out
    }

    /// The answers, each with the lines that go on from it. None when a loose line with a no is about more than the answer
    /// above it.
    fn blocks<'m>(&self, lines: &[Line<'m>]) -> R<Option<Vec<Block<'m>>>> {
        let starts = self.starts(lines);
        let mut blocks: Vec<Block> = Vec::new();
        let Some(last) = starts.iter().rposition(|s| *s) else {
            return Ok(None);
        };
        let is_bare = |l: &Line| is_only_ids(l.text, self.all_ids, self.names);
        // A line of ids alone, with no answer on the line below it.
        let is_listed = |i: usize| {
            let answered = lines
                .get(i + 1)
                .filter(|l| !starts[i + 1] && !l.after_blank);
            let is_heading = |l: &&Line| l.text.trim_end().ends_with(':');
            let has_colon = lines[i].text.trim_end().ends_with(':');
            starts[i] && is_bare(&lines[i]) && !has_colon && answered.is_none_or(|l| is_heading(&l))
        };
        for (i, line) in lines.iter().enumerate() {
            // "Not now:" above lines of ids alone answers each of them.
            let under_heading = blocks.last().is_some_and(|b| b.is_heading) && is_listed(i);
            let is_heading = !starts[i]
                && line.text.trim_end().ends_with(':')
                && i + 1 < lines.len()
                && is_listed(i + 1);
            if (starts[i] && !under_heading) || is_heading {
                blocks.push(Block {
                    first: line.text,
                    text: line.text.to_string(),
                    read: String::new(),
                    rows: vec![i],
                    is_last: i >= last,
                    is_heading,
                    has_id: line.has_id,
                    goes_on: !line.has_id && !line.has_number && about::goes_on(line.text),
                });
                continue;
            }
            if let (true, Some(block)) = (under_heading, blocks.last_mut()) {
                block.text = [&block.text, "\n", line.text].concat();
                block.rows.push(i);
                block.is_last = i >= last;
                continue;
            }
            let said = match blocks.is_empty() {
                true => without_answered(line.text),
                false => without_closing(line.text),
            };
            let noes = self.against_with(&said, self.human);
            let no = !noes.is_empty();
            let Some(block) = blocks.last_mut() else {
                // What stands before the first answer counts only where it is about the answers.
                let refuses = |text: &str| self.against_with(text, self.human);
                if about::is_no_above(&said, &refuses) {
                    return match no {
                        true => self.about_more(&noes),
                        false => Err(refuse_all(line.text.trim(), &[])),
                    };
                }
                continue;
            };
            // "D-1:" with its answer on the next line.
            let above = &lines[i - 1];
            let is_answer = starts[i - 1] && (is_bare(above) || lines::is_number_alone(above.text));
            let is_note = || is_note(line.text) && about::is_condition(line.text);
            let first_indent = lines
                .iter()
                .find(|l| l.text == block.first)
                .map_or(0, |l| l.indent);
            // "It clashes with D-7" says which entry it is about by the one above.
            let is_it = holds(
                line.text.split_whitespace().next().unwrap_or_default(),
                "flowcmd.word.lines.it",
            );
            let is_under = line.indent > first_indent || (is_it && self.ids_in(line.text) > 0);
            let is_apart = line.after_blank
                || line.text.trim_end().ends_with(':')
                || (i + 1 < lines.len() && is_listed(i + 1))
                || speaks_of_all(line.text)
                || (i > last && !is_answer && !is_under && !is_note());
            let same = || holds(line.text, "flowcmd.word.lines.same") && self.any_no(lines);
            if no && is_apart {
                return self.about_more(&noes);
            }
            if same() {
                return Ok(None);
            }
            // "The rest is up to you" goes on from no answer.
            if no || !handed::hands_the_rest(line.text) {
                block.text = [&block.text, "\n", &said].concat();
                block.rows.push(i);
            }
        }
        self.read_handed(&mut blocks);
        Ok(Some(blocks))
    }

    /// Give each answer the text that is read for a no: without the words of not knowing, where its line hands the decision over.
    fn read_handed(&self, blocks: &mut [Block]) {
        let ours: Vec<_> = blocks.iter().map(|b| self.answered_in(b, blocks)).collect();
        for (block, ours) in blocks.iter_mut().zip(ours) {
            let of_entries = !ours.is_empty() && ours.iter().all(|id| self.is_entry(id));
            block.read = match of_entries && self.named(&self.redo, &block.text).is_empty() {
                true => handed::without_not_knowing(&block.text, &|text| self.ids_in(text)),
                false => block.text.clone(),
            };
        }
    }

    fn any_no(&self, lines: &[Line]) -> bool {
        lines.iter().any(|l| self.holds_no(l.text))
    }

    /// The ids of `of` that a text names.
    fn named<'s>(&self, of: &'s BTreeSet<String>, text: &str) -> Vec<&'s String> {
        let named = of.iter().filter(|id| is_said(self.names, text, id));
        named.collect()
    }

    /// The ids that the command would answer and that a line is about. A bare number can stand for an id: "5: no" for D-5, where
    /// no line is about D-5 alone.
    fn answered_in(&self, block: &Block, blocks: &[Block]) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = BTreeSet::new();
        for of in [&self.agreed, &self.closes] {
            out.extend(self.named(of, &block.text).into_iter().cloned());
        }
        let numbers = lines::numbers_of(block.first);
        let has_own = |id: &String| {
            let mut firsts = blocks.iter().map(|b| b.first);
            firsts.any(|line| {
                let mut named = self.all_ids.iter();
                is_said(self.names, line, id)
                    && !named.any(|other| other != id && is_said(self.names, line, other))
            })
        };
        let by_number = |id: &String, own_count: bool| {
            let number = lines::number_of(id);
            let loose = lines::is_written(block.first, id);
            let is_meant = number.is_some_and(|n| numbers.contains(&n));
            // "5: no" beside "D-4 to D-6: yes" can be about D-5. "5. The lamp is wrong" is a point of its own.
            let (_, answer) = lines::answer_of(block.first);
            let has_no = |text: &str| self.holds_no(text);
            let is_brief = answer.split_whitespace().count() <= 3
                && !about::is_beyond_point(block.first, false, block.is_last, &has_no);
            let mut others = blocks.iter().filter(|b| b.first != block.first);
            let mut is_named = || others.any(|b| is_said(self.names, b.first, id));
            loose || (is_meant && is_brief && !own_count && !has_own(id) && is_named())
        };
        let ours = || self.agreed.iter().chain(&self.closes);
        // "3: B" beside "5: no" shows that the numbers count other points, and none of the entries.
        let is_ours = |n: &u64| ours().any(|id| lines::number_of(id) == Some(*n));
        let mut all = blocks.iter().flat_map(|b| lines::numbers_of(b.first));
        let own_count = all.any(|n| !is_ours(&n));
        out.extend(ours().filter(|id| by_number(id, own_count)).cloned());
        out
    }

    /// The ids that the lines say no to. None when one of the noes is about more than its line.
    fn left(&self, blocks: &[Block]) -> R<Option<Left>> {
        let noes: Vec<Vec<Against>> = blocks.iter().map(|b| self.against(&b.read)).collect();
        // "1. D-1 yes": the numbers count the lines, and "6." below it is no question.
        let in_list = |kind| {
            blocks.iter().any(|b| {
                let names = self.ids_in(b.first) > 0;
                let is_counted = !b.has_id && !lines::numbers_of(b.first).is_empty();
                names && is_counted && lines::answer_of(b.first).0 == kind
            })
        };
        let mut left = Left::new();
        for (i, block) in blocks.iter().enumerate() {
            let no = &noes[i];
            let ours = self.answered_in(block, blocks);
            let redo = self.named(&self.redo, &block.text);
            if !no.is_empty() {
                let about_rule = !self.named(&self.rules, &block.text).is_empty();
                let taken_back = ours.is_empty() && no.iter().any(|a| a.refuses_yes);
                let has_no = |text: &str| self.holds_no(text);
                let is_beyond = match ours.is_empty() && redo.is_empty() {
                    false => about::is_beyond_entry(&block.read, block.is_last, &has_no),
                    true => {
                        let text = without_closing(&block.text);
                        let is_known = block.has_id;
                        let in_list = !is_known && in_list(lines::answer_of(&text).0);
                        self.holds_no(&text)
                            && about::is_beyond_point(&text, in_list, block.is_last, &has_no)
                    }
                };
                if about_rule || taken_back || is_beyond {
                    return self.about_more(no);
                }
                // "But D-9 has to land first" is about the answer above it too.
                let above = i.checked_sub(1).filter(|_| block.goes_on);
                for id in above
                    .map(|k| self.answered_in(&blocks[k], blocks))
                    .into_iter()
                    .flatten()
                {
                    left.entry(id).or_insert(no[0].word.clone());
                }
            }
            if ours.is_empty() {
                continue;
            }
            // Words on an id to redo and on one to keep in one line need a yes of their own.
            if no.is_empty() && !redo.is_empty() {
                return Ok(None);
            }
            for (id, word) in self.refused_in(block, blocks, no, &ours) {
                left.entry(id).or_insert(word);
            }
            if let Some(no) = self.no_of_another(i, blocks, &noes) {
                for id in &ours {
                    left.entry(id.clone()).or_insert(no.word.clone());
                }
            }
        }
        Ok(Some(left))
    }

    /// The no of another line that is the answer of this one too.
    fn no_of_another<'n>(
        &self,
        i: usize,
        blocks: &[Block],
        noes: &'n [Vec<Against>],
    ) -> Option<&'n Against> {
        let bare = |b: &Block| is_only_ids(&b.text, self.all_ids, self.names);
        let above = || i.checked_sub(1).and_then(|k| noes[k].first());
        if bare(&blocks[i]) {
            // "D-1", "D-2", "D-3: no" on three lines says it of all three.
            let is_answer = |k: &usize| !bare(&blocks[*k]);
            let up = (0..i).rev().find(is_answer);
            let down = (i + 1..blocks.len()).find(is_answer);
            let no = |k: Option<usize>| k.and_then(|k| noes[k].first());
            return no(up).or_else(|| no(down));
        }
        let to_a_known_id = || {
            let mut all = blocks.iter().zip(noes);
            let known = all.find(|(b, no)| {
                let names = |id: &String| is_said(self.names, &b.text, id);
                !no.is_empty() && self.all_ids.iter().any(names)
            });
            known.and_then(|(_, no)| no.first())
        };
        match blocks[i].same()? {
            Same::AsNumber => noes.iter().find_map(|no| no.first()),
            Same::Plain => above().or_else(to_a_known_id),
            Same::Weak => above(),
        }
    }

    /// The ids of a line that its noes are about: those beside the word, where the line says it of some of its ids only, or
    /// all of them.
    fn refused_in(
        &self,
        block: &Block,
        blocks: &[Block],
        no: &[Against],
        ours: &BTreeSet<String>,
    ) -> Left {
        let mut out = Left::new();
        let line = block.read.lines().next().unwrap_or_default();
        let (head, answer) = match line.split_once(": ") {
            Some((head, answer)) => (Some(head), answer),
            None => (None, line),
        };
        let first = clauses_of(answer).first().map_or("", |c| c.trim());
        let is_same = block.same().is_some();
        for against in no {
            let mut beside: BTreeSet<&String> = BTreeSet::new();
            for of in [&self.agreed, &self.closes, &self.redo] {
                beside.extend(self.named(of, &against.text));
            }
            let in_head = |id: &&String| head.is_none_or(|h| is_said(self.names, h, id));
            // "D-1: not before D-2" is about D-1.
            let is_answer = head.is_some() && !first.is_empty() && against.text.contains(first);
            let is_tied = is_tied_to(&against.text, &|w| {
                beside.iter().any(|id| is_said(self.names, w, id))
            });
            let of_some = !beside.is_empty()
                && beside.iter().all(in_head)
                && !block.is_heading
                && !is_answer
                && !is_same
                && !is_tied;
            // D-2 there has a line of its own that answers it.
            let only_named = |id: &String| {
                let mut others = blocks.iter().filter(|b| b.first != block.first);
                is_tied
                    && is_answer
                    && !in_head(&id)
                    && others.any(|b| is_said(self.names, b.first, id))
            };
            let about = ours.iter().filter(|id| match of_some {
                true => beside.contains(id),
                false => !only_named(id),
            });
            for id in about {
                out.entry(id.clone()).or_insert(against.word.clone());
            }
        }
        // "D-1 to D-3: yes, except D-2" holds no word of refusal.
        for phrase in phrases("flowcmd.word.lines.leaves_out") {
            let low = [" ", &block.text.to_lowercase().replace('\n', " \n")].concat();
            for (at, _) in low.match_indices(&format!(" {phrase} ")) {
                let behind = clauses_of(&low[at + phrase.len() + 1..]);
                let behind = behind.first().copied().unwrap_or_default();
                for id in ours.iter().filter(|id| is_said(self.names, behind, id)) {
                    out.entry(id.clone()).or_insert(phrase.clone());
                }
            }
        }
        out
    }
}

/// The "no" to a command that agrees to nothing but what the message says no to.
fn refuse_all(word: &str, ids: &[String]) -> Fail {
    let mut no = from_key("flowcmd.word.refusing", &[("word", word)]);
    if let (Fail::Refused(r), false) = (&mut no, ids.is_empty()) {
        let step = t("flowcmd.word.beside_refusal", &[("ids", &ids.join(", "))]);
        r.do_this.push(step);
    }
    no
}

/// Whether a word such as "before" stands right in front of an id: "not before D-2".
fn is_tied_to(text: &str, names_id: &dyn Fn(&str) -> bool) -> bool {
    let ties = phrases("flowcmd.word.lines.ties");
    let words: Vec<&str> = text.split_whitespace().collect();
    let is_tie = |w: &str| {
        let low = w
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        ties.contains(&low)
    };
    let mut places = (0..words.len()).filter(|i| is_tie(words[*i]));
    places.any(|i| words[i + 1..].iter().take(2).any(|w| names_id(w)))
}

/// A line that answers something, with the lines that go on from it.
struct Block<'a> {
    first: &'a str,
    text: String,
    /// The text without the words of not knowing, where the line hands the decision over.
    read: String,
    /// The places of its lines among the lines of the message.
    rows: Vec<usize>,
    /// No other answer comes behind it.
    is_last: bool,
    /// It is a heading such as "Not now:", with lines of ids below it.
    is_heading: bool,
    /// It starts with an id.
    has_id: bool,
    /// It starts with a word such as "but", which goes on from the answer above.
    goes_on: bool,
}

/// How a line says that its answer is the one of another line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Same {
    /// "D-2: same as 3"
    AsNumber,
    /// "D-2: ditto"
    Plain,
    /// "D-2 too"
    Weak,
}

impl Block<'_> {
    fn same(&self) -> Option<Same> {
        let words: Vec<String> = self
            .text
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '#'))
            .map(str::to_lowercase)
            .collect();
        let like = phrases("flowcmd.word.lines.like");
        let as_number = words.windows(2).any(|w| {
            let number = w[1].trim_start_matches('#');
            like.contains(&w[0]) && number.starts_with(|c: char| c.is_ascii_digit())
        });
        let says = |key: &str| holds(&self.text, key);
        if as_number {
            return Some(Same::AsNumber);
        }
        if says("flowcmd.word.lines.same") {
            return Some(Same::Plain);
        }
        says("flowcmd.word.lines.same_weak").then_some(Same::Weak)
    }
}

/// A text without the words that end a message and refuse nothing.
fn without_closing(text: &str) -> String {
    let closing = phrases("flowcmd.word.lines.closing");
    let lines: Vec<String> = text
        .lines()
        .map(|line| match first_hit(line, &closing) {
            Some(_) => without(line, &closing),
            None => line.to_string(),
        })
        .collect();
    lines.join("\n")
}

/// A line above the answers without the word "questions", where it says that they were answered: "Questions answered. Picks:"
fn without_answered(text: &str) -> String {
    // "Answer my questions first:" asks for something.
    let is_done = holds(text, "flowcmd.word.lines.answers")
        && !holds(text, "flowcmd.word.lines.puts_off")
        && !holds(text, "flowcmd.word.lines.my_questions");
    match is_done {
        true => without(text, &phrases("flowcmd.word.lines.questions")),
        false => text.to_string(),
    }
}

/// Whether a loose line is a note on the answer above it.
fn is_note(text: &str) -> bool {
    let low = text.trim_start().to_lowercase();
    let first = low.split(|c: char| !c.is_alphanumeric()).next();
    first.is_some_and(|w| phrases("flowcmd.word.lines.note").iter().any(|n| n == w))
}

/// The command without what the message says no to, and those of the open entries that `--seen` now leaves open.
pub(super) fn without_left(
    w: &WordIn,
    acts: &mut Vec<Act>,
    before: &Standing,
    left: &Left,
) -> WordIn {
    let stays = |id: &String| {
        let bare = id.strip_prefix(CHANGE_PREFIX).unwrap_or(id);
        !left.contains_key(id) && !left.contains_key(bare)
    };
    let only =
        |ids: &[String]| -> Vec<String> { ids.iter().filter(|id| stays(id)).cloned().collect() };
    for a in acts.iter_mut() {
        match a {
            Act::Keep { entries, .. } => entries.retain(|id| stays(id)),
            Act::ApproveChanges { items } => items.retain(|(id, _)| stays(id)),
            _ => {}
        }
    }
    acts.retain(|a| match a {
        Act::Keep { entries, .. } => !entries.is_empty(),
        Act::ApproveChanges { items } => !items.is_empty(),
        _ => true,
    });
    let is_open = |id: &&String| before.open_list.contains(&Open::Entry((*id).clone()));
    let entries: Vec<String> = left.keys().filter(is_open).cloned().collect();
    if w.seen && !entries.is_empty() {
        acts.push(Act::LeaveOpen { entries });
    }
    WordIn {
        keep: only(&w.keep),
        changes: only(&w.changes),
        ..w.clone()
    }
}

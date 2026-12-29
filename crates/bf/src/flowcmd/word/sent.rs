//! What the answers to questions and entries say of a gate, typed in the chat or sent with Done.
//!
//! A no in them leaves an older yes to the gate as it is only where its line is one of a few known short forms: the number of a
//! question or an id, and then a pick with its label, a bare "no", "redo" or a change to that one thing. A word that waits,
//! stops, takes back or speaks of the gate or of more than that one is in none of them. Everything else is in doubt, and a
//! no in it takes the yes back, which costs the human one more yes.

use super::by_line::{answer_in, question_in, speaks_for_more};
use super::names::{id_forms, Names};
use super::refusals::{no_to_gate, refusals_in};
use crate::decisions::names::holds_name;
use crate::decisions::{first_hit, only_questions, without};
use crate::flowcmd::clauses::{clauses_of, phrases};
use crate::policy::HumanPol;
use crate::rulefiles::list::joins;
use crate::words::done::{is_first_line, is_own_line};
use std::collections::BTreeSet;

/// Every word that refuses, waits, stops or takes back.
fn words_against(human: &HumanPol) -> Vec<String> {
    // What the chat reads as a no only when nothing stands beside it counts behind a number too.
    let lists = [
        "flowcmd.word.puts_off",
        "flowcmd.word.no_whole",
        "flowcmd.word.refuses.alone",
        "flowcmd.word.refuses.takes_back",
        "flowcmd.word.lines.asks_to_wait",
        "flowcmd.word.sent.more",
    ];
    let more = lists.iter().flat_map(|list| phrases(list));
    human.refusal_words.iter().cloned().chain(more).collect()
}

/// The line beside a press on the page of a gate that says no, waits, asks for a change or asks a question. The app's own lines are
/// known, so another one can be the human's.
pub(super) fn no_beside<'a>(
    new_lines: &'a [String],
    all_ids: &BTreeSet<String>,
    names: &Names,
    human: &HumanPol,
) -> Option<&'a String> {
    let against = words_against(human);
    let asks = |l: &str| {
        l.trim_end().ends_with('?') || no_to_gate(l, &[], all_ids, names, human).is_some()
    };
    let says_no = |l: &&String| {
        first_hit(&without(l, &human.harmless_phrases), &against).is_some() || asks(l)
    };
    new_lines.iter().find(says_no)
}

/// What the lines are read with.
pub(super) struct Lines<'a> {
    pub gate: &'a str,
    /// The entries of the list and the promises.
    pub all_ids: &'a BTreeSet<String>,
    pub names: &'a Names,
    pub human: &'a HumanPol,
}

/// What typed answers say of the gate.
pub(super) enum Typed {
    /// Every line is a known short form, so none is about the gate.
    Stands,
    /// By this line.
    TakesBack(String),
    /// The message is to be read as a whole, as any other.
    Whole,
}

impl Lines<'_> {
    /// The line of the answers that Done sent that takes back a yes to the gate that was typed before them. The label of a pick is the
    /// page's text, so for the short forms only the letter and what the human typed are read.
    pub fn sent_take_back(&self, answers: &str) -> Option<String> {
        let lines: Vec<&str> = lines_of(answers).collect();
        let holds_no = lines.iter().any(|line| self.refuses(&own_words(line)));
        let is_about_more = |line: &str| {
            let own = own_words(line);
            let same = [
                "flowcmd.word.lines.same",
                "flowcmd.word.lines.same_weak",
                "flowcmd.word.lines.like",
            ];
            let is_same = || same.iter().any(|key| holds(&own, key));
            let goes_on = || holds_no && self.names_gate(&own) && is_same();
            !self.is_short(&own, true)
                && (self.refuses(&own) || self.changes_more(&own) || goes_on())
        };
        let mut all = lines.iter().enumerate();
        let no = all.find(|(at, line)| {
            self.takes_back(&as_in_chat(line), at + 1 == lines.len()) || is_about_more(line)
        });
        no.map(|(_, line)| line.trim().to_string())
    }

    /// What a typed message says of the gate. Any other text beside the short forms can be about it, "Same for the gate.", so
    /// then the message is read as a whole.
    pub fn typed(&self, message: &str) -> Typed {
        let lines: Vec<&str> = lines_of(message).collect();
        if lines
            .iter()
            .all(|line| self.is_short(&as_in_chat(line), false))
        {
            return Typed::Stands;
        }
        // What Done sent can come without the frame of the app, pasted or handed over. Each line is then an answer of the page too.
        let is_answer = |line: &&str| {
            let has_place = without_place(line) != **line;
            has_place || question_in(line).is_some() || self.starts_with_entry(line)
        };
        if holds_first_line(message) && lines.iter().all(is_answer) {
            return match self.sent_take_back(message) {
                Some(line) => Typed::TakesBack(line),
                None => Typed::Stands,
            };
        }
        let mut all = lines.iter().enumerate();
        let no = all.find(|(at, line)| {
            let answer = question_in(line).or_else(|| self.starts_with_entry(line).then_some(line));
            answer.is_some_and(|a| self.takes_back(&as_in_chat(a), at + 1 == lines.len()))
        });
        match no {
            Some((_, line)) => Typed::TakesBack(line.trim().to_string()),
            None => Typed::Whole,
        }
    }

    /// The line of a message that was read as a whole which holds its no, as `is_no` reads one alone, and the text beside it
    /// where that line would be a short form by itself.
    pub fn line_of_whole<'t>(
        &self,
        message: &'t str,
        is_no: &dyn Fn(&str) -> bool,
    ) -> Option<(&'t str, Option<&'t str>)> {
        let lines = || lines_of(message).map(str::trim);
        let is_short = |line: &str| self.is_short(&as_in_chat(line), false);
        let more = lines().find(|line| !is_short(line));
        let alone = lines().find(|line| !is_short(line) && is_no(line));
        let beside = || lines().find(|line| is_no(line)).map(|line| (line, more));
        alone.map(|line| (line, None)).or_else(beside)
    }

    /// Whether a line is one of the short forms that speak for one question, entry or promise alone. One free word behind a no,
    /// "2: no, blue", is in one only where Done sent it: there it stands in the field of that question.
    fn is_short(&self, line: &str, by_done: bool) -> bool {
        let line = line.trim().trim_end_matches(['.', '!']);
        let line = line.trim_start_matches(|c: char| "-*\u{2022} ".contains(c));
        let line = question_in(line).unwrap_or(line);
        let is_question = question_in(line).is_some();
        let said = match is_question {
            true => answer_in(line).to_string(),
            false => without_place(line),
        };
        // A second sentence, or a question, is more than a short form.
        let has_sign = said.contains(['?', '!']) || said.contains(". ");
        if has_sign || self.is_barred(line) {
            return false;
        }
        let parts: Vec<&str> = clauses_of(&said).into_iter().map(str::trim).collect();
        let is_pick = |part: &str| part.len() == 1 && part.bytes().all(|b| b.is_ascii_uppercase());
        let is_no = |part: &str| is_in(part, "flowcmd.word.sent.noes");
        let is_answer = |part: &str| {
            is_in(part, "flowcmd.word.sent.short")
                || is_no(part)
                || self.forbids_entry(part)
                || self.is_change(part)
        };
        // Where one answer was given, only another id can follow: "D-1: yes, D-2: no".
        let mut may_answer = true;
        // Behind free text most answers can be about that text: "2: B, go ahead: no".
        let mut has_label = false;
        for (i, part) in parts.iter().enumerate() {
            let above = i.checked_sub(1).map(|k| parts[k]);
            let is_last = i + 1 == parts.len();
            let is_hidden = has_label && !is_in(part, "flowcmd.word.sent.behind_label");
            let stands_with_id = i > 0 || is_question || self.names_entry(part);
            if self.is_only_ids(part) && !has_label {
                may_answer = true;
            } else if i == 0 && is_question && is_pick(part) {
                continue;
            } else if may_answer && !is_hidden && stands_with_id && is_answer(part) {
                may_answer = false;
            } else if i == 1 && is_question && above.is_some_and(is_pick) && self.is_label(part) {
                has_label = true;
            } else if !(by_done && is_last && above.is_some_and(is_no) && self.is_one_word(part)) {
                return false;
            }
        }
        !parts.is_empty()
    }

    /// Whether a line holds a word that waits, stops, takes back, or speaks of the gate or of more than one thing. A rule has a
    /// reading of its own.
    fn is_barred(&self, line: &str) -> bool {
        let more = [
            "flowcmd.word.lines.all",
            "flowcmd.word.lines.all_elsewhere",
            "flowcmd.word.lines.all_behind",
            "flowcmd.word.lines.same",
            "flowcmd.word.lines.same_weak",
        ];
        let mut rules = self.all_ids.iter().filter(|id| joins(id));
        self.halts(line)
            || self.names_gate(line)
            || more.iter().any(|key| holds(line, key))
            || rules.any(|id| self.names.by_id(line, id))
    }

    /// The words of an option, as far as they can be told: a few that do not start as a remark does and that ask for nothing.
    fn is_label(&self, part: &str) -> bool {
        let first = part.split_whitespace().next().unwrap_or_default();
        part.split_whitespace().count() <= 6
            && self.is_plain(part)
            && refusals_in(part, self.all_ids, self.names, self.human, true).is_empty()
            && !is_in(first, "flowcmd.word.sent.remarks")
    }

    fn is_one_word(&self, part: &str) -> bool {
        part.split_whitespace().count() == 1
            && self.is_plain(part)
            && !holds(part, "flowcmd.word.lines.times")
    }

    /// No refusal, no condition and nothing that puts off.
    fn is_plain(&self, text: &str) -> bool {
        !self.refuses(text)
            && !holds(text, "flowcmd.word.lines.puts_off")
            && !holds(text, "flowcmd.word.lines.conditions")
            && !holds(text, "flowcmd.word.lines.turns_around")
            && !holds(text, "flowcmd.word.lines.halts")
            && !holds(text, "flowcmd.word.lines.short_no")
    }

    /// "change the button to blue", "change D-1 to blue": a part of a page by its everyday name or an id, and what it becomes.
    fn is_change(&self, part: &str) -> bool {
        let words: Vec<&str> = part.split_whitespace().collect();
        let low = words.join(" ").to_lowercase();
        let parts = phrases("flowcmd.word.asks.parts");
        let is_thing = |what: &str| {
            let named = what.strip_prefix("the ");
            named.is_some_and(|x| parts.iter().any(|p| p == x)) || self.is_id(what)
        };
        phrases("flowcmd.word.sent.changes").iter().any(|form| {
            let (verb, to) = form.split_once(" ... ").unwrap_or((form, ""));
            let rest = low.strip_prefix(&format!("{verb} "));
            let sides = rest.and_then(|rest| rest.split_once(&format!(" {to} ")));
            sides.is_some_and(|(what, new)| {
                is_thing(what)
                    && new.split_whitespace().count() <= 3
                    && self.is_plain(new)
                    && !holds(new, "flowcmd.word.lines.times")
            })
        })
    }

    /// "D-1", "Redo D-1 and D-2", "No to D-1".
    fn is_only_ids(&self, part: &str) -> bool {
        let leads = phrases("flowcmd.word.sent.leads");
        self.names_entry(part)
            && part.split_whitespace().all(|w| {
                let word = w.trim_matches(|c: char| !c.is_alphanumeric());
                leads.contains(&word.to_lowercase()) || self.is_id(word)
            })
    }

    /// Whether a word is the id of an entry or a promise and nothing more.
    fn is_id(&self, word: &str) -> bool {
        let mut entries = self.all_ids.iter().filter(|id| !joins(id));
        entries.any(|id| {
            let forms = id_forms(id);
            forms.iter().any(|form| form.eq_ignore_ascii_case(word))
        })
    }

    fn names_entry(&self, text: &str) -> bool {
        let mut entries = self.all_ids.iter().filter(|id| !joins(id));
        entries.any(|id| self.names.by_id(text, id))
    }

    fn names_gate(&self, text: &str) -> bool {
        holds_name(text, self.gate) || holds(text, "flowcmd.word.sent.of_gate")
    }

    /// Whether a part of a line is nothing but "do not build N-1". Any other verb, "do not merge N-1", and any other word, "do
    /// not build N-1 yet", can hold back more.
    fn forbids_entry(&self, part: &str) -> bool {
        let words: Vec<&str> = part.split_whitespace().collect();
        let Some((id, order)) = words.split_last() else {
            return false;
        };
        is_in(&order.join(" "), "flowcmd.word.sent.forbids") && self.is_id(id)
    }

    /// "D-1: ..", "Redo D-1 ..", "Do not build N-1".
    fn starts_with_entry(&self, line: &str) -> bool {
        let first = clauses_of(line).first().copied().unwrap_or_default();
        let leads = phrases("flowcmd.word.sent.leads");
        let words = first.split_whitespace();
        let mut words = words
            .filter(|w| w.contains(char::is_alphanumeric))
            .skip_while(|w| {
                let word = w.trim_matches(|c: char| !c.is_alphanumeric());
                leads.contains(&word.to_lowercase())
            });
        self.forbids_entry(first) || words.next().is_some_and(|w| self.names_entry(w))
    }

    /// Whether a text holds a word of refusal that the chat is read with. A question alone refuses nothing.
    fn refuses(&self, text: &str) -> bool {
        let against = refusals_in(text, self.all_ids, self.names, self.human, false);
        !against.is_empty() && !only_questions(text)
    }

    /// Whether what the human typed in an answer asks for a change, as plain text in the chat is read, or puts something before
    /// the work: "remove the footer", "make it green first".
    fn changes_more(&self, text: &str) -> bool {
        let first = phrases("flowcmd.word.lines.first");
        let mut against = refusals_in(text, self.all_ids, self.names, self.human, true).into_iter();
        against.any(|a| a.asks_change)
            || clauses_of(text).iter().any(|part| {
                let last = part.split_whitespace().last().unwrap_or_default();
                first.contains(&last.to_lowercase())
            })
    }

    /// Whether a line holds a word that waits, stops or takes back, and not only a no to its own question.
    fn halts(&self, line: &str) -> bool {
        let own_answer = phrases("flowcmd.word.sent.own_answer");
        let mut halts = words_against(self.human);
        halts.retain(|w| !own_answer.contains(&w.to_lowercase()));
        let parts = clauses_of(line).into_iter();
        let forbidding = parts.filter(|part| self.forbids_entry(part));
        let text = forbidding.fold(line.to_string(), |text, part| text.replace(part, " "));
        first_hit(&without(&text, &self.human.harmless_phrases), &halts).is_some()
    }

    /// Whether the line of one answer takes the yes back by its words, whatever form it has.
    fn takes_back(&self, line: &str, is_last: bool) -> bool {
        let against = |text: &str| refusals_in(text, self.all_ids, self.names, self.human, true);
        let has_no = |text: &str| !against(text).is_empty();
        self.halts(line)
            || against(line).iter().any(|a| a.refuses_yes)
            || (has_no(line) && (self.names_gate(line) || speaks_for_more(line, is_last, &has_no)))
    }
}

/// The lines that are not empty and not the page's own. Answers can be copied from the page into the chat with those.
fn lines_of(message: &str) -> impl Iterator<Item = &str> {
    message
        .lines()
        .filter(|l| !l.trim().is_empty() && !is_own_line(l.trim()))
}

/// A message without the page's own lines: "Questions answered. Picks:" is no word of the human, and "questions" would refuse.
pub(super) fn without_page_lines(message: &str) -> String {
    match holds_first_line(message) {
        true => lines_of(message).collect::<Vec<_>>().join("\n"),
        false => message.to_string(),
    }
}

/// Whether a message holds the line that stands above the answers of a page.
fn holds_first_line(message: &str) -> bool {
    message.lines().any(|l| is_first_line(l.trim()))
}

fn holds(text: &str, key: &str) -> bool {
    first_hit(text, &phrases(key)).is_some()
}

/// Whether a part is one of the phrases and nothing else.
fn is_in(part: &str, key: &str) -> bool {
    phrases(key).contains(&part.to_lowercase().replace('\u{2019}', "'"))
}

/// A line as the human would type it: "2: typed: no" is "2: no".
fn as_in_chat(line: &str) -> String {
    line.replace(" | typed: ", ", ")
        .replace(": nothing picked, ", ": ")
        .replace(": typed: ", ": ")
}

/// A line that Done sent without the label of its pick: "2: B, No history | typed: not longer" is "2: B, not longer".
fn own_words(line: &str) -> String {
    let (picked, typed) = match line.split_once(" | typed: ") {
        Some((picked, typed)) => (picked, Some(typed)),
        None => (line, None),
    };
    let letter = picked
        .split_once(": ")
        .filter(|(number, _)| number.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|(number, pick)| {
            let (letter, _) = pick.split_once(", ")?;
            let is_letter = letter.len() == 1 && letter.bytes().all(|b| b.is_ascii_uppercase());
            is_letter.then(|| [number, ": ", letter].concat())
        });
    let picked = letter.unwrap_or_else(|| picked.to_string());
    let said = typed.map_or(picked.clone(), |typed| {
        [&picked, " | typed: ", typed].concat()
    });
    as_in_chat(&said)
}

/// "Redo D-1 (1: B)" without the place of the question.
fn without_place(line: &str) -> String {
    let place = line.split_once(" (").and_then(|(before, rest)| {
        let (place, behind) = rest.split_once(')')?;
        let (number, letter) = place.split_once(": ")?;
        let is_place = number.bytes().all(|b| b.is_ascii_digit()) && letter.len() == 1;
        is_place.then(|| [before, behind].concat())
    });
    place.unwrap_or_else(|| line.to_string())
}

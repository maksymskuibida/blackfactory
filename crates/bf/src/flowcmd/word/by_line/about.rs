//! What a line with a no is about: its own answer, or all the answers of the message.

use super::super::refusals::Against;
use super::lines::{self, Kind};
use crate::decisions::first_hit;
use crate::flowcmd::clauses::{clauses_of, phrases, split_at};

/// Whether a text holds one of the phrases of the strings.
pub(super) fn holds(text: &str, key: &str) -> bool {
    first_hit(text, &phrases(key)).is_some()
}

/// Whether a text speaks of all the answers: "all of these", "the rest", "leave it all".
pub(super) fn speaks_of_all(text: &str) -> bool {
    let ends = |c: &&str| {
        let low = c.trim().to_lowercase();
        low == "all" || (low.ends_with(" all") && !low.ends_with("at all"))
    };
    holds(text, "flowcmd.word.lines.all") || clauses_of(text).iter().any(ends)
}

/// Whether a text starts with one of the phrases, as words of their own.
fn starts_with(text: &str, key: &str) -> bool {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    phrases(key).iter().any(|p| {
        let rest = low.strip_prefix(p.as_str());
        rest.is_some_and(|r| !r.starts_with(char::is_alphanumeric))
    })
}

/// Whether a line goes on from the one above it: "But D-9 has to land first."
pub(super) fn goes_on(text: &str) -> bool {
    starts_with(text, "flowcmd.word.lines.goes_on")
}

/// Whether a part of a sentence starts with a word of leaving it out: "skip it for this year".
pub(super) fn skips(text: &str) -> bool {
    starts_with(text, "flowcmd.word.lines.skips")
}

/// Whether a text names a condition: "if this gets slow later, tell me".
pub(super) fn is_condition(text: &str) -> bool {
    holds(text, "flowcmd.word.lines.conditions")
}

fn sentences(text: &str) -> Vec<&str> {
    let all = split_at(text, ".!?").into_iter().map(|(_, s)| s.trim());
    all.filter(|s| !s.is_empty()).collect()
}

/// Whether what stands behind the answer of a line speaks of more than that line.
fn goes_beyond(sentence: &str) -> bool {
    holds(sentence, "flowcmd.word.lines.all_behind")
        || holds(sentence, "flowcmd.word.lines.all_elsewhere")
        // "If these get slow later" is about what stands in its own line.
        || (holds(sentence, "flowcmd.word.lines.pointing") && !is_condition(sentence))
}

/// Whether the no in the line of an entry is about more than that entry: it says so, or it is the last word of the message and
/// turns around what stands before it.
pub(super) fn is_beyond_entry(text: &str, is_last: bool, has_no: &dyn Fn(&str) -> bool) -> bool {
    let mut all = sentences(text).into_iter();
    // The number of the line can stand as a sentence of its own: "1. D-1: no."
    let answer = all.find(|s| s.split_whitespace().count() > 1);
    let rest: Vec<&str> = all.collect();
    // "D-1: no idea. Wait for the numbers." turns nothing around.
    let is_yes = answer.is_some_and(|a| !has_no(a));
    let turns = |s: &&str| {
        starts_with(s, "flowcmd.word.lines.turns_around")
            || starts_with(s, "flowcmd.word.lines.halts")
    };
    speaks_of_all(text)
        // "You decide nothing here without me" is about the entry.
        || rest.iter().any(|s| goes_beyond(s) && !starts_with(s, "flowcmd.word.lines.hands_over"))
        || (is_last && is_yes && rest.iter().any(turns))
}

/// Whether the no in a line about something else is about the entries too. A line keeps its no to itself when it answers a
/// question ("3: B, more of it later", "3: no") or says what it is about ("3. The lamp is wrong"). "4. Not yet though." does
/// neither. `in_list` says that the entries stand in the same numbered list, so that a number is no question.
pub(super) fn is_beyond_point(
    text: &str,
    in_list: bool,
    is_last: bool,
    has_no: &dyn Fn(&str) -> bool,
) -> bool {
    let (kind, answer) = lines::answer_of(text);
    if speaks_of_all(text) || holds(answer, "flowcmd.word.lines.all_elsewhere") {
        return true;
    }
    let turned = |s: &str| starts_with(s, "flowcmd.word.lines.turns_around");
    let all = sentences(answer);
    if all.iter().any(|s| turned(s)) || all.iter().skip(1).any(|s| goes_beyond(s)) {
        return true;
    }
    let halts = |s: &&str| starts_with(s, "flowcmd.word.lines.halts");
    // "6. Cancel that." is no answer, where the number is the one of a list.
    let skipped = usize::from(kind != Kind::Point);
    if is_last && all.iter().skip(skipped).any(halts) {
        return true;
    }
    // An id or a year says itself what the line is about.
    if kind == Kind::Named {
        return false;
    }
    let mut has_subject = false;
    for (i, sentence) in all.iter().enumerate() {
        let is_own = holds(sentence, "flowcmd.word.lines.ifs")
            || says_its_subject(sentence)
            || (has_subject && holds(sentence, "flowcmd.word.lines.it"))
            || (i == 0 && is_answer(sentence, kind, in_list));
        if !is_own && has_no(sentence) {
            return true;
        }
        has_subject |= says_its_subject(sentence);
    }
    false
}

/// Whether a line above the first answer holds the answers back: it asks to wait, or it says no to all of them, to the list or
/// to the answers. A no about something else, "I could not open the page on my phone", says nothing of them.
pub(super) fn is_no_above(line: &str, refuses: &dyn Fn(&str) -> Vec<Against>) -> bool {
    let is_heading = line.trim_end().ends_with(':');
    // Behind a comma goes on what the sentence says, so it is read whole.
    sentences(line).into_iter().any(|s| {
        let asks = holds(s, "flowcmd.word.lines.asks_to_wait")
            || (starts_with(s, "flowcmd.word.lines.asks") && holds(s, "flowcmd.word.lines.first"));
        let no = refuses(s);
        let of_answers = || {
            speaks_of_all(s)
                || goes_beyond(s)
                || holds(s, "flowcmd.word.lines.of_answers")
                || holds(s, "flowcmd.word.lines.waits_above")
        };
        let is_short = || s.split_whitespace().count() <= 2;
        let takes_back = no.iter().any(|a| a.refuses_yes);
        asks || takes_back || (!no.is_empty() && (is_heading || is_short() || of_answers()))
    })
}

/// Whether these words answer the question of their number.
fn is_answer(sentence: &str, kind: Kind, in_list: bool) -> bool {
    let is_turned = goes_on(sentence)
        || holds(sentence, "flowcmd.word.lines.after_all")
        || (kind == Kind::Point && holds(sentence, "flowcmd.word.lines.not_yet"));
    let is_short = sentence.split_whitespace().count() <= 3;
    lines::is_option(sentence) || (!in_list && !is_turned && (kind == Kind::Question || is_short))
}

/// Whether a sentence names a thing that it is about near its start. "I need the numbers first" puts off, so there the thing
/// has to stand first.
fn says_its_subject(sentence: &str) -> bool {
    let words: Vec<String> = sentence
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect();
    let [articles, times, ties] =
        ["articles", "times", "waits_for"].map(|k| phrases(&format!("flowcmd.word.lines.{k}")));
    let puts_off = holds(sentence, "flowcmd.word.lines.puts_off");
    // "Note: show me the numbers later" stays with the answer that it is a note on.
    let is_note = starts_with(sentence, "flowcmd.word.lines.note");
    let near = match (is_note, puts_off) {
        (true, _) => 6,
        (_, true) => 1,
        _ => 5,
    };
    // "This is a draft" says nothing of what it is about.
    let first = words.first().map_or("", String::as_str);
    let points = holds(first, "flowcmd.word.lines.points");
    let is_thing = |i: usize| {
        let of_time = words.get(i + 1).is_none_or(|w| times.contains(w));
        let is_tied = i.checked_sub(1).is_some_and(|k| ties.contains(&words[k]));
        articles.contains(&words[i]) && !of_time && !is_tied
    };
    !points && (0..words.len().min(near)).any(is_thing)
}

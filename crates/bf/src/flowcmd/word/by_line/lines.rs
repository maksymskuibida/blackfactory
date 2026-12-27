//! The lines of a message, and which of them start an answer: with an id, or with a number of their own.

use super::super::names::{is_said, Names};
use crate::flowcmd::clauses::phrases;
use std::collections::BTreeSet;

/// One line that is not empty.
pub(super) struct Line<'a> {
    pub text: &'a str,
    /// It starts with an id.
    pub has_id: bool,
    /// It starts with a number of its own, or with a year.
    pub has_number: bool,
    pub after_blank: bool,
    pub indent: usize,
}

/// The lines of a message without the empty ones. `knows` says whether a text names an id that exists.
pub(super) fn of<'a>(message: &'a str, knows: &dyn Fn(&str) -> bool) -> Vec<Line<'a>> {
    let mut out = Vec::new();
    let mut after_blank = false;
    for text in message.lines() {
        if text.trim().is_empty() {
            after_blank = true;
            continue;
        }
        let first = bare(text).split_whitespace().next().unwrap_or_default();
        out.push(Line {
            text,
            has_id: is_dashed(first) || knows(first),
            has_number: head(text).is_some() || is_year(text),
            after_blank,
            indent: text.chars().take_while(|c| c.is_whitespace()).count(),
        });
        after_blank = false;
    }
    out
}

/// What a line starts with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// An id or a year.
    Named,
    /// "3:", the answer to a question.
    Question,
    /// "3." or "3)", as in a list.
    Point,
}

/// What a line starts with, and what stands behind it.
pub(super) fn answer_of(text: &str) -> (Kind, &str) {
    let line = bare(text);
    let first = line.split_whitespace().next().unwrap_or_default();
    if is_dashed(first) {
        return (Kind::Named, line[first.len()..].trim());
    }
    if is_year(text) {
        return (
            Kind::Named,
            line.split_once(':').map_or("", |(_, a)| a.trim()),
        );
    }
    let Some(head) = head(text) else {
        return (Kind::Point, line);
    };
    let rest = line[head.len()..].trim_start();
    let is_point = rest.starts_with(['.', ')', ']']);
    let answer = rest.trim_start_matches(|c: char| ":.)]=*_`".contains(c) || is_dash(c));
    match is_point {
        true => (Kind::Point, answer.trim()),
        false => (Kind::Question, answer.trim()),
    }
}

/// Whether a line starts with the number of a question: "2: B", "Question 2: B". "2. Rename the button" is a point of a list,
/// and "D2: no" can be an id.
pub(super) fn is_question(text: &str) -> bool {
    let labels = phrases("flowcmd.word.lines.labels");
    let is_known = |head: &str| {
        let mut words = head.split(|c: char| !c.is_alphabetic());
        words.all(|w| w.is_empty() || labels.contains(&w.to_lowercase()))
    };
    answer_of(text).0 == Kind::Question && head(text).is_some_and(is_known)
}

/// Whether an answer starts with one of the options of a question: "B", "Other".
pub(super) fn is_option(answer: &str) -> bool {
    let first = answer.split(|c: char| !c.is_alphanumeric()).next();
    let first = first.unwrap_or_default();
    let is_letter =
        first.chars().count() == 1 && first != "I" && first.chars().all(char::is_uppercase);
    is_letter || phrases("flowcmd.word.lines.options").contains(&first.to_lowercase())
}

/// Whether a line starts with a year and says what of it it is about: "2026 budget: not decided".
fn is_year(line: &str) -> bool {
    let Some((head, _)) = bare(line).split_once(": ") else {
        return false;
    };
    let words: Vec<&str> = head.split_whitespace().collect();
    let is_number = words
        .first()
        .is_some_and(|w| w.len() == 4 && w.starts_with("20"));
    is_number && words[0].chars().all(|c| c.is_ascii_digit()) && (2..=5).contains(&words.len())
}

/// A line without the signs of a list, a quotation or bold letters before it.
fn bare(line: &str) -> &str {
    line.trim_start_matches(|c: char| c.is_whitespace() || "-*•>#([`_\"'".contains(c))
}

fn is_dash(c: char) -> bool {
    matches!(c, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}')
}

/// Whether a word has the form of an id, "Q-3" or "Q3", or of a number, "3" or "3.1".
fn has_number(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let digits = word.trim_start_matches(|c: char| c.is_alphabetic() || is_dash(c));
    let letters = word[..word.len() - digits.len()].chars().count();
    let rest = |c: char| c.is_ascii_digit() || is_dash(c) || c == '.' || c == '/';
    letters <= 7 && digits.starts_with(|c: char| c.is_ascii_digit()) && digits.chars().all(rest)
}

/// Whether a word is an id with a dash in it, which starts an answer whatever stands behind it.
fn is_dashed(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let first_dash = word.find(is_dash);
    let letters = first_dash.map_or("", |at| &word[..at]);
    !letters.is_empty() && letters.chars().all(char::is_alphabetic) && has_number(word)
}

/// What stands before the sign that ends the number of a line: "3" of "3: B", "Point 4 and 5" of "Point 4 and 5: no".
fn head(line: &str) -> Option<&str> {
    let line = bare(line);
    let is_end = |(i, c): &(usize, char)| {
        let next = line[i + c.len_utf8()..].chars().next();
        let ends = next.is_none_or(|n| n.is_whitespace() || "*_`".contains(n));
        let is_long_dash = matches!(c, '\u{2013}' | '\u{2014}');
        let alone = line[..*i].ends_with(' ') && ends;
        (":.)=]".contains(*c) && ends) || ((is_long_dash || *c == '-' || *c == '=') && alone)
    };
    let mut ends = line.char_indices().filter(is_end).map(|(i, _)| i);
    let head = ends.find(|i| !line[..*i].trim().is_empty());
    let is_head = |head: &&str| {
        let mut labels = phrases("flowcmd.word.lines.labels");
        labels.extend(phrases("flowcmd.word.lines.to"));
        let words: Vec<&str> = head.split([' ', ',', '&', '+', '*', '_', '`']).collect();
        let known = |w: &&str| {
            let low = w
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            low.is_empty() || has_number(w) || labels.contains(&low)
        };
        words.iter().any(|w| has_number(w)) && words.iter().all(known)
    };
    head.map(|i| &line[..i]).filter(is_head).or_else(|| {
        // "3 B, more of that later"
        let (number, rest) = line.split_once(' ')?;
        let mut rest = rest.chars();
        let is_option = rest.next().is_some_and(char::is_uppercase)
            && rest.next().is_none_or(|c| !c.is_alphanumeric());
        (is_option && has_number(number)).then_some(number)
    })
}

/// Whether a line holds nothing but its number: "3:".
pub(super) fn is_number_alone(line: &str) -> bool {
    let end = line
        .trim_end()
        .trim_end_matches(|c: char| !c.is_alphanumeric());
    head(line).is_some_and(|h| line.contains(&[h, ":"].concat()) && end.ends_with(h.trim()))
}

/// The numbers without letters that a line starts with, a range with all in it.
pub(super) fn numbers_of(line: &str) -> BTreeSet<u64> {
    let Some(head) = head(line) else {
        return BTreeSet::new();
    };
    let is_range = |c: char| is_dash(c);
    let to = phrases("flowcmd.word.lines.to");
    let mut out = BTreeSet::new();
    let mut from: Option<u64> = None;
    for word in head.split([' ', ',', '&', '+', '/']) {
        if to.contains(&word.to_lowercase()) || (!word.is_empty() && word.chars().all(is_dash)) {
            from = out.last().copied();
            continue;
        }
        let ends: Vec<Option<u64>> = word
            .split(is_range)
            .map(|n| n.trim_matches(|c: char| !c.is_alphanumeric()).parse().ok())
            .collect();
        let (Some(Some(first)), Some(Some(last))) = (ends.first(), ends.last()) else {
            continue;
        };
        let first = from.take().unwrap_or(*first);
        if first <= *last && last - first <= 200 {
            out.extend(first..=*last);
        }
    }
    out
}

/// The number at the end of an id.
pub(super) fn number_of(id: &str) -> Option<u64> {
    let (_, number) = id.rsplit_once('-')?;
    number.parse().ok()
}

/// Whether a line starts with an id that is written without its dash, "D5" or "D 5".
pub(super) fn is_written(line: &str, id: &str) -> bool {
    let Some(head) = head(line) else {
        return false;
    };
    let only = |s: &str| -> String {
        let s = s.chars().filter(|c| c.is_alphanumeric());
        s.collect::<String>().to_lowercase()
    };
    let mut parts = head.split([',', '&', '+', '/']);
    parts.any(|p| only(p) == only(id))
}

/// Whether a line holds nothing but ids and what stands between them.
pub(super) fn is_only_ids(line: &str, all_ids: &BTreeSet<String>, names: &Names) -> bool {
    let line = line.trim().trim_end_matches([':', ',', ';', '.']);
    let mut words = line
        .split_whitespace()
        .filter(|w| !w.contains(|c: char| c.is_ascii_digit()));
    let between = phrases("flowcmd.word.lines.to");
    let has_sign =
        line.contains(|c: char| c > '\u{2100}' && !is_dash(c)) || line.contains(['?', '[']);
    !has_sign
        && words.all(|w| !w.contains(char::is_alphanumeric) || between.contains(&w.to_lowercase()))
        && all_ids.iter().any(|id| is_said(names, line, id))
}

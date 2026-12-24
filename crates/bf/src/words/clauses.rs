//! The sentences and the parts of sentences of a message, for the checks that look at which words stand beside which id.

use super::decide::first_hit;
use crate::strings::t;

/// The parts of a text between the signs in `ends`. A sign ends a part only before a space or the end, so an id such
/// as `N-1.2` stays whole. A line that ends with a colon goes on in the next one.
pub(crate) fn split_at<'a>(text: &'a str, ends: &str) -> Vec<(usize, &'a str)> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        let next = text[i + c.len_utf8()..].chars().next();
        let line_ends = c == '\n' && !text[start..i].trim_end().ends_with(':');
        if line_ends || (ends.contains(c) && next.is_none_or(char::is_whitespace)) {
            out.push((start, &text[start..i]));
            start = i + c.len_utf8();
        }
    }
    out.push((start, &text[start..]));
    out
}

/// The whole sentences of a message that the quoted words touch: "yes" out of "N-2: yes" speaks of N-2.
pub(crate) fn sentences_of<'a>(text: &'a str, quote: &str) -> Vec<&'a str> {
    let Some(from) = text.find(quote.trim()) else {
        return Vec::new();
    };
    let to = from + quote.trim().len();
    split_at(text, ".!?")
        .into_iter()
        .filter(|(at, s)| {
            let (a, b) = (from.max(*at), to.min(at + s.len()));
            a < b && !text[a..b].trim().is_empty()
        })
        .map(|(_, s)| s)
        .collect()
}

/// The words that say that the list was seen.
pub(crate) fn seen_words() -> Vec<String> {
    phrases("flowcmd.word.seen_words")
}

/// The phrases of a text of the strings.
pub(crate) fn phrases(key: &str) -> Vec<String> {
    let all = t(key, &[]);
    all.split('|').map(str::to_string).collect()
}

/// The clauses of a message, without the empty ones.
pub(crate) fn clauses_of(message: &str) -> Vec<&str> {
    split_at(message, ".!?,;:")
        .into_iter()
        .map(|(_, c)| c)
        .filter(|c| !c.trim().is_empty())
        .collect()
}

/// Whether the word "keep" stands in a text. Beside `--keep` it can be the yes.
pub(crate) fn says_keep(text: &str) -> bool {
    first_hit(text, &["keep".to_string()]).is_some()
}

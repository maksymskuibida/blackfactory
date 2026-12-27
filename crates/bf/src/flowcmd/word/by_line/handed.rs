//! "No idea what that is, decide yourself": the human does not know, and leaves the decision to the session. Only for entries
//! of the list, and only where both stand in one line.

use super::about::{holds, is_condition};
use crate::decisions::{first_hit, without};
use crate::flowcmd::clauses::{phrases, split_at};

fn words_of(name: &str) -> Vec<String> {
    phrases(&format!("flowcmd.word.lines.{name}"))
}

/// Whether a line hands the decision over in a part of its own that ends with it: "you decide", "so your call". A question
/// hands nothing over, and neither does "your call sounds risky". With a condition or a time in the line it is no decision for
/// now, and "not sure I want this" is no question that the session can answer.
pub(super) fn hands_over(line: &str) -> bool {
    !waits(line) && says_it_hands_over(line)
}

/// Whether a line hands the decision over later or on a condition: "your call, but only after Friday". That is no yes for now.
pub(super) fn hands_over_later(line: &str) -> bool {
    waits(line) && says_it_hands_over(line)
}

fn waits(line: &str) -> bool {
    is_condition(line)
        || holds(line, "flowcmd.word.lines.puts_off")
        || holds(line, "flowcmd.word.lines.times")
        || holds(line, "flowcmd.word.lines.doubts")
}

fn says_it_hands_over(line: &str) -> bool {
    let hands = words_of("hands_over");
    let leads = words_of("leads_over");
    let tails = words_of("tails");
    let unknown = words_of("not_knowing");
    let is_word = |w: &&str| w.contains(char::is_alphanumeric);
    let all_of = |text: &str, known: &[String]| {
        let mut words = text.split_whitespace().filter(is_word);
        words.all(|w| known.iter().any(|k| k == w))
    };
    let mut parts = split_at(line, ".!?,;:").into_iter();
    parts.any(|(at, part)| {
        let low = part.trim().to_lowercase().replace('\u{2019}', "'");
        let says = |phrase: &String| {
            let mut places = low.match_indices(phrase.as_str());
            places.any(|(i, _)| {
                let (before, behind) = (&low[..i], &low[i + phrase.len()..]);
                // "Show me the numbers and you decide" asks for something first.
                let last = before.split_whitespace().next_back();
                let is_led = last.is_none_or(|w| leads.iter().any(|l| l == w) || !is_word(&w))
                    && all_of(&without(before, &unknown), &leads);
                is_led && !behind.starts_with(char::is_alphanumeric) && all_of(behind, &tails)
            })
        };
        !line[at + part.len()..].starts_with('?') && hands.iter().any(says)
    })
}

/// Whether a line leaves every answer that is missing to the session: "The rest is up to you."
pub(super) fn hands_the_rest(line: &str) -> bool {
    let whole = without(line, &words_of("rest"));
    // What stands between the two is short: "the rest is up to you".
    let verbs = words_of("is");
    let without_verbs: Vec<&str> = whole
        .split_whitespace()
        .filter(|w| !verbs.iter().any(|v| v == w))
        .collect();
    first_hit(line, &words_of("rest")).is_some() && hands_over(&without_verbs.join(" "))
}

/// Whether the ids of a line all stand before its answer, so that what it hands over is about each of them. In "D-2: not
/// sure. D-3: your call." it is about D-3 alone.
fn is_about_head(line: &str, ids_in: &dyn Fn(&str) -> usize) -> bool {
    match line.split_once(": ") {
        Some((_, answer)) => ids_in(answer) == 0,
        None => ids_in(line) <= 1,
    }
}

/// The line that hands the decision on its ids over.
pub(super) fn hands_its_ids(line: &str, ids_in: &dyn Fn(&str) -> usize) -> bool {
    is_about_head(line, ids_in) && hands_over(line)
}

/// The text with the words of not knowing taken out of each line that hands the decision over.
pub(super) fn without_not_knowing(text: &str, ids_in: &dyn Fn(&str) -> usize) -> String {
    let unknown = words_of("not_knowing");
    let read = |line: &str| match hands_its_ids(line, ids_in) {
        true => without(line, &unknown),
        false => line.to_string(),
    };
    let lines: Vec<String> = text.lines().map(read).collect();
    lines.join("\n")
}

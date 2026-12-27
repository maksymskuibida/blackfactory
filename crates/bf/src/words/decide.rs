//! What the words of a message can decide, and how a message is held against the word lists.

use crate::strings::t;

/// What a human act decides, which sets the words it must hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decide {
    Approve,
    Reject,
}

/// The policy's word lists, as the engine reads a message.
#[derive(Clone, Debug, Default)]
pub struct Words {
    pub approve: Vec<String>,
    pub refuse: Vec<String>,
    /// Phrases that are no refusal though they hold such a word.
    pub harmless: Vec<String>,
}

impl Words {
    /// The first word of refusal in a text, with the harmless phrases taken out of it before.
    pub fn refusal_in(&self, text: &str) -> Option<String> {
        first_hit(&without(text, &self.harmless), &self.refuse)
    }
}

/// The text as the lists are compared with it: small letters, one kind of apostrophe, one space between words of a line.
fn plain(text: &str) -> String {
    let lower = text.replace('\u{2019}', "'").to_lowercase();
    let mut out = String::with_capacity(lower.len());
    for c in lower.chars() {
        match c {
            '\n' => out.push('\n'),
            c if c.is_whitespace() => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Where a phrase stands in a plain text with whole words. A sign between its words parts them: "no, changes needed"
/// does not hold "no changes needed".
fn phrase_at(text: &str, phrase: &str) -> Option<usize> {
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '\'');
    text.match_indices(phrase).map(|(i, _)| i).find(|i| {
        !joins(text[..*i].chars().next_back()) && !joins(text[i + phrase.len()..].chars().next())
    })
}

/// A text without these phrases, the longest first. A sign stands in the place of each, so nothing new is joined.
pub(crate) fn without(text: &str, phrases: &[String]) -> String {
    let mut text = plain(text);
    let mut phrases: Vec<String> = phrases.iter().map(|p| plain(p.trim())).collect();
    // A phrase of signs alone says nothing, and the sign put in its place would be found again without end.
    phrases.retain(|p| p.contains(char::is_alphanumeric));
    phrases.sort_by_key(|p| std::cmp::Reverse(p.len()));
    for p in &phrases {
        while let Some(i) = phrase_at(&text, p) {
            text.replace_range(i..i + p.len(), ",");
        }
    }
    text
}

fn tokens_of(text: &str) -> Vec<String> {
    text.replace('\u{2019}', "'")
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

/// The first listed word (or phrase) found in the text.
pub(crate) fn first_hit(text: &str, list: &[String]) -> Option<String> {
    let lower = plain(text);
    let toks = tokens_of(text);
    for w in list {
        let w = w.to_lowercase();
        if w.contains(' ') {
            if phrase_at(&lower, &w).is_some() {
                return Some(w);
            }
        } else if toks.contains(&w) {
            return Some(w);
        }
    }
    // "isn't" and its like hold a "not", so they belong to a list that has that word and to no other.
    let refuses = list.iter().any(|w| w.eq_ignore_ascii_case("not"));
    let short = |t: &&String| refuses && t.ends_with("n't");
    toks.iter().find(short).cloned()
}

/// The sentences of a message, each trimmed, with its closing punctuation.
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?' | '\n') {
            if !cur.trim().is_empty() {
                out.push(cur.trim().to_string());
            }
            cur.clear();
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// A message that is only questions asks; it does not decide.
pub(crate) fn only_questions(text: &str) -> bool {
    let ss = sentences(text);
    !ss.is_empty() && ss.iter().all(|s| s.trim_end().ends_with('?'))
}

/// A visible caution, never a refusal: the message also holds a word that points the other way
/// ("the message also contains: not"). Shown with the approval and by
/// `bf gate show`, so that whoever reads it sees what was read as a decision.
pub fn caution(text: &str, kind: Decide, w: &Words) -> String {
    let (hit, what) = match kind {
        Decide::Approve => (w.refusal_in(text), "decisions.caution.can_mean_no"),
        Decide::Reject => (
            first_hit(text, &w.approve),
            "decisions.caution.can_mean_yes",
        ),
    };
    match hit {
        Some(h) => t(
            "decisions.caution.line",
            &[("what", &t(what, &[])), ("word", &h)],
        ),
        None => String::new(),
    }
}

/// The one judge of the human's words. `thing` is the human's whole message, `quote` the words the
/// conductor took as the decision. The engine checks only what it can check: the quote is in the
/// message, and an approval is not a question. It does not
/// decide what the human meant; the quote and the message are stored and shown (see `caution`).
pub fn judge_words(thing: &str, kind: Decide, quote: &str) -> Result<(), String> {
    let q = quote.trim();
    if q.is_empty() || !thing.contains(q) {
        return Err(t("decisions.judge.not_in_message", &[]));
    }
    match kind {
        Decide::Approve => {
            if q.ends_with('?') {
                return Err(t("decisions.judge.question_not_approval", &[]));
            }
            if only_questions(thing) {
                return Err(t("decisions.judge.only_questions", &[]));
            }
            Ok(())
        }
        Decide::Reject => Ok(()),
    }
}

/// The part of a recorded quote that is judged. A word on answers that stand line by line can end with a question about
/// something else: its line holds the words before that question as `judged`, beside the whole quote. A gate, a looser judge
/// and the absent flag are never taken from such a message, so there the field counts for nothing.
pub(crate) fn judged_part<'a>(quote: &'a str, judged: &'a str, is_by_id: bool) -> &'a str {
    let is_part = !judged.trim().is_empty() && quote.trim().starts_with(judged);
    match is_by_id && is_part {
        true => judged,
        false => quote,
    }
}

/// The kinds whose event the replay judges against the human's turn it cites. The one list: the recheck
/// under the log's lock (`events::refuse_used_message`) reads it through `judges_turn`, and
/// `decision_turn_ok` asserts that its caller's kind is in it.
pub(crate) const TURN_JUDGED_KINDS: &[&str] = &[
    "absent.set",
    "absent.stay",
    "absent.release",
    "head.accept",
    "word.recorded",
];

/// Does the replay judge the human's turn an event of this kind cites?
pub(crate) fn judges_turn(kind: &str) -> bool {
    TURN_JUDGED_KINDS.contains(&kind)
}

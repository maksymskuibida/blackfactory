//! Whether a message refuses the approval in plain words that hold none of the policy's words of refusal: "I approve
//! nothing.", "I take back my yes." The phrases are tied to the approval, because "nothing" and "decline" stand in many a
//! plain yes, and a yes that is refused is the worse fault. They stand in the strings under `flowcmd.word.refuses`.

use super::clauses::{phrases, split_at};
use super::decide::{first_hit, without, Words};

/// The phrases, for one message.
pub(crate) struct Refuses {
    /// They refuse the approval, and count where no sentence of the message approves.
    refusing: Vec<String>,
    /// They announce an approval, and count where no part of the message approves.
    not_yet: Vec<String>,
    /// They take the approval back, and always count.
    taking_back: Vec<String>,
    plain: Vec<String>,
    breaks: Vec<String>,
    /// The sentences that refuse as they stand, "Denied.", with no approval behind them.
    alone: Vec<String>,
    /// Whether a sentence, and whether a part of one, says a yes and nothing against it.
    approves: [bool; 2],
}

impl Refuses {
    pub(crate) fn new(message: &str, lists: &Words) -> Refuses {
        let of = |name: &str| phrases(&format!("flowcmd.word.refuses{name}"));
        let mut out = Refuses {
            refusing: of(""),
            not_yet: of(".not_yet"),
            taking_back: of(".takes_back"),
            plain: of(".plain"),
            breaks: of(".breaks"),
            alone: Vec::new(),
            approves: [false; 2],
        };
        let listed = of(".alone");
        let mut alone: Vec<String> = Vec::new();
        let is_asked = |end: usize| message[end..].starts_with('?');
        for (at, sentence) in split_at(message, ".!?") {
            let said = words_of(sentence).join(" ");
            if listed.contains(&said) {
                alone.push(said);
            } else if !is_asked(at + sentence.len()) && out.is_yes(sentence, lists) {
                out.approves = [true; 2];
                alone.clear();
            }
        }
        let mut parts = split_at(message, ".!?,;:").into_iter();
        out.approves[1] |= parts.any(|(at, part)| {
            !is_asked(at + part.len())
                && !listed.contains(&words_of(part).join(" "))
                && out.is_yes(part, lists)
        });
        out.alone = alone;
        out
    }

    /// Whether a text holds a word of approval and nothing against it.
    fn is_yes(&self, text: &str, lists: &Words) -> bool {
        let words = self.words(text);
        let mut all = self
            .refusing
            .iter()
            .chain(&self.not_yet)
            .chain(&self.taking_back);
        first_hit(text, &lists.approve).is_some()
            && lists.refusal_in(text).is_none()
            && !all.any(|phrase| self.holds(&words, phrase))
    }

    fn words(&self, text: &str) -> Vec<String> {
        words_of(&without(text, &self.plain))
    }

    /// The phrase in a part of the message that refuses the approval.
    pub(crate) fn hit(&self, part: &str) -> Option<String> {
        let words = self.words(part);
        let of = |list: &[String]| list.iter().find(|p| self.holds(&words, p)).cloned();
        let said = words.join(" ");
        let alone = || self.alone.iter().find(|p| **p == said).cloned();
        let [sentence, part] = self.approves;
        of(&self.taking_back)
            .or_else(alone)
            .or_else(|| of(&self.refusing).filter(|_| !sentence))
            .or_else(|| of(&self.not_yet).filter(|_| !part))
    }

    /// Whether a phrase stands in these words. Three dots in it stand for up to four words, none of which joins a new
    /// statement.
    fn holds(&self, words: &[String], phrase: &str) -> bool {
        let parts: Vec<Vec<&str>> = phrase
            .split(" ... ")
            .map(|part| part.split(' ').collect())
            .collect();
        let stands = |at: usize, part: &[&str]| {
            let there = words.get(at..at + part.len());
            let is_there = there.is_some_and(|there| there.iter().eq(part));
            is_there.then_some(at + part.len())
        };
        let gap = |from: usize| {
            let rest = words[from..].iter().take(4);
            rest.take_while(|w| !self.breaks.contains(w)).count()
        };
        let follows = |ends: Vec<usize>, part: &Vec<&str>| -> Vec<usize> {
            let next = |end: usize| (end..=end + gap(end)).filter_map(|at| stands(at, part));
            ends.into_iter().flat_map(next).collect()
        };
        let first = (0..words.len()).filter_map(|at| stands(at, &parts[0]));
        !parts[1..].iter().fold(first.collect(), follows).is_empty()
    }
}

/// Whether a message says nothing but one of the noes that are only read where they stand alone: "Nah.", "Denied."
pub(crate) fn is_whole_no(message: &str) -> bool {
    let whole = message.trim().trim_end_matches(['.', '!']).to_lowercase();
    phrases("flowcmd.word.no_whole").contains(&whole.replace('\u{2019}', "'"))
}

/// The words of a text in small letters.
fn words_of(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('\u{2019}', "'");
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '\'');
    words
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(text: &str) -> bool {
        let refuses = Refuses::new(text, &crate::policy::HumanPol::default().words());
        let parts = split_at(text, ".!?,;:");
        parts
            .into_iter()
            .any(|(_, part)| refuses.hit(part).is_some())
    }

    #[test]
    fn a_phrase_holds_up_to_four_words_that_join_no_new_statement() {
        assert!(hit("Nothing is approved"));
        assert!(hit("Nothing on this new page is approved"));
        assert!(!hit("Nothing to add and this is approved"));
        assert!(!hit("Nothing else is approved"));
        assert!(!hit("Nothing that I saw on this page is approved"));
    }

    #[test]
    fn a_sentence_that_approves_stands_against_all_but_taking_back() {
        for yes in [
            "Approved.",
            "Yes.",
            "Go ahead.",
            "LGTM.",
            "Checkout approved.",
            "I approve it as it is.",
        ] {
            for phrase in ["I may approve this.", "I approve nothing."] {
                assert!(!hit(&format!("{yes} {phrase}")), "{yes} {phrase}");
                assert!(!hit(&format!("{phrase} {yes}")), "{phrase} {yes}");
            }
            for taken in ["I withdraw my approval.", "I take back my yes."] {
                assert!(hit(&format!("{yes} {taken}")), "{yes} {taken}");
                assert!(hit(&format!("{taken} {yes}")), "{taken} {yes}");
            }
            for alone in ["I take it back.", "Denied.", "I decline."] {
                assert!(hit(&format!("{yes} {alone}")), "{yes} {alone}");
                assert!(!hit(&format!("{alone} {yes}")), "{alone} {yes}");
            }
        }
        assert!(hit("Yes, and I approve nothing."));
        assert!(hit("Approved? I approve nothing."));
        assert!(hit("Approved? I decline."));
        assert!(!hit("I take it back to the team. Approved."));
    }
}

//! Whether words that do not name an intent can still say which one is meant. The session reads the meaning and names its
//! choice. Here stands only what speaks against that choice: a doubt is a question to the human, never a guess.

use super::clauses::{clauses_of, phrases};
use super::decide::first_hit;
use super::names::{names_intent, says_to_use, Instruction, Naming};
use std::collections::BTreeSet;

/// An intent as the human knows it: its name and the words that started it.
#[derive(Clone, Copy, Debug)]
pub struct Work<'a> {
    pub name: &'a str,
    pub about: &'a str,
}

/// Why the words do not say that this intent is meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsure {
    /// They name another intent.
    Names(String),
    /// They speak of new or other work.
    OtherWork(String),
    /// They say no, alone or to this intent.
    SaysNo,
    /// Several intents are unfinished and the words fit each of them: "go on".
    SaysNothing,
    /// They share words with what another intent is about, and none with this one.
    Fits(String),
    /// They hold a yes, which a move away would lose.
    SaysYes(String),
}

/// What the words are held against.
pub struct Choice<'a> {
    pub chosen: Work<'a>,
    /// The other unfinished intents.
    pub others: &'a [Work<'a>],
    /// The names of the intents that are finished or archived.
    pub over: &'a [&'a str],
    /// The intent that the session leaves, when the words correct a tie: "No, the other one."
    pub leaves: Option<Work<'a>>,
    /// The policy's words of approval.
    pub approvals: &'a [String],
}

/// What speaks against the choice, or none.
pub fn why_unsure(text: &str, choice: &Choice) -> Option<Unsure> {
    let of = |key: &str| phrases(&format!("decisions.meaning.{key}"));
    let name = choice.chosen.name;
    let how_named = |name: &str| match says_to_use(text, name, Instruction::Use) {
        true => Naming::Clearly,
        false => names_intent(text, name, &[]),
    };
    let own = how_named(name);
    // A finished one is meant only where it is named for sure: its name can be an everyday word, and there can be many.
    let named = |w: &&Work| {
        let how = how_named(w.name);
        how == Naming::Clearly || (how == Naming::Maybe && own != Naming::Clearly)
    };
    if let Some(other) = choice.others.iter().find(named) {
        return Some(Unsure::Names(other.name.to_string()));
    }
    let is_over = |n: &&&str| names_intent(text, n, &[name]) == Naming::Clearly;
    if let Some(other) = choice.over.iter().find(is_over) {
        return Some(Unsure::Names(other.to_string()));
    }
    let noes = of("noes");
    let filler = of("filler");
    let mut said = telling(text, &filler);
    let fits = |w: &Work, said: &BTreeSet<String>| {
        let own = telling(&[w.name, " ", w.about].concat().replace('-', " "), &filler);
        said.intersection(&own).count()
    };
    if let Some(left) = choice.leaves {
        if let Some(yes) = first_hit(text, choice.approvals) {
            return Some(Unsure::SaysYes(yes));
        }
        // "Not blog, the tickets." speaks of the intent that is left only to leave it.
        let is_put_off = says_no_to(text, left.name, &noes);
        if !is_put_off && fits(&choice.chosen, &said) == 0 {
            if how_named(left.name) != Naming::No {
                return Some(Unsure::Names(left.name.to_string()));
            }
            if fits(&left, &said) > 0 {
                return Some(Unsure::Fits(left.name.to_string()));
            }
        }
        let name = telling(&left.name.replace('-', " "), &filler);
        said.retain(|w| !name.contains(w));
    }
    if let Some(said) = first_hit(text, &of("other_work")) {
        return Some(Unsure::OtherWork(said));
    }
    if says_no_to(text, name, &noes) || (choice.leaves.is_none() && says_a_bare_no(text, &noes)) {
        return Some(Unsure::SaysNo);
    }
    if choice.others.is_empty() {
        return None;
    }
    if said.is_empty() {
        return Some(Unsure::SaysNothing);
    }
    if fits(&choice.chosen, &said) > 0 {
        return None;
    }
    let other = choice.others.iter().find(|w| fits(w, &said) > 0);
    other.map(|w| Unsure::Fits(w.name.to_string()))
}

fn words_of(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('\u{2019}', "'");
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '\'');
    words
        .map(|w| w.trim_matches('\'').to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// The words of a text that say what it is about, each without the ending of a plural.
fn telling(text: &str, filler: &[String]) -> BTreeSet<String> {
    let words = words_of(text).into_iter();
    let words = words.filter(|w| !filler.contains(w));
    words
        .map(|w| w.strip_suffix('s').unwrap_or(&w).to_string())
        .collect()
}

/// Whether two texts are about the same thing, as far as a word of both says it: "the printing" and "It prints on one sheet."
pub(crate) fn shares_a_word(text: &str, other: &str) -> bool {
    !stems(text).is_disjoint(&stems(other))
}

/// The words of a text that say what it is about, each without its ending.
pub(crate) fn stems(text: &str) -> BTreeSet<String> {
    let filler = phrases("decisions.meaning.filler");
    let words = words_of(text).into_iter();
    let words = words.filter(|w| !filler.contains(w));
    words.map(|w| without_ending(&w)).collect()
}

/// A word without one English ending, so that "printing" and "prints" are one.
fn without_ending(word: &str) -> String {
    let endings = ["ing", "ed", "es", "s", "e"].into_iter();
    let mut bare = endings.filter_map(|end| word.strip_suffix(end));
    let long = bare.find(|w| w.chars().count() >= 3 && !word.ends_with("ss"));
    long.unwrap_or(word).to_string()
}

/// "No.", "No, wait": a part of the message that is nothing but a no.
fn says_a_bare_no(text: &str, noes: &[String]) -> bool {
    let is_no = |clause: &&str| {
        let words = words_of(clause);
        !words.is_empty() && words.iter().all(|w| noes.contains(w))
    };
    clauses_of(text).iter().any(is_no)
}

/// "Not shop", "don't work on the shop": a no right before the name, with nothing between but the verb of a tie.
fn says_no_to(text: &str, name: &str, noes: &[String]) -> bool {
    let between: BTreeSet<String> = ["use", "article", "intent"]
        .iter()
        .flat_map(|k| phrases(&format!("decisions.tie_words.{k}")))
        .flat_map(|p| words_of(&p))
        .collect();
    let name = words_of(name);
    let is_led_by_a_no = |words: &[String]| {
        let lead = words.iter().rev().find(|w| !between.contains(*w));
        lead.is_some_and(|w| noes.contains(w))
    };
    clauses_of(text).iter().any(|clause| {
        let words = words_of(clause);
        let mut at = words.windows(name.len().max(1)).enumerate();
        at.any(|(i, w)| w == name.as_slice() && is_led_by_a_no(&words[..i]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOP: Work = Work {
        name: "shop",
        about: "Start new work: sell concert tickets online.",
    };
    const BLOG: Work = Work {
        name: "blog",
        about: "Start new work: write articles about gardening.",
    };

    const SITE: Work = Work {
        name: "site",
        about: "Start new work: a map of the town.",
    };

    fn of(text: &str, others: &[Work]) -> Option<Unsure> {
        let choice = Choice {
            chosen: SHOP,
            others,
            over: &["old-site", "page"],
            leaves: None,
            approvals: &[],
        };
        why_unsure(text, &choice)
    }

    #[test]
    fn with_one_unfinished_intent_only_other_work_or_a_no_speaks_against_it() {
        for text in [
            "Go on.",
            "The buyers cannot pay by card.",
            "The shop page does not load.",
            "No problem, go on with the tickets.",
            "The first page is slow.",
            "Продовжуй, квитки не продаються.",
        ] {
            assert_eq!(of(text, &[]), None, "{text}");
        }
        for text in [
            "No.",
            "No, leave it",
            "Not shop please",
            "Don't work on the shop",
        ] {
            assert_eq!(of(text, &[]), Some(Unsure::SaysNo), "{text}");
        }
        let other = |said: &str| Some(Unsure::OtherWork(said.to_string()));
        assert_eq!(of("Start a new project for me", &[]), other("new project"));
        assert_eq!(
            of("I want something else today", &[]),
            other("something else")
        );
        let named = Some(Unsure::Names("old-site".into()));
        assert_eq!(of("Change the colour of old-site", &[]), named);
    }

    #[test]
    fn with_several_the_words_have_to_tell_them_apart() {
        for text in [
            "The tickets have no date.",
            "Go on with the shop, the blog links there.",
            "Продовжуй з квитками.",
            "The checkout is slow.",
        ] {
            assert_eq!(of(text, &[BLOG]), None, "{text}");
        }
        for text in ["Go on.", "Continue the build, please.", "Where were we?"] {
            assert_eq!(of(text, &[BLOG]), Some(Unsure::SaysNothing), "{text}");
        }
        let fits = Some(Unsure::Fits("blog".into()));
        assert_eq!(of("The article about roses has a typo.", &[BLOG]), fits);
        let named = Some(Unsure::Names("blog".into()));
        for text in [
            "The blog is slow.",
            "Not blog, the other one",
            "Go on with blog",
        ] {
            assert_eq!(of(text, &[BLOG]), named, "{text}");
        }
    }

    #[test]
    fn a_word_in_another_form_is_shared_and_a_filler_is_not() {
        let was = "It prints on one sheet.";
        for text in ["keep the printing", "the sheets", "Printed?"] {
            assert!(shares_a_word(text, was), "{text}");
        }
        for text in ["keep it on", "the one", "the footer", ""] {
            assert!(!shares_a_word(text, was), "{text}");
        }
    }

    #[test]
    fn a_correction_can_begin_with_a_no() {
        let mut choice = Choice {
            chosen: SHOP,
            others: &[],
            over: &[],
            leaves: Some(BLOG),
            approvals: &["approved".to_string(), "yes".to_string()],
        };
        let text = "No, I meant the other one.";
        assert_eq!(why_unsure(text, &choice), None);
        for text in [
            "No, not the articles, I meant the tickets.",
            "Not blog, the tickets.",
            "Not the blog, the other one.",
        ] {
            assert_eq!(why_unsure(text, &choice), None, "{text}");
        }
        // What speaks of the intent that is left, or says yes, is no correction.
        for (text, why) in [
            ("The article has a typo.", Unsure::Fits("blog".into())),
            ("The blog is slow.", Unsure::Names("blog".into())),
            ("Approved, go on.", Unsure::SaysYes("approved".into())),
        ] {
            assert_eq!(why_unsure(text, &choice), Some(why), "{text}");
        }
        // With a third one these words fit both.
        choice.others = &[SITE];
        assert_eq!(why_unsure(text, &choice), Some(Unsure::SaysNothing));
    }
}

//! What the human's words say of a rule: whether they set one, and whether they take one off. The engine does not
//! guess, so words that can be read two ways are a "no", and the caller gets the step that helps.

use crate::decisions::{first_hit, holds_name, name_places};
use crate::flowcmd::word::sentences_of;
use crate::strings::t;

/// A message of the human with the words quoted from it.
pub struct Said<'a> {
    pub message: &'a str,
    pub quote: &'a str,
    /// The question it answers, when it was picked in a question box; empty for a typed one. Whoever asks writes it, so
    /// it takes no rule off.
    pub question: &'a str,
    /// The policy's words of refusal.
    pub refusal: &'a [String],
    /// The policy's words of taking off.
    pub removal: &'a [String],
}

/// The words of taking off, by the side of the name they stand on.
struct Removal {
    before: Vec<String>,
    after: Vec<String>,
}

impl Removal {
    /// "drop ..." stands before the name, "... off" after it, and a word with no dots on either side.
    fn of(words: &[String]) -> Removal {
        let bare = |w: &str| plain(w).split_whitespace().collect::<Vec<_>>().join(" ");
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for word in words.iter().map(|w| w.trim().replace('\u{2026}', "...")) {
            let (start, end) = (word.strip_prefix("..."), word.strip_suffix("..."));
            if start.is_none() {
                before.push(bare(end.unwrap_or(&word)));
            }
            if end.is_none() {
                after.push(bare(start.unwrap_or(&word)));
            }
        }
        before.retain(|w| !w.is_empty());
        after.retain(|w| !w.is_empty());
        Removal { before, after }
    }
}

/// The rule that is taken off.
#[derive(Clone, Copy)]
pub struct Rule<'a> {
    pub name: &'a str,
    /// The name of a duty is a plain word, so it counts only beside the word duty or rule.
    pub is_duty: bool,
}

/// Why the words do not do it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    /// They do not name the rule.
    Unnamed,
    /// They name it, and hold no word of taking off.
    NoOff,
    /// They hold a word that can mean no, or that the rule stays.
    Doubt,
    /// The message holds a question.
    Asks,
    /// They take off another rule too.
    Other,
    /// They are a part of a sentence.
    Part,
    /// The message says more than that the thing goes.
    More,
}

fn list(key: &str) -> Vec<String> {
    let all = t(&format!("around.setters.{key}"), &[]);
    all.split('|').map(str::to_string).collect()
}

fn plain(text: &str) -> String {
    text.replace('\u{2019}', "'").to_lowercase()
}

/// What stands in a text for the name of the rule. A name may hold a dot or a word that is on a list, as `no-secrets`
/// does, and it says nothing by that.
const NAME: &str = "thisruleitself";

impl Rule<'_> {
    /// The text with `NAME` for each name of the rule. The name of a duty counts only beside the word duty or rule.
    fn marked(&self, text: &str) -> String {
        let text: Vec<char> = plain(text).chars().collect();
        let kinds = list("kinds");
        let between = |c: &&char| {
            c.is_whitespace() || "\"'`\u{201c}\u{201d}\u{201e}\u{ab}\u{bb}".contains(**c)
        };
        let in_word = |c: &&char| c.is_alphanumeric() || **c == '\'';
        let mut out = String::new();
        let mut done = 0;
        for (from, to) in name_places(&text, &plain(self.name)) {
            let left: Vec<char> = {
                let back = text[done..from].iter().rev().skip_while(between);
                back.take_while(in_word).copied().collect()
            };
            let left: String = left.into_iter().rev().collect();
            let right = text[to..].iter().skip_while(between);
            let right: String = right.take_while(in_word).collect();
            let is_beside = kinds.iter().any(|k| *k == left || *k == right);
            if from < done || (self.is_duty && !is_beside) {
                continue;
            }
            out.extend(&text[done..from]);
            out.push_str(NAME);
            done = to;
        }
        out.extend(&text[done..]);
        out
    }
}

/// Where a sentence names a rule: the words from `from` up to `to`, and the names in them. Rules that a word joins
/// are one such place.
struct Place {
    from: usize,
    to: usize,
    names: Vec<String>,
}

/// The words of a sentence, and each sign that parts it as a word of its own.
fn words_of(sentence: &str) -> Vec<String> {
    let mut text = String::new();
    for c in plain(sentence).chars() {
        match c {
            ',' | ';' | ':' | '.' | '!' | '?' | '(' | ')' | '\u{2013}' | '\u{2014}' => {
                text.extend([' ', c, ' ']);
            }
            '"' | '`' | '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{ab}' | '\u{bb}' => {
                text.push(' ')
            }
            _ => text.push(c),
        }
    }
    let words = text.split_whitespace().map(|w| w.trim_matches('\''));
    words
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn is_word(w: &str) -> bool {
    w.starts_with(char::is_alphanumeric)
}

/// Whether a word is the id of an entry of the hook table.
fn is_id(w: &str) -> bool {
    let digits = w.strip_prefix("h-").unwrap_or("");
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// Whether one of the phrases ends right before the word at `at`, or starts with it.
fn phrase_beside(words: &[String], phrases: &[String], at: usize, before: bool) -> bool {
    phrases.iter().any(|p| {
        let p: Vec<&str> = p.split(' ').collect();
        let part = match before {
            true => at.checked_sub(p.len()).map(|from| &words[from..at]),
            false => words.get(at..at + p.len()),
        };
        part.is_some_and(|part| part.iter().eq(p.iter()))
    })
}

/// Every place where a marked sentence names a rule.
fn places(words: &[String], removal: &Removal) -> Vec<Place> {
    let (kinds, articles) = (list("kinds"), list("articles"));
    let is_in = |all: &[String], i: usize| words.get(i).is_some_and(|w| all.contains(w));
    let is_kind = |i: usize| is_in(&kinds, i);
    let is_name = |i: usize| words.get(i).is_some_and(|w| w == NAME || is_id(w));
    let mut out: Vec<Place> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let (mut from, mut to) = (i, i + 1);
        let names = if is_name(i) {
            from -= usize::from(i > 0 && is_kind(i - 1));
            to += usize::from(is_kind(to));
            vec![words[i].clone()]
        } else if is_kind(i) && !is_name(i + 1) {
            // The name of another duty stands on one side of the word. A word of taking off there is none.
            let left = i.checked_sub(1).filter(|l| {
                is_word(&words[*l])
                    && !is_in(&articles, *l)
                    && !phrase_beside(words, &removal.before, i, true)
            });
            let right = Some(to).filter(|r| {
                words.get(*r).is_some_and(|w| is_word(w))
                    && !phrase_beside(words, &removal.after, *r, false)
            });
            from = left.unwrap_or(from);
            to = right.map_or(to, |r| r + 1);
            let sides = left.into_iter().chain(right);
            sides.map(|at| words[at].clone()).collect()
        } else {
            Vec::new()
        };
        if names.is_empty() {
            i += 1;
            continue;
        }
        from -= usize::from(from > 0 && is_in(&articles, from - 1));
        i = to;
        out.push(Place { from, to, names });
    }
    joined(words, out)
}

/// Whether a marked sentence holds a word of taking off right beside this rule, and right beside another one.
fn beside(sentence: &str, removal: &Removal) -> (bool, bool) {
    let words = words_of(sentence);
    let (mut own, mut other) = (false, false);
    for place in places(&words, removal) {
        if phrase_beside(&words, &removal.before, place.from, true)
            || phrase_beside(&words, &removal.after, place.to, false)
        {
            own |= place.names.iter().any(|n| n == NAME);
            other |= place.names.iter().any(|n| n != NAME);
        }
    }
    (own, other)
}

/// The places with those made one that a joining word stands between: "H-1 and H-2". After a comma alone something
/// new may start: "Drop H-1, H-2 is fine".
fn joined(words: &[String], places: Vec<Place>) -> Vec<Place> {
    let joins = list("joins");
    let mut out: Vec<Place> = Vec::new();
    for place in places {
        let is_joined = |last: &Place| {
            let between = &words[last.to.min(place.from)..place.from];
            match between {
                [join] => joins.contains(join),
                [comma, join] => comma == "," && joins.contains(join),
                _ => false,
            }
        };
        match out.last_mut().filter(|last| is_joined(last)) {
            Some(last) => {
                last.to = place.to;
                last.names.extend(place.names);
            }
            None => out.push(place),
        }
    }
    out
}

/// Whether a newer message stands against older words that take the rule off: it names the rule, itself or in the question
/// that it answers, and would not take it off by itself. The bare name of a duty is enough: in doubt the rule stays.
pub fn stops(newer: &Said, rule: &Rule) -> bool {
    let is_named = [newer.message, newer.question]
        .iter()
        .any(|text| holds_name(text, rule.name));
    is_named && take_off(newer, rule).is_err()
}

/// Whether the words take the rule off: a sentence that is quoted holds a word of taking off right beside its name. The
/// whole message is read, whatever is quoted: it asks nothing, takes no other rule off, and holds no word that can speak
/// against it.
pub fn take_off(said: &Said, rule: &Rule) -> Result<(), No> {
    // The sentences are found in the text as it was written, because the quote may hold a part of the name.
    let touched = sentences_of(said.message, said.quote);
    let touched: Vec<String> = touched.into_iter().map(|s| rule.marked(s)).collect();
    if !touched.iter().any(|s| s.contains(NAME)) {
        return Err(No::Unnamed);
    }
    if said.message.contains(['?', '\u{ff1f}']) {
        return Err(No::Asks);
    }
    let message = rule.marked(said.message);
    let all = sentences_of(&message, &message);
    let against = [said.refusal.to_vec(), list("stays"), list("limits")].concat();
    if first_hit(&message, &against).is_some() {
        return Err(No::Doubt);
    }
    let removal = Removal::of(said.removal);
    if !touched.iter().any(|s| beside(s, &removal).0) {
        return Err(No::NoOff);
    }
    // A word that the project took out of its list may not hide that the message takes another rule off.
    let every = [said.removal, &crate::policy::default_removal()].concat();
    let every = Removal::of(&every);
    if all.iter().any(|s| beside(s, &every).1) {
        return Err(No::Other);
    }
    Ok(())
}

/// Whether the words let a file go: a sentence that is quoted holds its name and one phrase of taking off beside it, and
/// nothing else. Every other sentence of the message says the same of another file, or is a short yes or a thank you. What
/// is let go is lost, so no other word is read past.
pub fn let_go(said: &Said, rule: &Rule) -> Result<(), No> {
    take_off(said, rule)?;
    let removal = Removal::of(said.removal);
    let phrase = |words: &[String], all: &[String]| all.contains(&words.join(" "));
    // Any other sign, such as a thumb that points down or the mark of a quoted line, can turn the words around.
    let only_words = |text: &str| -> Option<Vec<String>> {
        let mut words = words_of(text);
        words.retain(|w| ![".", ",", "!"].contains(&w.as_str()));
        words.iter().all(|w| is_word(w)).then_some(words)
    };
    let is_plain = |marked: &str| {
        let words = only_words(marked).unwrap_or_default();
        match (words.first(), words.last()) {
            (Some(first), _) if first == NAME => phrase(&words[1..], &removal.after),
            (_, Some(last)) if last == NAME => phrase(&words[..words.len() - 1], &removal.before),
            _ => false,
        }
    };
    let touched = sentences_of(said.message, said.quote);
    let says_it = touched.iter().any(|s| is_plain(&rule.marked(s)));
    // The name of another file holds a slash, as this one does.
    let of_any = |sentence: &str| {
        let of_a_path = |c: char| c.is_alphanumeric() || "/-_.!,\"'`".contains(c);
        let is_path = |w: &str| w.contains('/') && w.chars().all(of_a_path);
        let words = sentence.split_whitespace().map(|w| match is_path(w) {
            true => NAME,
            false => w,
        });
        words.collect::<Vec<_>>().join(" ")
    };
    let polite = list("polite");
    let is_harmless = |sentence: &str| {
        let Some(words) = only_words(&of_any(sentence)) else {
            return false;
        };
        words.is_empty() || polite.contains(&words.join(" ")) || is_plain(&of_any(sentence))
    };
    let all = sentences_of(said.message, said.message);
    match says_it && all.iter().all(|s| is_harmless(s)) {
        true => Ok(()),
        false => Err(No::More),
    }
}

/// Whether the words set a rule. "Never push" is the wish itself, so no word is held against a typed message: it has
/// to be a whole sentence, and the lead is told of it. An answer in a box refuses by its own words.
pub fn set(said: &Said) -> Result<(), No> {
    let ends = |c: char| c.is_whitespace() || ".!?".contains(c);
    let touched = sentences_of(said.message, said.quote);
    if !said.question.is_empty() {
        let refuses = touched.iter().any(|s| first_hit(s, said.refusal).is_some());
        return if refuses { Err(No::Doubt) } else { Ok(()) };
    }
    let quote = said.quote.trim_matches(ends);
    let first = touched.first().map(|s| s.trim_matches(ends));
    let last = touched.last().map(|s| s.trim_matches(ends));
    let whole =
        first.is_some_and(|s| quote.starts_with(s)) && last.is_some_and(|s| quote.ends_with(s));
    if whole {
        Ok(())
    } else {
        Err(No::Part)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal() -> Vec<String> {
        crate::policy::HumanPol::default().refusal_words
    }

    fn removal() -> Vec<String> {
        crate::policy::HumanPol::default().removal_words
    }

    /// What the whole message, quoted, does to a rule.
    fn off(message: &str, question: &str, name: &str, is_duty: bool) -> Result<(), No> {
        let refusal = refusal();
        let said = Said {
            message,
            quote: message,
            question,
            refusal: &refusal,
            removal: &removal(),
        };
        take_off(&said, &Rule { name, is_duty })
    }

    #[test]
    fn a_sentence_takes_off_the_rule_it_names_with_a_word_of_taking_off() {
        for yes in [
            "Take H-1 off.",
            "Fine, H-1 can go.",
            "Please remove H-1 now.",
            "Drop H-1!",
            "The parser is done. Lift H-1.",
            "Take off the rule H-1.",
            "Drop H-1, H-2 is fine.",
            "H-1 can go now, please.",
            "Drop H-1 for now.",
            // What follows the word is not read.
            "Drop H-1 and go on.",
            "H-1 off, please.",
            "The review is done. Drop H-1.",
            "The rule H-1 can go, it was for the old parser.",
            "H-1 can be removed.",
            "The parser is done so drop H-1.",
        ] {
            assert_eq!(off(yes, "", "H-1", false), Ok(()), "{yes}");
        }
        for (no, why) in [
            ("H-1 is a good rule.", No::NoOff),
            ("Looks good so far, go on.", No::Unnamed),
            ("Take H-10 off.", No::Unnamed),
            ("Take the rule off.", No::Unnamed),
            ("Do not take H-1 off.", No::Doubt),
            ("Don't drop H-1.", No::Doubt),
            ("Keep H-1, drop the other.", No::Doubt),
            ("H-1 stays.", No::Doubt),
            // "Not needed" holds a word of refusal, and the engine does not tell the one from the other.
            ("H-1 is no longer needed.", No::Doubt),
            ("We don\u{2019}t need H-1 any more.", No::Doubt),
            ("There is no need for H-1 now.", No::Doubt),
            ("I don't need H-1 to be removed.", No::Doubt),
            ("There is no need for H-1 to go.", No::Doubt),
            ("There is no need to drop H-1.", No::Doubt),
            ("You don't need to drop H-1.", No::Doubt),
            ("We do not need to take H-1 off.", No::Doubt),
            ("I don't need H-1 off.", No::Doubt),
            ("I don't need H-1 removed.", No::Doubt),
            // The word of taking off is about something else.
            ("Take H-2 off, H-1 is fine.", No::NoOff),
            ("H-1 blocks you, so skip src for now.", No::NoOff),
            ("H-1 blocks you so skip src for now.", No::NoOff),
            ("Remove the old parser, H-1 covers it.", No::NoOff),
            ("Remove the old parser because H-1 covers it.", No::NoOff),
            ("Drop the file that H-1 guards.", No::NoOff),
            // It tells what happened, or takes only a part off, or later.
            ("The worker dropped H-1 by mistake.", No::Doubt),
            ("The worker dropped H-1.", No::NoOff),
            ("I want H-1 back, it was removed.", No::Doubt),
            ("Lift H-1 for the parser only.", No::Doubt),
            ("Drop H-1 once the tests pass.", No::Doubt),
            (
                "I\u{2019}m asking you to wait before you drop H-1.",
                No::Doubt,
            ),
            // A question, in the sentence that names the rule or in another one.
            ("Can we drop H-1? Tell me what you think.", No::Asks),
            ("Drop H-1. Or what do you think?", No::Asks),
            // A word about the rule that takes nothing off.
            ("You don't need to change H-1.", No::Doubt),
            ("There is no need to touch H-1.", No::Doubt),
            ("H-1 puts src off limits.", No::NoOff),
            ("With H-1 in place you can go on.", No::NoOff),
            ("Hands off H-1.", No::NoOff),
            ("Ask me before you remove H-1.", No::Doubt),
            ("You cannot drop H-1.", No::Doubt),
            ("Nobody may remove H-1.", No::Doubt),
            ("Tell me whether to drop H-1.", No::Doubt),
            // Other languages speak against it from the start, and take a rule off once the policy has their words.
            ("H-1 \u{43d}\u{435} \u{43f}\u{43e}\u{442}\u{440}\u{456}\u{431}\u{43d}\u{43e} \u{432}\u{438}\u{434}\u{430}\u{43b}\u{44f}\u{442}\u{438}.", No::Doubt),
            ("Regel H-1 aufheben.", No::NoOff),
            ("Drop H-1. \u{41d}\u{456}, \u{43f}\u{43e}\u{447}\u{435}\u{43a}\u{430}\u{439}.", No::Doubt),
            ("Drop H-1. Nein, H-1 bleibt.", No::Doubt),
            // More than one rule goes.
            ("Take H-1 and H-2 off.", No::Other),
            ("Drop H-1, and H-2.", No::Other),
            ("Take H-3, H-2 and H-1 off.", No::Other),
            ("Drop H-1 or H-2.", No::Other),
            ("Drop H-1. Drop H-2 too.", No::Other),
            ("Drop H-1 and the duty tests.", No::Other),
            ("Drop H-1. The review duty can go.", No::Other),
            ("Take H-1 off. No, wait.", No::Doubt),
            ("Take H-1 off. H-1 stays after all.", No::Doubt),
        ] {
            assert_eq!(off(no, "", "H-1", false), Err(why), "{no}");
        }
    }

    #[test]
    fn a_duty_is_named_only_beside_the_word_duty_or_rule() {
        for (name, yes) in [
            ("review", "Take the duty review off."),
            ("review", "Drop the `review` duty."),
            ("tests", "The rule \"tests\" can go."),
            ("tests", "The tests pass now. Remove the duty tests."),
            // A name with a sign in it, or with a word that speaks against taking off.
            ("unit.tests", "Take the duty unit.tests off."),
            ("no-secrets", "Drop the duty `no-secrets`, please."),
            ("fix-log", "The fix-log duty can go."),
            ("keep-docs", "The duty keep-docs can be removed."),
        ] {
            let refusal = refusal();
            let quote = sentences_of(yes, yes).pop().unwrap();
            let said = Said {
                message: yes,
                quote,
                question: "",
                refusal: &refusal,
                removal: &removal(),
            };
            let rule = Rule {
                name,
                is_duty: true,
            };
            assert_eq!(take_off(&said, &rule), Ok(()), "{yes}");
        }
        for (name, no, why) in [
            ("review", "The review looks good, go on.", No::Unnamed),
            (
                "tests",
                "Run the tests and tell me the result.",
                No::Unnamed,
            ),
            ("tests", "Remove the tests of the old parser.", No::Unnamed),
            ("tests", "Remove the duty unit.tests.", No::Unnamed),
            (
                "tests",
                "The tests do not pass yet. Remove the duty tests.",
                No::Doubt,
            ),
            ("no-secrets", "Do not drop the duty no-secrets.", No::Doubt),
            (
                "keep-docs",
                "Drop the duty keep-docs. No, keep it.",
                No::Doubt,
            ),
            ("review", "The duty review is a good one.", No::NoOff),
            (
                "tests",
                "Remove the old file, the duty tests covers it.",
                No::NoOff,
            ),
            (
                "review",
                "Drop the duty review. Hm, keep the review.",
                No::Doubt,
            ),
        ] {
            assert_eq!(off(no, "", name, true), Err(why), "{no}");
        }
    }

    #[test]
    fn a_project_adds_the_words_of_its_own_language() {
        let refusal = refusal();
        let off = |message: &str, added: &[&str]| {
            let mut removal = removal();
            removal.extend(added.iter().map(|w| w.to_string()));
            let said = Said {
                message,
                quote: message,
                question: "",
                refusal: &refusal,
                removal: &removal,
            };
            let rule = Rule {
                name: "H-1",
                is_duty: false,
            };
            take_off(&said, &rule)
        };
        for (message, word) in [
            ("Entferne die Regel H-1.", "entferne ..."),
            ("Bitte H-1 entfernen.", "... entfernen"),
            ("Прибери H-1.", "Прибери"),
            ("H-1 прибери.", "Прибери"),
        ] {
            assert_eq!(off(message, &[]), Err(No::NoOff), "{message}");
            assert_eq!(off(message, &[word]), Ok(()), "{message}");
        }
        assert_eq!(off("Entfernen H-1.", &["... entfernen"]), Err(No::NoOff));
        assert_eq!(off("Не прибери H-1.", &["прибери"]), Err(No::Doubt));
        assert_eq!(off("Take H-1.", &["...", " "]), Err(No::NoOff));
    }

    #[test]
    fn the_whole_message_is_read_whatever_is_quoted() {
        let refusal = refusal();
        for (message, quote, question) in [
            ("Drop H-1. No, leave it.", "Drop H-1", ""),
            ("There is no need to drop H-1.", "drop H-1", ""),
            ("You don't need to drop H-1.", "drop H-1", ""),
            ("We do not need to take H-1 off.", "take H-1 off", ""),
            (
                "Drop H-1. But only when the tests are green.",
                "Drop H-1",
                "",
            ),
            (
                "Never do these:\n- Push to main.\n- Drop H-1",
                "Drop H-1",
                "",
            ),
            ("Drop H-1\nWait, I have to look first.", "Drop H-1", ""),
            (
                "Drop H-1\nonly for the parser",
                "Drop H-1",
                "Which rule may go?",
            ),
        ] {
            let said = Said {
                message,
                quote,
                question,
                refusal: &refusal,
                removal: &removal(),
            };
            let rule = Rule {
                name: "H-1",
                is_duty: false,
            };
            assert_eq!(take_off(&said, &rule), Err(No::Doubt), "{message}");
        }
    }

    #[test]
    fn a_newer_message_about_the_rule_stops_older_words_unless_it_takes_the_rule_off_itself() {
        let refusal = refusal();
        for (name, question, message, is) in [
            ("H-1", "", "There is no need to drop H-1.", true),
            ("H-1", "", "About H-1 again. Do not drop it yet.", true),
            ("H-1", "", "Drop H-1. No, wait.", true),
            ("H-1", "", "I looked at H-1.\nLeave it.", true),
            ("H-1", "", "Drop H-1?", true),
            ("H-1", "", "Drop H-1 only when the tests pass.", true),
            ("H-1", "", "H-1 is a good rule.", true),
            ("H-1", "Take H-1 off?", "No", true),
            ("H-1", "Should H-1 stay?", "Yes", true),
            // An answer that does not name the rule takes nothing off, so it does not repeat the older words.
            ("H-1", "Take H-1 off?", "Yes", true),
            ("review", "", "Don't drop the review yet.", true),
            ("review", "", "Keep the review.", true),
            ("review", "", "The review looks good.", true),
            ("review", "Drop the review?", "No", true),
            // It takes the rule off itself, or is about something else.
            ("H-1", "", "Drop H-1.", false),
            ("H-1", "Which rule may go?", "Take H-1 off", false),
            ("H-1", "", "Do not push yet.", false),
            ("H-1", "Take H-2 off?", "No", false),
            ("H-1", "", "H-10 stays.", false),
            ("review", "", "Drop the duty review.", false),
        ] {
            let said = Said {
                message,
                quote: message,
                question,
                refusal: &refusal,
                removal: &removal(),
            };
            let rule = Rule {
                name,
                is_duty: name == "review",
            };
            assert_eq!(stops(&said, &rule), is, "{question} {message}");
        }
    }

    #[test]
    fn one_message_takes_one_duty_off() {
        for no in [
            "Drop the duty review and the duty tests.",
            "Drop the duty review. The tests duty can go.",
            "Drop the duty review and H-1.",
        ] {
            assert_eq!(off(no, "", "review", true), Err(No::Other), "{no}");
        }
        // A sentence that only speaks of another rule is in nobody's way.
        for yes in [
            "Drop the duty review, H-1 is fine.",
            "Drop the duty review. The duty tests is a good one.",
            "The duty review can go. That rule is old.",
        ] {
            assert_eq!(off(yes, "", "review", true), Ok(()), "{yes}");
        }
    }

    #[test]
    fn a_picked_answer_takes_off_only_the_rule_that_it_names_itself() {
        for (question, answer, is) in [
            ("Which rule may go?", "Take H-1 off", Ok(())),
            ("Drop H-1 or H-2?", "Drop H-1", Ok(())),
            ("Take H-1 off?", "Yes", Err(No::Unnamed)),
            ("Take H-1 off?", "No", Err(No::Unnamed)),
            ("Take H-1 off?", "Let the lead decide", Err(No::Unnamed)),
            ("Drop H-1 or H-2?", "H-2", Err(No::Unnamed)),
            ("Drop H-1 or H-2?", "Drop H-2", Err(No::Unnamed)),
            ("Drop H-1 or H-2?", "H-1", Err(No::NoOff)),
            ("Which rule may go?", "Drop H-1 and H-2", Err(No::Other)),
            ("What about H-1?", "H-1 stays", Err(No::Doubt)),
        ] {
            assert_eq!(
                off(answer, question, "H-1", false),
                is,
                "{question} {answer}"
            );
        }
        for (question, answer, is) in [
            ("Which duty?", "Drop the duty review", Ok(())),
            ("Drop the duty review?", "Yes", Err(No::Unnamed)),
            ("Remove the old review?", "Yes", Err(No::Unnamed)),
        ] {
            assert_eq!(off(answer, question, "review", true), is, "{question}");
        }
    }

    #[test]
    fn a_rule_is_set_by_a_whole_sentence_whatever_words_it_holds() {
        let refusal = refusal();
        let set_by = |message: &str, quote: &str, question: &str| {
            set(&Said {
                message,
                quote,
                question,
                refusal: &refusal,
                removal: &removal(),
            })
        };
        for whole in [
            "Don't let anyone push to main.",
            "Workers must not push.",
            "Never push without my ok.",
        ] {
            assert_eq!(set_by(whole, whole, ""), Ok(()));
            let message = format!("Good. {whole} Go on.");
            assert_eq!(set_by(&message, whole.trim_end_matches('.'), ""), Ok(()));
        }
        let message = "Please do not stop the pushes.";
        assert_eq!(set_by(message, "stop the pushes", ""), Err(No::Part));
        assert_eq!(set_by("Yes", "Yes", "Stop every push?"), Ok(()));
        assert_eq!(set_by("No", "No", "Stop every push?"), Err(No::Doubt));
    }
}

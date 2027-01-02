//! Whether an answer of the human lets a security finding wait. "No." says the opposite after "May S-1 wait?" and after
//! "Shall I fix S-1 now?", so the question is read before the answer.
//!
//! The reading knows words and their places, no grammar. Words that say it themselves, "it can wait" or "fix it", count
//! whatever was asked. A bare no lets nothing wait, and a bare yes does not where the question was about the fix. What the
//! reading does not know it says so of, and the caller decides. The words stand in the strings under `security.words`.

use super::clauses::{phrases, split_at};
use super::decide::{first_hit, without, Words};
use super::meaning::shares_a_word;

/// The finding that the words are about.
#[derive(Clone, Copy)]
pub(crate) struct Finding<'a> {
    pub id: &'a str,
    pub saw: &'a str,
}

/// What the human's words say of the finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Says {
    /// It may wait.
    Waits,
    /// It may not: it is to be fixed, or the question whether it may wait got a no.
    Not,
    /// A yes or a no that says neither.
    Unclear,
    /// Nothing that the reading knows.
    Unread,
}

/// What the session asked before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Wait,
    Fix,
    Either,
    Unknown,
}

/// What a clause is about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Topic {
    Own,
    Other,
    /// "It", or nothing that is named.
    Open,
}

/// What the clauses of an answer hold.
#[derive(Default)]
struct Held {
    /// The last clause that says itself whether the finding waits.
    plain: Option<bool>,
    /// "Fix it" behind words on something else.
    other_fix: bool,
    /// "Fix it before the release": not now, and not never.
    dated_fix: bool,
    no: bool,
    yes: bool,
    later: bool,
    not_now: bool,
}

struct Lists {
    waits: Vec<String>,
    calm: Vec<String>,
    never: Vec<String>,
    fixes: Vec<String>,
    fixed: Vec<String>,
    urgent: Vec<String>,
    now: Vec<String>,
    not_now: Vec<String>,
    later: Vec<String>,
    dates: Vec<String>,
    noes: Noes,
    yes: Vec<String>,
    turns: Vec<String>,
    breaks: Vec<String>,
    past: Vec<String>,
    behind_no: Vec<String>,
    pronouns: Vec<String>,
    articles: Vec<String>,
    names: Vec<String>,
}

/// The words of a text in small letters. An id such as `S-1` stays one word.
fn words_of(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('\u{2019}', "'");
    // A thumb down or a cross is a word too, and stands in the list of noes.
    let is_sign = |c| ['\u{1f44e}', '\u{274c}', '\u{1f6ab}', '\u{26d4}'].contains(&c);
    let words = text.split(|c: char| !c.is_alphanumeric() && !"'-".contains(c) && !is_sign(c));
    let words = words.map(|w| w.trim_matches(['\'', '-']));
    words
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Where a phrase of the list begins in these words, for each place.
fn places(words: &[String], list: &[String]) -> Vec<usize> {
    let stands = |at: usize| {
        list.iter().any(|phrase| {
            let mut words = words[at..].iter();
            phrase
                .split(' ')
                .all(|p| words.next().is_some_and(|w| w == p))
        })
    };
    (0..words.len()).filter(|at| stands(*at)).collect()
}

fn holds(words: &[String], list: &[String]) -> bool {
    !places(words, list).is_empty()
}

/// The noes, for a clause that is nothing but one.
struct Noes {
    /// "No", "never": one or several of them in a row.
    single: Vec<String>,
    /// "Don't", "under no circumstances".
    whole: Vec<String>,
    leads: Vec<String>,
    polite: Vec<String>,
}

impl Noes {
    fn new() -> Noes {
        Noes {
            single: phrases("security.words.noes"),
            whole: phrases("security.words.whole_noes"),
            leads: phrases("security.words.leads"),
            polite: phrases("security.words.polite"),
        }
    }

    /// The words of a clause without what leads into it: "Hmm, well no".
    fn led<'w>(&self, words: &'w [String]) -> &'w [String] {
        let start = words.iter().position(|w| !self.leads.contains(w));
        &words[start.unwrap_or(words.len())..]
    }

    fn is_no(&self, words: &[String]) -> bool {
        let words = self.led(words);
        let end = words.iter().rposition(|w| !self.polite.contains(w));
        let words = &words[..end.map_or(0, |at| at + 1)];
        let is_single = !words.is_empty() && words.iter().all(|w| self.single.contains(w));
        is_single || self.whole.contains(&words.join(" "))
    }

    /// Whether a clause says nothing by itself: "thanks", "hmm".
    fn is_empty(&self, words: &[String]) -> bool {
        let words = self.led(words);
        words.is_empty() || self.polite.contains(&words.join(" "))
    }
}

/// Whether a text is nothing but a no: "No.", "No, thanks.", "Not now." Such a message gives leave to nothing, whatever it is
/// quoted for.
pub(crate) fn is_only_no(message: &str) -> bool {
    let noes = Noes::new();
    let not_now = phrases("security.words.not_now");
    let clauses = split_at(message, ".!?,;:").into_iter();
    let clauses = clauses.map(|(_, c)| words_of(c));
    let clauses: Vec<Vec<String>> = clauses.filter(|c| !noes.is_empty(c)).collect();
    let is_no = |c: &Vec<String>| noes.is_no(c) || not_now.contains(&noes.led(c).join(" "));
    !message.contains('?') && !clauses.is_empty() && clauses.iter().all(is_no)
}

impl Lists {
    fn new() -> Lists {
        Lists {
            waits: phrases("security.words.waits"),
            calm: phrases("security.words.calm"),
            never: phrases("security.words.never"),
            fixes: phrases("security.words.fixes"),
            fixed: phrases("security.words.fixed"),
            urgent: phrases("security.words.urgent"),
            now: phrases("security.words.now"),
            not_now: phrases("security.words.not_now"),
            later: phrases("security.words.later"),
            dates: phrases("security.words.dates"),
            noes: Noes::new(),
            yes: phrases("security.words.yes"),
            turns: phrases("security.words.turns"),
            breaks: phrases("security.words.breaks"),
            past: phrases("security.words.past"),
            behind_no: phrases("security.words.behind_no"),
            pronouns: phrases("security.words.pronouns"),
            articles: phrases("security.words.articles"),
            names: phrases("security.finding_words"),
        }
    }

    /// Whether a word right before this place turns it around: "do not leave it", "no need to fix it".
    fn is_turned(&self, words: &[String], at: usize) -> bool {
        let before = words[..at].iter().rev().take(5);
        let mut before = before.take_while(|w| !self.breaks.contains(w));
        before.any(|w| self.turns.contains(w) || w.ends_with("n't"))
    }

    fn names(&self, text: &str, finding: &Finding) -> bool {
        words_of(text).contains(&finding.id.to_lowercase())
            || shares_a_word(text, finding.saw)
            || first_hit(text, &self.names).is_some()
    }

    fn topic(&self, clause: &str, words: &[String], finding: &Finding) -> Topic {
        let id = finding.id.to_lowercase();
        // The ids of findings have one form.
        let is_other_id = |w: &String| {
            *w != id && w.len() == id.len() && w.starts_with("s-") && w[2..].bytes().all(is_hex)
        };
        if words.contains(&id) {
            return Topic::Own;
        }
        if words.iter().any(is_other_id) {
            return Topic::Other;
        }
        if self.names(clause, finding) {
            return Topic::Own;
        }
        let is_named = holds(words, &self.articles) && !holds(words, &self.pronouns);
        match is_named {
            true => Topic::Other,
            false => Topic::Open,
        }
    }

    /// Whether a clause orders the fix, or says that there is to be none.
    fn orders_fix(&self, words: &[String], is_own: bool) -> Option<bool> {
        let is_past = holds(words, &self.past);
        let orders = places(words, &self.fixes).into_iter().filter(|at| {
            let next = words[at + 1..].iter().take(3).cloned().collect::<Vec<_>>();
            let starts = |list| places(&next, list).contains(&0);
            is_own || next.is_empty() || starts(&self.pronouns) || starts(&self.now)
        });
        // "It is not fixed" tells how it stands, "it has to be fixed" orders it.
        let orders = orders.chain(places(words, &self.fixed));
        let at = orders.max().filter(|_| !is_past)?;
        Some(!self.is_turned(words, at))
    }

    /// What a clause says by itself: it waits, it does not, or nothing of it.
    fn says(&self, words: &[String], is_own: bool) -> Option<bool> {
        if holds(words, &self.never) {
            return Some(false);
        }
        if holds(words, &self.calm) {
            return Some(true);
        }
        let first = Some(words.len() - self.noes.led(words).len());
        // "Wait" alone holds the session back and says nothing of the finding, "wait with it" does.
        let is_call = |at: usize| {
            Some(at) == first
                && words[at] == "wait"
                && words.get(at + 1).is_none_or(|w| w != "with")
        };
        let mut waits = places(words, &self.waits).into_iter();
        if let Some(at) = waits.find(|at| !is_call(*at)) {
            return Some(!self.is_turned(words, at));
        }
        if let Some(is_ordered) = self.orders_fix(words, is_own) {
            let is_put_off = holds(words, &self.later) || holds(words, &self.dates);
            let is_dated = is_ordered && is_put_off && !holds(words, &self.now);
            return (!is_dated).then_some(!is_ordered);
        }
        let urgent = places(words, &self.urgent).into_iter().next();
        if let Some(at) = urgent {
            return Some(self.is_turned(words, at));
        }
        let of_now = self.now.iter().flat_map(|p| p.split(' '));
        let is_now = |w: &String| of_now.clone().any(|n| n == w) || self.pronouns.contains(w);
        let at_once = holds(words, &self.now) && words.iter().all(|w| is_now(w) || w == "do");
        at_once.then_some(false)
    }

    /// The words of a clause behind a no that leads it with no sign: "no leave it". "No need to wait" stays whole.
    fn behind_no<'w>(&self, words: &'w [String]) -> (bool, &'w [String]) {
        if self.noes.is_no(words) {
            return (true, &[]);
        }
        if self.noes.is_empty(words) {
            return (false, &[]);
        }
        let words = self.noes.led(words);
        let is_led = words.first().is_some_and(|w| self.noes.single.contains(w))
            && words.get(1).is_some_and(|w| self.behind_no.contains(w));
        match is_led {
            true => (true, &words[1..]),
            false => (false, words),
        }
    }

    /// The clauses of an answer. `quoted` tells of a sentence whether the command quotes it: a yes counts only there, and
    /// so does a no with more behind it, because another sentence can be about another thing.
    fn read(
        &self,
        message: &str,
        quoted: &dyn Fn(usize, usize) -> bool,
        finding: &Finding,
        approve: &[String],
    ) -> Held {
        let mut held = Held::default();
        let mut topic = Topic::Open;
        for (at, sentence) in split_at(message, ".!?") {
            let end = at + sentence.len();
            if message[end..].starts_with('?') {
                continue;
            }
            let is_quoted = quoted(at, end);
            let clauses: Vec<&str> = split_at(sentence, ",;:\u{2013}\u{2014}-")
                .into_iter()
                .map(|(_, c)| c)
                .collect();
            let whole = clauses
                .iter()
                .all(|c| self.behind_no(&words_of(c)).1.is_empty());
            for clause in clauses {
                let all = words_of(clause);
                let (is_no, words) = self.behind_no(&all);
                held.no |= is_no && (is_quoted || whole);
                let here = self.topic(clause, words, finding);
                // "The login is bad, fix it" speaks of the login.
                topic = match here {
                    Topic::Open => topic,
                    here => here,
                };
                let says = self.says(words, here == Topic::Own);
                match (topic, says) {
                    (Topic::Other, Some(false)) if here == Topic::Open => held.other_fix = true,
                    (Topic::Other, _) => {}
                    (_, Some(waits)) => held.plain = Some(waits),
                    (_, None) => {}
                }
                held.dated_fix |= topic != Topic::Other
                    && says.is_none()
                    && self.orders_fix(words, here == Topic::Own) == Some(true);
                let is_not_now = holds(words, &self.not_now);
                held.not_now |= is_not_now;
                held.later |= !is_not_now
                    && places(words, &self.later)
                        .into_iter()
                        .any(|at| !self.is_turned(words, at));
                // "Not ok" holds a word of a yes and is none.
                let has_turn = (0..=words.len()).any(|at| self.is_turned(words, at));
                let yes = places(words, &self.yes).into_iter();
                let is_yes = yes.into_iter().any(|at| !self.is_turned(words, at))
                    || (!has_turn && first_hit(clause, approve).is_some());
                held.yes |= is_quoted && is_yes;
            }
        }
        held
    }

    /// Which way a question is put.
    fn way_of(&self, sentence: &str) -> Asked {
        let words = words_of(sentence);
        // "Shouldn't we fix it?" asks about the fix all the same.
        let is_turned = |at: usize| at > 1 && self.is_turned(&words[1..], at - 1);
        let is_later = holds(&words, &self.later);
        let or = words.iter().position(|w| w == "or");
        let is_put_off = is_later && or.is_none() && !holds(&words, &self.now);
        let waits = places(&words, &self.waits).into_iter();
        let mut ways: Vec<(usize, bool)> = waits.map(|at| (at, !is_turned(at))).collect();
        ways.extend(places(&words, &self.calm).into_iter().map(|at| (at, true)));
        for list in [&self.fixes, &self.fixed, &self.urgent] {
            let all = places(&words, list).into_iter();
            ways.extend(all.map(|at| (at, is_turned(at) || is_put_off)));
        }
        ways.sort();
        let Some((first, waits)) = ways.first().copied() else {
            return Asked::Unknown;
        };
        let parts = |at: usize| or.is_some_and(|or| first < or && or < at);
        let other = ways.iter().any(|(at, other)| *other != waits && parts(*at));
        let later = places(&words, &self.later).into_iter().any(parts);
        match (waits, other || (!waits && later)) {
            (_, true) => Asked::Either,
            (true, false) => Asked::Wait,
            (false, false) => Asked::Fix,
        }
    }

    /// Which way the finding was asked about in what the session wrote: in a question that names it, else in one that
    /// says "it". Where no question does, a text that speaks only of the fix counts as one about the fix.
    fn asked(&self, text: &str, finding: &Finding) -> Asked {
        let id = finding.id.to_lowercase();
        let sentences = split_at(text, ".!?");
        let is_question = |(at, s): &&(usize, &str)| text[at + s.len()..].starts_with('?');
        let has_id = |s: &str| words_of(s).contains(&id);
        let says_it = |s: &str| holds(&words_of(s), &self.pronouns);
        let all = |is_it: &dyn Fn(&str) -> bool, questions: bool| {
            let of = sentences
                .iter()
                .filter(|s| !questions || is_question(s))
                .filter(|(_, s)| is_it(s));
            let ways = of.map(|(_, s)| self.way_of(s));
            let mut ways = ways.filter(|way| *way != Asked::Unknown);
            let first = ways.next().unwrap_or(Asked::Unknown);
            match ways.all(|way| way == first) {
                true => first,
                false => Asked::Either,
            }
        };
        let known = |way: &Asked| *way != Asked::Unknown;
        let in_question = Some(all(&has_id, true))
            .filter(known)
            .or_else(|| Some(all(&|s| self.names(s, finding), true)).filter(known))
            .or_else(|| Some(all(&says_it, true)).filter(known));
        let told = || all(&|s| has_id(s) || says_it(s), false);
        in_question
            .or_else(|| Some(told()).filter(|way| *way == Asked::Fix))
            .unwrap_or(Asked::Unknown)
    }
}

fn is_hex(c: u8) -> bool {
    c.is_ascii_hexdigit()
}

/// What a message says of a finding. `asked`: the question that it was picked for, or what the session wrote just before.
pub(crate) fn says(
    (message, quote): (&str, &str),
    asked: &str,
    finding: &Finding,
    human: &Words,
) -> Says {
    let lists = Lists::new();
    let harmless = [human.harmless.clone(), phrases("security.words.harmless")].concat();
    // A harmless phrase that is taken out moves the places, so the quoted words are looked up in the text without them.
    let text = without(message, &harmless);
    let quote = without(quote.trim(), &harmless);
    let from = text.find(&quote).unwrap_or(0);
    let to = from + quote.len();
    let quoted = |start: usize, end: usize| start < to && from < end;
    let held = lists.read(&text, &quoted, finding, &human.approve);
    if let Some(waits) = held.plain {
        return if waits { Says::Waits } else { Says::Not };
    }
    if held.other_fix {
        return Says::Unclear;
    }
    let later = held.later || held.not_now;
    match lists.asked(asked, finding) {
        Asked::Wait if held.no || held.not_now => Says::Not,
        Asked::Fix | Asked::Either if later => Says::Waits,
        Asked::Fix if held.yes && !held.no => Says::Not,
        Asked::Fix | Asked::Either if held.yes || held.no => Says::Unclear,
        Asked::Unknown if held.no => Says::Unclear,
        _ if later => Says::Waits,
        // "Yes, but fix it before the release." is a yes to waiting, and alone it sets nothing aside.
        _ if held.dated_fix && !held.yes => Says::Unclear,
        // What the lists do not know can be a no in other words: "That does not work for me."
        _ if !held.yes && first_hit(&text, &human.refuse).is_some() => Says::Unclear,
        _ => Says::Unread,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::HumanPol;

    const WAIT: &str = "May S-1a2b3c wait?";
    const FIX: &str = "Shall I fix S-1a2b3c now?";

    fn of(asked: &str, message: &str) -> Says {
        let finding = Finding {
            id: "S-1a2b3c",
            saw: "A token stands in the log.",
        };
        says(
            (message, message),
            asked,
            &finding,
            &HumanPol::default().words(),
        )
    }

    fn all(asked: &str, is: Says, messages: &[&str]) {
        for message in messages {
            assert_eq!(of(asked, message), is, "{asked} {message}");
        }
    }

    #[test]
    fn a_no_to_waiting_lets_nothing_wait() {
        let noes = [
            "No.",
            "no",
            "Nope",
            "No, thanks.",
            "no, fix it",
            "No, fix it now.",
            "No fix it",
            "Not now.",
            "No, later.",
            "No. Later.",
            "Nein.",
            "It can't wait.",
            "No, S-1a2b3c cannot wait.",
            "Please don't.",
            "It may not.",
            "Sorry, no.",
            "Do not leave it open.",
            "No, S-2a2b3c can wait.",
            "No, the footer can wait.",
            "Now.",
            "No, it has to be fixed first.",
            "No, fix it before the release.",
            "Do not go on until it is fixed.",
            "It has to be done now.",
            "No, wait.",
            "\u{41d}\u{435}\u{442}.",
            "Negative.",
            "Auf keinen Fall.",
            "\u{1f44e}",
            "I don't think so.",
            "I'd say no.",
            "I said no.",
            "Hell no.",
            "Not ok",
            "Under no circumstances.",
            "Hmm, no.",
            "No no no",
            "Stop.",
            "Don't do it.",
        ];
        for message in noes {
            let said = of(WAIT, message);
            assert!(said == Says::Not, "{message}: {said:?}");
        }
    }

    #[test]
    fn a_no_in_words_that_no_list_has_lets_nothing_wait() {
        for message in [
            "I would say that is a no from me.",
            "I am not OK with that.",
            "That does not work for me.",
            "I have doubts.",
            "I don't agree.",
            "Certainly not with a token in it.",
        ] {
            for asked in [WAIT, ""] {
                let said = of(asked, message);
                let is_no = matches!(said, Says::Not | Says::Unclear);
                assert!(is_no, "{asked} {message}: {said:?}");
            }
        }
    }

    #[test]
    fn plain_leave_to_wait_stays_leave() {
        let plain = [
            "Yes.",
            "Yes, later is fine.",
            "Sure.",
            "OK",
            "Later.",
            "It can wait.",
            "No problem.",
            "No objection.",
            "No problem, it can wait.",
            "I don't mind if it waits.",
            "Yes, do not fix it now.",
            "Yes, no need to fix it before the release.",
            "Fine, leave it. Do not build yet.",
            "Yes. Do not rename the button.",
            "No, do not rename the button. S-1a2b3c can wait.",
            "Fix the footer first, S-1a2b3c can wait.",
            "It is not urgent.",
            "After the release.",
            "Yes, it is only a test token.",
            "Leave it for now and fix it with the next job.",
            "Yes, wait with it.",
            "Yes, but fix it before the release.",
            "Yes, fix footer first.",
            "Don't worry, it can wait.",
            "Don't worry it can wait.",
            "Yes, go on without it.",
            "It does not have to be done now.",
        ];
        for message in plain {
            for asked in [WAIT, "", "S-1a2b3c: a token stands in the log."] {
                let said = of(asked, message);
                assert!(
                    matches!(said, Says::Waits | Says::Unread),
                    "{asked} {message}: {said:?}"
                );
            }
        }
    }

    #[test]
    fn a_question_about_the_fix_takes_an_order_to_wait_and_no_bare_answer() {
        all(
            FIX,
            Says::Waits,
            &[
                "No, set it aside.",
                "Later.",
                "Not now.",
                "No, later.",
                "No, not now.",
                "No, it can wait.",
                "No leave it for later",
                "Don't fix it.",
                "No, there is no need to fix it.",
                "Yes, but later.",
                "No, leave the token.",
                "No. Put it on the list.",
                "No, fix it later.",
                "No, go on without it.",
                "After the release.",
            ],
        );
        all(
            FIX,
            Says::Unclear,
            &[
                "No.",
                "No, thanks.",
                "Rather not.",
                "No, it is a test one.",
                "Fix it before the release.",
                "Wait.",
            ],
        );
        all(
            FIX,
            Says::Not,
            &[
                "Yes.",
                "Yes, please.",
                "Go ahead.",
                "Yes, fix it when the tests ran.",
                "Now.",
            ],
        );
        // The words that are only known where they stand alone are left to the caller.
        all(FIX, Says::Unread, &["It is a test token."]);
    }

    #[test]
    fn a_bare_no_is_none_whatever_was_asked() {
        for asked in [
            "",
            "S-1a2b3c: a token stands in the log.",
            "May S-1a2b3c wait, or shall I fix it now?",
        ] {
            all(asked, Says::Unclear, &["No.", "Nein"]);
        }
        all(
            "",
            Says::Not,
            &[
                "Fix it.",
                "S-1a2b3c must not wait.",
                "The token has to be fixed.",
                "Do not set it aside.",
            ],
        );
    }

    #[test]
    fn the_way_a_question_is_put_is_read_by_its_first_word_on_it() {
        let lists = Lists::new();
        for (question, way) in [
            ("May S-1 wait until I fixed the login", Asked::Wait),
            ("Can we release without fixing S-1", Asked::Wait),
            ("Can S-1 be fixed later", Asked::Wait),
            ("Shall I leave S-1 for later", Asked::Wait),
            ("Is it true that S-1 cannot wait", Asked::Fix),
            ("Shouldn't we fix S-1 now", Asked::Fix),
            ("Shall I fix S-1 now instead of later", Asked::Fix),
            (
                "Shall I fix S-1 first, or go on with the release",
                Asked::Fix,
            ),
            ("Shall I fix S-1 now or later", Asked::Either),
            ("May S-1 wait, or shall I fix it now", Asked::Either),
            ("What do you say to S-1", Asked::Unknown),
        ] {
            assert_eq!(lists.way_of(question), way, "{question}");
        }
        let finding = Finding {
            id: "S-1",
            saw: "A token stands in the log.",
        };
        for (text, way) in [
            ("Shall I fix S-2 now? May S-1 wait?", Asked::Wait),
            ("S-1 is open. Shall I fix it now?", Asked::Fix),
            ("S-1 is open. Shall I change the footer?", Asked::Unknown),
            ("I would fix S-1 now. OK?", Asked::Fix),
            (
                "S-1 needs a fix. I would leave it for later. OK?",
                Asked::Unknown,
            ),
        ] {
            assert_eq!(lists.asked(text, &finding), way, "{text}");
        }
    }

    #[test]
    fn it_is_what_was_named_last() {
        for message in [
            "The token can wait. The login is bad, fix it.",
            "The login is bad. Fix it. The token can wait.",
        ] {
            assert_eq!(of(WAIT, message), Says::Waits, "{message}");
        }
        assert_eq!(of(WAIT, "The release is on Friday, fix it."), Says::Unclear);
        assert_eq!(of(WAIT, "It can wait. No, fix it."), Says::Not);
    }

    #[test]
    fn only_a_message_that_is_all_no_is_one() {
        for no in [
            "No.",
            "no",
            "No, no.",
            "Nope!",
            "No, thanks.",
            "Not now.",
            "Please don\u{2019}t.",
            "No way",
            "Nein, danke.",
            "Hmm, no.",
            "Well, no.",
            "No no no",
            "Stop.",
            "Don't do it.",
            "\u{1f44e}",
            "\u{41d}\u{456}.",
            "Nay.",
            "\u{41d}\u{435} \u{437}\u{430}\u{440}\u{430}\u{437}.",
            "Negative.",
            "I'd say no.",
        ] {
            assert!(is_only_no(no), "{no}");
        }
        for other in [
            "",
            "Thanks.",
            "Well.",
            "Stop the build.",
            "No rush.",
            "Yes.",
            "No problem.",
            "No, redo it.",
            "No, the other one.",
            "No?",
            "Archive it.",
            "Nobody pushes.",
        ] {
            assert!(!is_only_no(other), "{other}");
        }
    }
}

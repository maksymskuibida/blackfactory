//! Whether a whole message gives leave to what a command does. This is the one place that says so: a message that refuses,
//! in whatever short form, gives leave to nothing and sets nothing aside.
//!
//! No list holds the noes of every language. What is in none is left to the other checks, because a plain yes that is refused
//! is the worse fault. The lists stand in the strings under `decisions.leave` and `security.words`.

use super::clauses::{phrases, split_at};

/// The words of a text in small letters. An id such as `S-1` stays one word.
pub(super) fn words_of(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('\u{2019}', "'");
    // A thumb down or a cross is a word too, and stands in the list of noes.
    let is_sign =
        |c: char| "\u{1f44e}\u{274c}\u{1f6ab}\u{26d4}\u{1f6d1}\u{270b}\u{1f645}".contains(c);
    let words = text.split(|c: char| !c.is_alphanumeric() && !"'-".contains(c) && !is_sign(c));
    let words = words.map(|w| w.trim_matches(['\'', '-']));
    words
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// A word with each letter that is drawn out written once: "nooo", "yesss".
fn drawn_in(word: &str) -> String {
    let mut out: Vec<char> = word.chars().collect();
    out.dedup();
    out.into_iter().collect()
}

/// The noes, for a clause that is nothing but one.
pub(super) struct Noes {
    /// "No", "never": one or several of them in a row.
    pub(super) single: Vec<String>,
    /// "Don't", "under no circumstances", "I disagree".
    whole: Vec<String>,
    leads: Vec<String>,
    polite: Vec<String>,
}

impl Noes {
    pub(super) fn new() -> Noes {
        let of = |own: &str, more: &str| [phrases(own), phrases(more)].concat();
        Noes {
            single: of("security.words.noes", "decisions.leave.noes"),
            whole: of("security.words.whole_noes", "decisions.leave.whole_noes"),
            leads: phrases("security.words.leads"),
            polite: of("security.words.polite", "decisions.leave.polite"),
        }
    }

    /// The words of a clause without what leads into it: "Hmm, well no".
    pub(super) fn led<'w>(&self, words: &'w [String]) -> &'w [String] {
        let start = words.iter().position(|w| !self.leads.contains(w));
        &words[start.unwrap_or(words.len())..]
    }

    /// The words of a clause without the thanks that end it.
    fn said<'w>(&self, words: &'w [String]) -> &'w [String] {
        let mut words = self.led(words);
        let ends = |words: &[String]| {
            let of = |p: &&String| {
                let p: Vec<&str> = p.split(' ').collect();
                words.len() >= p.len() && words[words.len() - p.len()..].iter().eq(p.iter())
            };
            self.polite.iter().find(of).map(|p| p.split(' ').count())
        };
        while let Some(end) = ends(words) {
            words = &words[..words.len() - end];
        }
        words
    }

    fn is_single(&self, word: &String) -> bool {
        self.single.contains(word) || self.single.contains(&drawn_in(word))
    }

    pub(super) fn is_no(&self, words: &[String]) -> bool {
        let words = self.said(words);
        let is_single = !words.is_empty() && words.iter().all(|w| self.is_single(w));
        is_single || self.whole.contains(&words.join(" "))
    }

    /// Whether a clause says nothing by itself: "thanks", "hmm".
    pub(super) fn is_empty(&self, words: &[String]) -> bool {
        self.said(words).is_empty()
    }
}

/// The clauses of a message that say something, for a message that asks nothing.
fn clauses(message: &str, noes: &Noes) -> Vec<Vec<String>> {
    if message.contains('?') {
        return Vec::new();
    }
    let clauses = split_at(message, ".!?,;:\u{2013}\u{2014}-").into_iter();
    let clauses = clauses.map(|(_, c)| words_of(c));
    clauses.filter(|c| !noes.is_empty(c)).collect()
}

/// Whether a message refuses and says nothing else: "No.", "n", "No, thanks.", "Not now.", "No, not that.", "I disagree.",
/// "Forget it.", "OK, no." Such a message gives leave to nothing, whatever it is quoted for.
pub(crate) fn is_no(message: &str) -> bool {
    refuses(message, &[])
}

/// The same for an approval, which a complaint refuses too: "Bad idea.", "Too expensive." For a redo it can be the reason.
/// `discards`: the act is no order that "Drop it." could ask for.
pub(crate) fn is_no_to_approval(message: &str, discards: bool) -> bool {
    let mut more = phrases("decisions.leave.complaints");
    if discards {
        more.extend(phrases("decisions.leave.discards"));
    }
    refuses(message, &more)
}

/// Whether every part of a message is a no of the lists or one of `more`, or a short yes before one.
fn refuses(message: &str, more: &[String]) -> bool {
    let noes = Noes::new();
    let alone = phrases("flowcmd.word.no_whole");
    let whole = message.trim().trim_end_matches(['.', '!']).to_lowercase();
    if alone.contains(&whole.replace('\u{2019}', "'")) {
        return true;
    }
    let lists = [
        alone,
        phrases("security.words.not_now"),
        phrases("decisions.leave.puts_off"),
        more.to_vec(),
    ]
    .concat();
    let yes = phrases("decisions.leave.beside_no");
    let is_no = |c: &[String]| noes.is_no(c) || lists.contains(&noes.said(c).join(" "));
    let clauses = clauses(message, &noes);
    // "OK no" has no sign behind the yes.
    let behind_yes = |c: &[String]| {
        let said = noes.led(c);
        let yes = said.iter().take_while(|w| yes.contains(w)).count();
        said[yes..].to_vec()
    };
    let says = |c: &Vec<String>| is_no(c) || is_no(&behind_yes(c));
    clauses.last().is_some_and(says) && clauses.iter().all(|c| says(c) || behind_yes(c).is_empty())
}

/// Whether a message is a no that leaves things as they are: "No, keep it." It is a yes to keeping, and to nothing that
/// would change, make or close something. `names` are those of the thing.
pub(crate) fn is_no_that_keeps(message: &str, names: &[&str]) -> bool {
    Stays::new(names).holds(message, false)
}

/// The same, or an order not to do it: "Don't redo it.", "No, do not archive shop." For a rule such an order can be the rule.
pub(crate) fn is_order_not_to(message: &str, names: &[&str]) -> bool {
    Stays::new(names).holds(message, true)
}

/// What a clause that leaves things as they are is made of.
struct Stays {
    noes: Noes,
    keeps: Vec<String>,
    beside: Vec<String>,
    orders: Vec<String>,
}

impl Stays {
    fn new(names: &[&str]) -> Stays {
        let names = names.iter().flat_map(|name| words_of(name));
        Stays {
            noes: Noes::new(),
            keeps: phrases("decisions.leave.keeps"),
            beside: phrases("decisions.leave.beside_keeps")
                .into_iter()
                .chain(names)
                .collect(),
            orders: phrases("decisions.leave.orders"),
        }
    }

    fn is_beside(&self, words: &[String]) -> bool {
        let is_id = |w: &String| w.contains('-') && w.ends_with(|c: char| c.is_ascii_digit());
        words.iter().all(|w| self.beside.contains(w) || is_id(w))
    }

    fn says(&self, clause: &[String]) -> bool {
        let clause = self.noes.said(clause);
        // "It stays", "the intent shop stays open".
        let verb = clause.iter().position(|w| self.keeps.contains(w));
        verb.is_some_and(|at| self.is_beside(&clause[..at]) && self.is_beside(&clause[at + 1..]))
    }

    fn orders_not_to(&self, clause: &[String]) -> bool {
        let behind = match self.noes.said(clause) {
            [not, behind @ ..] if ["don't", "dont", "never"].contains(&not.as_str()) => behind,
            [start, not, behind @ ..] if start == "do" && not == "not" => behind,
            _ => return false,
        };
        let verb = behind.first().is_some_and(|w| self.orders.contains(w));
        verb && self.is_beside(&behind[1..])
    }

    fn holds(&self, message: &str, with_orders: bool) -> bool {
        let clauses = clauses(message, &self.noes);
        let Some(first) = clauses.first() else {
            return false;
        };
        let noes = &self.noes;
        // "No keep it" has no sign behind the no.
        let behind = match noes.led(first) {
            _ if with_orders && self.orders_not_to(first) => first,
            [no, behind @ ..] if noes.is_single(no) && !noes.is_no(first) => behind,
            _ => first,
        };
        let is_led = noes.is_no(first) || behind.len() < noes.led(first).len();
        let is_order = |c: &[String]| with_orders && self.orders_not_to(c);
        let all = std::iter::once(behind).chain(clauses[1..].iter().map(Vec::as_slice));
        let mut all = all.filter(|c| !noes.is_no(c)).peekable();
        all.peek().is_some() && all.all(|c| is_order(c) || (is_led && self.says(c)))
    }
}

/// Whether a message of signs alone says yes: a thumb up, a tick.
pub(super) fn is_sign_of_yes(message: &str) -> bool {
    let signs = phrases("decisions.leave.signs");
    !message.contains(char::is_alphanumeric) && signs.iter().any(|sign| message.contains(sign))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_message_that_is_all_no_is_one() {
        for no in [
            "No.",
            "no",
            "n",
            "N.",
            "Nooo!",
            "No, no.",
            "Nope!",
            "No, thanks.",
            "Not now.",
            "Please don\u{2019}t.",
            "No way",
            "Nein, danke.",
            "Nej tak",
            "Nei takk.",
            "Nee, dank je.",
            "Hmm, no.",
            "Well, no.",
            "No no no",
            "No - thanks",
            "Stop.",
            "Don't do it.",
            "\u{1f44e}",
            "\u{41d}\u{456}.",
            "Nay.",
            "\u{41d}\u{435} \u{437}\u{430}\u{440}\u{430}\u{437}.",
            "Negative.",
            "I'd say no.",
            "I disagree.",
            "No, I disagree.",
            "I don't agree.",
            "No, not that.",
            "No, not this one.",
            "Not that.",
            "I'm against it.",
            "No deal.",
            "Nah.",
            "Forget it.",
            "Later.",
            "No, later.",
            "Maybe.",
            "No, forget it.",
            "I changed my mind.",
            "Approve? Nah.",
            "Not ready.",
            "Not sure.",
            "Rejected.",
            "Yes, but not now.",
            "I refuse",
            "ok, no",
            "OK no",
            "не згоден",
            "стоп",
            "не треба",
            "lieber nicht",
            "\u{1f6d1}",
        ] {
            assert!(is_no(no), "{no}");
        }
        for other in [
            "",
            "Thanks.",
            "Tak.",
            "Well.",
            "Stop the build.",
            "No rush.",
            "Yes.",
            "No problem.",
            "No objections.",
            "No, redo it.",
            "No. OK.",
            "OK, no problem.",
            "Yes, no doubt.",
            "без проблем",
            "не проти",
            "Чому ні",
            "why not",
            "gern",
            "Too slow.",
            "No, keep it.",
            "No, the other one.",
            "No, not that one, the other.",
            "Not that bad.",
            "No?",
            "Archive it.",
            "Nobody pushes.",
            "Never push.",
            "No pushes on Friday.",
            "I disagree with the title, use two tables.",
        ] {
            assert!(!is_no(other), "{other}");
        }
    }

    #[test]
    fn a_no_that_keeps_things_as_they_are_is_known() {
        for no in [
            "No, keep it.",
            "No keep it",
            "No, keep D-1.",
            "No. Leave it as it is.",
            "No, leave it open, thanks.",
            "No, keep shop open.",
            "No, it stays.",
            "Nope, leave it alone.",
        ] {
            assert!(is_no_that_keeps(no, &["shop"]), "{no}");
        }
        for other in [
            "Keep it.",
            "No.",
            "No, redo it.",
            "No, keep it short.",
            "No, keep two tables.",
            "No, keep it, but split the table.",
            "No, leave out the footer.",
            "No, use one table.",
            "No problem, keep it.",
            "No, keep blog open.",
        ] {
            assert!(!is_no_that_keeps(other, &["shop"]), "{other}");
        }
    }

    #[test]
    fn an_order_not_to_do_it_gives_no_leave() {
        for no in [
            "Don't redo it.",
            "No, do not archive shop.",
            "Please don\u{2019}t archive it",
            "Never redo D-1.",
        ] {
            assert!(is_order_not_to(no, &["shop"]), "{no}");
            assert!(!is_no_that_keeps(no, &["shop"]), "{no}");
        }
        for other in [
            "Don't use one table.",
            "Do not change the title.",
            "Redo it.",
            "Never push.",
            "Yes.",
        ] {
            assert!(!is_order_not_to(other, &["shop"]), "{other}");
        }
    }

    #[test]
    fn a_complaint_refuses_an_approval_and_can_be_the_reason_for_a_redo() {
        for no in [
            "Bad idea.",
            "Too expensive",
            "No, too risky.",
            "погано",
            "zu teuer",
        ] {
            assert!(is_no_to_approval(no, false) && !is_no(no), "{no}");
        }
        assert!(is_no_to_approval("Drop it.", true) && !is_no_to_approval("Drop it.", false));
        for yes in [
            "Not bad.",
            "Not bad at all",
            "Bad idea? No, good.",
            "Too good!",
        ] {
            assert!(!is_no_to_approval(yes, true), "{yes}");
        }
    }
}

//! What a message says of each gate. "I approve the gate plan. The gate look is not approved." is a yes to plan and a no to
//! look. A sentence is taken as one on another gate only where it is a plain yes, no, not yet or change of that gate in a
//! short known form, made of words of the lists under `flowcmd.word.by_gate` in the strings. Any other sentence stays with
//! the gate in hand and is read as if no message were ever divided.

use super::names::Names;
use super::refusals::{is_bare_no, no_to_gate, says_a_yes};
use crate::decisions::names::holds_name;
use crate::flow::decide::NoWhy;
use crate::flowcmd::clauses::{phrases, split_at};
use crate::policy::HumanPol;
use std::collections::BTreeSet;

/// What the words of a message are read with.
pub(super) struct Reader<'a> {
    pub gates: Vec<String>,
    pub all_ids: &'a BTreeSet<String>,
    pub names: &'a Names,
    pub human: &'a HumanPol,
}

/// What a message says of the gate in hand, and what it says of each other one.
pub(super) struct ByGate {
    /// The message without the sentences on other gates.
    pub own: String,
    /// Each other gate that the message is about, with its answer.
    pub others: Vec<(String, Form)>,
    /// Nothing is left but plain yeses to the gate in hand, bare answers and thanks.
    pub is_plain: bool,
}

/// The known forms of a sentence on a gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Form {
    Yes,
    /// "The gate look is not approved.", "Not yet for the gate look."
    No,
    /// "The gate look has to wait.", "Rename the button on the gate look." It is no yes, and no no to record either.
    Later,
}

impl Form {
    fn is_yes(self) -> bool {
        self == Form::Yes
    }

    /// Whether a bare "Yes." or "No." before it says the same. A "No." before a change or a wait can be about more.
    fn says(self, yes: bool) -> bool {
        self == if yes { Form::Yes } else { Form::No }
    }
}

type Said = Vec<(String, Form)>;

impl Reader<'_> {
    pub(super) fn read(&self, message: &str, gate: &str) -> ByGate {
        let words = Lists::new();
        // Each sentence that is kept, whether it is a bare "Yes." or "No.", and whether it is plain.
        let mut own: Vec<(String, Option<bool>, bool)> = Vec::new();
        let mut others = Said::new();
        for (at, sentence) in split_at(message, ".!?") {
            let end = at + sentence.len();
            let sign = message[end..].chars().next();
            let sign = sign.map(String::from).unwrap_or_default();
            // The end of a line behind a full stop parts nothing.
            if let (true, Some((last, ..))) = (sentence.trim().is_empty(), own.last_mut()) {
                last.push_str(sentence);
                last.push_str(&sign);
                continue;
            }
            let is_asked = sign == "?";
            let divided = match is_asked {
                true => None,
                false => self.divided(&words, sentence, gate),
            };
            let Some((kept, said)) = divided else {
                let is_plain = !is_asked && self.is_plain_own(&words, sentence, gate);
                let bare = words.bare_yes(sentence).filter(|_| !is_asked);
                own.push((sentence.to_string() + &sign, bare, is_plain));
                continue;
            };
            match kept.is_empty() {
                // A bare "Yes." or "No." leads to the sentence behind it that says the same.
                true => {
                    while own.last().is_some_and(|(_, bare, _)| {
                        bare.is_some_and(|yes| said.iter().all(|(_, form)| form.says(yes)))
                    }) {
                        own.pop();
                    }
                }
                false => {
                    let kept = kept.join(",") + &sign;
                    let is_plain = self.is_plain_own(&words, &kept, gate);
                    own.push((kept, None, is_plain));
                }
            }
            others.extend(said);
        }
        ByGate {
            is_plain: own.iter().all(|(_, _, is_plain)| *is_plain),
            own: own.into_iter().map(|(text, ..)| text).collect(),
            others,
        }
    }

    /// The words of a plain no to the gate in hand beside what a message says of another one: "Not the gate plan.", or
    /// "Neither is this." beside a no to the other.
    pub(super) fn plain_no(&self, said: &ByGate, gate: &str) -> Option<String> {
        let lists = Lists::new();
        let is_no = |text: &str| {
            let form = self.form(&lists, text);
            form.is_some_and(|(gates, form)| form == Form::No && gates.iter().any(|g| g == gate))
        };
        let other_no = said.others.iter().any(|(_, form)| !form.is_yes());
        let is_neither = |text: &str| {
            let words = words_of(text);
            let of_list = |w: &String| is_in(&lists.neither, w) || *w == gate.to_lowercase();
            let goes_on = words.iter().any(|w| w == "neither" || w == "nor");
            let is_neither = goes_on && words.iter().all(of_list);
            other_no && (is_neither || is_in(&lists.same, &words.join(" ")))
        };
        let says_no =
            |part: &str| is_no(part) || is_no(lists.without_joint(part)) || is_neither(part);
        let sentences = split_at(&said.own, ".!?").into_iter();
        let given = sentences.filter(|(at, s)| !said.own[at + s.len()..].starts_with('?'));
        given
            .map(|(_, sentence)| sentence)
            .find(|s| says_no(s) || lists.parts_of(s, true).into_iter().any(says_no))
            .map(|s| s.trim().to_string())
    }

    /// A sentence in its parts on the gate in hand and what it says of other gates. None where it is not wholly made of
    /// known forms, or names no other gate.
    fn divided<'t>(
        &self,
        words: &Lists,
        sentence: &'t str,
        gate: &str,
    ) -> Option<(Vec<&'t str>, Said)> {
        if let Some((gates, form)) = self.form(words, sentence) {
            let is_own = gates.iter().any(|g| g == gate);
            let said = gates.into_iter().map(|g| (g, form)).collect();
            return (!is_own).then_some((Vec::new(), said));
        }
        let names_own = holds_name(sentence, gate);
        let mut kept = Vec::new();
        let mut said = Said::new();
        let mut bare = Vec::new();
        for (at, part) in words.parts_of(sentence, names_own).into_iter().enumerate() {
            if let (false, Some(yes)) = (names_own, words.bare_yes(part)) {
                bare.push(yes);
                continue;
            }
            // "But not the gate look" goes on from what was said of the gate in hand.
            let joined = names_own && at > 0;
            let text = if joined {
                words.without_joint(part)
            } else {
                part
            };
            let (gates, form) = self.form(words, text)?;
            match (gates.iter().any(|g| g == gate), gates.len()) {
                (true, 1) => kept.push(part),
                (true, _) => return None,
                (false, _) => said.extend(gates.into_iter().map(|g| (g, form))),
            }
        }
        let same = |yes: &bool| said.iter().all(|(_, form)| form.says(*yes));
        (!said.is_empty() && bare.iter().all(same)).then_some((kept, said))
    }

    /// The gates that a text is about and the known form it has.
    fn form(&self, lists: &Lists, text: &str) -> Option<(Vec<String>, Form)> {
        let is_named = self.gates.iter().any(|g| is_named_as_gate(text, g));
        if !is_named || self.is_parted(text) {
            return None;
        }
        let words = words_of(text);
        let is_name = |w: &str| self.gates.iter().find(|g| g.to_lowercase() == w);
        let gates: BTreeSet<&String> = words.iter().filter_map(|w| is_name(w)).collect();
        let rest: Vec<&str> = words
            .iter()
            .map(String::as_str)
            .filter(|w| is_name(w).is_none() && !(gates.len() > 1 && *w == "and"))
            .collect();
        let count = |list: &[String]| rest.iter().filter(|w| is_in(list, w)).count();
        let all_of = |list: &[String]| rest.iter().all(|w| is_in(list, w) || is_in(&lists.noes, w));
        let said_once = rest.iter().filter(|w| w.starts_with("approve")).count() <= 1
            && rest.iter().filter(|w| w.starts_with("gate")).count() <= gates.len();
        let noes = count(&lists.noes);
        // "Not yet the gate look is approved" is two statements without a sign: a no before the gate leaves nothing to
        // say behind it.
        let mark = |list: &[String]| words.iter().position(|w| is_in(list, w));
        let first = words.iter().position(|w| is_name(w).is_some());
        let last = words.iter().rposition(|w| is_name(w).is_some())?;
        let ends = |w: &String| ["gate", "gates", "yet", "still"].contains(&w.as_str());
        let is_one = |at: Option<usize>| at > first || words[last + 1..].iter().all(ends);
        let puts_off = mark(&lists.later_marks) > first || words.iter().any(|w| w == "with");
        let form = match () {
            _ if !said_once => return None,
            _ if noes == 1 && all_of(&lists.no) && is_one(mark(&lists.noes)) => Form::No,
            _ if noes == 0 && all_of(&lists.yes) && count(&lists.yes_marks) > 0 => Form::Yes,
            _ if noes == 0
                && all_of(&lists.later)
                && count(&lists.later_marks) == 1
                && is_one(mark(&lists.later_marks))
                && puts_off =>
            {
                Form::Later
            }
            _ if lists.is_change(&words, &rest) => Form::Later,
            _ => return None,
        };
        Some((gates.into_iter().cloned().collect(), form))
    }

    /// Whether a sign stands in a text that can part two statements: any but quotes, and a colon right behind the name of a
    /// gate, as in "look: not yet".
    fn is_parted(&self, text: &str) -> bool {
        let text = text.trim();
        let is_quote = |c: char| "`\"'\u{201c}\u{201d}\u{2018}\u{2019}".contains(c);
        let behind_name = |at: usize| {
            let before = text[..at].trim_end_matches(is_quote).to_lowercase();
            let mut gates = self.gates.iter();
            before.split_whitespace().count() <= 3
                && gates.any(|g| before.ends_with(&g.to_lowercase()))
        };
        text.char_indices().any(|(at, c)| match c {
            ':' => !behind_name(at),
            '-' => text[at + 1..].starts_with(' ') || text[..at].ends_with(' '),
            _ => !(c.is_alphanumeric() || c == '_' || c == ' ' || is_quote(c)),
        })
    }

    /// Whether what stays with the gate in hand is a plain yes to it, a bare answer or thanks.
    fn is_plain_own(&self, lists: &Lists, sentence: &str, gate: &str) -> bool {
        let of_part = |part: &str| {
            let is_yes = |(gates, form): (Vec<String>, Form)| form.is_yes() && gates == [gate];
            lists.bare_yes(part).is_some()
                || words_of(part).iter().all(|w| is_in(&lists.own, w))
                || self.form(lists, part).is_some_and(is_yes)
        };
        let whole = sentence.trim_end_matches(['.', '!']);
        of_part(whole)
            || split_at(whole, ",;")
                .into_iter()
                .all(|(_, part)| of_part(part))
    }

    /// Why a text is a no to its gate, with the words.
    pub(super) fn no_in(&self, text: &str, half: &[&String]) -> Option<(NoWhy, String)> {
        no_to_gate(text, half, self.all_ids, self.names, self.human)
    }

    /// Whether a message says a plain yes to this gate beside what it says of another: "I approve the gate plan. The gate
    /// look is not approved." Where another gate has a yes too, this one has to be named beside its own.
    pub(super) fn yes_beside(&self, message: &str, gate: &str) -> Option<String> {
        let ByGate {
            own,
            others,
            is_plain,
        } = self.read(message, gate);
        let is_said = says_a_yes(&own, self.human).is_some()
            && (holds_name(&own, gate) || !others.iter().any(|(_, form)| form.is_yes()));
        let is_yes = !others.is_empty() && is_plain && is_said && self.no_in(&own, &[]).is_none();
        is_yes.then_some(own)
    }
}

/// The lists of the strings that the known forms are made of.
struct Lists {
    noes: Vec<String>,
    no: Vec<String>,
    yes: Vec<String>,
    yes_marks: Vec<String>,
    later: Vec<String>,
    later_marks: Vec<String>,
    own: Vec<String>,
    bare: Vec<String>,
    joints: Vec<String>,
    orders: Vec<String>,
    parts: Vec<String>,
    places: Vec<String>,
    neither: Vec<String>,
    same: Vec<String>,
}

impl Lists {
    fn new() -> Lists {
        let of = |name: &str| phrases(&format!("flowcmd.word.by_gate.{name}"));
        Lists {
            noes: phrases("flowcmd.word.plain_no.noes"),
            no: of("no"),
            yes: of("yes"),
            yes_marks: of("yes_marks"),
            later: of("later"),
            later_marks: of("later_marks"),
            own: of("own"),
            bare: of("bare_yes"),
            joints: of("joints"),
            orders: phrases("flowcmd.word.asks.orders"),
            parts: phrases("flowcmd.word.asks.parts"),
            places: of("places"),
            neither: of("neither"),
            same: of("same"),
        }
    }

    /// Whether a text is nothing but a yes (`true`) or a no.
    fn bare_yes(&self, text: &str) -> Option<bool> {
        let word = text.trim().to_lowercase();
        match is_bare_no(&word) {
            true => Some(false),
            false => self.bare.contains(&word).then_some(true),
        }
    }

    /// "Rename the button on the gate look": an order, one part of a page, a place and the gate, in this order.
    fn is_change(&self, words: &[String], rest: &[&str]) -> bool {
        let small = ["the", "a", "gate", "please"];
        let said: Vec<&str> = rest
            .iter()
            .filter(|w| !small.contains(w))
            .copied()
            .collect();
        let [order, part, place] = said[..] else {
            return false;
        };
        let behind = words.iter().skip_while(|w| *w != place).skip(1);
        let is_gate = |w: &String| w == "the" || w == "gate" || !rest.contains(&w.as_str());
        is_in(&self.orders, order)
            && is_in(&self.parts, part)
            && is_in(&self.places, place)
            && behind.clone().count() >= 2
            && behind.into_iter().all(is_gate)
    }

    fn without_joint<'t>(&self, part: &'t str) -> &'t str {
        let part = part.trim_start();
        let first = part.split(' ').next().unwrap_or_default();
        match is_in(&self.joints, &first.to_lowercase()) {
            true => &part[first.len()..],
            false => part,
        }
    }

    /// The parts of a sentence between its signs, and where it names the gate in hand also between two statements.
    fn parts_of<'t>(&self, sentence: &'t str, at_joints: bool) -> Vec<&'t str> {
        let mut out = Vec::new();
        for (_, part) in split_at(sentence, ",;") {
            let mut start = 0;
            for (at, _) in part.match_indices(' ').filter(|_| at_joints) {
                let next = part[at + 1..].split(' ').next().unwrap_or_default();
                if is_in(&self.joints, &next.to_lowercase()) {
                    out.push(&part[start..at]);
                    start = at;
                }
            }
            out.push(&part[start..]);
        }
        out.retain(|part| !part.trim().is_empty());
        out
    }
}

fn is_in(list: &[String], word: &str) -> bool {
    list.iter().any(|w| w == word)
}

/// The words of a text in small letters, without its signs.
pub(super) fn words_of(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('\u{2019}', "'");
    let inside = |c: char| c.is_alphanumeric() || "-_'".contains(c);
    let words = text.split(|c| !inside(c)).map(|w| w.trim_matches('\''));
    words
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether a text names a gate as one: "gate look", "the look gate", or the name alone at the start of a sentence before a
/// colon. The name of a gate can be an everyday word, so "have a look" names none.
pub(super) fn is_named_as_gate(text: &str, gate: &str) -> bool {
    let (text, gate) = (text.to_lowercase(), gate.to_lowercase());
    let is_quote = |c: char| "`\"'\u{201c}\u{201d}\u{2018}\u{2019}".contains(c);
    let in_word = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    let is_gate = |word: Option<&str>| matches!(word, Some("gate" | "gates"));
    text.match_indices(&gate).any(|(at, _)| {
        let (before, after) = (&text[..at], &text[at + gate.len()..]);
        if before.ends_with(in_word) || after.starts_with(in_word) {
            return false;
        }
        let before = before
            .trim_end_matches(is_quote)
            .trim_end_matches([' ', '\t']);
        let after = after.trim_start_matches(is_quote).trim_start();
        let starts = before.is_empty() || before.ends_with(['.', '!', '?', '\n']);
        is_gate(before.rsplit(|c| !in_word(c)).next())
            || is_gate(after.split(|c| !in_word(c)).next())
            || (starts && after.starts_with(':'))
    })
}

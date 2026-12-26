//! Whether a message asks for a change to what a page shows. A yes to a gate that also asks for one is no yes: the human has
//! not seen the page with the change in it.
//!
//! The reading knows words and their places, no grammar, and a plain yes comes first: what it does not know, it passes over.
//! What still gets through stands in `docs/engine.md` under the known limits.

use super::clauses::phrases;
use super::decide::{first_hit, without};

/// The table of words, from the strings. What each list holds is said beside it there.
pub(crate) struct Asks {
    plain: Vec<String>,
    beside: Vec<String>,
    signs: Vec<String>,
    signs_of_parts: Vec<String>,
    orders: Vec<String>,
    orders_of_parts: Vec<String>,
    parts: Vec<String>,
    before: Vec<String>,
}

impl Asks {
    pub(crate) fn new() -> Asks {
        let of = |name: &str| phrases(&format!("flowcmd.word.asks.{name}"));
        Asks {
            plain: of("plain"),
            beside: of("beside"),
            signs: of("signs"),
            signs_of_parts: of("signs_of_parts"),
            orders: of("orders"),
            orders_of_parts: of("orders_of_parts"),
            parts: of("parts"),
            before: of("before"),
        }
    }

    /// The part of a message without the phrases that ask for nothing, though they hold a word of refusal or of change.
    pub(crate) fn without_plain(&self, clause: &str) -> String {
        without(clause, &self.plain)
    }

    /// Whether a part of a message asks for a change: it holds a sign of one, or an order at its start or behind a word that
    /// can lead to one. An order about "it" is about the work, and so is one with a word for something beside the page. An everyday
    /// verb such as "put" counts only where a part of a page is named.
    /// `is_other` tells whether words name something else that is on no page, as "RP-1" does, and `names_id` whether they
    /// name an item of a page by its id, which is a part of it.
    pub(crate) fn asks(
        &self,
        clause: &str,
        is_other: &dyn Fn(&str) -> bool,
        names_id: &dyn Fn(&str) -> bool,
    ) -> bool {
        let text = self.without_plain(clause);
        if first_hit(&text, &self.beside).is_some() {
            return false;
        }
        let inside = |c: char| c.is_alphanumeric() || c == '\'';
        let words: Vec<&str> = text
            .split(|c| !inside(c))
            .filter(|w| !w.is_empty())
            .collect();
        let is_led = |at: usize| {
            let said = words[..at].join(" ");
            let ends = |b: &String| said == *b || said.ends_with(&format!(" {b}"));
            at == 0 || self.before.iter().any(ends)
        };
        let names_a_part = first_hit(&text, &self.parts).is_some() || names_id(clause);
        let is_order = |at: usize| {
            let Some(next) = words.get(at + 1) else {
                return false;
            };
            let about = words[at + 1..].iter().take(2).copied().collect::<Vec<_>>();
            let is_in = |list: &[String]| list.iter().any(|o| o == words[at]);
            let is_verb = is_in(&self.orders) || (names_a_part && is_in(&self.orders_of_parts));
            is_verb
                && !["it", "this", "that"].contains(next)
                && is_led(at)
                && !is_other(&about.join(" "))
        };
        let is_sign = |list: &[String]| first_hit(&text, list).is_some();
        is_sign(&self.signs)
            || (names_a_part && is_sign(&self.signs_of_parts))
            || (0..words.len()).any(is_order)
    }
}

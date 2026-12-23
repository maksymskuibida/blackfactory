//! The numbers of what the engine files in the log: decisions `D-n`, edits of the policy `P-n` and cleanup entries
//! `C-n`. A number is taken and its line written under one hold of the log's lock, so two commands at the same
//! moment never get the same one.

use super::events::{CLEANUP_ADDED, DECISION_ADDED, POLICY_NOTICED};
use crate::events::kinds::NUMBERS_START;
use crate::events::Item;
use crate::lock::guards;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::Value;
use std::collections::BTreeMap;

/// The letters that the engine counts with in the log of an intent.
const LETTERS: [&str; 3] = ["D", "P", "C"];

/// The highest number the log holds for each letter.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Numbers(BTreeMap<String, u64>);

/// The letter of a kind of line, and the field its id stands in.
fn letter_of(kind: &str) -> Option<(&'static str, &'static str)> {
    match kind {
        DECISION_ADDED => Some(("D", "id")),
        POLICY_NOTICED => Some(("P", "id")),
        CLEANUP_ADDED => Some(("C", "key")),
        _ => None,
    }
}

/// The number of an id of this letter.
fn number(id: &str, letter: &str) -> Option<u64> {
    id.strip_prefix(letter)?.strip_prefix('-')?.parse().ok()
}

impl Numbers {
    /// The highest number among these ids for each letter.
    pub fn of<'a>(ids: impl Iterator<Item = &'a str>) -> Numbers {
        let mut out = Numbers::default();
        for id in ids {
            let letter = LETTERS.iter().find(|l| number(id, l).is_some());
            if let Some((letter, n)) = letter.and_then(|l| Some((l, number(id, l)?))) {
                out.raise(letter, n);
            }
        }
        out
    }

    /// Whether these numbers are as high for each letter.
    pub fn covers(&self, other: &Numbers) -> bool {
        let mut all = other.0.iter();
        all.all(|(letter, n)| self.0.get(letter).is_some_and(|mine| mine >= n))
    }

    fn raise(&mut self, letter: &str, n: u64) {
        let last = self.0.entry(letter.to_string()).or_default();
        *last = (*last).max(n);
    }

    /// Take one line of the log in.
    pub fn take(&mut self, ev: &Value) {
        if ev["kind"] == NUMBERS_START {
            for letter in LETTERS {
                if let Some(n) = ev["above"][letter].as_u64() {
                    self.raise(letter, n);
                }
            }
            return;
        }
        let Some((letter, field)) = ev["kind"].as_str().and_then(letter_of) else {
            return;
        };
        if let Some(n) = ev[field].as_str().and_then(|id| number(id, letter)) {
            self.raise(letter, n);
        }
    }

    fn next(&self, letter: &str) -> String {
        let n = self.0.get(letter).copied().unwrap_or(0) + 1;
        [letter, &n.to_string()].join("-")
    }
}

/// Append a line of `kind` with the next free id in its field, and return that id.
pub fn append(cx: &mut Cx, kind: &str, mut payload: Value) -> R<String> {
    let mut log = guards::intent_log(cx, &t("lock.step.write_run_log", &[]))?;
    let mut id = String::new();
    if let Some((letter, field)) = letter_of(kind) {
        id = log.state()?.flow_numbers.next(letter);
        payload[field] = Value::String(id.clone());
    }
    log.append(vec![Item::new(kind, payload)])?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_next_number_follows_the_highest_of_its_letter() {
        let mut n = Numbers::default();
        assert_eq!(n.next("D"), "D-1");
        for ev in [
            json!({"kind": "decision.added", "id": "D-4"}),
            json!({"kind": "decision.added", "id": "D-2"}),
            json!({"kind": "cleanup.added", "key": "mine"}),
            json!({"kind": "word.recorded", "id": "D-9"}),
        ] {
            n.take(&ev);
        }
        assert_eq!(n.next("D"), "D-5");
        assert_eq!(n.next("C"), "C-1");
    }

    #[test]
    fn the_numbers_of_a_moved_run_are_never_given_again() {
        let ids = ["D-7", "D-30", "C-2", "R-90", "D-x", "DD-99", "D"];
        let old = Numbers::of(ids.into_iter());
        let mut n = Numbers::default();
        assert!(!n.covers(&old) && n.covers(&n));
        n.take(&json!({"kind": "decision.added", "id": "D-4"}));
        n.take(&json!({"kind": NUMBERS_START, "above": old}));
        assert!(n.covers(&old));
        assert_eq!(
            (n.next("D"), n.next("C"), n.next("P")),
            ("D-31".into(), "C-3".into(), "P-1".into())
        );
        // A lower one takes nothing back.
        n.take(&json!({"kind": NUMBERS_START, "above": {"D": 2}}));
        assert_eq!(n.next("D"), "D-31");
    }
}

//! The numbers of what the engine files in the log: decisions `D-n`, edits of the policy `P-n` and cleanup entries
//! `C-n`. A number is taken and its line written under one hold of the log's lock, so two commands at the same
//! moment never get the same one.

use super::events::{CLEANUP_ADDED, DECISION_ADDED, POLICY_NOTICED};
use crate::events::Item;
use crate::lock::guards;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::Value;
use std::collections::BTreeMap;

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

impl Numbers {
    /// Take one line of the log in.
    pub fn take(&mut self, ev: &Value) {
        let Some((letter, field)) = ev["kind"].as_str().and_then(letter_of) else {
            return;
        };
        let n = ev[field]
            .as_str()
            .and_then(|id| id.strip_prefix(letter)?.strip_prefix('-')?.parse().ok());
        if let Some(n) = n {
            let last = self.0.entry(letter.to_string()).or_default();
            *last = (*last).max(n);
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
}

//! Which messages of the human are one message that two hooks delivered.
//!
//! Two settings files can each name the prompt hook, and then Claude Code starts both at one moment with the same payload.
//! The id of the prompt alone does not tell this: a message typed while Claude works has the id of the prompt that runs. When
//! several wait, Claude Code runs the hooks of one message to their end before those of the next, all within a moment and
//! before the transcript has a row for any. So a copy comes right after its message, and other words between the two say that
//! the second was typed: "No.", "Yes.", "No." are three messages.

use crate::words::done::{sent_in, thread_in, SENT_WITH_DONE};
use crate::words::thread::FROM_THREAD;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The field with the moment at which the prompt hook began, in milliseconds. A line of an older engine has none.
pub const TOLD_AT: &str = "told_at_ms";

/// How far apart two hooks for one message can begin on a busy machine. The same words with the same id that come later were
/// typed again.
const APART_MS: u64 = 3_000;

/// How far apart, in seconds, a comment and the message that the app makes of it can say that it was sent.
pub(super) const SENT_APART: u64 = 5;

/// The human's messages so far, as far as a copy of one is known by them.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Delivered {
    /// The newest message of each session, when it was typed: what it is, and its moment.
    newest: BTreeMap<String, (String, u64)>,
    /// The messages without a moment: picks in a question box, which is answered once, and lines of an older engine.
    timeless: BTreeSet<String>,
    /// The comments that a session took from the thread of a page.
    #[serde(default)]
    comments: BTreeSet<String>,
    /// What the buttons of pages sent: the thread with the words, when it was sent, and whether it was taken from the thread.
    #[serde(default)]
    presses: Vec<(String, u64, bool)>,
}

impl Delivered {
    /// Takes in the message of a line, in the order of the log, and says whether it is a second delivery of an earlier one.
    /// A message without the id of a prompt never is.
    pub fn is_again(&mut self, line: &Value) -> bool {
        if line[FROM_THREAD].is_object() {
            return self.is_read_again(line);
        }
        self.is_told_again(line) || self.is_press_again(line)
    }

    /// Whether a press from the thread of a page was taken before, from there or as the message that the app made of it.
    fn is_read_again(&mut self, line: &Value) -> bool {
        let of = &line[FROM_THREAD];
        let text = |k: &str| of[k].as_str().unwrap_or("").to_string();
        let is_new = self.comments.insert(text("comment"));
        let sent_at = of["sent_at"].as_u64().unwrap_or(0);
        !is_new || self.is_other_way(&text("thread"), line, sent_at, true)
    }

    /// Whether the app hands over a press that was taken from its thread before. With a line beside it that is not known as the
    /// app's it is a message of its own, because that line can be a no.
    fn is_press_again(&mut self, line: &Value) -> bool {
        let whole = line[SENT_WITH_DONE].as_str().unwrap_or("");
        let sent = sent_in(whole).filter(|sent| sent.new_lines.is_empty());
        let Some((thread, sent_at)) = sent.and_then(|_| thread_in(whole)) else {
            return false;
        };
        self.is_other_way(&thread, line, sent_at, false)
    }

    /// Whether the same press came the other way before. Each is the other one of one press only.
    fn is_other_way(
        &mut self,
        thread: &str,
        line: &Value,
        sent_at: u64,
        from_thread: bool,
    ) -> bool {
        let words = line["text"].as_str().unwrap_or("").split_whitespace();
        let what = json!([thread, words.collect::<Vec<_>>().join(" ")]).to_string();
        let is_it = |(x, at, by): &(String, u64, bool)| {
            *x == what && *by != from_thread && at.abs_diff(sent_at) <= SENT_APART
        };
        match self.presses.iter().position(is_it) {
            Some(at) => {
                self.presses.remove(at);
                true
            }
            None => {
                self.presses.push((what, sent_at, from_thread));
                false
            }
        }
    }

    /// Whether two hooks told one typed message.
    fn is_told_again(&mut self, line: &Value) -> bool {
        let text = |k: &str| line[k].as_str().unwrap_or("");
        let (session, id) = (text("session"), text("prompt_id"));
        let what = json!([session, id, text("text")]).to_string();
        let Some(at) = line[TOLD_AT].as_u64() else {
            let is_again = !id.is_empty() && !self.timeless.insert(what);
            // An answer picked between two typed messages stands between them like typed words.
            if !is_again {
                self.newest.remove(session);
            }
            return is_again;
        };
        let held = self.newest.get(session);
        let is_again = !id.is_empty()
            && held.is_some_and(|(x, then)| *x == what && then.abs_diff(at) <= APART_MS);
        if !is_again {
            self.newest.insert(session.to_string(), (what, at));
        }
        is_again
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_words_with_the_same_id_at_one_moment_are_one_message() {
        let line = |session: &str, id: &str, text: &str, at: Option<u64>| {
            let mut v = json!({"session": session, "prompt_id": id, "text": text});
            if let Some(at) = at {
                v[TOLD_AT] = json!(at);
            }
            v
        };
        let first = line("s-1", "p-1", "Yes.", Some(10_000));
        for (about, next, is_again) in [
            ("two hooks", line("s-1", "p-1", "Yes.", Some(10_040)), true),
            (
                "two hooks, the other first",
                line("s-1", "p-1", "Yes.", Some(9_960)),
                true,
            ),
            (
                "beside a line without a moment",
                line("s-1", "p-1", "Yes.", None),
                false,
            ),
            (
                "typed again",
                line("s-1", "p-1", "Yes.", Some(14_000)),
                false,
            ),
            (
                "other words",
                line("s-1", "p-1", "No.", Some(10_040)),
                false,
            ),
            (
                "other words, no moment",
                line("s-1", "p-1", "No.", None),
                false,
            ),
            (
                "another prompt",
                line("s-1", "p-2", "Yes.", Some(10_040)),
                false,
            ),
            (
                "another session",
                line("s-2", "p-1", "Yes.", Some(10_040)),
                false,
            ),
            ("no id", line("s-1", "", "Yes.", Some(10_040)), false),
        ] {
            let mut all = Delivered::default();
            assert!(!all.is_again(&first));
            assert_eq!(all.is_again(&next), is_again, "{about}");
        }
    }

    #[test]
    fn the_same_words_after_other_words_are_another_message() {
        let line = |session: &str, text: &str, at: u64| json!({"session": session, "prompt_id": "p-1", "text": text, TOLD_AT: at});
        let mut all = Delivered::default();
        let mut found = Vec::new();
        for (session, text, at) in [
            ("s-1", "No.", 10_000),
            ("s-1", "No.", 10_010),
            ("s-1", "Yes.", 10_020),
            // Another session says nothing about this one.
            ("s-2", "No.", 10_025),
            ("s-1", "Yes.", 10_030),
            ("s-1", "No.", 10_040),
            ("s-1", "No.", 10_050),
        ] {
            found.push(all.is_again(&line(session, text, at)));
        }
        assert_eq!(found, [false, true, false, false, true, false, true]);
    }

    #[test]
    fn a_message_without_a_moment_is_known_by_its_id_and_words() {
        let pick = |text: &str| json!({"session": "s-1", "prompt_id": "t-1", "text": text});
        let mut all = Delivered::default();
        let found = ["A", "B", "A", "B"].map(|x| all.is_again(&pick(x)));
        assert_eq!(found, [false, false, true, true]);
    }
}

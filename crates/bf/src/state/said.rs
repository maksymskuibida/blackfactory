//! What the human said to a gate, and what was read again for a final one, as plain data.

use super::flow::{content_from_json, content_json};
use crate::flow::decide::{Content, Ev};
use serde_json::{json, Value};

/// The human's word for a gate as it was opened last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub turn: u64,
    pub quote: String,
    /// The whole message the quote was taken from.
    pub message: String,
    /// The question the message answers, when the human picked it in a question box; empty for a typed one.
    pub question: String,
    /// Empty when nothing in the message points the other way.
    pub caution: String,
}

/// What stands in the checkout of a final gate now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Again {
    /// None when a folder does not read, or is gone and the checkout here does not stand for it ([`read_here`]).
    pub content: Option<Content>,
    pub set_hash: String,
}

impl Again {
    /// The event the deciding function reads before the word of `turn`.
    pub fn event(&self, turn: u64, gate: &str) -> Ev {
        Ev::Reread {
            turn,
            gate: gate.to_string(),
            content: self.content.clone(),
            set_hash: self.set_hash.clone(),
        }
    }

    pub fn json(&self) -> Value {
        let content = self.content.as_ref().map(|c| {
            let mut v = content_json(c);
            v["clean"] = json!(c.clean);
            v
        });
        json!({
            "content": content,
            "set_hash": self.set_hash,
        })
    }

    /// The reading a line of a word holds. A line that does not say whether the checkout was clean is from an engine
    /// that did not look, and what it approved stays approved.
    pub fn of_line(line: &Value) -> Option<Again> {
        let v = line.get("final")?;
        Some(Again {
            content: v.get("content").filter(|c| c.is_object()).map(|c| Content {
                clean: c["clean"].as_bool().unwrap_or(true),
                ..content_from_json(c)
            }),
            set_hash: v["set_hash"].as_str().unwrap_or("").to_string(),
        })
    }
}

//! The sealed short form of an intent's state, as its file holds it, and the word for how far an intent is.

use crate::util;
use serde::{Deserialize, Serialize};

/// The state of an intent, derived from its own facts: `Design` until the human approved a design
/// gate, `Complete` when the intent is finished, `Old` for a run of the old flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Design,
    Building,
    Complete,
    Old,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            State::Design => "design",
            State::Building => "building",
            State::Complete => "complete",
            State::Old => "old",
        }
    }
}

/// The form of the summary this engine writes. A summary of no `form` reads as form 0 and is never
/// trusted.
pub const FORM: u32 = 7;

/// The sealed short form of one intent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// The form number, covered by the seal.
    #[serde(default)]
    pub form: u32,
    pub space: String,
    pub intent: String,
    /// The state word: design, building, complete or old.
    pub state: String,
    /// The kinds of what the intent waits for, from its own state.
    pub wait_kinds: Vec<String>,
    /// The human's yes ended it, and it had no promises.
    #[serde(default)]
    pub nothing_checked: bool,
    /// The count and last hash of the log this summary was derived from.
    pub head_count: u64,
    pub head_hash: String,
    /// The hash of what was read beside the log ([`beside`]).
    pub beside: String,
    /// The keyed hash of the content above, which holds the space and the intent.
    pub seal: String,
}

impl Summary {
    /// The state as the enum.
    pub fn state(&self) -> State {
        match self.state.as_str() {
            "complete" => State::Complete,
            "building" => State::Building,
            "old" => State::Old,
            _ => State::Design,
        }
    }

    /// The keyed hash of the content, with the seal itself left out.
    pub fn seal_of(&self, key: &str) -> String {
        let mut c = self.clone();
        c.seal = String::new();
        let body = serde_json::to_string(&c).unwrap_or_default();
        util::hmac_sha256_hex(key.as_bytes(), format!("summary\n{body}").as_bytes())
    }
}

//! One shared refusal type. Every refusal has four parts: what was refused,
//! why, numbered steps to fix it, and how to tell it worked.

use crate::strings;
use serde_json::{json, Value};
use std::fmt;

#[derive(Debug, Clone)]
pub struct Refusal {
    pub refused: String,
    pub because: String,
    pub do_this: Vec<String>,
    pub worked_when: String,
}

#[derive(Debug)]
pub enum Fail {
    /// Exit code 2: the engine understood the request and said no.
    Refused(Refusal),
    /// Exit code 1: something broke.
    Error(String),
}

pub type R<T> = Result<T, Fail>;

impl Refusal {
    pub fn to_json(&self) -> Value {
        json!({
            "ok": false,
            "refused": self.refused,
            "because": self.because,
            "do_this": self.do_this,
            "it_worked_when": self.worked_when,
        })
    }

    /// The refusal of a key stem, as [`from_key`] builds it, for a caller that shows it and goes on.
    pub fn of_key(stem: &str, values: &[(&str, &str)]) -> Refusal {
        let part = |p: &str| strings::t(&format!("{stem}.{p}"), values);
        let mut steps = Vec::new();
        loop {
            let step = part(&format!("do_this.{}", steps.len() + 1));
            if step.is_empty() {
                break;
            }
            steps.push(step);
        }
        let r = Refusal {
            refused: part("refused"),
            because: part("because"),
            do_this: steps,
            worked_when: part("worked_when"),
        };
        debug_assert!(!r.refused.is_empty() && !r.because.is_empty() && !r.worked_when.is_empty());
        debug_assert!(!r.do_this.is_empty());
        r
    }

    /// The refusal that `to_json` wrote, or `None` for any other value.
    pub fn from_json(v: &Value) -> Option<Refusal> {
        let part = |name: &str| v[name].as_str().map(str::to_string);
        let steps = v["do_this"].as_array()?.iter();
        Some(Refusal {
            refused: part("refused")?,
            because: part("because")?,
            do_this: steps
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect(),
            worked_when: part("it_worked_when")?,
        })
    }

    /// Plain-text form, the same four parts in the same order, each under its label from a key.
    pub fn text(&self) -> String {
        let label = |part: &str| strings::t(&format!("cli.refusal.part.{part}"), &[]);
        let mut s = format!(
            "{} {}\n{} {}\n{}\n",
            label("refused"),
            self.refused,
            label("because"),
            self.because,
            label("do_this")
        );
        for (i, step) in self.do_this.iter().enumerate() {
            s.push_str(&format!("  {}. {}\n", i + 1, step));
        }
        s.push_str(&format!("{} {}\n", label("worked_when"), self.worked_when));
        s
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fail::Refused(r) => write!(f, "{r}"),
            Fail::Error(e) => write!(f, "{} {e}", strings::t("cli.error.prefix", &[])),
        }
    }
}

/// Build a refusal. All four parts are required; empty parts are a bug.
pub fn refuse(
    refused: impl Into<String>,
    because: impl Into<String>,
    steps: &[&str],
    worked_when: impl Into<String>,
) -> Fail {
    let r = Refusal {
        refused: refused.into(),
        because: because.into(),
        do_this: steps.iter().map(|s| s.to_string()).collect(),
        worked_when: worked_when.into(),
    };
    debug_assert!(!r.refused.is_empty() && !r.because.is_empty() && !r.worked_when.is_empty());
    debug_assert!(!r.do_this.is_empty());
    Fail::Refused(r)
}

/// Build a refusal from a key stem: `<stem>.refused`, `<stem>.because`, `<stem>.do_this.1` and
/// following, and `<stem>.worked_when`. Places are filled from `values`.
pub fn from_key(stem: &str, values: &[(&str, &str)]) -> Fail {
    Fail::Refused(Refusal::of_key(stem, values))
}

pub fn refuse_owned(
    refused: impl Into<String>,
    because: impl Into<String>,
    steps: Vec<String>,
    worked_when: impl Into<String>,
) -> Fail {
    let r = Refusal {
        refused: refused.into(),
        because: because.into(),
        do_this: steps,
        worked_when: worked_when.into(),
    };
    debug_assert!(!r.do_this.is_empty());
    Fail::Refused(r)
}

pub fn err(msg: impl Into<String>) -> Fail {
    Fail::Error(msg.into())
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Fail::Error(strings::t(
            "sweep_core.refusal.from.1",
            &[("e", &e.to_string())],
        ))
    }
}
impl From<serde_json::Error> for Fail {
    fn from(e: serde_json::Error) -> Self {
        Fail::Error(strings::t(
            "sweep_core.refusal.from.2",
            &[("e", &e.to_string())],
        ))
    }
}
impl From<toml::de::Error> for Fail {
    fn from(e: toml::de::Error) -> Self {
        Fail::Error(strings::t(
            "sweep_core.refusal.from.3",
            &[("e", &e.to_string())],
        ))
    }
}
impl From<toml::ser::Error> for Fail {
    fn from(e: toml::ser::Error) -> Self {
        Fail::Error(strings::t(
            "sweep_core.refusal.from.3",
            &[("e", &e.to_string())],
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_parts_in_text_and_json() {
        let Fail::Refused(r) = refuse(
            "a thing",
            "a reason",
            &["step one", "step two"],
            "it passes",
        ) else {
            panic!()
        };
        let t = r.text();
        for part in [
            "refused: ",
            "because: ",
            "do this:",
            "  1. step one",
            "  2. step two",
            "it worked when: ",
        ] {
            assert!(t.contains(part), "{part}");
        }
        let j = r.to_json();
        for k in ["refused", "because", "do_this", "it_worked_when"] {
            assert!(j.get(k).is_some());
        }
    }
}

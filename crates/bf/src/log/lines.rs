//! The lines of a log as text, before anything is read into them.

use serde_json::Value;

/// The field of a moved line with the ids it had before each sync that gave it another one, the oldest first.
pub const IDS_BEFORE: &str = "ids_before";

/// The whole lines of a log. A last line a killed process left half written is no line yet: the next
/// append takes it away. A blank line is none either: the engine reads past it, and it has no number.
pub fn lines(text: Option<&str>) -> Vec<&str> {
    let mut out: Vec<&str> = text
        .map(|t| t.lines().filter(|l| !l.trim().is_empty()).collect())
        .unwrap_or_default();
    let torn = |l: &&str| l.starts_with('{') && serde_json::from_str::<Value>(l).is_err();
    if out.last().is_some_and(torn) {
        out.pop();
    }
    out
}

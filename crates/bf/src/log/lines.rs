//! The lines of a log as text, before anything is read into them.

use serde_json::Value;
use std::collections::BTreeSet;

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

/// The seals that the lines of a log had first. A line of this set lies in the log, whatever number it has now.
pub fn seals(text: Option<&str>) -> BTreeSet<String> {
    let all = lines(text).into_iter();
    let all = all.filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok());
    let first = |e: serde_json::Value| {
        let seal = e[crate::events::FIRST_SEAL].as_str().or(e["h"].as_str());
        seal.map(str::to_string)
    };
    all.filter_map(first).collect()
}

/// How many lines of `here` are not in `there`.
pub fn lacking(there: Option<&str>, here: Option<&str>) -> usize {
    seals(here).difference(&seals(there)).count()
}

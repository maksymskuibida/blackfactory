//! The marked block of an accepted rule in its layer's file (D-64, H-12): written exactly as given,
//! removed with all other text left as it was, and the fixed lines of a rule section.
//!
//! A block opens with a comment line holding `bf:rule` and the rule's id and closes with a comment
//! line holding `bf:end` and the id. Everything outside such blocks is the human's own text.

use crate::refusal::{from_key, R};

const OPEN: &str = "<!-- bf:rule ";
const CLOSE: &str = "<!-- bf:end ";
const END: &str = " -->";

/// The line that opens the block of a rule.
pub fn open_line(id: &str) -> String {
    format!("{OPEN}{id}{END}")
}

/// The line that closes the block of a rule.
pub fn close_line(id: &str) -> String {
    format!("{CLOSE}{id}{END}")
}

/// The place of a rule's block in a text: from the start of its opening line to the end of its closing
/// line, with that line's newline when it has one. `None` when the text holds no block of the id.
pub fn find(text: &str, id: &str) -> R<Option<(usize, usize)>> {
    let (open, close) = (open_line(id), close_line(id));
    let mut at = 0;
    let mut start: Option<usize> = None;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        if start.is_none() && bare == open {
            start = Some(at);
        } else if start.is_some() && bare == close {
            return Ok(start.map(|s| (s, at + line.len())));
        }
        at += line.len();
    }
    match start {
        Some(_) => Err(from_key("spacefiles.rules.broken_block", &[("id", id)])),
        None => Ok(None),
    }
}

/// The ids of the blocks a text holds, in order.
pub fn ids(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim_end().strip_prefix(OPEN))
        .filter_map(|r| r.strip_suffix(END))
        .map(|s| s.to_string())
        .collect()
}

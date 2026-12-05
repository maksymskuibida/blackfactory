//! The marked block of an accepted rule in its layer's file (D-64, H-12): written exactly as given,
//! removed with all other text left as it was, and the fixed lines of a rule section.
//!
//! A block opens with a comment line holding `bf:rule` and the rule's id and closes with a comment
//! line holding `bf:end` and the id. Everything outside such blocks is the human's own text.

use super::{layer_path, layer_text, write, Change, Written};
use crate::refusal::{from_key, R};
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;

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

/// A rule's id is letters, digits, dots, dashes and underscores.
pub fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn mark_line(line: &str) -> bool {
    let l = line.trim();
    l.starts_with(OPEN.trim_end()) && l.ends_with("-->") && l.contains("bf:rule")
        || l.starts_with(CLOSE.trim_end()) && l.ends_with("-->") && l.contains("bf:end")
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

/// The text with the rule's block written: a new block at the end, or the old block's place taken by
/// the new one. Nothing outside the block changes. A body that holds a marker line of its own is
/// refused, since it would split the block.
pub fn put_block(text: &str, id: &str, body: &str) -> R<String> {
    if !id_ok(id) {
        return Err(from_key("spacefiles.rules.bad_id", &[("id", id)]));
    }
    if body.lines().any(mark_line) {
        return Err(from_key("spacefiles.rules.marker_in_body", &[("id", id)]));
    }
    let existing = find(text, id)?;
    let ends_line = match existing {
        Some((_, end)) => text[..end].ends_with('\n'),
        None => text.is_empty() || text.ends_with('\n'),
    };
    let mut block = String::new();
    if existing.is_none() && !ends_line {
        block.push('\n');
    }
    block.push_str(&open_line(id));
    block.push('\n');
    // The body is kept exactly as given; the newline that parts it from the closing line is always
    // added, so "one" and "one\n" give different blocks and the body reads back byte for byte.
    block.push_str(body);
    block.push('\n');
    block.push_str(&close_line(id));
    if ends_line {
        block.push('\n');
    }
    Ok(match existing {
        Some((s, e)) => format!("{}{}{}", &text[..s], block, &text[e..]),
        None => format!("{text}{block}"),
    })
}

/// The text with the rule's block removed and nothing else changed. A block that closed the file
/// with no newline takes with it the newline the writing added before it.
pub fn remove_block(text: &str, id: &str) -> R<String> {
    let Some((mut s, e)) = find(text, id)? else {
        return Err(from_key("spacefiles.rules.no_block", &[("id", id)]));
    };
    if !text[..e].ends_with('\n') && s > 0 && text[..s].ends_with('\n') {
        s -= 1;
    }
    Ok(format!("{}{}", &text[..s], &text[e..]))
}

fn layer_change(p: &Project, space: &str, layer: &str) -> R<(String, String)> {
    let Some(rel) = layer_path(layer) else {
        return Err(from_key("spacefiles.rules.bad_layer", &[("layer", layer)]));
    };
    Ok((rel, layer_text(p, space, layer)))
}

/// Write the block of an accepted rule into a named layer file, on the accepted text of that layer, as
/// the one write function takes it (H-12). The event kind and fields are the caller's.
#[allow(clippy::too_many_arguments)]
pub fn write_rule_block(
    p: &Project,
    lock: &crate::lock::EngineLock,
    space: &str,
    layer: &str,
    id: &str,
    body: &str,
    event_kind: &str,
    fields: Value,
) -> R<Written> {
    let (rel, text) = layer_change(p, space, layer)?;
    let next = put_block(&text, id, body)?;
    write(
        p,
        lock,
        space,
        &[Change::put(&rel, next.into_bytes())],
        event_kind,
        fields,
    )
}

/// Remove the block of a retired rule from a layer file, leaving all other text as it was (H-12).
pub fn remove_rule_block(
    p: &Project,
    lock: &crate::lock::EngineLock,
    space: &str,
    layer: &str,
    id: &str,
    event_kind: &str,
    fields: Value,
) -> R<Written> {
    let (rel, text) = layer_change(p, space, layer)?;
    let next = remove_block(&text, id)?;
    write(
        p,
        lock,
        space,
        &[Change::put(&rel, next.into_bytes())],
        event_kind,
        fields,
    )
}

/// The fixed line above a rule section longer than `[rules] note_bytes`, with its size and layers;
/// `None` for a section within the limit. The section itself is never cut (D-64).
pub fn size_note(p: &Project, section_bytes: usize, layers: &[&str]) -> Option<String> {
    (section_bytes > p.policy.rules.note_bytes).then(|| {
        t(
            "spacefiles.rules.size_note",
            &[
                ("size", &section_bytes.to_string()),
                ("layers", &layers.join(", ")),
            ],
        )
    })
}

/// The sentence that opens the rule section of a role that files findings.
pub fn judges_sentence() -> String {
    t("spacefiles.rules.judges", &[])
}

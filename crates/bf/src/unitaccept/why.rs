//! What the human gives with an accept of findings (C-35, D-205, R-109): a reason, a follow-up, or both.
//! The four forms that accept findings call `read` before they write anything: an accept with neither is
//! refused, a follow-up that names no record of the space is refused, and so is a reason that begins with
//! the lead the engine itself writes before a follow-up (TH-29). The text is kept on the finding record
//! (`accept_reason`, `follow_up`) and in the `reason` of the accept event, led by `follow-up <ID>: ` when a
//! follow-up is named, so a reader of the event alone has both. `split`, `of_record` and `lines` are what
//! every place that shows an accepted finding reads it back with.

use crate::intent_links;
use crate::intents::Registry;
use crate::refusal::{from_key, R};
use crate::store::{s, Project};
use crate::strings::t;
use serde_json::Value;

/// The words a stored reason begins with when a follow-up is named: this lead, the ID, a colon.
const LEAD: &str = "follow-up ";

/// The reason and the follow-up of one accept, as the engine checked them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Why {
    /// The human's reason, trimmed; empty when only a follow-up was given.
    pub reason: String,
    /// The ID of the record that follows the finding up, as the human wrote it and the engine resolved it;
    /// empty when only a reason was given.
    pub follow_up: String,
}

impl Why {
    /// The text kept in the `reason` of an accept event: the reason, led by `follow-up <ID>: ` when a
    /// follow-up is named.
    pub fn stored(&self) -> String {
        if self.follow_up.is_empty() {
            return self.reason.clone();
        }
        format!("{LEAD}{}: {}", self.follow_up, self.reason)
            .trim_end()
            .to_string()
    }

    /// The lines a page or an output shows beside the outcome; none for an accept with neither.
    pub fn lines(&self) -> Vec<String> {
        lines(&self.reason, &self.follow_up)
    }

    /// Keep the reason and the follow-up on a finding record, clearing what an earlier accept left.
    pub fn keep(&self, rec: &mut Value) {
        let Some(o) = rec.as_object_mut() else {
            return;
        };
        for (key, val) in [
            ("accept_reason", &self.reason),
            ("follow_up", &self.follow_up),
        ] {
            if val.is_empty() {
                o.remove(key);
            } else {
                o.insert(key.to_string(), Value::String(val.clone()));
            }
        }
    }
}

/// Read what a call gave. `form` names the command for the refusal.
pub fn read(p: &Project, form: &str, reason: &str, follow_up: &str) -> R<Why> {
    let (reason, follow_up) = (reason.trim(), follow_up.trim());
    if reason.is_empty() && follow_up.is_empty() {
        return Err(from_key("accept_why.neither", &[("form", form)]));
    }
    if !split(reason).1.is_empty() {
        return Err(from_key("accept_why.lead", &[("form", form)]));
    }
    if !follow_up.is_empty() {
        resolve(p, form, follow_up)?;
    }
    Ok(Why {
        reason: reason.to_string(),
        follow_up: follow_up.to_string(),
    })
}

/// A follow-up names a record of the space: an ID of the intent in hand, or `<intent>:<ID>` of an approved
/// record of another intent, followed as a link between intents is.
fn resolve(p: &Project, form: &str, id: &str) -> R<()> {
    if id.contains(':') {
        let found = Registry::load(p)
            .map_err(|_| ())
            .and_then(|reg| intent_links::resolve(p, &reg, id).map_err(|_| ()));
        if found.is_ok() {
            return Ok(());
        }
        return Err(from_key(
            "accept_why.unknown",
            &[("form", form), ("id", &crate::strings::clean(id))],
        ));
    }
    match p.get_record(id) {
        Ok(Some(_)) => Ok(()),
        _ => Err(from_key(
            "accept_why.unknown",
            &[("form", form), ("id", &crate::strings::clean(id))],
        )),
    }
}

/// Take a stored reason apart into the reason and the follow-up of its `follow-up <ID>: ` lead. A text with
/// no lead is all reason.
pub fn split(stored: &str) -> (String, String) {
    let text = stored.trim();
    let Some(head) = text.get(..LEAD.len()) else {
        return (text.to_string(), String::new());
    };
    if !head.eq_ignore_ascii_case(LEAD) {
        return (text.to_string(), String::new());
    }
    let rest = &text[LEAD.len()..];
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    match rest[..end].strip_suffix(':') {
        Some(id) if !id.is_empty() => (rest[end..].trim().to_string(), id.to_string()),
        _ => (text.to_string(), String::new()),
    }
}

/// The reason and the follow-up a finding record holds from its accept; empty for an accept before this
/// change.
pub fn of_record(rec: &Value) -> (String, String) {
    (
        s(rec, "accept_reason").trim().to_string(),
        s(rec, "follow_up").trim().to_string(),
    )
}

/// The lines for a reason and a follow-up, each a key of `accept_why.toml`; none for an accept with neither.
pub fn lines(reason: &str, follow_up: &str) -> Vec<String> {
    let mut out = Vec::new();
    if !reason.trim().is_empty() {
        out.push(t("accept_why.line.reason", &[("reason", reason.trim())]));
    }
    if !follow_up.trim().is_empty() {
        out.push(t("accept_why.line.follow_up", &[("id", follow_up.trim())]));
    }
    out
}

/// The lines for a stored reason, as an accept event holds it.
pub fn lines_of_stored(stored: &str) -> Vec<String> {
    let (reason, follow_up) = split(stored);
    lines(&reason, &follow_up)
}

/// The lines of a human's accept as a block under a finding's line in a brief: each line indented to sit
/// under the list item, ended by a line break. Empty for no lines.
pub fn block(lines: &[String]) -> String {
    lines
        .iter()
        .map(|l| t("accept_why.brief.line", &[("line", l)]))
        .collect()
}

/// The block for a finding record's reason and follow-up; empty for an accept with neither, and for a
/// finding the judge accepted, whose record carries none.
pub fn block_of_record(rec: &Value) -> String {
    if s(rec, "outcome") != "accepted" {
        return String::new();
    }
    let (reason, follow_up) = of_record(rec);
    block(&lines(&reason, &follow_up))
}

/// The block for a stored reason, as an accept event holds it.
pub fn block_of_stored(stored: &str) -> String {
    block(&lines_of_stored(stored))
}

/// The `reason` of the human's event at a log position of one of the kinds given: empty when no such event
/// is there, or when the judge wrote it (its `by` is not empty).
pub fn human_reason_at(log: &[Value], seq: u64, kinds: &[&str]) -> String {
    log.iter()
        .find(|e| e["seq"].as_u64() == Some(seq) && kinds.contains(&s(e, "kind")))
        .filter(|e| s(e, "by").is_empty())
        .map(|e| s(e, "reason").trim().to_string())
        .unwrap_or_default()
}

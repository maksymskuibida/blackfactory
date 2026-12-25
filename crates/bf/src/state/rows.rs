//! Which lines are decisions on the human's words, and which message each names.

use serde_json::Value;

pub(crate) fn is_switch(kind: &str) -> bool {
    kind == "session.switched"
}

/// The head of a decision's row: the sequence of the message it names and its quoted words. None when the event is no decision (a mark of a used message, an event
/// that names no message, or one with no quote that is no switch).
pub(crate) fn row_head(ev: &Value) -> Option<(u64, &str)> {
    let kind = ev["kind"].as_str().unwrap_or("");
    // A mark of a used message is no decision: it never shows as a row.
    if kind == "message.used" {
        return None;
    }
    let tseq = ev["turn"].as_u64().or_else(|| ev["message"].as_u64())?;
    let quote = ev["quote"].as_str().unwrap_or("");
    if quote.is_empty() && !is_switch(kind) {
        return None;
    }
    Some((tseq, quote))
}

/// The sequence of the message a row event names, none for an event that is no row event.
pub fn row_turn(ev: &Value) -> Option<u64> {
    row_head(ev).map(|(t, _)| t)
}

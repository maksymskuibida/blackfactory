//! The rows of the audit view (D-41, S-21): each decision the human's words made, read from the log.
//!
//! A decision is an event that names the message it used (`turn`) and holds the quoted words (`quote`).
//! A row says what was decided, the ids it settled, the recorded day, the quoted words and the whole
//! message. A switch on the human's words is a row of the place it left and of the place it entered.

use serde_json::{json, Value};
use std::collections::HashMap;

/// What the audit view is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The decisions of one intent of one space.
    Intent { space: String, intent: String },
    /// The decisions of one space.
    Space { space: String },
}

const ID_FIELDS: &[&str] = &[
    "gate",
    "amend",
    "amends",
    "finding",
    "findings",
    "unit",
    "units",
    "checkpoint",
    "rules",
    "rule",
    "ids",
    "id",
    "space",
    "intent",
    "name",
];

fn strs(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) if !s.is_empty() => vec![s.clone()],
        Value::Array(a) => a
            .iter()
            .flat_map(|x| match x {
                Value::String(s) => vec![s.clone()],
                Value::Object(_) => x["id"].as_str().map(String::from).into_iter().collect(),
                _ => vec![],
            })
            .collect(),
        _ => vec![],
    }
}

/// The ids a decision event settled.
fn ids_of(ev: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // A word of the human names what it settled in its acts: a gate, changes by id, entries of the list.
    for act in ev["acts"].as_array().into_iter().flatten() {
        for f in ["gate", "items", "entries"] {
            // The word for a final gate that does not count settled no gate.
            if f == "gate" && ev["not_counted"].is_string() {
                continue;
            }
            for id in strs(&act[f]) {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
    }
    for f in ID_FIELDS {
        if let Some(v) = ev.get(*f) {
            for s in strs(v) {
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
    }
    out
}

fn is_switch(kind: &str) -> bool {
    kind == "session.switched"
}

/// The head of a decision's row: the sequence of the message it names and its quoted words. None when the event is no decision (a mark of a used message, an event
/// that names no message, or one with no quote that is no switch).
fn row_head(ev: &Value) -> Option<(u64, &str)> {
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

/// Every decision of the log that belongs to the scope, newest first, as fields.
pub fn rows(events: &[Value], scope: &Scope) -> Vec<Value> {
    let mut turns: HashMap<u64, &Value> = HashMap::new();
    for ev in events {
        if ev["kind"] == "human.turn" {
            if let Some(s) = ev["seq"].as_u64() {
                turns.insert(s, ev);
            }
        }
    }
    let mut out = Vec::new();
    for ev in events.iter().rev() {
        let kind = ev["kind"].as_str().unwrap_or("");
        let Some((tseq, quote)) = row_head(ev) else {
            continue;
        };
        // A creation, an archiving or an unarchiving of the registry stores the whole message with
        // the quote, since the message lies in the log of another place.
        if let Some(text) = ev["message"].as_str() {
            let ev_space = ev["space"].as_str().unwrap_or("");
            let belongs = match scope {
                Scope::Intent { space, intent } => {
                    kind.starts_with("intent.")
                        && ev["intent"].as_str() == Some(intent.as_str())
                        && ev_space == space
                }
                Scope::Space { space } => {
                    (kind.starts_with("space.") || kind.starts_with("intent.")) && ev_space == space
                }
            };
            if belongs {
                let mut row = json!({
                    "kind": kind,
                    "seq": ev["seq"],
                    "day": ev["at"].as_str().unwrap_or("").chars().take(10).collect::<String>(),
                    "ids": ids_of(ev),
                    "quote": quote,
                    "message": text,
                    "message_seq": tseq,
                });
                if let Some(q) = ev["question"].as_str() {
                    row["question"] = json!(q);
                }
                out.push(row);
            }
            continue;
        }
        let Some(turn) = turns.get(&tseq) else {
            continue;
        };
        let t_intent = turn["intent"].as_str().unwrap_or("");
        let t_space = turn["space"].as_str().unwrap_or("");
        let belongs = match scope {
            Scope::Intent { space, intent } => {
                if is_switch(kind) {
                    ev["from_intent"].as_str() == Some(intent.as_str())
                        || ev["to_intent"].as_str() == Some(intent.as_str())
                        || ev["intent"].as_str() == Some(intent.as_str())
                } else {
                    // A message with no intent is an older record and reads as the first intent's.
                    (t_intent.is_empty() && !is_workspace_kind(kind))
                        || (t_intent == intent && (t_space.is_empty() || t_space == space))
                }
            }
            Scope::Space { space } => {
                if is_switch(kind) {
                    ev["from_space"].as_str() == Some(space.as_str())
                        || ev["to_space"].as_str() == Some(space.as_str())
                } else {
                    is_workspace_kind(kind)
                        && (t_space.is_empty() || t_space == space)
                        && ev["space"].as_str().is_none_or(|s| s == space)
                }
            }
        };
        if !belongs {
            continue;
        }
        let mut row = json!({
            "kind": kind,
            "seq": ev["seq"],
            "day": ev["at"].as_str().unwrap_or("").chars().take(10).collect::<String>(),
            "ids": ids_of(ev),
            "quote": quote,
            "message": turn["text"],
            "message_seq": tseq,
        });
        let question = crate::gates::question_of(turn);
        if !question.is_empty() {
            row["question"] = json!(question);
        }
        if let Some(c) = ev["caution"].as_str().filter(|c| !c.is_empty()) {
            row["caution"] = json!(c);
        }
        if let Some(c) = ev["not_counted"].as_str() {
            row["not_counted"] = json!(c);
        }
        if let Some(r) = ev.get("read_as") {
            row["read_as"] = r.clone();
        }
        if is_switch(kind) {
            for f in ["from_space", "from_intent", "to_space", "to_intent"] {
                row[f] = ev[f].clone();
            }
        }
        out.push(row);
    }
    out
}

/// Decisions that belong to no intent: a space's policy and rules, files, archives, creations and the
/// switch of a session tied to no intent.
fn is_workspace_kind(kind: &str) -> bool {
    kind.starts_with("policy.")
        || kind.starts_with("rule")
        || kind.starts_with("space.")
        || kind.starts_with("spacefiles.")
        || kind.starts_with("archive")
        || kind.starts_with("unarchive")
        || kind.starts_with("intent.archive")
        || kind.starts_with("intent.unarchive")
}

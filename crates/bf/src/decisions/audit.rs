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
    // The findings of a checkpoint's review settled by the human, each by an id that says its review:
    // `K-1/r1.2` for the checkpoint's own review, `K-1/f1.2` for a fix's review (R-30).
    if let (Some(k), Some(list)) = (
        ev["checkpoint"].as_str(),
        ev["ids"]
            .as_array()
            .or_else(|| ev["finding_ids"].as_array()),
    ) {
        let word = if ev["kind"]
            .as_str()
            .is_some_and(|x| x.contains("fix.finding"))
        {
            'f'
        } else {
            'r'
        };
        for x in list {
            if let (Some(r), Some(i)) = (x["round"].as_u64(), x["index"].as_u64()) {
                out.push(format!("{k}/{word}{r}.{i}"));
            }
        }
        // The findings alone: the checkpoint they belong to is no id the decision settled.
        if !out.is_empty() {
            return out;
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

/// The head of a decision's row: whether the event used a picked fix's words, the sequence of the message
/// it names and its quoted words. None when the event is no decision (a mark of a used message, an event
/// that names no message, or one with no quote that is no switch).
fn row_head(ev: &Value) -> Option<(bool, u64, &str)> {
    let kind = ev["kind"].as_str().unwrap_or("");
    // A mark of a used message is no decision: it never shows as a row.
    if kind == "message.used" {
        return None;
    }
    // A fix the human picked findings for names its words in `human` (R-30).
    let picked = kind == "checkpoint.fix.open" && ev["human"]["turn"].is_u64();
    let tseq = ev["turn"]
        .as_u64()
        .or_else(|| ev["message"].as_u64())
        .or_else(|| ev["human"]["turn"].as_u64().filter(|_| picked))?;
    let quote = if picked {
        ev["human"]["quote"].as_str().unwrap_or("")
    } else {
        ev["quote"].as_str().unwrap_or("")
    };
    if quote.is_empty() && !is_switch(kind) {
        return None;
    }
    Some((picked, tseq, quote))
}

/// Whether an event is a decision the audit view may show as a row: the test `rows` makes before it builds one.
pub fn is_row_event(ev: &Value) -> bool {
    row_head(ev).is_some()
}

/// The sequence of the message a row event names, none for an event that is no row event.
pub fn row_turn(ev: &Value) -> Option<u64> {
    row_head(ev).map(|(_, t, _)| t)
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
        let Some((picked, tseq, quote)) = row_head(ev) else {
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
                out.push(json!({
                    "kind": kind,
                    "seq": ev["seq"],
                    "day": ev["at"].as_str().unwrap_or("").chars().take(10).collect::<String>(),
                    "ids": ids_of(ev),
                    "quote": quote,
                    "message": text,
                    "message_seq": tseq,
                }));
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
        if let Some(r) = ev.get("read_as") {
            row["read_as"] = r.clone();
        }
        // A finding the human filed or edited: its wording, and for an edit the wording it replaced.
        if let Some(w) = ev["wording"].as_str().filter(|w| !w.is_empty()) {
            row["wording"] = json!(w);
        }
        if let Some(b) = ev["before"]["text"].as_str() {
            row["earlier"] = json!(b);
        }
        // What became of the findings the event settled (R-30).
        let fate = ev["fate"].as_str().or(match kind {
            "review.finding.accept" | "unit.finding.accept" => Some("accepted"),
            "checkpoint.fix.open" if picked => Some("to_fix"),
            _ => None,
        });
        if let Some(f) = fate {
            row["fate"] = json!(f);
            row["reason"] = ev["reason"].clone();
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

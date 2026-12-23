//! What the human said to a gate, as every place that shows the gate tells it: the words that were taken, the
//! whole message, and a caution when the message also holds a word that points the other way. For a final gate
//! also what was read again for the word ([`read_again`]), and in what it differs from the page.

use super::events::{content_from_json, content_json};
use super::gather::Gathered;
use crate::decisions::{caution, Decide, Words};
use crate::flow::decide::{Act, Content, Ev, GateKind, Outdated};
use crate::flow::fingerprint::promise_set_hash;
use crate::store::{git_dir_of, Project};
use crate::strings::t;
use crate::verify::content::{folder_content, places_of, Place};
use serde_json::{json, Value};
use std::path::PathBuf;

/// The human's word for a gate as it was opened last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub turn: u64,
    pub quote: String,
    /// The whole message the quote was taken from.
    pub message: String,
    /// The question the message answers, when the human picked it in a question box; empty for a typed one.
    pub question: String,
    /// Empty when nothing in the message points the other way.
    pub caution: String,
}

/// The caution for a message and what it settles: a "no" beside an approval, or a "yes" beside a redo alone.
pub fn caution_of(p: &Project, message: &str, acts: &[Act]) -> String {
    let agrees = acts.iter().any(|a| {
        matches!(
            a,
            Act::ApproveGate { .. }
                | Act::ApproveChanges { .. }
                | Act::Seen
                | Act::Keep { .. }
                | Act::LoosenMode
        )
    });
    let redo = acts
        .iter()
        .any(|a| matches!(a, Act::Redo { .. } | Act::RedoChanges { .. }));
    let words = Words::of(&p.policy.human);
    match (agrees, redo) {
        (true, _) => caution(message, Decide::Approve, &words),
        (false, true) => caution(message, Decide::Reject, &words),
        (false, false) => String::new(),
    }
}

/// The lines that show the words, for a command that tells of them.
pub fn lines(s: &Said) -> Vec<String> {
    let mut out = vec![t("flowcmd.said.quote", &[("quote", &s.quote)])];
    if !s.question.is_empty() {
        out.push(t("flowcmd.said.question", &[("question", &s.question)]));
    }
    if s.message.trim() != s.quote.trim() {
        out.push(t("flowcmd.said.message", &[("message", &s.message)]));
    }
    if !s.caution.is_empty() {
        out.push(t("flowcmd.said.caution", &[("caution", &s.caution)]));
    }
    out
}

/// The same as fields of a JSON answer.
pub fn put(value: &mut Value, s: &Said) {
    value["human_turn"] = json!(s.turn);
    value["quote"] = json!(s.quote);
    value["human_message"] = json!(s.message);
    value["caution"] = json!(s.caution);
    if !s.question.is_empty() {
        value["question"] = json!(s.question);
    }
}

/// What Claude does about a final gate that does not count.
pub fn outdated_next(d: &Outdated) -> String {
    let key = match d.verify_again() {
        true => "flowcmd.outdated.next.verify",
        false => "flowcmd.outdated.next.open",
    };
    t(key, &[])
}

/// The sentence on a final gate that has the human's word and does not count.
pub fn outdated_line(gate: &str, d: &Outdated) -> String {
    let parts = [
        ("name", gate),
        ("why", &outdated_words(d)),
        ("next", &outdated_next(d)),
    ];
    t("flowcmd.outdated.line", &parts)
}

/// Why the human's word for a final gate does not count.
pub fn outdated_words(d: &Outdated) -> String {
    [
        (d.content, "flowcmd.outdated.content"),
        (d.unclean, "flowcmd.outdated.unclean"),
        (d.promises, "flowcmd.outdated.promises"),
        (d.unread, "flowcmd.outdated.unread"),
        (d.older, "flowcmd.outdated.older"),
        (d.verification, "flowcmd.outdated.verification"),
        (d.redo, "flowcmd.outdated.redo"),
        (d.elsewhere, "flowcmd.outdated.elsewhere"),
    ]
    .iter()
    .filter(|(holds, _)| *holds)
    .map(|(_, key)| t(key, &[]))
    .chain(
        [
            (&d.left_out, "flowcmd.outdated.left_out"),
            (&d.newer, "flowcmd.outdated.newer"),
            (&d.changed, "flowcmd.outdated.changed"),
        ]
        .iter()
        .filter(|(ids, _)| !ids.is_empty())
        .map(|(ids, key)| t(key, &[("ids", &ids.join(", "))])),
    )
    .collect::<Vec<_>>()
    .join("; ")
}

// ---- the checkout of a final gate ----

/// The folders a final gate was opened from, as its line keeps them.
pub fn checkouts_json(places: &[Place]) -> Value {
    places
        .iter()
        .map(|p| json!({"repo": p.repo, "dir": p.dir.display().to_string(), "whole": p.whole}))
        .collect()
}

fn checkouts(line: &Value) -> Vec<Place> {
    line["checkouts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            Some(Place {
                repo: c["repo"].as_str()?.to_string(),
                dir: PathBuf::from(c["dir"].as_str()?),
                whole: c["whole"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

/// What stands in the checkout of a final gate now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Again {
    /// None when a folder does not read, or is gone and the checkout here does not stand for it ([`read_here`]).
    pub content: Option<Content>,
    pub set_hash: String,
}

/// Whether a checkout is gone: its folder is not there, or is no checkout any more.
fn gone(place: &Place) -> bool {
    !place.dir.is_dir() || git_dir_of(&place.dir).is_none()
}

/// The content of a gate whose checkout is gone, as with the machine it was opened on, or is not clean any more: the
/// checkout the command runs in stands for each such folder. It counts only as a clean checkout of the files the page
/// showed.
fn read_here(p: &Project, places: Vec<Place>, line: &Value) -> Option<Content> {
    let showed = line.get("content").filter(|c| c.is_object())?;
    let here = places_of(p, &[]).ok()?;
    let mut read = Vec::new();
    for place in places {
        let stays = !gone(&place) && folder_content(std::slice::from_ref(&place)).ok()?.clean;
        read.push(match stays {
            true => place,
            false => here.iter().find(|h| h.repo == place.repo)?.clone(),
        });
    }
    let content = folder_content(&read).ok()?;
    (content.clean && content.same_as(&content_from_json(showed))).then_some(content)
}

/// Read again what the page of a final gate was about: the content of the checkout the gate was opened from, or of
/// the one that stands for it ([`read_here`]), and the promises. None for a gate of another kind.
pub fn read_again(p: &Project, g: &Gathered, lines: &[Value], gate: &str) -> Option<Again> {
    let kind = g.log.opened.iter().rev().find(|o| o.gate == gate)?.kind;
    if kind != GateKind::Final {
        return None;
    }
    let line = lines
        .iter()
        .rev()
        .find(|l| l["kind"] == super::events::GATE_OPENED && l["gate"] == gate);
    let content = line.and_then(|line| {
        let places = checkouts(line);
        if places.is_empty() {
            return None;
        }
        if places.iter().any(gone) {
            return read_here(p, places, line);
        }
        let there = folder_content(&places).ok()?;
        match there.clean {
            true => Some(there),
            false => read_here(p, places, line).or(Some(there)),
        }
    });
    Some(Again {
        content,
        set_hash: promise_set_hash(&g.promises),
    })
}

impl Again {
    /// The event the deciding function reads before the word of `turn`.
    pub fn event(&self, turn: u64, gate: &str) -> Ev {
        Ev::Reread {
            turn,
            gate: gate.to_string(),
            content: self.content.clone(),
            set_hash: self.set_hash.clone(),
        }
    }

    pub fn json(&self) -> Value {
        let content = self.content.as_ref().map(|c| {
            let mut v = content_json(c);
            v["clean"] = json!(c.clean);
            v
        });
        json!({
            "content": content,
            "set_hash": self.set_hash,
        })
    }

    /// The reading a line of a word holds. A line that does not say whether the checkout was clean is from an engine
    /// that did not look, and what it approved stays approved.
    pub fn of_line(line: &Value) -> Option<Again> {
        let v = line.get("final")?;
        Some(Again {
            content: v.get("content").filter(|c| c.is_object()).map(|c| Content {
                clean: c["clean"].as_bool().unwrap_or(true),
                ..content_from_json(c)
            }),
            set_hash: v["set_hash"].as_str().unwrap_or("").to_string(),
        })
    }
}

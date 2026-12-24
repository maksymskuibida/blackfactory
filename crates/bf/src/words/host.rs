//! Who wrote a text: the human, the harness itself, or another session, by its form alone.

use crate::adapter::DATA;
use crate::strings::{self, t};
use serde_json::{json, Value};

/// Host-written elements that are a prompt only when they are the WHOLE prompt (a message of the human
/// that quotes one inside other words is still theirs): the tag and the names of its closing forms.
const HOST_ELEMENTS: &[(&str, &str)] = &[
    ("task-notification", "sweep_core.gates.top.1"),
    ("agent-message", "sweep_core.gates.top.2"),
    ("cross-session-message", "sweep_core.gates.top.3"),
    ("side-sessions-event", "sweep_core.gates.top.4"),
    ("ci-monitor-event", "sweep_core.gates.top.5"),
];

const QUIT_SENTENCE: &str =
    "The app was quit while you were working. Please continue from where you left off.";

/// The prompt without the `<system-reminder>` blocks the host puts in front of it.
fn without_reminders(text: &str) -> (&str, bool) {
    let mut t = text.trim();
    let mut stripped = false;
    while let Some(rest) = t.strip_prefix("<system-reminder>") {
        match rest.find("</system-reminder>") {
            Some(end) => {
                t = rest[end + "</system-reminder>".len()..].trim();
                stripped = true;
            }
            None => break,
        }
    }
    (t, stripped)
}

/// The human's own words of a prompt: what follows the `<system-reminder>` blocks the host puts in front of
/// it. The turn is recorded with them, and the flag's part of the turn, the required-model line and the
/// check of a pending note read them; text in a block is never the human's. A prompt with no block in
/// front is returned as it is.
pub fn typed_words(text: &str) -> &str {
    match without_reminders(text) {
        (words, true) => words,
        _ => text,
    }
}

/// Is the whole prompt one of the host's own forms? Names the form. Anchored at both ends for the
/// element forms, so a human message that contains or quotes a block is not matched.
pub fn host_form(text: &str) -> Option<String> {
    let (t, stripped) = without_reminders(text);
    if t.is_empty() {
        return if stripped {
            Some(strings::t("sweep_core.gates.host_form.1", &[]))
        } else {
            None
        };
    }
    if t == QUIT_SENTENCE {
        return Some(strings::t("sweep_core.gates.host_form.2", &[]));
    }
    for lead in ["Background", "Task"] {
        let head = strings::t("sweep_core.gates.host_form.3", &[("lead", lead)]);
        if let Some(rest) = t.strip_prefix(&head) {
            if rest.starts_with('\n') || rest.starts_with("\r\n") {
                return Some(strings::t("sweep_core.gates.host_form.4", &[]));
            }
        }
    }
    for (name, what) in HOST_ELEMENTS {
        let what = strings::t(what, &[]);
        // `<name ...>` with an optional `\` and `~` before the name, and a matching close tag.
        let Some(rest) = t.strip_prefix('<') else {
            continue;
        };
        let rest = rest.trim_start_matches(['\\', '~']);
        let Some(after) = rest.strip_prefix(name) else {
            continue;
        };
        if !(after.starts_with('>') || after.starts_with(char::is_whitespace)) {
            continue;
        }
        let closes = [
            format!("</{name}>"),
            format!("<~/{name}>"),
            format!("<\\~/{name}>"),
        ];
        // The first close tag must be the end of the prompt: one element, not an element and more.
        let first = closes
            .iter()
            .filter_map(|c| after.find(c.as_str()).map(|p| (p, c.len())))
            .min();
        if let Some((p, len)) = first {
            if after[p + len..].trim().is_empty() {
                return Some(strings::t(
                    "sweep_core.gates.element_of",
                    &[("what", &what), ("name", name)],
                ));
            }
        }
    }
    None
}

/// Wrapper tags that mark text written by a program or another session, not typed by the human.
const MACHINE_TAGS: &[&str] = &[
    "system-reminder",
    "task-notification",
    "side-sessions-event",
    "ci-monitor-event",
    "local-command-stdout",
    "local-command-caveat",
    "user-prompt-submit-hook",
    "teammate-message",
    "cross-session-message",
    "agent-message",
    "channel",
];

/// Wrappers that mark a prompt as the host's when it STARTS with one (no closing form is checked).
const PREFIX_TAGS: &[&str] = &[
    "local-command-stdout",
    "local-command-caveat",
    "user-prompt-submit-hook",
    "teammate-message",
    "channel",
];

pub(crate) fn machine_tag_prefix(text: &str) -> Option<String> {
    let (t, _) = without_reminders(text);
    machine_tag(t).filter(|tag| PREFIX_TAGS.contains(&tag.as_str()))
}

/// Can this recorded turn never be the human's? An older build recorded some host messages (a
/// subagent's hand-back, another session's message) as human turns; replay treats them as used.
pub fn recorded_text_is_host(text: &str) -> bool {
    host_form(text).is_some()
        || machine_tag_prefix(text).is_some()
        || machine_tag(text)
            .map(|t| matches!(t.as_str(), "agent-message" | "cross-session-message"))
            .unwrap_or(false)
}

/// Whether the text is a message of another session: its brief, or the wrapper around what it sent. A
/// notification of a task and a text of the harness itself are not.
pub fn text_of_another_session(text: &str) -> bool {
    let (words, _) = without_reminders(text);
    nested_form(words)
        || machine_tag(words)
            .is_some_and(|t| matches!(t.as_str(), "cross-session-message" | "teammate-message"))
}

/// The wrapper tag a program or another session puts around its text, when the text starts with one
/// (after leading whitespace; a `\` or `~` between `<` and the name is allowed). The human's own pasted
/// text arrives as `<pasted_content` and is not one.
pub fn machine_tag(text: &str) -> Option<String> {
    let rest = text.trim_start().strip_prefix('<')?;
    let rest = rest.trim_start_matches(['\\', '~']);
    let tag: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if MACHINE_TAGS.contains(&tag.as_str()) {
        Some(tag)
    } else {
        None
    }
}

/// What the human picked or typed in a question box: each question with its answer, in the order they were
/// asked. Nothing comes back for a call that is not the main session's own, or for a box that was closed
/// with no answer.
pub fn picked_answers(payload: &Value) -> Vec<(String, String)> {
    let tool = payload["tool_name"].as_str().unwrap_or("");
    let is_box = DATA.question_tools.iter().any(|q| q.tool == tool);
    if !is_box || is_subagent(payload) || payload_session(payload).is_empty() {
        return Vec::new();
    }
    let parsed;
    let response = match &payload["tool_response"] {
        Value::String(text) => {
            parsed = serde_json::from_str::<Value>(text).unwrap_or(Value::Null);
            &parsed
        }
        other => other,
    };
    fn said(v: &Value) -> Vec<String> {
        match v {
            Value::String(x) if !x.trim().is_empty() => vec![x.trim().to_string()],
            Value::Array(a) => a.iter().flat_map(said).collect(),
            _ => Vec::new(),
        }
    }
    let mut out = Vec::new();
    for q in payload["tool_input"]["questions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let question = q["question"].as_str().unwrap_or("");
        // The question that older runs asked has events of its own for its two answers (`hooks`).
        if question.trim() == legacy_question() {
            continue;
        }
        let mut words = said(&response["answers"][question]).join(", ");
        // A note is typed by the human beside the pick.
        for note in said(&response["annotations"][question]["notes"]) {
            if !words.is_empty() {
                words.push('\n');
            }
            words.push_str(&note);
        }
        if !words.is_empty() {
            out.push((question.trim().to_string(), words));
        }
    }
    out
}

/// The question a recorded message answers, empty for a typed one.
pub fn question_of(turn: &Value) -> String {
    let asked = turn["picked"].as_array().into_iter().flatten();
    asked
        .filter_map(|x| x["question"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The session id of a hook payload, or an empty text for a payload that carries none (D-51).
pub fn payload_session(payload: &Value) -> &str {
    match payload.get("session_id").and_then(|v| v.as_str()) {
        Some(s) if !s.trim().is_empty() => s,
        _ => "",
    }
}

pub(crate) fn nested_form(prompt: &str) -> bool {
    let p = prompt.trim_start();
    DATA.nested_forms.iter().any(|f| p.starts_with(f))
}

pub(crate) fn is_subagent(payload: &Value) -> bool {
    DATA.subagent_fields.iter().any(|k| {
        payload
            .get(*k)
            .map(|v| !v.is_null() && v != &json!(false) && v != &json!(""))
            .unwrap_or(false)
    })
}

/// The question that older runs asked: an answer to it still counts, it is never shown.
pub(crate) fn legacy_question() -> String {
    t(
        "absent.release_question.legacy",
        &[
            ("yes", &t("absent.answer_yes", &[])),
            ("stay", &t("absent.answer_stay", &[])),
        ],
    )
}

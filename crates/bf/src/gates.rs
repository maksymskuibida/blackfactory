//! The human's turns: which prompt is the human's, and what is recorded of it.

use crate::events::{self};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use serde_json::{json, Value};
use std::path::Path;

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

/// The id the harness gave this prompt, when it gave one.
fn prompt_id(payload: &Value) -> Option<&str> {
    payload
        .get("prompt_id")
        .or_else(|| payload.get("promptId"))
        .and_then(|v| v.as_str())
        .filter(|p| !p.is_empty())
}

/// What the transcript row for this prompt says about who wrote it.
enum Origin {
    Host(String),
    Human,
}

/// The row's own marks, when the row can be found (same prompt id and exactly this text). Host:
/// `promptSource` = `system`; `turnOrigin` = `task_notification` or `peer`; `origin.kind` =
/// `task-notification`, `coordinator`, `peer` or `auto-continuation`. Human: `origin.kind` or
/// `turnOrigin` = `human`, or `promptSource` = `typed`. A row with neither mark decides nothing, and
/// neither does a missing row (the transcript may be written after the hook runs).
fn transcript_origin(payload: &Value, prompt: &str) -> Option<Origin> {
    let tp = payload.get("transcript_path").and_then(|v| v.as_str())?;
    let same = |said: &str| said.trim() == prompt.trim();
    origin_in(Path::new(tp), prompt_id(payload)?, same)
}

/// The mark by which the harness says that this recorded message was not typed: written by the harness itself or
/// sent by another session. The prompt hook mostly runs before the row is written, so the row is read again when
/// the words are used. `None` with no such row, which decides nothing.
pub fn not_typed(p: &Project, session: &str, pid: &str, text: &str) -> Option<String> {
    let plain = |s: &str| !s.is_empty() && !s.contains(['/', '\\']) && !s.starts_with('.');
    if !plain(session) || pid.is_empty() {
        return None;
    }
    let name = format!("{session}.jsonl");
    let root = expand_home(&p.policy.human.transcript_root);
    let folders = std::fs::read_dir(root).ok()?.flatten().map(|e| e.path());
    // The turn holds the words without the blocks in front of them, and the row holds the whole prompt.
    let holds = |said: &str| said.contains(text.trim());
    let mut origins = folders.filter_map(|d| origin_in(&d.join(&name), pid, holds));
    match origins.next()? {
        Origin::Host(mark) => Some(mark),
        Origin::Human => None,
    }
}

/// What the row of a prompt says, found by the id of the prompt and its text.
fn origin_in(file: &Path, pid: &str, same: impl Fn(&str) -> bool) -> Option<Origin> {
    let text = std::fs::read_to_string(file).ok()?;
    for line in text.lines().rev() {
        if !line.contains(pid) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let id = v
            .get("promptId")
            .or_else(|| v.get("prompt_id"))
            .and_then(|x| x.as_str());
        if id != Some(pid) {
            continue;
        }
        let said = match &v["message"]["content"] {
            Value::String(x) => x.clone(),
            Value::Array(a) => a
                .iter()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => continue,
        };
        if !same(&said) {
            continue;
        }
        let g = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let kind = v["origin"]["kind"].as_str().unwrap_or("").to_string();
        let (source, turn) = (g("promptSource"), g("turnOrigin"));
        if kind == "human" || turn == "human" || source == "typed" {
            return Some(Origin::Human);
        }
        if source == "system"
            || matches!(turn.as_str(), "task_notification" | "peer")
            || matches!(
                kind.as_str(),
                "task-notification" | "coordinator" | "peer" | "auto-continuation"
            )
        {
            // The mark of another session says more than that the message was not typed, so it is named first.
            let peer = |k: &str| matches!(k, "peer" | "coordinator");
            let mark = if source == "system" && !peer(&turn) && !peer(&kind) {
                "promptSource = system".to_string()
            } else if !turn.is_empty() && !peer(&kind) {
                format!("turnOrigin = {turn}")
            } else {
                format!("origin.kind = {kind}")
            };
            return Some(Origin::Host(mark));
        }
        return None;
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

fn machine_tag_prefix(text: &str) -> Option<String> {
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

/// Whether a mark of a transcript row (`origin_in`) says that another session sent the message, and not that the
/// harness wrote it.
fn is_peer_mark(mark: &str) -> bool {
    mark.ends_with("= peer") || mark.ends_with("= coordinator")
}

/// Whether the text is a message of another session: its brief, or the wrapper around what it sent. A
/// notification of a task and a text of the harness itself are not.
pub fn text_of_another_session(text: &str) -> bool {
    let (words, _) = without_reminders(text);
    crate::absent::nested_form(words)
        || machine_tag(words)
            .is_some_and(|t| matches!(t.as_str(), "cross-session-message" | "teammate-message"))
}

/// Whether the transcript marks a recorded message as sent by another session.
pub fn sent_by_another_session(p: &Project, session: &str, pid: &str, text: &str) -> bool {
    not_typed(p, session, pid, text).is_some_and(|mark| is_peer_mark(&mark))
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

/// Decide whether a UserPromptSubmit payload is a message the human typed.
/// Returns Ok(text) or Err(reason).
pub fn classify_prompt(
    payload: &Value,
    project_root: &str,
    pol: &crate::store::HumanPol,
) -> Result<(String, &'static str), String> {
    match payload.get("hook_event_name").and_then(|v| v.as_str()) {
        Some("UserPromptSubmit") => {}
        Some(h) => {
            return Err(strings::t(
                "sweep_core.gates.classify_prompt.1",
                &[("h", h)],
            ))
        }
        None => return Err(strings::t("sweep_core.gates.classify_prompt.2", &[])),
    }
    // A payload with no `session_id` is the human's message with no session id (D-51); the policy's list
    // of sessions, when it has one, refuses it below, since nothing shows it came from a listed session.
    for key in [
        "agent_id",
        "agent_type",
        "parent_tool_use_id",
        "subagent",
        "agent_name",
    ] {
        if payload
            .get(key)
            .map(|v| !v.is_null() && v != &json!(false) && v != &json!(""))
            .unwrap_or(false)
        {
            return Err(strings::t(
                "sweep_core.gates.classify_prompt.3",
                &[("key", key)],
            ));
        }
    }
    if let Some(src) = payload.get("source").and_then(|v| v.as_str()) {
        if !matches!(src, "user" | "keyboard" | "typed" | "human") {
            return Err(strings::t(
                "sweep_core.gates.classify_prompt.4",
                &[("src", src)],
            ));
        }
    }
    let text = payload
        .get("prompt")
        .or_else(|| payload.get("user_prompt"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| strings::t("sweep_core.gates.classify_prompt.5", &[]).to_string())?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(strings::t("sweep_core.gates.classify_prompt.6", &[]));
    }
    // Who wrote this prompt? The transcript row for it, when it can be found, says so by its own marks;
    // without a decisive mark the words decide: the whole prompt must be one of the host's own forms.
    match transcript_origin(payload, text) {
        Some(Origin::Host(why)) => {
            return Err(strings::t(
                "sweep_core.gates.classify_prompt.7",
                &[("why", &why.to_string())],
            ))
        }
        Some(Origin::Human) => {}
        None => {
            if let Some(form) = host_form(text) {
                return Err(strings::t(
                    "sweep_core.gates.classify_prompt.8",
                    &[("form", &form.to_string())],
                ));
            }
            if let Some(tag) = machine_tag_prefix(text) {
                return Err(strings::t(
                    "sweep_core.gates.classify_prompt.9",
                    &[("tag", &tag.to_string())],
                ));
            }
        }
    }
    refuse_place(payload, project_root, pol)?;
    let strict = pol.transcript_match == "strict";
    let check = transcript_status(payload, &pol.transcript_root);
    if strict && check != "match" {
        return Err(strings::t(
            "sweep_core.gates.classify_prompt.13",
            &[("check", check)],
        ));
    }
    // The turn holds the human's words only; the host's own message and the transcript row were judged
    // above on the whole prompt.
    Ok((typed_words(text).to_string(), check))
}

/// Why the place or the session of a payload keeps its words from being the human's: a folder outside the
/// project, a working copy, or a session the policy's list does not name.
fn refuse_place(
    payload: &Value,
    project_root: &str,
    pol: &crate::store::HumanPol,
) -> Result<(), String> {
    let policy_sessions = &pol.sessions;
    if let Some(cwd) = payload.get("cwd").and_then(|v| v.as_str()) {
        // A session in a git worktree's copy of the workspace speaks in the main checkout (C-1).
        let real = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.into());
        // The project's own path has every link followed, so the folder's has too.
        let in_main = crate::store::layout::as_in_main(&real);
        let cwd = in_main.as_path();
        if !project_root.is_empty() {
            if !Path::new(cwd).starts_with(project_root) {
                return Err(strings::t("sweep_core.gates.classify_prompt.10", &[]));
            }
            if crate::store::layout::as_in_main(Path::new(cwd))
                .starts_with(crate::store::layout::work_root(Path::new(project_root)))
            {
                return Err(strings::t("sweep_core.gates.classify_prompt.11", &[]));
            }
        }
    }
    if !policy_sessions.is_empty() {
        let sid = payload_session(payload);
        if !policy_sessions.iter().any(|x| x == sid) {
            return Err(strings::t("sweep_core.gates.classify_prompt.12", &[]));
        }
    }
    Ok(())
}

/// What the human picked or typed in a question box: each question with its answer, in the order they were
/// asked. Nothing comes back for a call that is not the main session's own, or for a box that was closed
/// with no answer.
pub fn picked_answers(payload: &Value) -> Vec<(String, String)> {
    let tool = payload["tool_name"].as_str().unwrap_or("");
    let is_box = crate::adapter::DATA
        .question_tools
        .iter()
        .any(|q| q.tool == tool);
    if !is_box || crate::absent::is_subagent(payload) || payload_session(payload).is_empty() {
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
        if question.trim() == crate::absent::legacy_question() {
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

/// Record what the human picked in a question box, in the spool like typed messages: one message for each
/// question, because an answer speaks of its own question alone. The text holds only the human's answer; what
/// was asked lies in a field of its own, because Claude wrote it. Returns whether a message was recorded. A
/// project that asks for a match with the transcript takes typed messages only: the transcript holds no line
/// of the human for a pick.
pub fn picked_answer_spooled(cx: &Cx, payload: &Value, unplaced: bool) -> R<bool> {
    let p = &cx.project().clone();
    let answers = picked_answers(payload);
    if answers.is_empty()
        || p.policy.human.transcript_match == "strict"
        || refuse_place(payload, &p.root.to_string_lossy(), &p.policy.human).is_err()
    {
        return Ok(false);
    }
    let session = payload_session(payload);
    // Two settings files that each name the hook deliver one answer twice. The call's own id goes with the
    // turn as its prompt id, with the place of the question after the first, and the second is dropped when
    // the log is written.
    let call = payload["tool_use_id"].as_str().unwrap_or("");
    for (i, (question, answer)) in answers.iter().enumerate() {
        let mut fields = turn_fields(cx, session, answer, payload, "absent");
        if !call.is_empty() {
            fields["prompt_id"] = match i {
                0 => json!(call),
                _ => json!(format!("{call}#{i}")),
            };
        }
        fields["picked"] = json!([{"question": question, "answer": answer}]);
        crate::turn_spool::put(p, "human.turn", fields, unplaced)?;
    }
    Ok(true)
}

/// The question a recorded message answers, empty for a typed one.
pub fn question_of(turn: &Value) -> String {
    let asked = turn["picked"].as_array().into_iter().flatten();
    asked
        .filter_map(|x| x["question"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn expand_home(p: &str) -> String {
    match p.strip_prefix("~/") {
        Some(_) => crate::session::home::resolve_tilde(p)
            .map(|h| h.to_string_lossy().into_owned())
            .unwrap_or_default(),
        None => p.to_string(),
    }
}

/// What the transcript says about this prompt, for information: `absent` when the payload names no
/// transcript, or the file does not exist or is not under the harness's transcript root; `unparsed`
/// when no human message could be read in it; `match` when the last human message is the prompt;
/// `differs` when it is another message (the harness may write the file only after the hook runs).
pub fn transcript_status(payload: &Value, root: &str) -> &'static str {
    let tp = payload
        .get("transcript_path")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if tp.is_empty() {
        return "absent";
    }
    let (Ok(canon_tp), Ok(canon_root)) = (
        std::fs::canonicalize(tp),
        std::fs::canonicalize(expand_home(root)),
    ) else {
        return "absent";
    };
    if !canon_tp.is_file() || !canon_tp.starts_with(&canon_root) {
        return "absent";
    }
    transcript_check(payload)
}

/// The human's lines in a transcript: type `user`, not a tool result, not a meta line.
pub fn transcript_says(path: &str, prompt: &str) -> &'static str {
    let Ok(text) = std::fs::read_to_string(path) else {
        return "unparsed";
    };
    for line in text.lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v["type"] != "user" || v["isMeta"] == true {
            continue;
        }
        let c = &v["message"]["content"];
        let said = match c {
            Value::String(x) => x.clone(),
            Value::Array(a) => {
                if a.iter().any(|b| b["type"] == "tool_result") {
                    continue;
                }
                a.iter()
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            _ => continue,
        };
        return if said.trim() == prompt.trim() {
            "match"
        } else {
            "differs"
        };
    }
    "unparsed"
}

pub fn transcript_check(payload: &Value) -> &'static str {
    match (
        payload.get("transcript_path").and_then(|v| v.as_str()),
        payload.get("prompt").and_then(|v| v.as_str()),
    ) {
        (Some(tp), Some(prompt)) => transcript_says(tp, prompt),
        _ => "unparsed",
    }
}

/// The session id of a hook payload, or an empty text for a payload that carries none (D-51).
pub fn payload_session(payload: &Value) -> &str {
    match payload.get("session_id").and_then(|v| v.as_str()) {
        Some(s) if !s.trim().is_empty() => s,
        _ => "",
    }
}

/// Whether an earlier turn of the same session id in the log the message is written to was given the
/// notice; for a message with no session id, an earlier message with no session id (D-51, D-52).
fn earlier_notice(cx: &Cx, session: &str, has_intent: bool) -> bool {
    let p = cx.project();
    let log = if has_intent {
        cx.log()
    } else {
        cx.workspace_log()
    };
    let noticed = |e: &Value| {
        e["kind"] == "human.turn"
            && e["notice"].as_bool() == Some(true)
            && e["session"].as_str().unwrap_or("") == session
    };
    // A message still in the spool counts as it will lie in the log, before this one.
    log.is_ok_and(|l| {
        l.events.iter().any(noticed) || crate::turn_spool::spooled_for(p, &l).iter().any(noticed)
    })
}

/// Record a human turn from the hook payload. Returns Ok(Some(event)) or Ok(None) when rejected.
/// The fields of a recorded message (D-52): the words, the session id of the payload, the space and
/// the intent the session works on (none for a session tied to nothing), the count of the workspace
/// log, whether the notice was given with it, whether an earlier message of the same session in the
/// same log was given it, and the conductor mark of the session's file. It holds no mark of a tie: the
/// engine ties nothing on its own (D-51).
fn turn_fields(cx: &Cx, session: &str, text: &str, payload: &Value, transcript: &str) -> Value {
    let p = &cx.project().clone();
    // The conductor mark is read from the session's own file, never from a context resolved with no
    // session (K-11 finding r2.1).
    let file = if session.is_empty() {
        None
    } else {
        crate::session::files::read(p, session).ok().flatten()
    };
    let conductor = file.as_ref().is_some_and(|f| f.conductor);
    let has_intent = !p.intent().is_empty();
    // The log the message goes to is the log of the intent in hand: the message is of that intent.
    let (space, intent) = if has_intent {
        (p.space().to_string(), p.intent().to_string())
    } else {
        // Tied to no intent: a session tied to a space and no intent keeps the space, a session tied
        // to nothing, or a message with no session id, has none (D-52).
        let space = file.and_then(|f| f.space).unwrap_or_default();
        (space, String::new())
    };
    // The notice is given with every message recorded in the workspace log with no intent (D-51).
    let notice = !has_intent;
    let after_notice = earlier_notice(cx, session, has_intent);
    json!({
        "text": text,
        "session": session,
        "cwd": payload.get("cwd").and_then(|v| v.as_str()).unwrap_or(""),
        "transcript": transcript,
        "prompt_id": prompt_id(payload).unwrap_or(""),
        "space": space,
        "intent": intent,
        "count": workspace_count_with_spool(cx),
        "notice": notice,
        "after_notice": after_notice,
        "conductor": conductor,
    })
}

/// The count of the workspace log as the message will find it: the events it holds and the messages
/// still in the spool for it, which lie in it before anything written later (D-52).
fn workspace_count_with_spool(cx: &Cx) -> u64 {
    cx.workspace_log()
        .map(|l| l.events.len() as u64 + crate::turn_spool::spooled_in_workspace(cx.project(), &l))
        .unwrap_or(0)
}

/// The record of the prompt hook, and the one thing it does before anything that can wait: the payload
/// is judged, and the message (`human.turn`) or the rejection (`human.turn.rejected`) is written to the
/// spool, durable and sealed, for the log of the session's intent, or the workspace log for a session
/// tied to no intent. No lock of a log is taken. Returns whether it is the human's, and the spool id.
pub fn human_turn_spooled(cx: &Cx, payload: &Value, unplaced: bool) -> R<(bool, String)> {
    let p = &cx.project().clone();
    match classify_prompt(payload, &p.root.to_string_lossy(), &p.policy.human) {
        Ok((text, transcript)) => {
            let session = payload_session(payload);
            let fields = turn_fields(cx, session, &text, payload, transcript);
            Ok((
                true,
                crate::turn_spool::put(p, "human.turn", fields, unplaced)?,
            ))
        }
        Err(reason) => {
            let text = payload.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
            // The session is named, and whether another one sent the text, so that a first message says which
            // session another one started.
            let by_row = matches!(transcript_origin(payload, text), Some(Origin::Host(m)) if is_peer_mark(&m));
            let data = json!({
                "reason": reason,
                "text": text,
                "session": payload_session(payload),
                "by_session": by_row || text_of_another_session(text),
            });
            Ok((
                false,
                crate::turn_spool::put(p, "human.turn.rejected", data, unplaced)?,
            ))
        }
    }
}

/// Record a human turn from the hook payload and write it to its log: whether it was recorded as the
/// human's, and the event. The prompt hook does the same in two parts (`human_turn_spooled`, then the
/// drain within its budget); this is the whole of it in one call.
pub fn human_turn(p: &Project, payload: &Value) -> R<(bool, Value)> {
    human_turn_cx(&mut Cx::uncached(p), payload)
}

fn human_turn_cx(cx: &mut Cx, payload: &Value) -> R<(bool, Value)> {
    let p = &cx.project().clone();
    let (recorded, id) = human_turn_spooled(cx, payload, false)?;
    let written = crate::turn_spool::drain_all(p)?;
    let place = if p.layout.has_intent() {
        events::Place::Intent
    } else {
        events::Place::Workspace
    };
    let ev = written
        .into_iter()
        .find(|e| e.get("spool").and_then(|s| s.as_str()) == Some(id.as_str()))
        .or_else(|| {
            cx.log_at(place).ok().and_then(|l| {
                l.events
                    .into_iter()
                    .rev()
                    .find(|e| e.get("spool").and_then(|s| s.as_str()) == Some(id.as_str()))
            })
        })
        .unwrap_or(Value::Null);
    // The table is renewed only for a message that changed a row of it (`absent::turn_changes_guard`).
    if recorded
        && p.layout.has_intent()
        && cx
            .state_now()
            .map_or(true, crate::absent::turn_changes_guard)
    {
        crate::guardtable::write(cx)?;
    }
    Ok((recorded, ev))
}

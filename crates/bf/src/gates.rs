//! Human turns, gates, test mode and amendments: everything that depends on the human.

use crate::decisions::{self, Kind};
use crate::events::{self, Gate, State};
use crate::ledger;
use crate::plan;
use crate::refusal::{refuse, refuse_owned, R};
use crate::schema;
use crate::store::{s, str_list, Project};
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

pub const GATE_KINDS: &[&str] = &[
    "idea",
    "requirements",
    "ui",
    "architecture",
    "plan",
    "checkpoint-step",
];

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
    let pid = payload
        .get("prompt_id")
        .or_else(|| payload.get("promptId"))
        .and_then(|v| v.as_str())
        .filter(|p| !p.is_empty())?;
    let text = std::fs::read_to_string(tp).ok()?;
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
        if said.trim() != prompt.trim() {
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
            let mark = if source == "system" {
                "promptSource = system".to_string()
            } else if !turn.is_empty() && turn != "human" {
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
    let policy_sessions = &pol.sessions;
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
    if let Some(cwd) = payload.get("cwd").and_then(|v| v.as_str()) {
        // A session in a git worktree's copy of the workspace speaks in the main checkout (C-1).
        let real = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.into());
        let in_main = crate::store::layout::as_in_main(&real);
        let cwd = if in_main != real {
            in_main.as_path()
        } else {
            Path::new(cwd)
        };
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
fn earlier_notice(p: &Project, session: &str, has_intent: bool) -> bool {
    let log = if has_intent {
        events::load_log(p)
    } else {
        events::load_workspace_log(p)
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
fn turn_fields(p: &Project, session: &str, text: &str, payload: &Value, transcript: &str) -> Value {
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
    let after_notice = earlier_notice(p, session, has_intent);
    json!({
        "text": text,
        "session": session,
        "cwd": payload.get("cwd").and_then(|v| v.as_str()).unwrap_or(""),
        "transcript": transcript,
        "space": space,
        "intent": intent,
        "count": workspace_count_with_spool(p),
        "notice": notice,
        "after_notice": after_notice,
        "conductor": conductor,
    })
}

/// The count of the workspace log as the message will find it: the events it holds and the messages
/// still in the spool for it, which lie in it before anything written later (D-52).
fn workspace_count_with_spool(p: &Project) -> u64 {
    events::load_workspace_log(p)
        .map(|l| l.events.len() as u64 + crate::turn_spool::spooled_in_workspace(p, &l))
        .unwrap_or(0)
}

/// Record a human turn from the hook payload and write it to its log: whether it was recorded as the
/// human's, and the event. The prompt hook does the same in two parts (`human_turn_spooled`, then the
/// drain within its budget); this is the whole of it in one call.
pub fn human_turn(p: &Project, payload: &Value) -> R<(bool, Value)> {
    let (recorded, id) = human_turn_spooled(p, payload)?;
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
            events::load_log_at(p, place).ok().and_then(|l| {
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
        && events::replay(p).map_or(true, |st| crate::absent::turn_changes_guard(&st))
    {
        p.write_guard()?;
    }
    Ok((recorded, ev))
}

/// The record of the prompt hook, and the one thing it does before anything that can wait: the payload
/// is judged, and the message (`human.turn`) or the rejection (`human.turn.rejected`) is written to the
/// spool, durable and sealed, for the log of the session's intent, or the workspace log for a session
/// tied to no intent. No lock of a log is taken. Returns whether it is the human's, and the spool id.
pub fn human_turn_spooled(p: &Project, payload: &Value) -> R<(bool, String)> {
    match classify_prompt(payload, &p.root.to_string_lossy(), &p.policy.human) {
        Ok((text, transcript)) => {
            let session = payload_session(payload);
            let fields = turn_fields(p, session, &text, payload, transcript);
            Ok((true, crate::turn_spool::put(p, "human.turn", fields)?))
        }
        Err(reason) => {
            let text = payload.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
            let data = json!({"reason": reason, "text": text});
            Ok((
                false,
                crate::turn_spool::put(p, "human.turn.rejected", data)?,
            ))
        }
    }
}

fn snapshot_kinds(kind: &str) -> &'static [&'static str] {
    match kind {
        "idea" => &["idea"],
        "requirements" => &["requirement"],
        "ui" => &["screen", "journey"],
        "architecture" => &["component", "decision", "target", "threat", "markets"],
        "plan" => &["unit", "handoff", "checkpoint", "check", "plan_settings"],
        _ => &[],
    }
}

/// The records a gate page shows, as {id: {h, title}}.
pub fn snapshot(p: &Project, kind: &str, refr: Option<&str>) -> R<Value> {
    let mut m = serde_json::Map::new();
    let mut add = |rec: &Value| {
        let canon = serde_json::to_string(rec).unwrap_or_default();
        let mut e = json!({"h": util::sha256_hex(canon.as_bytes()), "title": s(rec, "title"),
            "rec": rec});
        // The unit a check belongs to, so a landing can tell which checks the record in force holds.
        if !s(rec, "unit").is_empty() {
            e["unit"] = json!(s(rec, "unit"));
        }
        m.insert(s(rec, "id").to_string(), e);
    };
    for k in snapshot_kinds(kind) {
        for rec in p.list_records(schema::kind_by_name(k))? {
            add(&rec);
        }
    }
    if kind == "checkpoint-step" {
        if let Some(k) = refr {
            let rec = p.require_record(k)?;
            add(&rec);
            for id in str_list(&rec, "proves") {
                if let Some(r) = p.get_record(&id)? {
                    add(&r);
                }
            }
        }
    }
    // The driver decisions are approved with the ui gate: approving it approves their tools.
    if kind == "ui" {
        for d in crate::uiux::driver_decisions(p)? {
            add(&d);
        }
    }
    if kind == "idea" {
        if let Some((title, text)) = idea_brief(p) {
            m.insert(
                "idea.md".into(),
                json!({"h": util::sha256_hex(text.as_bytes()), "title": title}),
            );
        }
    }
    Ok(Value::Object(m))
}

/// The hash of what a gate page shows: the hash of each record of a snapshot, in order of their IDs.
fn snapshot_hash(snap: &Value) -> Option<String> {
    let m = snap.as_object()?;
    let mut lines: Vec<String> = m
        .iter()
        .filter_map(|(id, e)| Some(format!("{id}:{}", e.get("h")?.as_str()?)))
        .collect();
    lines.sort();
    Some(util::sha256_hex(lines.join("\n").as_bytes()))
}

/// The hash the gate's listing stored and the hash of what its page would show now (TH-6): none for a
/// gate listed before the snapshot was kept.
fn gate_hashes(p: &Project, g: &Gate) -> Option<(String, String)> {
    let listed = snapshot_hash(&g.snapshot)?;
    let now = snapshot_hash(&snapshot(p, &g.kind, g.refr.as_deref()).ok()?)?;
    Some((listed, now))
}

/// The idea brief, `factory/idea.md`, when it exists: its first heading (or line) and its text.
pub fn idea_brief(p: &Project) -> Option<(String, String)> {
    let text = std::fs::read_to_string(p.idea_path()).ok()?;
    let title = text
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty())
        .unwrap_or(&strings::t("sweep_core.gates.idea_brief.1", &[]))
        .to_string();
    Some((title, text))
}

/// Which stage's gate holds a record of this kind still.
pub fn stage_of_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "idea" => Some("idea"),
        "requirement" => Some("requirements"),
        "screen" | "journey" => Some("ui"),
        "component" | "decision" | "target" | "threat" | "markets" => Some("architecture"),
        "unit" | "handoff" | "checkpoint" | "check" | "plan_settings" => Some("plan"),
        _ => None,
    }
}

/// An amendment covers this ID for a change now: one that waits for the human names it among its own
/// set (its new or changed records and the agent's not affected decisions are put while it waits for the
/// human, R-39, and the one approval covers them). A kept record of the impact set is not among them: one
/// that must change is named with `bf amend revise`, narrowed again and read again. An approval recorded before the content was kept
/// covers its IDs for ever, as it did. A newer approval covers only the content it approved: a later
/// change of the record is a change with no amendment (see `approved_entry`).
pub fn amended(st: &State, id: &str) -> bool {
    named_by_waiting(st, id).is_some()
        || st.amends.iter().any(|a| {
            a.status == "approved"
                && a.approved.is_none()
                && (a.keep.iter().any(|k| k == id)
                    || a.ids.iter().any(|k| k == id)
                    || a.touched.iter().any(|k| k == id))
        })
}

/// The amendment still waiting for the human that names this ID.
pub fn named_by_waiting<'a>(st: &'a State, id: &str) -> Option<&'a events::Amend> {
    st.amends.iter().find(|a| {
        matches!(a.status.as_str(), "open" | "narrowed")
            && (a.ids.iter().any(|k| k == id) || a.touched.iter().any(|k| k == id))
    })
}

/// The open plan repair that waits for the human and names this ID, by the rule that lets a put change a
/// named record (`bf record remove` of a unit needs one, R-73).
pub fn waiting_repair_naming<'a>(st: &'a State, id: &str) -> Option<&'a events::Amend> {
    named_by_waiting(st, id).filter(|a| crate::amend::is_repair(a))
}

/// An amendment of any state names this ID.
fn named_ever(st: &State, id: &str) -> bool {
    st.amends.iter().any(|a| {
        a.ids.iter().any(|k| k == id)
            || a.touched.iter().any(|k| k == id)
            || (a.status == "approved" && a.keep.iter().any(|k| k == id))
    })
}

/// The latest approval covering this ID found no record by that ID: the amendment lets the record be
/// put once, after the approval (`bf record put` binds the content it puts).
pub fn approved_missing(st: &State, id: &str) -> bool {
    // A unit that an approval removed (its earlier approved entry had a real hash) is gone for good,
    // and a later approval that writes `missing` again keeps it so: only a real hash brings it back
    // (R-73). Worked out from the approvals in log order, so replay needs no extra state.
    if crate::schema::kind_of_id(id).is_some_and(|k| k.name == "unit") {
        let mut was = st
            .latest_gate("plan", None)
            .filter(|g| g.status == "approved")
            .and_then(|g| {
                g.snapshot
                    .as_object()
                    .and_then(|o| o.get(id))
                    .map(|e| e["h"] != "missing")
            })
            .unwrap_or(false);
        let mut removed = false;
        for a in &st.amends {
            if a.status != "approved" {
                continue;
            }
            if let Some(e) = a.approved.as_ref().and_then(|m| m.get(id)) {
                if e["h"] == "missing" {
                    if was {
                        removed = true;
                    }
                    was = false;
                } else {
                    removed = false;
                    was = true;
                }
            }
        }
        if removed {
            return false;
        }
    }
    st.approved_content
        .get(id)
        .map(|(_, e)| e["h"] == "missing")
        .unwrap_or(false)
}

/// What the human approved for a record: its hash (`missing` for a record the approval removed) and, for
/// a check, the unit it belonged to. It is the content the stage's gate approved, or the content the
/// latest approved amendment covering the ID approved when that came after the gate.
pub fn approved_entry(st: &State, stage: &str, id: &str) -> Option<(String, Option<String>)> {
    let g = st
        .latest_gate(stage, None)
        .filter(|g| g.status == "approved")?;
    if let Some((seq, e)) = st.approved_content.get(id) {
        if g.decided_seq.map(|d| d < *seq).unwrap_or(true) {
            return Some((
                e["h"].as_str().unwrap_or_default().to_string(),
                e["unit"].as_str().map(|x| x.to_string()),
            ));
        }
    }
    let e = g.snapshot.as_object()?.get(id)?;
    Some((
        e["h"].as_str().unwrap_or_default().to_string(),
        e["unit"].as_str().map(|x| x.to_string()),
    ))
}

/// The content the human approved for a record, when the approval kept it: the same entry
/// `approved_entry` reads, so the old content and its hash always belong together.
pub fn approved_record(st: &State, stage: &str, id: &str) -> Option<Value> {
    let g = st
        .latest_gate(stage, None)
        .filter(|g| g.status == "approved")?;
    if let Some((seq, e)) = st.approved_content.get(id) {
        if g.decided_seq.map(|d| d < *seq).unwrap_or(true) {
            return e.get("rec").cloned();
        }
    }
    g.snapshot.as_object()?.get(id)?.get("rec").cloned()
}

/// Whether this record is, byte for byte, the content the human approved for its ID.
pub fn is_approved_content(st: &State, rec: &Value) -> bool {
    let Some(stage) = stage_of_kind(s(rec, "kind")) else {
        return false;
    };
    approved_entry(st, stage, s(rec, "id"))
        .map(|(h, _)| h == crate::evidence::record_hash(rec))
        .unwrap_or(false)
}

/// The plan records a draft holds back: a unit, a check, a checkpoint or a handoff of the approved plan
/// whose content is not the content the human approved, with the amendment that waits for the human and
/// names it. A change that no amendment names (an edit by hand, or what a withdrawn amendment left) is a
/// draft as well: it is not the record in force. A draft has no force: no evidence run, no scope, no
/// landing and no checkpoint close rest on it until the human approves it (R-39).
pub fn unapproved_change(st: &State, rec: &Value) -> Option<String> {
    let kind = s(rec, "kind");
    if !matches!(
        kind,
        "unit" | "check" | "checkpoint" | "handoff" | "plan_settings"
    ) {
        return None;
    }
    let id = s(rec, "id");
    let waiting = named_by_waiting(st, id);
    match approved_entry(st, "plan", id) {
        Some((h, _)) if h == crate::evidence::record_hash(rec) => None,
        Some(_) => match waiting {
            Some(a) => Some(a.id.clone()),
            // An approval from before the content was kept covers its IDs for ever.
            None if amended(st, id) => None,
            // A change after an amendment that was approved or withdrawn named the record is not the
            // record in force. A change of a record that no amendment ever named is not a draft: its
            // receipts stop counting and the plan is frozen (`drift`), as before.
            None if named_ever(st, id) => {
                Some(strings::t("sweep_core.gates.unapproved_change.1", &[]).to_string())
            }
            None => None,
        },
        None => waiting.map(|a| a.id.clone()),
    }
}

/// The checks of the approved plan that belonged to `unit` and are not, as they stand now, the content
/// the human approved: moved to another unit or to checkpoint scope, changed or deleted by a draft. A
/// landing of the unit waits for each, with the amendment that holds it.
pub fn drafts_off_unit(st: &State, plan_checks: &[Value], unit: &str) -> Vec<(String, String)> {
    let Some(g) = st
        .latest_gate("plan", None)
        .filter(|g| g.status == "approved")
    else {
        return Vec::new();
    };
    let mut ids: Vec<String> = g
        .snapshot
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    ids.extend(st.approved_content.keys().cloned());
    ids.sort();
    ids.dedup();
    let mut out = Vec::new();
    for id in ids {
        let Some((_, Some(u))) = approved_entry(st, "plan", &id) else {
            continue;
        };
        if u != unit {
            continue;
        }
        match plan_checks.iter().find(|c| s(c, "id") == id) {
            Some(c) => {
                if let Some(a) = unapproved_change(st, c) {
                    out.push((id, a));
                }
            }
            None => {
                if st
                    .approved_content
                    .get(&id)
                    .map(|(_, e)| e["h"] != "missing")
                    .unwrap_or(true)
                {
                    let a = st
                        .amends
                        .iter()
                        .find(|a| matches!(a.status.as_str(), "open" | "narrowed"))
                        .map(|a| a.id.clone())
                        .unwrap_or_else(|| strings::t("sweep_core.gates.drafts_off_unit.1", &[]));
                    out.push((id, a));
                }
            }
        }
    }
    out
}

/// The refusal of an act that rests on a draft of the plan. `a` is what `unapproved_change` returned.
/// With an amendment that waits for the human it names that amendment; with none it says so and gives
/// the steps that work, and never a step that waits for an approval that cannot come (R-45).
pub fn draft_refusal(st: &State, what: &str, draft: &str, a: &str) -> crate::refusal::Fail {
    let waits = st
        .amends
        .iter()
        .any(|x| x.id == a && matches!(x.status.as_str(), "open" | "narrowed"));
    let (stem, who) = if waits {
        ("cli.amend.draft_waits", a.to_string())
    } else if let Some(o) = waiting_amendment(st) {
        ("cli.amend.draft_other_open", o)
    } else {
        ("cli.amend.draft_no_amendment", a.to_string())
    };
    crate::refusal::from_key(stem, &[("what", what), ("draft", draft), ("amend", &who)])
}

/// The amendment that waits for the human, when one does (only one is open at a time).
fn waiting_amendment(st: &State) -> Option<String> {
    st.amends
        .iter()
        .find(|x| matches!(x.status.as_str(), "open" | "narrowed"))
        .map(|x| x.id.clone())
}

/// The line that says a record of the plan is a draft, for the evidence and checkpoint lists: it names
/// the amendment that waits for the human when one names the record, and otherwise says that no
/// approval is coming and gives the steps that work (R-45). `a` is what `unapproved_change` returned.
pub fn draft_line(st: &State, id: &str, a: &str) -> String {
    let waits = st
        .amends
        .iter()
        .any(|x| x.id == a && matches!(x.status.as_str(), "open" | "narrowed"));
    let (key, who) = if waits {
        ("cli.amend.draft_line.waits", a.to_string())
    } else if let Some(o) = waiting_amendment(st) {
        ("cli.amend.draft_line.other_open", o)
    } else {
        ("cli.amend.draft_line.none", a.to_string())
    };
    strings::t(key, &[("id", id), ("amend", &who)])
}

/// Records of a gate that was approved and that no longer match what the human approved: changed,
/// removed, or new since. A record that an amendment waiting for the human names is a draft in the
/// making and waits for that amendment; an approved amendment covers the content it approved and no
/// other. This is how a plan stays frozen, and how a check record edited by hand after the plan gate is
/// found.
pub fn drift(p: &Project, st: &State) -> R<Vec<String>> {
    let mut out = Vec::new();
    for stage in events::DESIGN_GATES {
        let Some(g) = st
            .latest_gate(stage, None)
            .filter(|g| g.status == "approved")
        else {
            continue;
        };
        let Some(snap) = g.snapshot.as_object() else {
            continue;
        };
        let mut seen = std::collections::HashSet::new();
        for k in snapshot_kinds(stage) {
            for rec in p.list_records(schema::kind_by_name(k))? {
                let id = s(&rec, "id").to_string();
                seen.insert(id.clone());
                if amended(st, &id) {
                    continue;
                }
                match approved_entry(st, stage, &id) {
                    None => out.push(strings::t(
                        "sweep_core.gates.drift.1",
                        &[
                            ("id", &id.to_string()),
                            ("stage", stage),
                            ("id_2", &g.id.to_string()),
                        ],
                    )),
                    Some((h, _)) => {
                        if h != crate::evidence::record_hash(&rec) {
                            out.push(strings::t(
                                "sweep_core.gates.drift.2",
                                &[
                                    ("id", &id.to_string()),
                                    ("stage", stage),
                                    ("id_2", &g.id.to_string()),
                                ],
                            ));
                        }
                    }
                }
            }
        }
        for id in snap.keys() {
            if seen.contains(id) || amended(st, id) || id == "idea.md" {
                continue;
            }
            let gone = approved_entry(st, stage, id)
                .map(|(h, _)| h == "missing")
                .unwrap_or(false);
            if !gone {
                out.push(strings::t(
                    "sweep_core.gates.drift.3",
                    &[
                        ("id", &id.to_string()),
                        ("stage", stage),
                        ("id_2", &g.id.to_string()),
                    ],
                ));
            }
        }
    }
    Ok(out)
}

pub fn refuse_if_drift(p: &Project, st: &State, what: &str) -> R<()> {
    let d = drift(p, st)?;
    if d.is_empty() {
        return Ok(());
    }
    let mut steps: Vec<String> = d.iter().take(20).map(|x| format!("{x}.")).collect();
    steps.push(strings::t("sweep_core.gates.refuse_if_drift.3", &[]));
    Err(crate::refusal::refuse_owned(
        what.to_string(),
        strings::t(
            "sweep_core.gates.refuse_if_drift.1",
            &[("len", &d.len().to_string())],
        ),
        steps,
        strings::t("sweep_core.gates.refuse_if_drift.2", &[]),
    ))
}

pub fn gate_id(kind: &str, refr: Option<&str>, round: u32) -> String {
    match refr {
        Some(r) => format!("{kind}-{r}-r{round}"),
        None => format!("{kind}-r{round}"),
    }
}

pub fn open(p: &Project, kind: &str, refr: Option<&str>) -> R<Gate> {
    if !GATE_KINDS.contains(&kind) {
        return Err(refuse(
            strings::t("sweep_core.gates.open.1", &[("kind", kind)]),
            strings::t("sweep_core.gates.open.2", &[]),
            &[&strings::t("sweep_core.gates.open.3", &[])],
            strings::t("sweep_core.gates.open.4", &[]),
        ));
    }
    if kind == "checkpoint-step" && refr.is_none() {
        return Err(refuse(
            strings::t("sweep_core.gates.open.5", &[]),
            strings::t("sweep_core.gates.open.6", &[]),
            &[&strings::t("sweep_core.gates.open.7", &[])],
            strings::t("sweep_core.gates.open.8", &[]),
        ));
    }
    if kind != "checkpoint-step" && refr.is_some() {
        return Err(refuse(
            strings::t("sweep_core.gates.open.9", &[("kind", kind)]),
            strings::t("sweep_core.gates.open.10", &[]),
            &[&strings::t("sweep_core.gates.open.11", &[])],
            strings::t("sweep_core.gates.open.12", &[]),
        ));
    }
    if let Some(r) = refr {
        p.require_record(r)?;
    }
    let st = events::require_chain(p)?;
    if let Some(g) = st.latest_gate(kind, refr) {
        if g.status == "open" {
            return Err(refuse(
                strings::t("sweep_core.gates.open.13", &[("kind", kind)]),
                strings::t("sweep_core.gates.open.14", &[("id", &g.id.to_string())]),
                &[&strings::t(
                    "sweep_core.gates.open.15",
                    &[("id", &g.id.to_string()), ("id_2", &g.id.to_string())],
                )],
                strings::t("sweep_core.gates.open.16", &[]),
            ));
        }
    }
    if p.policy.gates.in_order && DESIGN_ORDER.contains(&kind) {
        check_order_and_content(p, &st, kind)?;
    }
    if kind == "architecture" {
        components_say_their_dependencies(p)?;
    }
    // The ui gate waits on the mockup check when its screens carry states (R-26).
    if let Err(e) = crate::mockup::gate_blocker(p, &st, kind) {
        crate::mockup::note_hold(p, &st, kind)?;
        return Err(e);
    }
    // A required check's design-stage product comes before its gate.
    crate::enforce::design_blocker(p, &st, kind)?;
    // A design gate with its review check on opens after the review of its records as they are now.
    let held = crate::checks::review::gate_blocker(p, &st, kind)?;
    if !held.is_empty() {
        return Err(refuse_owned(
            strings::t("sweep_core.gates.open.17", &[("kind", kind)]),
            strings::t(
                "sweep_core.gates.open.18",
                &[("v1", &held.join("; ").to_string())],
            ),
            vec![
                strings::t("sweep_core.gates.open.19", &[]).replace("{kind}", kind),
                strings::t("sweep_core.gates.open.20", &[]).to_string(),
            ],
            strings::t("sweep_core.gates.open.21", &[("kind", kind)]),
        ));
    }
    // Decision D-19: a stage's questions come before its gate.
    let open_q: Vec<String> = p
        .list_records(schema::kind_by_name("question"))?
        .iter()
        .filter(|q| s(q, "stage") == kind && q.get("answer").is_none())
        .map(|q| s(q, "id").to_string())
        .collect();
    if !open_q.is_empty() {
        return Err(refuse(
            strings::t("sweep_core.gates.open.17", &[("kind", kind)]),
            strings::t(
                "sweep_core.gates.open.22",
                &[("v1", &open_q.join(", ").to_string())],
            ),
            &[
                &strings::t("sweep_core.gates.open.23", &[]),
                &strings::t("sweep_core.gates.open.24", &[]),
            ],
            strings::t("sweep_core.gates.open.25", &[]),
        ));
    }
    if kind == "plan" {
        let pl = plan::load(p)?;
        plan::check_or_refuse(&pl)?;
        plan::standing::refuse_if_plan_misses(p, &pl)?;
    }
    let round = st
        .gates
        .iter()
        .filter(|g| g.kind == kind && g.refr.as_deref() == refr)
        .count() as u32
        + 1;
    let id = gate_id(kind, refr, round);
    let snap = snapshot(p, kind, refr)?;
    events::append(
        p,
        "gate.open",
        json!({"gate": id, "gate_kind": kind, "ref": refr, "round": round, "snapshot": snap, "tests_rule": true}),
    )?;
    p.write_guard()?;
    let st = events::replay(p)?;
    Ok(st.gate(&id).cloned().unwrap())
}

/// Why `bf gate open <kind>` would refuse right now for want of records or an earlier gate, in words,
/// or `None` when it would open. `bf next` uses it so that no directive carries a command the engine
/// would refuse.
pub fn open_blocker(p: &Project, st: &State, kind: &str) -> Option<String> {
    let product = crate::mockup::gate_blocker(p, st, kind)
        .and_then(|_| crate::enforce::design_blocker(p, st, kind))
        .and_then(|_| {
            let held = crate::checks::review::gate_blocker(p, st, kind)?;
            if held.is_empty() {
                Ok(())
            } else {
                Err(refuse(
                    strings::t("sweep_core.gates.open_blocker.1", &[("kind", kind)]),
                    strings::t(
                        "sweep_core.gates.open_blocker.2",
                        &[("v1", &held.join("; ").to_string())],
                    ),
                    &[&strings::t("sweep_core.gates.open_blocker.3", &[])],
                    strings::t("sweep_core.gates.open_blocker.4", &[]),
                ))
            }
        });
    let deps = if kind == "architecture" {
        components_say_their_dependencies(p)
    } else {
        Ok(())
    };
    match check_order_and_content(p, st, kind).and(deps).and(product) {
        Ok(()) => None,
        Err(crate::refusal::Fail::Refused(r)) => {
            let mut why = r.because.clone();
            if kind == "plan" {
                if let Ok(pl) = plan::load(p) {
                    if !pl.problems.is_empty() {
                        why = strings::t(
                            "sweep_core.gates.open_blocker.5",
                            &[(
                                "v1",
                                &(pl.problems
                                    .iter()
                                    .take(5)
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join("; "))
                                .to_string(),
                            )],
                        );
                    }
                }
            }
            Some(why)
        }
        Err(crate::refusal::Fail::Error(e)) => Some(e),
    }
}

/// The first design gate, in order, that is neither approved nor skipped.
pub fn first_unpassed_design_gate(st: &State) -> &'static str {
    DESIGN_ORDER
        .iter()
        .copied()
        .find(|k| !(st.gate_passed(k, None) || (*k == "ui" && st.skipped_words("ui").is_some())))
        .unwrap_or("plan")
}

/// The design gates, in the order they are approved.
pub const DESIGN_ORDER: &[&str] = &["idea", "requirements", "ui", "architecture", "plan"];

/// A design gate opens when the earlier ones are approved (a rejected gate's next round is not held by
/// that), and when the stage has something to approve.
fn check_order_and_content(p: &Project, st: &State, kind: &str) -> R<()> {
    let i = DESIGN_ORDER.iter().position(|k| *k == kind).unwrap_or(0);
    let retry = st
        .latest_gate(kind, None)
        .map(|g| g.status == "rejected" || g.status == "superseded")
        .unwrap_or(false);
    if !retry {
        for e in &DESIGN_ORDER[..i] {
            if st.gate_passed(e, None) || (*e == "ui" && st.skipped_words("ui").is_some()) {
                continue;
            }
            return Err(refuse(
                strings::t(
                    "sweep_core.gates.check_order_and_content.1",
                    &[("kind", kind)],
                ),
                strings::t("sweep_core.gates.check_order_and_content.2", &[("e", e)]),
                &[
                    &strings::t("sweep_core.gates.check_order_and_content.3", &[("e", e)]),
                    &(if *e == "ui" {
                        strings::t("sweep_core.gates.check_order_and_content.5", &[])
                    } else {
                        strings::t("sweep_core.gates.check_order_and_content.6", &[])
                    }),
                ],
                strings::t(
                    "sweep_core.gates.check_order_and_content.7",
                    &[("e", e), ("kind", kind)],
                ),
            ));
        }
    }
    let count = |k: &str| -> R<usize> { Ok(p.list_records(schema::kind_by_name(k))?.len()) };
    let (empty, what, how): (bool, &str, &str) = match kind {
        "idea" => {
            let file = std::fs::read_to_string(p.idea_path())
                .map(|t| !t.trim().is_empty())
                .unwrap_or(false);
            (
                count("idea")? == 0 && !file,
                &strings::t("sweep_core.gates.check_order_and_content.4", &[]),
                &strings::t("sweep_core.gates.check_order_and_content.11", &[]),
            )
        }
        "requirements" => (
            count("requirement")? == 0,
            &strings::t("sweep_core.gates.check_order_and_content.12", &[]),
            &strings::t("sweep_core.gates.check_order_and_content.13", &[]),
        ),
        "ui" => (
            count("screen")? + count("journey")? == 0,
            &strings::t("sweep_core.gates.check_order_and_content.14", &[]),
            &strings::t("sweep_core.gates.check_order_and_content.15", &[]),
        ),
        "architecture" => (
            count("component")? == 0 || count("decision")? == 0,
            &strings::t("sweep_core.gates.check_order_and_content.16", &[]),
            &strings::t("sweep_core.gates.check_order_and_content.17", &[]),
        ),
        "plan" => {
            let pl = plan::load(p)?;
            plan::check_or_refuse(&pl)?;
            plan::standing::refuse_if_plan_misses(p, &pl)?;
            (
                pl.units.is_empty() || pl.checkpoints.is_empty(),
                &strings::t("sweep_core.gates.check_order_and_content.18", &[]),
                &strings::t("sweep_core.gates.check_order_and_content.19", &[]),
            )
        }
        _ => (false, "", ""),
    };
    if empty {
        return Err(refuse(
            strings::t(
                "sweep_core.gates.check_order_and_content.1",
                &[("kind", kind)],
            ),
            strings::t(
                "sweep_core.gates.check_order_and_content.8",
                &[("what", what)],
            ),
            &[
                how,
                &strings::t("sweep_core.gates.check_order_and_content.9", &[]),
            ],
            strings::t(
                "sweep_core.gates.check_order_and_content.10",
                &[("kind", kind)],
            ),
        ));
    }
    Ok(())
}

/// With two or more components, every component states `depends_on`, an empty list when it uses no
/// other. The gate page draws the component graph and checks the layer rule from these lists, so a
/// missing list would show every component as depending on nothing.
fn components_say_their_dependencies(p: &Project) -> R<()> {
    let comps = p.list_records(schema::kind_by_name("component"))?;
    if comps.len() < 2 {
        return Ok(());
    }
    let missing: Vec<String> = comps
        .iter()
        .filter(|c| c.get("depends_on").is_none())
        .filter_map(|c| c.get("id").and_then(|v| v.as_str()).map(String::from))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let list = if missing.len() > 10 {
        crate::strings::t(
            "sweep_core.join.arch_depends.3",
            &[
                ("first", &missing[..10].join(", ")),
                ("more", &(missing.len() - 10).to_string()),
            ],
        )
    } else {
        missing.join(", ")
    };
    let (n, total) = (missing.len().to_string(), comps.len().to_string());
    Err(refuse_owned(
        crate::strings::t("sweep_core.join.arch_depends.1", &[]),
        crate::strings::t(
            "sweep_core.join.arch_depends.2",
            &[("n", &n), ("total", &total), ("list", &list)],
        ),
        vec![
            crate::strings::t("sweep_core.join.arch_depends.4", &[]),
            crate::strings::t("sweep_core.join.arch_depends.5", &[]),
            crate::strings::t("sweep_core.join.arch_depends.6", &[]),
        ],
        crate::strings::t("sweep_core.join.arch_depends.7", &[]),
    ))
}

/// `bf gate skip ui --quote "..."`: the human skips the ui gate once (a product with no interface). The
/// words are recorded; the skipped gate counts as passed for the order rule, and the index and the
/// architecture page say so.
pub fn skip(p: &Project, kind: &str, quote: &str) -> R<Value> {
    let st = events::require_chain(p)?;
    if kind != "ui" {
        return Err(refuse(
            strings::t("sweep_core.gates.skip.1", &[("kind", kind)]),
            strings::t("sweep_core.gates.skip.2", &[]),
            &[&strings::t("sweep_core.gates.skip.3", &[])],
            strings::t("sweep_core.gates.skip.4", &[]),
        ));
    }
    if st.skipped_words("ui").is_some() {
        return Err(refuse(
            strings::t("sweep_core.gates.skip.5", &[]),
            strings::t("sweep_core.gates.skip.6", &[]),
            &[&strings::t("sweep_core.gates.skip.7", &[])],
            strings::t("sweep_core.gates.skip.8", &[]),
        ));
    }
    if st.gate_passed("ui", None)
        || st
            .latest_gate("ui", None)
            .map(|g| g.status == "open")
            .unwrap_or(false)
    {
        return Err(refuse(
            strings::t("sweep_core.gates.skip.5", &[]),
            strings::t("sweep_core.gates.skip.9", &[]),
            &[&strings::t("sweep_core.gates.skip.10", &[])],
            strings::t("sweep_core.gates.skip.11", &[]),
        ));
    }
    let (seq, _) = decisions::decide_turn(p, &st, 0, events::Decide::Approve, Kind::Gate, quote)?;
    events::append(
        p,
        "gate.skip",
        json!({"gate_kind": "ui", "turn": seq, "quote": quote.trim()}),
    )?;
    p.write_guard()?;
    Ok(json!({"skipped": "ui", "quote": quote.trim()}))
}

pub fn find_gate<'a>(st: &'a State, arg: &str) -> R<&'a Gate> {
    if let Some(g) = st.gate(arg) {
        return Ok(g);
    }
    // A bare kind means its latest round.
    if let Some(g) = st.gates.iter().rev().find(|g| g.kind == arg) {
        return Ok(g);
    }
    Err(refuse(
        strings::t("sweep_core.gates.find_gate.1", &[("arg", arg)]),
        strings::t("sweep_core.gates.find_gate.2", &[]),
        &[&strings::t("sweep_core.gates.find_gate.3", &[])],
        strings::t("sweep_core.gates.find_gate.4", &[]),
    ))
}

/// The command that opens the next round of a gate, as the human types it.
fn open_command(g: &Gate) -> String {
    match &g.refr {
        Some(r) => format!("bf gate open {} --ref {r}", g.kind),
        None => format!("bf gate open {}", g.kind),
    }
}

/// A round the engine closed because an approved amendment changed its records: it is decided by no
/// one, and the next round lists the records as they are now.
fn refuse_if_superseded(g: &Gate, what: &str) -> R<()> {
    if g.status != "superseded" {
        return Ok(());
    }
    Err(crate::refusal::from_key(
        "gate_round.superseded",
        &[
            ("what", what),
            ("id", &g.id),
            ("amend", &g.superseded_by),
            ("open", &open_command(g)),
        ],
    ))
}

pub fn approve(p: &Project, arg: &str, simulated: bool, quote: &str) -> R<Gate> {
    let st = events::require_chain(p)?;
    let g = find_gate(&st, arg)?.clone();
    refuse_if_superseded(&g, "approve")?;
    if g.status != "open" {
        return Err(refuse(
            strings::t("sweep_core.gates.approve.1", &[("id", &g.id.to_string())]),
            strings::t(
                "sweep_core.gates.approve.2",
                &[("status", &g.status.to_string())],
            ),
            &[&strings::t("sweep_core.gates.approve.3", &[])],
            strings::t("sweep_core.gates.approve.4", &[]),
        ));
    }
    if simulated {
        let design = events::DESIGN_GATES.contains(&g.kind.as_str());
        if let Some(run) = st.active_run().filter(|r| r.test_mode) {
            let run = run.id.clone();
            events::append(
                p,
                "gate.approve",
                json!({"gate": g.id, "simulated": true, "run": run}),
            )?;
        } else if let (true, Some(grant)) = (design, st.pending_grants.last().copied()) {
            // A grant made before `bf run start` covers the design gates, so a test run can
            // go through them in order.
            events::append(
                p,
                "gate.approve",
                json!({"gate": g.id, "simulated": true, "grant": grant}),
            )?;
        } else {
            return Err(refuse(
                strings::t("sweep_core.gates.approve.5", &[("id", &g.id.to_string())]),
                strings::t("sweep_core.gates.approve.6", &[]),
                &[
                    &strings::t("sweep_core.gates.approve.7", &[]),
                    &strings::t("sweep_core.gates.approve.8", &[]),
                    &strings::t("sweep_core.gates.approve.9", &[]),
                ],
                strings::t("sweep_core.gates.approve.10", &[]),
            ));
        }
    } else {
        let hashes = gate_hashes(p, &g);
        // A round whose records changed for another reason than an approved amendment stays open: the
        // human decided on a page older than the records, so the refusal names the round and its way out.
        if let Some((listed, now)) = &hashes {
            if listed != now {
                return Err(crate::refusal::from_key(
                    "gate_round.stale",
                    &[("id", &g.id), ("open", &open_command(&g))],
                ));
            }
        }
        let j = decisions::Judging {
            same_wait: decisions::same_gate_waiting(p, &g.kind),
            hashes,
            ..decisions::Judging::default()
        };
        let (seq, _) = decisions::decide_turn_in(
            p,
            &st,
            g.open_seq,
            events::Decide::Approve,
            Kind::Gate,
            quote,
            j,
        )?;
        events::append(
            p,
            "gate.approve",
            json!({"gate": g.id, "turn": seq, "simulated": false, "quote": quote.trim()}),
        )?;
    }
    // The programs the plan's checks start are recorded as they are when the plan is approved.
    if g.kind == "plan" {
        let _ = crate::programs::record_all(p);
    }
    p.write_guard()?;
    let st = events::replay(p)?;
    let ng = st.gate(&g.id).cloned().unwrap();
    if ng.status != "approved" {
        return Err(refuse(
            strings::t("sweep_core.gates.approve.1", &[("id", &g.id.to_string())]),
            strings::t("sweep_core.gates.approve.11", &[]),
            &[&strings::t("sweep_core.gates.approve.12", &[])],
            strings::t("sweep_core.gates.approve.13", &[]),
        ));
    }
    Ok(ng)
}

pub fn reject(p: &Project, arg: &str, note: &str, quote: &str) -> R<Gate> {
    let st = events::require_chain(p)?;
    let g = find_gate(&st, arg)?.clone();
    refuse_if_superseded(&g, "reject")?;
    if g.status != "open" {
        return Err(refuse(
            strings::t("sweep_core.gates.reject.1", &[("id", &g.id.to_string())]),
            strings::t(
                "sweep_core.gates.reject.2",
                &[("status", &g.status.to_string())],
            ),
            &[&strings::t("sweep_core.gates.reject.3", &[])],
            strings::t("sweep_core.gates.reject.4", &[]),
        ));
    }
    let (seq, _) = decisions::decide_turn_with(
        p,
        &st,
        g.open_seq,
        events::Decide::Reject,
        Kind::Gate,
        quote,
        decisions::same_gate_waiting(p, &g.kind),
    )?;
    events::append(
        p,
        "gate.reject",
        json!({"gate": g.id, "turn": seq, "note": note, "quote": quote.trim()}),
    )?;
    p.write_guard()?;
    let st = events::replay(p)?;
    Ok(st.gate(&g.id).cloned().unwrap())
}

pub fn gate_json(g: &Gate) -> Value {
    json!({
        "id": g.id, "kind": g.kind, "ref": g.refr, "round": g.round, "status": g.status,
        "opened_at": g.open_at, "simulated": g.simulated, "human_turn": g.turn, "note": g.note, "quote": g.quote, "human_message": g.message, "caution": g.caution, "transcript_check": g.transcript,
    })
}

/// `bf test-mode grant`
pub fn grant(p: &Project, quote: &str) -> R<Value> {
    let st = events::require_chain(p)?;
    let (seq, _) = decisions::decide_turn(p, &st, 0, events::Decide::Grant, Kind::Gate, quote)?;
    if st.turns.last().map(|t| t.seq) != Some(seq) {
        return Err(refuse(
            strings::t("sweep_core.gates.grant.1", &[]),
            strings::t("sweep_core.gates.grant.2", &[]),
            &[
                &strings::t("sweep_core.gates.grant.3", &[]),
                &strings::t("sweep_core.gates.grant.4", &[]),
            ],
            strings::t("sweep_core.gates.grant.5", &[]),
        ));
    }
    let run = st.active_run().map(|r| r.id.clone());
    let ev = events::append(
        p,
        "testmode.grant",
        json!({"turn": seq, "run": run, "quote": quote.trim()}),
    )?;
    p.write_guard()?;
    Ok(
        json!({"granted": true, "turn": seq, "run": run, "event": ev["seq"], "applies_to": run.clone().unwrap_or_else(|| strings::t("sweep_core.gates.grant.6", &[]))}),
    )
}

// ---- the designer's token (R-67) ----

/// The log event of a record the engine accepted from a designer (or, lifted, from the conductor).
pub const MADE_EVENT: &str = "design.made";
/// The log event of the human's words that lift the designer rule for one stage or one amendment.
pub const LIFT_EVENT: &str = "designer.lift";

/// The roles whose tokens put a record of this kind at the design stage: the designer for every kind,
/// and each role that writes the kind.
fn design_writers(kind: &str) -> Vec<&'static str> {
    let needle = strings::t("sweep_core.gates.design_writers.1", &[("kind", kind)]);
    crate::roles::ROLES
        .iter()
        .filter(|r| {
            r.at_design()
                && r.stage == "design"
                && (r.name == "designer" || r.writes_list().iter().any(|w| w.contains(&needle)))
        })
        .map(|r| r.name)
        .collect()
}

/// What the designer rule says about a record put now.
#[derive(Clone, Debug)]
pub struct Made {
    /// The stage (`requirements`...) or the amendment ID the record belongs to.
    pub subject: String,
    /// The role whose token was given; empty when the human lifted the rule.
    pub role: String,
    pub model: String,
    /// The human's words, when the rule was lifted.
    pub lifted: String,
}

/// The subject a design record belongs to: the open amendment that holds it when it is not a plan
/// repair, else the stage while its gate is not approved. `None` when the record is no design record, or belongs to a plan
/// repair or to an approved amendment, which need no designer.
fn designer_subject(st: &State, kind: &str, id: &str) -> Option<(String, bool)> {
    let stage = stage_of_kind(kind)?;
    let open = st.amends.iter().find(|a| {
        matches!(a.status.as_str(), "open" | "narrowed")
            && (a.ids.iter().any(|k| k == id) || a.touched.iter().any(|k| k == id))
    });
    if let Some(a) = open {
        if crate::amend::is_repair(a) {
            return None;
        }
        return Some((a.id.clone(), true));
    }
    if st.gate_passed(stage, None) {
        return None;
    }
    Some((stage.to_string(), false))
}

/// The words with which the human lifted the rule for `subject`, if they did.
fn lifted_words(p: &Project, subject: &str) -> R<Option<String>> {
    let st = events::replay(p)?;
    let log = events::load_log(p)?;
    Ok(log
        .events
        .iter()
        .rev()
        .filter(|e| {
            e["seq"]
                .as_u64()
                .map(|q| st.answers.contains(&q))
                .unwrap_or(false)
        })
        .find(|e| e["kind"] == LIFT_EVENT && e["subject"] == subject)
        .map(|e| e["quote"].as_str().unwrap_or("").to_string()))
}

/// Accept or refuse a design record put with `token` and the `model` the agent reports. `Ok(None)`
/// when the rule does not apply: role tokens are off, the record is no design record, or it belongs to
/// a plan repair. The caller writes the record and then calls [`design_made`] with the result.
pub fn designer_accept(
    p: &Project,
    st: &State,
    kind: &str,
    id: &str,
    token: Option<&str>,
    model: Option<&str>,
) -> R<Option<Made>> {
    if !p.policy.roles.tokens {
        return Ok(None);
    }
    let Some((subject, amendment)) = designer_subject(st, kind, id) else {
        return Ok(None);
    };
    let model = model.map(|m| m.trim()).unwrap_or("");
    let mut role = String::new();
    if amendment {
        if crate::run::holds_token(p, &format!("{subject}:designer"), token) {
            role = "designer".into();
        } else {
            for stage in crate::roles::design::STAGES {
                for r in crate::roles::ROLES
                    .iter()
                    .filter(|r| r.at_design() && !r.writes_list().is_empty())
                {
                    if crate::run::holds_token(p, &format!("{subject}:{}:{stage}", r.name), token)
                        && crate::roles::design::stage_may_put(p, &subject, stage, id)
                    {
                        role = r.name.to_string();
                    }
                }
            }
        }
    } else {
        for r in design_writers(kind) {
            if crate::run::holds_token(p, &format!("{}:{r}", crate::roles::DESIGN), token) {
                role = r.to_string();
                break;
            }
        }
    }
    if role.is_empty() {
        if let Some(words) = lifted_words(p, &subject)? {
            return Ok(Some(Made {
                subject,
                role,
                model: model.to_string(),
                lifted: words,
            }));
        }
        let what = if amendment {
            strings::t(
                "sweep_core.gates.designer_accept.10",
                &[("subject", &subject.to_string())],
            )
        } else {
            strings::t(
                "sweep_core.gates.designer_accept.11",
                &[("subject", &subject.to_string())],
            )
        };
        return Err(refuse(
            strings::t(
                "sweep_core.gates.designer_accept.1",
                &[("kind", kind), ("id", id)],
            ),
            strings::t(
                "sweep_core.gates.designer_accept.2",
                &[("what", &what.to_string())],
            ),
            &[
                &strings::t(
                    "sweep_core.gates.designer_accept.3",
                    &[(
                        "v1",
                        (if amendment {
                            subject.as_str()
                        } else {
                            crate::roles::DESIGN
                        }),
                    )],
                ),
                &strings::t("sweep_core.gates.designer_accept.4", &[]),
                &strings::t(
                    "sweep_core.gates.designer_accept.5",
                    &[
                        ("what", &what.to_string()),
                        ("subject", &subject.to_string()),
                    ],
                ),
            ],
            strings::t("sweep_core.gates.designer_accept.6", &[("id", id)]),
        ));
    }
    if model.is_empty() {
        return Err(refuse(
            strings::t(
                "sweep_core.gates.designer_accept.1",
                &[("kind", kind), ("id", id)],
            ),
            strings::t("sweep_core.gates.designer_accept.7", &[]),
            &[&strings::t("sweep_core.gates.designer_accept.8", &[])],
            strings::t("sweep_core.gates.designer_accept.9", &[("id", id)]),
        ));
    }
    Ok(Some(Made {
        subject,
        role,
        model: model.to_string(),
        lifted: String::new(),
    }))
}

/// Keep with the record who made it: the log event the pages read.
pub fn design_made(p: &Project, id: &str, kind: &str, m: &Made) -> R<()> {
    events::append(
        p,
        MADE_EVENT,
        json!({"record": id, "record_kind": kind, "subject": m.subject, "role": m.role,
            "model": m.model, "lifted": m.lifted}),
    )?;
    p.write_guard()?;
    Ok(())
}

/// The `design.made` events of several records in one write to the log: one event for each, in order, as
/// `design_made` writes them, with one load of the log and one write for the whole batch.
pub fn designs_made(p: &Project, made: &[(&str, &str, &Made)]) -> R<()> {
    if made.is_empty() {
        return Ok(());
    }
    let items: Vec<(String, Value)> = made
        .iter()
        .map(|(id, kind, m)| {
            (
                MADE_EVENT.to_string(),
                json!({"record": id, "record_kind": kind, "subject": m.subject, "role": m.role,
                    "model": m.model, "lifted": m.lifted}),
            )
        })
        .collect();
    events::append_many(p, items)?;
    p.write_guard()?;
    Ok(())
}

/// Who made each record, by ID: the latest `design.made` event of each.
pub fn made_by(p: &Project) -> R<BTreeMap<String, Value>> {
    let log = events::load_log(p)?;
    let mut out = BTreeMap::new();
    for e in log.events.iter().filter(|e| e["kind"] == MADE_EVENT) {
        if let Some(id) = e["record"].as_str() {
            out.insert(id.to_string(), e.clone());
        }
    }
    Ok(out)
}

/// `bf roles lift <stage|A-n> --quote "..."`: the human lifts the designer rule for one stage or one
/// amendment. The words are recorded with the quote; a message lifts once.
pub fn designer_lift(p: &Project, subject: &str, quote: &str) -> R<Value> {
    let st = events::require_chain(p)?;
    let what = strings::t("sweep_core.gates.designer_lift.10", &[("subject", subject)]);
    let is_stage = DESIGN_ORDER.contains(&subject);
    let amend = st.amends.iter().find(|a| a.id == subject);
    if !is_stage && amend.is_none() {
        return Err(refuse(
            what,
            strings::t("sweep_core.gates.designer_lift.1", &[]),
            &[&strings::t("sweep_core.gates.designer_lift.2", &[])],
            strings::t("sweep_core.gates.designer_lift.3", &[]),
        ));
    }
    if let Some(a) = amend {
        if !matches!(a.status.as_str(), "open" | "narrowed") || crate::amend::is_repair(a) {
            return Err(refuse(
                what,
                strings::t(
                    "sweep_core.gates.designer_lift.4",
                    &[
                        ("subject", subject),
                        (
                            "v2",
                            &(if crate::amend::is_repair(a) {
                                strings::t("sweep_core.gates.designer_lift.5", &[]).to_string()
                            } else {
                                a.status.clone()
                            })
                            .to_string(),
                        ),
                    ],
                ),
                &[&strings::t("sweep_core.gates.designer_lift.6", &[])],
                strings::t("sweep_core.gates.designer_lift.3", &[]),
            ));
        }
    }
    if lifted_words(p, subject)?.is_some() {
        return Err(refuse(
            what,
            strings::t("sweep_core.gates.designer_lift.7", &[]),
            &[&strings::t("sweep_core.gates.designer_lift.8", &[])],
            strings::t("sweep_core.gates.designer_lift.9", &[]),
        ));
    }
    // Only words written after the work they lift: after the amendment was opened, or after the gate
    // before the stage was approved.
    let after = match amend {
        Some(a) => a.opened_seq,
        None => {
            let i = DESIGN_ORDER.iter().position(|k| *k == subject).unwrap_or(0);
            DESIGN_ORDER[..i]
                .iter()
                .filter_map(|k| st.latest_gate(k, None))
                .filter(|g| g.status == "approved")
                .filter_map(|g| g.decided_seq)
                .max()
                .unwrap_or(0)
        }
    };
    let mut st = st;
    for e in events::load_log(p)?
        .events
        .iter()
        .filter(|e| e["kind"] == LIFT_EVENT)
    {
        if let Some(t) = e["turn"].as_u64() {
            if let Some(x) = st.turns.iter_mut().find(|x| x.seq == t) {
                x.used = true;
            }
        }
    }
    let (seq, message) =
        decisions::decide_turn(p, &st, after, events::Decide::Approve, Kind::Release, quote)?;
    events::append(
        p,
        LIFT_EVENT,
        json!({"subject": subject, "turn": seq, "message": message, "quote": quote.trim()}),
    )?;
    p.write_guard()?;
    Ok(json!({"lifted": subject, "quote": quote.trim()}))
}

// ---- amendments ----

/// The amendment that is open now (not approved, not withdrawn), if any.
fn open_amendment(st: &State) -> Option<&events::Amend> {
    st.amends
        .iter()
        .find(|a| matches!(a.status.as_str(), "open" | "narrowed"))
}

/// Check the IDs of an amendment and work out its impact set.
fn amend_impact(p: &Project, ids: &[String]) -> R<(Value, Vec<String>)> {
    for id in ids {
        // A new record can be amended in too (the plan is frozen after its gate); it just has no links yet.
        if schema::kind_of_id(id).is_none() {
            p.require_record(id)?;
        }
    }
    let pl = plan::load(p)?;
    let imp = ledger::impact(p, &pl, ids)?;
    let mut all: Vec<String> = ids.to_vec();
    for k in ["units", "handoffs", "checks", "checkpoints"] {
        all.extend(str_list(&imp, k));
    }
    all.sort();
    all.dedup();
    Ok((imp, all))
}

pub fn amend_open(p: &Project, ids: &[String]) -> R<Value> {
    amend_open_marked(p, ids, false, None, None)
}

/// The longest title an amendment takes, in characters.
pub const AMEND_TITLE_MAX: usize = 140;

/// A title the engine accepts: one sentence in one line, not empty and not long.
fn check_amend_title(title: &str) -> R<String> {
    let t = title.trim();
    let key = if t.is_empty() {
        "empty"
    } else if t.contains('\n') || t.contains('\r') {
        "lines"
    } else if t.chars().count() > AMEND_TITLE_MAX {
        "long"
    } else {
        return Ok(t.to_string());
    };
    Err(refuse_owned(
        strings::t("amend.title.refused", &[]),
        strings::t(
            &format!("amend.title.because.{key}"),
            &[("max", &AMEND_TITLE_MAX.to_string())],
        ),
        vec![strings::t("amend.title.do_this", &[])],
        strings::t("amend.title.worked_when", &[]),
    ))
}

/// Set or change the title of an amendment that is open or narrowed. It is not part of the set, so
/// it leaves the narrowing as it is.
pub fn amend_title(p: &Project, arg: Option<&str>, title: &str) -> R<Value> {
    let st = events::require_chain(p)?;
    let title = check_amend_title(title)?;
    let aid = match arg {
        Some(a) if st.amends.iter().any(|x| x.id == a) => a.to_string(),
        Some(a) => {
            return Err(refuse_owned(
                strings::t("amend.title.unknown.refused", &[]),
                strings::t("amend.title.unknown.because", &[("id", a)]),
                vec![strings::t("amend.title.do_this", &[])],
                strings::t("amend.title.worked_when", &[]),
            ))
        }
        None => match open_amendment(&st) {
            Some(o) => o.id.clone(),
            None => {
                return Err(refuse_owned(
                    strings::t("amend.title.unknown.refused", &[]),
                    strings::t("amend.title.none_open", &[]),
                    vec![strings::t("amend.title.do_this", &[])],
                    strings::t("amend.title.worked_when", &[]),
                ))
            }
        },
    };
    let settled = st
        .amends
        .iter()
        .find(|x| x.id == aid)
        .is_some_and(|x| !matches!(x.status.as_str(), "open" | "narrowed"));
    if settled {
        return Err(refuse_owned(
            strings::t("amend.title.unknown.refused", &[]),
            strings::t("amend.title.settled", &[("id", &aid)]),
            vec![strings::t("amend.title.do_this", &[])],
            strings::t("amend.title.worked_when", &[]),
        ));
    }
    events::append(p, "amend.title", json!({"amend": aid, "title": title}))?;
    p.write_guard()?;
    Ok(json!({"amend": aid, "title": title}))
}

/// The open findings of checkpoint reviews an amendment names as the ones it answers (R-38), each as
/// `K-1/r1.2`: every one must exist and be open now, else the command is refused.
pub fn check_answers(p: &Project, st: &State, list: &str) -> R<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for id in list
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|x| !x.is_empty())
    {
        let bad = || crate::refusal::from_key("findings_message.refuse.answers_bad", &[("id", id)]);
        let (k, rest) = id.split_once('/').ok_or_else(bad)?;
        let (round, index) = rest
            .strip_prefix('r')
            .and_then(|x| x.split_once('.'))
            .and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<usize>().ok()?)))
            .filter(|_| k.starts_with("K-"))
            .ok_or_else(bad)?;
        let rs = crate::ckreview::rounds(p, k)?;
        let found = rs
            .iter()
            .find(|r| r.round == round)
            .and_then(|r| r.findings.get(index.wrapping_sub(1)));
        let not_open = |fate: &str| {
            crate::refusal::from_key(
                "findings_message.refuse.answers_not_open",
                &[("id", id), ("fate", fate)],
            )
        };
        let Some(f) = found else {
            return Err(not_open(&crate::strings::t(
                "findings_message.refuse.answers_not_open.no_such",
                &[],
            )));
        };
        if let Some((x, _)) = crate::ckreview::fate(st, k, round, index - 1, f) {
            return Err(not_open(&x));
        }
        if !out.iter().any(|o| o == id) {
            out.push(id.to_string());
        }
    }
    Ok(out)
}

/// Open an amendment; `repair` marks it as a plan repair, which the engine refuses when the set holds
/// a design part (R-41).
/// `from_design` names the fix design's checkpoint whose marked item the repair comes from (D-30, R-64):
/// such a repair is the human's for good and is never judged (finding F-202).
pub fn amend_open_marked(
    p: &Project,
    ids: &[String],
    repair: bool,
    from_design: Option<&str>,
    title: Option<&str>,
) -> R<Value> {
    amend_open_answering(p, ids, repair, from_design, "", title)
}

/// `amend_open_marked` with the open findings the amendment answers (R-38), as `K-1/r1.2,K-1/r1.3`.
pub fn amend_open_answering(
    p: &Project,
    ids: &[String],
    repair: bool,
    from_design: Option<&str>,
    answers: &str,
    title: Option<&str>,
) -> R<Value> {
    let st = events::require_chain(p)?;
    let title = title.map(check_amend_title).transpose()?;
    if ids.is_empty() {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_open_answering.1", &[]),
            strings::t("sweep_core.gates.amend_open_answering.2", &[]),
            &[&strings::t("sweep_core.gates.amend_open_answering.3", &[])],
            strings::t("sweep_core.gates.amend_open_answering.4", &[]),
        ));
    }
    // While the run's flag is on, nothing that only the human can approve may hold the one open place
    // (R-73, finding F-223). The flag is read from the run's state, whatever session calls.
    if crate::absent::is_on(&st) && (!repair || from_design.is_some()) {
        let key = if repair {
            "absent_judge.open.because.from_design"
        } else {
            "absent_judge.open.because.not_repair"
        };
        return Err(refuse_owned(
            strings::t("absent_judge.open.refused", &[]),
            strings::t(key, &[]),
            vec![strings::t("absent_judge.open.do_this", &[])],
            strings::t("absent_judge.open.worked_when", &[]),
        ));
    }
    if let Some(open) = open_amendment(&st) {
        let o = open.id.clone();
        return Err(refuse_owned(
            strings::t("sweep_core.gates.amend_open_answering.1", &[]),
            strings::t(
                "sweep_core.gates.amend_open_answering.5",
                &[("o", &o.to_string())],
            ),
            vec![
                strings::t(
                    "sweep_core.gates.amend_open_answering.6",
                    &[("o", &o.to_string())],
                ),
                strings::t(
                    "sweep_core.gates.amend_open_answering.7",
                    &[("o", &o.to_string())],
                ),
            ],
            strings::t("sweep_core.gates.amend_open_answering.8", &[]),
        ));
    }
    if repair {
        crate::amend::refuse_repair_mark(
            &strings::t("sweep_core.gates.amend_open_answering.9", &[]),
            ids,
        )?;
    }
    if let Some(k) = from_design {
        crate::judge::refuse_bad_from_design(p, k, repair)?;
    }
    let answers = check_answers(p, &st, answers)?;
    let (imp, all) = amend_impact(p, ids)?;
    let id = format!("A-{}", st.amends.len() + 1);
    let mut data =
        json!({"amend": id, "ids": ids, "impact": imp, "impact_ids": all, "repair": repair});
    if !answers.is_empty() {
        data["answers"] = json!(answers);
    }
    if let Some(k) = from_design {
        data["from_design"] = json!(k);
    }
    if let Some(t) = title {
        data["title"] = json!(t);
    }
    events::append(p, "amend.open", data.clone())?;
    p.write_guard()?;
    Ok(data)
}

/// Inside the open amendment: insert a checkpoint before or after a named one, or split one. The
/// operation is kept in the amendment and takes effect only when the human approves it (R-64).
pub fn amend_checkpoint(
    p: &Project,
    pos: &[String],
    title: Option<&str>,
    replace: bool,
) -> R<Value> {
    let st = events::require_chain(p)?;
    let Some(open) = open_amendment(&st) else {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_checkpoint.1", &[]),
            strings::t("sweep_core.gates.amend_checkpoint.2", &[]),
            &[&strings::t("sweep_core.gates.amend_checkpoint.3", &[])],
            strings::t("sweep_core.gates.amend_checkpoint.4", &[]),
        ));
    };
    let aid = open.id.clone();
    let dropped_lines =
        |ops: &[Value]| -> Vec<String> { ops.iter().map(crate::amend::op_line).collect() };
    if pos.first().map(|x| x.as_str()) == Some("clear") {
        if pos.len() != 1 {
            return Err(crate::refusal::from_key("cli.amend_merge.usage", &[]));
        }
        if open.ops.is_empty() {
            return Ok(json!({"amend": aid, "cleared": false, "dropped": [],
                "note": &strings::t("cli.amend_merge.clear.none", &[("amend", &aid)])}));
        }
        events::append(
            p,
            "amend.checkpoint.clear",
            json!({"amend": aid, "dropped": open.ops}),
        )?;
        p.write_guard()?;
        return Ok(json!({"amend": aid, "cleared": true,
            "dropped": dropped_lines(&open.ops),
            "note": &strings::t("cli.amend_merge.clear.done", &[("amend", &aid)])}));
    }
    let op = crate::amend::op_from_args(pos, title)?;
    let mut ops = if replace { vec![] } else { open.ops.clone() };
    ops.push(op.clone());
    let edit = crate::amend::edit_of(p, &st, &ops)?;
    let touched = edit.touched();
    let problems = crate::amend::result_problems(p, open, &edit)?;
    let mut data = json!({"amend": aid, "op": op, "touched": touched, "renamed": edit.renames});
    if replace {
        data["replace"] = json!(true);
        data["dropped"] = json!(open.ops);
    }
    events::append(p, "amend.checkpoint", data)?;
    p.write_guard()?;
    let mut out = json!({"amend": aid, "op": op,
        "renamed": edit.renames.iter().map(|(o, n)| json!({"from": o, "to": n})).collect::<Vec<_>>(),
        "created": edit.created, "touched": touched, "plan_problems": problems,
        "note": &strings::t("sweep_core.gates.amend_checkpoint.5", &[])});
    if replace {
        out["dropped"] = json!(dropped_lines(&open.ops));
    }
    Ok(out)
}

/// Change the records the open amendment covers. It keeps its ID, goes back to open (the narrowing
/// is void) and needs a narrowing and a human message after this revision before it can be approved.
pub fn amend_revise(p: &Project, ids: &[String]) -> R<Value> {
    amend_revise_answering(p, ids, None)
}

/// `amend_revise` that may also name the open findings the amendment answers (R-38); with none named
/// the amendment keeps the ones it had.
pub fn amend_revise_answering(p: &Project, ids: &[String], answers: Option<&str>) -> R<Value> {
    let st = events::require_chain(p)?;
    let Some(open) = open_amendment(&st) else {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_revise_answering.1", &[]),
            strings::t("sweep_core.gates.amend_revise_answering.2", &[]),
            &[&strings::t(
                "sweep_core.gates.amend_revise_answering.3",
                &[],
            )],
            strings::t("sweep_core.gates.amend_revise_answering.4", &[]),
        ));
    };
    let aid = open.id.clone();
    if ids.is_empty() {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_revise_answering.1", &[]),
            strings::t("sweep_core.gates.amend_revise_answering.5", &[]),
            &[&strings::t(
                "sweep_core.gates.amend_revise_answering.6",
                &[],
            )],
            strings::t("sweep_core.gates.amend_revise_answering.7", &[]),
        ));
    }
    if open.repair {
        crate::amend::refuse_repair_mark(
            &strings::t("sweep_core.gates.amend_revise_answering.8", &[]),
            ids,
        )?;
    }
    let named = match answers {
        Some(a) => Some(check_answers(p, &st, a)?),
        None => None,
    };
    let (imp, all) = amend_impact(p, ids)?;
    let mut data = json!({"amend": aid, "ids": ids, "impact": imp, "impact_ids": all});
    if let Some(n) = named {
        data["answers"] = json!(n);
    }
    events::append(p, "amend.revise", data)?;
    p.write_guard()?;
    Ok(
        json!({"amend": aid, "revised": true, "ids": ids, "impact": imp, "impact_ids": all,
        "note": &strings::t("sweep_core.gates.amend_revise_answering.9", &[])}),
    )
}

/// Withdraw an amendment the human has not approved. The log keeps that it existed and that it was
/// withdrawn; it can no longer be narrowed or approved.
pub fn amend_withdraw(p: &Project, arg: Option<&str>, reason: &str) -> R<Value> {
    let st = events::require_chain(p)?;
    let Some(aid) = arg else {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_withdraw.1", &[]),
            strings::t("sweep_core.gates.amend_withdraw.2", &[]),
            &[&strings::t("sweep_core.gates.amend_withdraw.3", &[])],
            strings::t("sweep_core.gates.amend_withdraw.4", &[]),
        ));
    };
    let Some(a) = st.amends.iter().find(|a| a.id == aid) else {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_withdraw.1", &[]),
            strings::t("sweep_core.gates.amend_withdraw.5", &[("aid", aid)]),
            &[&strings::t("sweep_core.gates.amend_withdraw.6", &[])],
            strings::t("sweep_core.gates.amend_withdraw.4", &[]),
        ));
    };
    if a.status == "approved" || a.status == "withdrawn" {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_withdraw.7", &[("aid", aid)]),
            strings::t(
                "sweep_core.gates.amend_withdraw.8",
                &[("status", &a.status.to_string())],
            ),
            &[&strings::t("sweep_core.gates.amend_withdraw.9", &[])],
            strings::t("sweep_core.gates.amend_withdraw.4", &[]),
        ));
    }
    if reason.trim().is_empty() {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_withdraw.7", &[("aid", aid)]),
            strings::t("sweep_core.gates.amend_withdraw.10", &[]),
            &[&strings::t(
                "sweep_core.gates.amend_withdraw.11",
                &[("aid", aid)],
            )],
            strings::t("sweep_core.gates.amend_withdraw.12", &[]),
        ));
    }
    // The records the amendment changed go back to the content last approved, and one it added is
    // taken out of the records in force; all or none (R-44).
    let back = crate::amend::withdraw_plan(p, &st, a)?;
    // What the withdrawal takes away is written into its event first, so the log keeps it: the
    // record an amendment added, and the content a restored record held (R-44).
    let mut taken = serde_json::Map::new();
    for (id, _) in &back {
        if let Some(r) = p.get_record(id)? {
            taken.insert(id.clone(), r);
        }
    }
    let written = crate::amend::apply_withdraw(p, &back)?;
    let listed: Vec<Value> = back
        .iter()
        .map(|(id, how)| {
            json!({"id": id, "how": match how {
                crate::amend::Back::Restore(_) => "restored",
                crate::amend::Back::Remove => "removed",
            }})
        })
        .collect();
    if let Err(e) = events::append(
        p,
        "amend.withdraw",
        json!({"amend": aid, "reason": reason.trim(), "put_back": listed, "taken_away": taken}),
    ) {
        crate::amend::undo_writes(p, &written);
        return Err(e);
    }
    p.write_guard()?;
    Ok(json!({"amend": aid, "withdrawn": true, "reason": reason.trim(), "put_back": listed}))
}

/// The status of an amendment as the human sees it: open, approved or withdrawn.
pub fn amend_status(a: &events::Amend) -> &'static str {
    match a.status.as_str() {
        "approved" => "approved",
        "withdrawn" => "withdrawn",
        _ => "open",
    }
}

pub fn amendments_json(st: &State) -> Vec<Value> {
    st.amends
        .iter()
        .map(|a| {
            json!({"id": a.id, "title": a.title, "ids": a.ids, "status": amend_status(a),
                "repair": crate::amend::is_repair(a), "answers": a.answers,
                "withdrawn_why": a.withdrawn_why})
        })
        .collect()
}

/// `bf amend narrow --again [A-n]`: rebuild the stored "before" copies of a narrowed amendment from the
/// approved content in the log, keeping its keep set, waived records and reasons. It is a new narrowing in
/// the log, so the human reads the page again before approving. It refuses when a record's approved text
/// cannot be read from the log, and names that record.
pub fn amend_narrow_again(p: &Project, arg: Option<&str>) -> R<Value> {
    let st = events::require_chain(p)?;
    let a = match arg {
        Some(id) => st.amends.iter().find(|a| a.id == id),
        None => st.amends.iter().rev().find(|a| a.status == "narrowed"),
    };
    let Some(a) = a.filter(|a| a.status == "narrowed") else {
        return Err(refuse_owned(
            strings::t("cli.amend.again.none.refused", &[]),
            strings::t("cli.amend.again.none.because", &[]),
            vec![strings::t("cli.amend.again.none.do_this", &[])],
            strings::t("cli.amend.again.none.worked_when", &[]),
        ));
    };
    let (_, lost) = crate::amend::wrong_before(&st, a);
    if !lost.is_empty() {
        return Err(refuse_owned(
            strings::t("cli.amend.again.lost.refused", &[("amend", &a.id)]),
            strings::t("cli.amend.again.lost.because", &[("ids", &lost.join(", "))]),
            vec![strings::t(
                "cli.amend.again.lost.do_this",
                &[("amend", &a.id)],
            )],
            strings::t("cli.amend.again.lost.worked_when", &[]),
        ));
    }
    let file = json!({"amend": a.id, "keep": a.keep, "waive": a.waive, "reasons": a.reasons});
    let mut out = amend_narrow(p, &file)?;
    out["rebuilt_before"] = json!(true);
    Ok(out)
}

pub fn amend_narrow(p: &Project, file: &Value) -> R<Value> {
    let st = events::require_chain(p)?;
    let aid = file
        .get("amend")
        .and_then(|v| v.as_str())
        .map(|x| x.to_string())
        .or_else(|| open_amendment(&st).map(|a| a.id.clone()));
    let Some(aid) = aid else {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_narrow.1", &[]),
            strings::t("sweep_core.gates.amend_narrow.2", &[]),
            &[&strings::t("sweep_core.gates.amend_narrow.3", &[])],
            strings::t("sweep_core.gates.amend_narrow.4", &[]),
        ));
    };
    let Some(a) = st.amends.iter().find(|a| a.id == aid) else {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_narrow.1", &[]),
            strings::t(
                "sweep_core.gates.amend_narrow.5",
                &[("aid", &aid.to_string())],
            ),
            &[&strings::t("sweep_core.gates.amend_narrow.6", &[])],
            strings::t("sweep_core.gates.amend_narrow.7", &[]),
        ));
    };
    if a.status == "withdrawn" {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_narrow.1", &[]),
            strings::t(
                "sweep_core.gates.amend_narrow.8",
                &[("aid", &aid.to_string())],
            ),
            &[&strings::t("sweep_core.gates.amend_narrow.9", &[])],
            strings::t("sweep_core.gates.amend_narrow.10", &[]),
        ));
    }
    if a.status == "approved" {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_narrow.1", &[]),
            strings::t(
                "sweep_core.gates.amend_narrow.11",
                &[("aid", &aid.to_string())],
            ),
            &[&strings::t("sweep_core.gates.amend_narrow.12", &[])],
            strings::t("sweep_core.gates.amend_narrow.13", &[]),
        ));
    }
    crate::amend::refuse_if_names_missing(p, a, "cli.amend.missing_narrow")?;
    let keep = str_list(file, "keep");
    let waive = str_list(file, "waive");
    let reasons = file.get("reasons").cloned().unwrap_or(json!({}));
    let mut problems: Vec<String> = Vec::new();
    let mut adds = false;
    let full: Vec<String> = a.keep.clone();
    for k in &keep {
        if !full.contains(k) {
            adds = true;
            problems.push(strings::t(
                "cli.amend.narrow.problem.not_in_set",
                &[("id", k)],
            ));
        }
    }
    for dropped in full.iter().filter(|x| !keep.contains(x)) {
        if reasons
            .get(dropped)
            .and_then(|v| v.as_str())
            .map(|r| r.trim().is_empty())
            .unwrap_or(true)
        {
            problems.push(strings::t(
                "cli.amend.narrow.problem.dropped_no_reason",
                &[("id", dropped)],
            ));
        }
    }
    for w in &waive {
        if !keep.contains(w) && !a.ids.contains(w) {
            problems.push(strings::t(
                "cli.amend.narrow.problem.waived_not_part",
                &[("id", w)],
            ));
        }
        if reasons
            .get(w)
            .and_then(|v| v.as_str())
            .map(|r| r.trim().is_empty())
            .unwrap_or(true)
        {
            problems.push(strings::t(
                "cli.amend.narrow.problem.waived_no_reason",
                &[("id", w)],
            ));
        }
    }
    if !problems.is_empty() {
        let mut steps: Vec<String> = problems
            .iter()
            .map(|x| strings::t("cli.amend.narrow.fix", &[("problem", x)]))
            .collect();
        if adds {
            steps.push(strings::t("cli.amend.narrow.add_step", &[("amend", &aid)]));
        }
        steps.push(strings::t("cli.amend.narrow.again", &[]));
        return Err(refuse_owned(
            strings::t("cli.amend.narrow.problems.refused", &[]),
            strings::t(
                "cli.amend.narrow.problems.because",
                &[("count", &problems.len().to_string())],
            ),
            steps,
            strings::t("cli.amend.narrow.problems.worked_when", &[]),
        ));
    }
    // A closed checkpoint stays closed: the kept set sends none of its landed units back to work.
    let mut narrowed = a.clone();
    narrowed.keep = keep.clone();
    narrowed.waive = waive.clone();
    refuse_if_closed_units_reopen(p, &st, &narrowed, "cli.closed_stays.narrow_refused")?;
    // The records of the set as the human reads them now: approval is refused if they change later.
    // Everything that differs from the last approved content, kept records included, is stored with
    // the narrowing; the page shows that list and the fingerprint covers exactly it.
    let (changes, set_hash) = crate::amend::narrowing(p, &st, a, &keep)?;
    events::append(
        p,
        "amend.narrow",
        json!({"amend": aid, "keep": keep, "waive": waive, "reasons": reasons, "set_hash": set_hash, "changes": changes}),
    )?;
    p.write_guard()?;
    Ok(json!({"amend": aid, "keep": keep, "waive": waive}))
}

pub fn amend_approve(p: &Project, arg: Option<&str>, quote: &str) -> R<Value> {
    let log = events::load_log(p)?;
    let st = events::require_chain(p)?;
    let aid = arg.map(|x| x.to_string()).or_else(|| {
        st.amends
            .iter()
            .rev()
            .find(|a| a.status == "narrowed")
            .map(|a| a.id.clone())
    });
    let Some(aid) = aid else {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_approve.1", &[]),
            strings::t("sweep_core.gates.amend_approve.2", &[]),
            &[&strings::t("sweep_core.gates.amend_approve.3", &[])],
            strings::t("sweep_core.gates.amend_approve.4", &[]),
        ));
    };
    let a = st.amends.iter().find(|a| a.id == aid);
    if a.map(|a| a.status == "withdrawn").unwrap_or(false) {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_approve.1", &[]),
            strings::t(
                "sweep_core.gates.amend_approve.5",
                &[("aid", &aid.to_string())],
            ),
            &[&strings::t("sweep_core.gates.amend_approve.6", &[])],
            strings::t("sweep_core.gates.amend_approve.7", &[]),
        ));
    }
    if a.map(|a| a.status != "narrowed").unwrap_or(true) {
        return Err(refuse(
            strings::t("sweep_core.gates.amend_approve.1", &[]),
            strings::t(
                "sweep_core.gates.amend_approve.8",
                &[("aid", &aid.to_string())],
            ),
            &[&strings::t("sweep_core.gates.amend_approve.9", &[])],
            strings::t("sweep_core.gates.amend_approve.4", &[]),
        ));
    }
    if let Some(a) = a {
        crate::amend::refuse_if_names_missing(p, a, "cli.amend.missing_approve")?;
    }
    let last_change = log.events.iter().rev().find(|e| {
        matches!(e["kind"].as_str(), Some("amend.narrow" | "amend.revise"))
            && e["amend"] == aid.as_str()
    });
    let narrow_seq = last_change.and_then(|e| e["seq"].as_u64()).unwrap_or(0);
    // The hash the narrowing stored, and the hash of the set as it stands now (TH-6, TH-12).
    let hashes = match (a, last_change.and_then(|e| e["set_hash"].as_str())) {
        (Some(a), Some(listed)) => crate::amend::narrowing(p, &st, a, &a.keep)
            .ok()
            .map(|(_, now)| (listed.to_string(), now)),
        _ => None,
    };
    // A set that changed since its narrowing keeps the refusal that says so (its text is the same
    // as before; the judge compares the same two hashes next).
    if let (Some((listed, now)), Some(a), Some(e)) = (&hashes, a, last_change) {
        if listed != now {
            crate::amend::refuse_if_changed_since_narrowing(p, a, e)?;
        }
    }
    let (seq, _) = decisions::decide_turn_in(
        p,
        &st,
        narrow_seq,
        events::Decide::Approve,
        Kind::Amend,
        quote,
        decisions::Judging {
            hashes,
            ..decisions::Judging::default()
        },
    )?;
    let a = a.unwrap();
    approval_checks(p, &st, a, last_change, true)?;
    let edit = approval_edit_of(p, &st, a)?;
    let cps = match &edit {
        Some(e) => e.cps.clone(),
        None => plan::load(p)?.checkpoints,
    };
    let closed_kept = closed_kept_of(&st, a, &cps);
    let unblocked = finish_approval(
        p,
        &st,
        a,
        edit,
        json!({"turn": seq, "quote": quote.trim(), "tests_rule": true}),
    )?;
    Ok(
        json!({"amend": aid, "approved": true, "turn": seq, "unblocked": unblocked,
        "closed_kept": closed_kept}),
    )
}

/// The checks every approval passes, the human's and the judge's (R-69): the stage coverage (a plan
/// repair needs none and may hold no design part, R-41), no record of the set changed since the
/// narrowing the reader read (TH-12), and a plan that has no problem the plan in force did not have.
/// `marker` says whether the approval carries the tests-rule marker (the human's does, the judge's not).
pub(crate) fn approval_checks(
    p: &Project,
    st: &State,
    a: &events::Amend,
    last_change: Option<&Value>,
    marker: bool,
) -> R<()> {
    // Every stage covered and every requirement linked, before the approval is written (R-40).
    // A plan repair needs no stage sentences and no links, but it may not hold a design part (R-41).
    if a.repair {
        crate::amend::refuse_repair_mark(
            &strings::t("cli.amend.approve_repair_what", &[("amend", &a.id)]),
            &a.ids,
        )?;
    }
    if !crate::amend::is_repair(a) {
        crate::amend::refuse_if_uncovered(p, a)?;
    }
    // And no record of the set changed after the narrowing the human read (TH-12).
    if let Some(e) = last_change {
        crate::amend::refuse_if_changed_since_narrowing(p, a, e)?;
    }
    // A closed checkpoint stays closed: no landed unit of one goes back to work (D-112).
    refuse_if_closed_units_reopen(p, st, a, "cli.closed_stays.approve_refused")?;
    // The plan the amendment leaves meets the space's standing targets, and the amendment itself stays
    // within the bound on its units (R-110, C-36).
    refuse_if_amendment_misses_targets(p, st, a)?;
    // The plan the amendment leaves, with its checkpoint operations if it has any, must pass the plan
    // check at every approval (R-64, FU-35).
    if !a.ops.is_empty() {
        let e = crate::amend::edit_of(p, st, &a.ops)?;
        return crate::amend::refuse_if_result_breaks_plan(p, a, &e);
    }
    // Any other approval: the plan it leaves has no problem that the plan in force has not, a check it
    // changed by `bf record put` counting as new for the test-target judge (R-69).
    let added = new_plan_problems(p, a, marker)?;
    if !added.is_empty() {
        let aid = &a.id;
        let mut steps: Vec<String> = added
            .iter()
            .take(20)
            .map(|x| strings::t("cli.amend.adds_problem.fix", &[("problem", x)]))
            .collect();
        steps.push(strings::t(
            "cli.amend.adds_problem.again",
            &[("amend", aid)],
        ));
        return Err(refuse_owned(
            strings::t("cli.amend.adds_problem.refused", &[("amend", aid)]),
            strings::t(
                "cli.amend.adds_problem.because",
                &[
                    ("count", &added.len().to_string()),
                    ("problems", &added.join("; ")),
                ],
            ),
            steps,
            strings::t("cli.amend.adds_problem.worked_when", &[]),
        ));
    }
    // And the plan the amendment leaves passes the plan check, as with checkpoint operations (FU-35).
    let e = crate::amend::edit_of(p, st, &a.ops)?;
    crate::amend::refuse_if_result_breaks_plan(p, a, &e)
}

/// Refuse while the plan the amendment would leave misses a standing target of the space, or the
/// amendment's own units pass the bound of `amendment_units`. The plan it leaves is the approved plan
/// over the records of `amend::Edit::load` (its checkpoint operations applied when it has any).
fn refuse_if_amendment_misses_targets(p: &Project, st: &State, a: &events::Amend) -> R<()> {
    if p.policy.targets.is_empty() {
        return Ok(());
    }
    let approved = before_plan(p, a)?;
    let e = match approval_edit_of(p, st, a)? {
        Some(e) => e,
        None => crate::amend::Edit::load(p)?,
    };
    let leaving = approved.edited(e.units, e.cps, e.checks);
    let readings = plan::standing::readings(&p.policy, &leaving, Some(&approved));
    plan::standing::refuse_if_missed(&readings, Some(&a.id))
}

/// Refuse while an ID the amendment names has no record (the judge's approval, as the human's).
pub(crate) fn refuse_if_names_missing_for(p: &Project, a: &events::Amend) -> R<()> {
    crate::amend::refuse_if_names_missing(p, a, "cli.amend.missing_approve")
}

/// The plan the checkpoint operations of `a` leave, when it has any.
pub(crate) fn approval_edit_of(
    p: &Project,
    st: &State,
    a: &events::Amend,
) -> R<Option<crate::amend::Edit>> {
    if a.ops.is_empty() {
        Ok(None)
    } else {
        Ok(Some(crate::amend::edit_of(p, st, &a.ops)?))
    }
}

/// The plan in force before the narrowing of `a`: the plan on disk with each record the amendment
/// changed put back as it was approved (a new record removed), A
/// check the amendment changed counts as new against it.
pub(crate) fn before_plan(p: &Project, a: &events::Amend) -> R<plan::Plan> {
    let mut before = plan::load(p)?;
    for c in &a.changes {
        let rec = if c["record"].is_null() {
            &c["was"]
        } else {
            &c["record"]
        };
        let list = match s(rec, "kind") {
            "unit" => &mut before.units,
            "checkpoint" => &mut before.checkpoints,
            "check" => &mut before.checks,
            "handoff" => &mut before.handoffs,
            _ => continue,
        };
        let id = s(c, "id").to_string();
        list.retain(|r| s(r, "id") != id);
        if s(c, "how") != "new" && !c["was"].is_null() {
            list.push(c["was"].clone());
        }
    }
    Ok(before)
}

/// The plan problems an approval of `a` (one with no checkpoint operation) would add: those of the plan
/// on disk now (the records of the narrowing as they stand, with the approval's effect on which units
/// count as new for the tests rule) that the plan in force before the narrowing did not have.
pub(crate) fn new_plan_problems(p: &Project, a: &events::Amend, marker: bool) -> R<Vec<String>> {
    let now = plan::load(p)?;
    let mut before = before_plan(p, a)?;
    let base: Vec<String> = plan::problems_of_edited(
        p,
        &before,
        before.units.clone(),
        before.checkpoints.clone(),
        before.checks.clone(),
        &[],
    )?;
    if marker {
        // The human's approval carries the marker: a unit it adds, or changes in `files`, `text` or
        // `delivers`, counts as new for the tests rule; a change of `depends_on` or `estimate` alone not.
        for c in &a.changes {
            let rec = &c["record"];
            if s(rec, "kind") != "unit" {
                continue;
            }
            let new = match s(c, "how") {
                "new" => true,
                "changed" => ["files", "text", "delivers"]
                    .iter()
                    .any(|f| rec.get(*f) != c["was"].get(*f)),
                _ => false,
            };
            if new {
                before.new_units.insert(s(rec, "id").to_string());
            }
        }
    }
    // The plan after the narrowing holds the handoffs as they stand on disk now.
    before.handoffs = now.handoffs.clone();
    // The units the approval sends back to work count as not landed on this side only.
    let st = events::replay(p)?;
    let reopened = reopen_units_of(&now.units, &st, a);
    let after = plan::problems_of_edited(
        p,
        &before,
        now.units,
        now.checkpoints,
        now.checks,
        &reopened,
    )?;
    Ok(after.into_iter().filter(|x| !base.contains(x)).collect())
}

/// The landed units of closed checkpoints that an approval of `a` would send back to work, each with
/// its checkpoint, from the plan the amendment leaves (its checkpoint operations applied).
pub(crate) fn closed_units_sent_back(
    p: &Project,
    st: &State,
    a: &events::Amend,
) -> R<Vec<(String, String)>> {
    if st.closed.is_empty() {
        return Ok(vec![]);
    }
    let (units, cps) = if a.ops.is_empty() {
        let pl = plan::load(p)?;
        (pl.units, pl.checkpoints)
    } else {
        let e = crate::amend::edit_of(p, st, &a.ops)?;
        (e.units, e.cps)
    };
    let mut out = vec![];
    for uid in reopen_units_of(&units, st, a) {
        let own = units
            .iter()
            .find(|u| s(u, "id") == uid)
            .map(|u| s(u, "checkpoint").to_string())
            .unwrap_or_default();
        let k = if st.closed.contains_key(&own) {
            Some(own)
        } else {
            cps.iter()
                .find(|k| st.closed.contains_key(s(k, "id")) && str_list(k, "after").contains(&uid))
                .map(|k| s(k, "id").to_string())
        };
        if let Some(k) = k {
            if st.units.get(&uid).is_some_and(|u| u.state == "landed") {
                out.push((uid, k));
            }
        }
    }
    Ok(out)
}

/// Refuse, naming each unit, an amendment whose kept set would send a landed unit of a closed
/// checkpoint back to work. `what_key` is the key of the refused command.
pub(crate) fn refuse_if_closed_units_reopen(
    p: &Project,
    st: &State,
    a: &events::Amend,
    what_key: &str,
) -> R<()> {
    let sent = closed_units_sent_back(p, st, a)?;
    if sent.is_empty() {
        return Ok(());
    }
    let lines: Vec<String> = sent
        .iter()
        .map(|(u, k)| {
            strings::t(
                "cli.closed_stays.unit_line",
                &[("unit", u), ("checkpoint", k)],
            )
        })
        .collect();
    let names: Vec<String> = sent.iter().map(|(u, _)| u.clone()).collect();
    Err(refuse_owned(
        strings::t(what_key, &[("amend", &a.id)]),
        strings::t(
            "cli.closed_stays.because",
            &[
                ("count", &sent.len().to_string()),
                ("units", &lines.join("; ")),
            ],
        ),
        vec![
            strings::t(
                "cli.closed_stays.do_this.1",
                &[("units", &names.join(", "))],
            ),
            strings::t("cli.closed_stays.do_this.2", &[("amend", &a.id)]),
        ],
        strings::t("cli.closed_stays.worked_when", &[]),
    ))
}

/// The closed checkpoints that prove an ID the approval of `a` changes, each with those IDs: they keep
/// their earlier proof, and the approval records them as `closed_kept`.
pub(crate) fn closed_kept_of(st: &State, a: &events::Amend, cps: &[Value]) -> Vec<Value> {
    let changed: Vec<String> = a
        .keep
        .iter()
        .chain(a.ids.iter())
        .filter(|i| !a.waive.contains(i))
        .cloned()
        .collect();
    cps.iter()
        .filter(|k| st.closed.contains_key(s(k, "id")))
        .filter_map(|k| {
            let mut ids: Vec<String> = str_list(k, "proves")
                .into_iter()
                .filter(|i| changed.contains(i))
                .collect();
            ids.sort();
            ids.dedup();
            (!ids.is_empty()).then(|| json!({"checkpoint": s(k, "id"), "ids": ids}))
        })
        .collect()
}

/// The units an approval of `a` sends back to work, from the units of the plan it leaves: the one
/// function `finish_approval` writes as `reopen_units` and the plan comparisons count as not landed.
pub(crate) fn reopen_units_of(units: &[Value], st: &State, a: &events::Amend) -> Vec<String> {
    units
        .iter()
        .filter(|u| {
            let uid = s(u, "id").to_string();
            let del = str_list(u, "delivers");
            a.keep.contains(&uid)
                && st.units.contains_key(&uid)
                && (del.is_empty() || del.iter().any(|d| !a.waive.contains(d)))
        })
        .map(|u| s(u, "id").to_string())
        .collect()
}

/// Write the approval of `a` after its checks passed: what it re-opens is worked out from the plan now
/// (as the operations leave it), the operations' records are written, and `amend.approve` is recorded
/// with `who` (the human's turn and quote, or the judge's `by` and `judge_seq`). Returns the units the
/// approval unblocked.
pub(crate) fn finish_approval(
    p: &Project,
    st: &State,
    a: &events::Amend,
    edit: Option<crate::amend::Edit>,
    who: Value,
) -> R<Value> {
    let aid = a.id.clone();
    // What the amendment re-opens, worked out from the plan now (as the operations leave it) and
    // written into the event.
    let mut pl = plan::load(p)?;
    if let Some(e) = &edit {
        pl.units = e.units.clone();
        pl.checkpoints = e.cps.clone();
        pl.checks = e.checks.clone();
    }
    // What changed is the amendment's IDs and the kept impact set, less what the human waived.
    let changed: Vec<String> = a
        .keep
        .iter()
        .chain(a.ids.iter())
        .filter(|i| !a.waive.contains(i))
        .cloned()
        .collect();
    let reopen_units: Vec<String> = reopen_units_of(&pl.units, st, a);
    // A closed checkpoint stays closed: it is never in the list, its checks' receipts keep counting,
    // and what it proves that changed is recorded as kept (D-112).
    let closed_kept = closed_kept_of(st, a, &pl.checkpoints);
    let reopen_checkpoints: Vec<String> = pl
        .checkpoints
        .iter()
        .filter(|k| !st.closed.contains_key(s(k, "id")))
        .filter(|k| {
            str_list(k, "proves").iter().any(|i| changed.contains(i))
                || str_list(k, "after")
                    .iter()
                    .any(|u| reopen_units.contains(u))
        })
        .map(|k| s(k, "id").to_string())
        .collect();
    let mut reopen_checks: Vec<String> = pl
        .checks
        .iter()
        .filter(|c| {
            let cid = s(c, "id").to_string();
            (a.keep.contains(&cid) && str_list(c, "proves").iter().any(|i| changed.contains(i)))
                || reopen_units.contains(&s(c, "unit").to_string())
                || pl.checkpoints.iter().any(|k| {
                    reopen_checkpoints.contains(&s(k, "id").to_string())
                        && str_list(k, "checks").contains(&cid)
                })
        })
        .map(|c| s(c, "id").to_string())
        .collect();
    // The checks of a closed checkpoint, and those of its units, are never re-opened, even when an open
    // checkpoint that is re-opened lists them as well: their receipts keep counting for the closed one.
    let closed_cps: Vec<&Value> = pl
        .checkpoints
        .iter()
        .filter(|k| st.closed.contains_key(s(k, "id")))
        .collect();
    reopen_checks.retain(|cid| {
        !closed_cps.iter().any(|k| {
            str_list(k, "checks").contains(cid)
                || pl
                    .checks
                    .iter()
                    .find(|c| s(c, "id") == cid)
                    .is_some_and(|c| str_list(k, "after").contains(&s(c, "unit").to_string()))
        })
    });
    reopen_checks.sort();
    reopen_checks.dedup();
    let receipt_floor = crate::evidence::highest_receipt_number(p);
    // The records take their new numbers first, all or none; the approval is recorded last, so a
    // failure leaves the amendment narrowed and the plan as it was, and approving again works.
    let written = match &edit {
        Some(e) => crate::amend::write_edit(p, e)?,
        None => vec![],
    };
    let extra = crate::scope::unblock::approve_fields(p, st, a, &reopen_units);
    // The content the human approves, bound to the approval: a later change of any of these records is
    // a change with no amendment.
    let mut content = serde_json::Map::new();
    for id in a.keep.iter().chain(a.ids.iter()).chain(a.touched.iter()) {
        let e = match p.get_record(id) {
            Ok(Some(r)) => {
                let mut e = json!({"h": crate::evidence::record_hash(&r), "rec": r});
                if !s(&r, "unit").is_empty() {
                    e["unit"] = json!(s(&r, "unit"));
                }
                e
            }
            _ => json!({"h": "missing"}),
        };
        content.insert(id.clone(), e);
    }
    let mut data = json!({"amend": aid, "content": content,
               "reopen_units": reopen_units, "reopen_checkpoints": reopen_checkpoints,
               "reopen_checks": reopen_checks, "closed_kept": closed_kept,
               "receipt_floor": receipt_floor,
               "not_affected": crate::amend::engine_not_affected(p, a).unwrap_or_default(),
               "renamed": edit.as_ref().map(|e| e.renames.clone()).unwrap_or_default()});
    crate::scope::merge_fields(&mut data, who);
    let unblocked = extra.get("unblock_units").cloned().unwrap_or(json!([]));
    crate::scope::merge_fields(&mut data, extra);
    // An open gate round whose listed records the amendment changed is closed with it: the human is
    // never asked to approve a page older than the records, and `bf next` asks for the next round.
    let mut items = vec![("amend.approve".to_string(), data)];
    for g in superseded_rounds(p, st, a, edit.as_ref()) {
        items.push((
            "gate.superseded".to_string(),
            json!({"gate": g, "amend": aid, "reason": strings::t("sweep_core.gates.superseded.reason", &[("amend", &aid)])}),
        ));
    }
    if let Err(err) = events::append_many(p, items) {
        crate::amend::undo_writes(p, &written);
        return Err(err);
    }
    crate::scope::wait::resume_waiting(p)?;
    // An open checkpoint fix reads its file list live: an approved repair takes effect at once (R-70).
    crate::ckfix::write_overlay(p)?;
    p.write_guard()?;
    Ok(unblocked)
}

/// The open gate rounds whose listed records this amendment changed: a record of the amendment's set
/// (its IDs, its kept impact, the records its operations touch and the records its narrowing lists)
/// that the round lists with other content than it has now, or that is new or gone since the listing.
/// A round whose checkpoint can no longer be listed counts as changed when the amendment touched that
/// checkpoint (a rename). Read after
/// the amendment's records are written.
fn superseded_rounds(
    p: &Project,
    st: &State,
    a: &events::Amend,
    edit: Option<&crate::amend::Edit>,
) -> Vec<String> {
    let mut set: std::collections::BTreeSet<String> = a
        .ids
        .iter()
        .chain(a.keep.iter())
        .chain(a.touched.iter())
        .cloned()
        .collect();
    set.extend(
        a.changes
            .iter()
            .filter_map(|c| c["id"].as_str().map(str::to_string)),
    );
    if let Some(e) = edit {
        for (old, new) in &e.renames {
            set.insert(old.clone());
            set.insert(new.clone());
        }
        set.extend(e.created.iter().cloned());
        set.extend(e.removed.iter().cloned());
    }
    let h = |snap: &Value, id: &str| snap.get(id).and_then(|e| e.get("h")).cloned();
    st.gates
        .iter()
        // A round listed before the snapshot was kept has nothing to compare, as at its approval.
        .filter(|g| g.status == "open" && g.snapshot.is_object())
        .filter(|g| match snapshot(p, &g.kind, g.refr.as_deref()) {
            Ok(now) => set.iter().any(|id| h(&g.snapshot, id) != h(&now, id)),
            // Its checkpoint can no longer be listed: closed only when the amendment touched it.
            Err(_) => g.refr.as_ref().is_some_and(|r| set.contains(r)),
        })
        .map(|g| g.id.clone())
        .collect()
}

/// IDs waived by approved amendments.
pub fn waived_ids(st: &State) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for a in st.amends.iter().filter(|a| a.status == "approved") {
        for w in &a.waive {
            m.insert(w.clone(), a.id.clone());
        }
    }
    m
}

// ---- the policy ----

/// The policy the human accepted is the policy in force. This is how a change on disk becomes one.
pub fn accept_policy(p: &Project, quote: &str) -> R<Value> {
    let disk = std::fs::read(p.policy_path())?;
    accept_policy_bytes(p, quote, &disk)
}

/// Accept the policy bytes that were checked, and store those same bytes as the accepted copy.
pub fn accept_policy_bytes(p: &Project, quote: &str, disk: &[u8]) -> R<Value> {
    let st = events::require_chain(p)?;
    let (seq, _) = decisions::decide_turn(p, &st, 0, events::Decide::Approve, Kind::Policy, quote)?;
    if let Err(e) = toml::from_str::<crate::store::Policy>(&String::from_utf8_lossy(disk)) {
        return Err(refuse(
            strings::t("sweep_core.gates.accept_policy_bytes.1", &[]),
            strings::t(
                "sweep_core.gates.accept_policy_bytes.2",
                &[("e", &e.to_string())],
            ),
            &[&strings::t("sweep_core.gates.accept_policy_bytes.3", &[])],
            strings::t("sweep_core.gates.accept_policy_bytes.4", &[]),
        ));
    }
    let old_bytes = std::fs::read(p.accepted_policy_path()).unwrap_or_default();
    let old = if old_bytes.is_empty() {
        String::new()
    } else {
        util::sha256_hex(&old_bytes)
    };
    // The tools the policy names reach the tool hook only through its matcher, which `install.sh`
    // writes (R-74): a change of those lists means the human runs the installer again.
    let tool_lists = |text: &str| {
        toml::from_str::<crate::store::Policy>(text)
            .map(|pol| {
                (
                    pol.absent.deny_tools,
                    pol.guard.command_tools,
                    pol.guard.input_tools,
                )
            })
            .unwrap_or_default()
    };
    let tools_changed = tool_lists(&String::from_utf8_lossy(&old_bytes))
        != tool_lists(&String::from_utf8_lossy(disk));
    let new = util::sha256_hex(disk);
    events::append(
        p,
        "policy.accept",
        json!({"turn": seq, "quote": quote.trim(), "old": old, "new": new}),
    )?;
    p.store_accepted_policy_bytes(disk)?;
    p.write_guard()?;
    Ok(json!({"accepted": true, "old": old, "new": new, "reinstall_hook": tools_changed}))
}

/// The lines that differ between the accepted policy and the file on disk, for the human to read.
pub fn policy_diff(p: &Project) -> String {
    let acc = std::fs::read_to_string(p.accepted_policy_path()).unwrap_or_default();
    let disk = std::fs::read_to_string(p.policy_path()).unwrap_or_default();
    let (a, d): (
        std::collections::HashSet<&str>,
        std::collections::HashSet<&str>,
    ) = (acc.lines().collect(), disk.lines().collect());
    let mut out = String::new();
    for l in acc.lines().filter(|l| !d.contains(l)) {
        out.push_str(&format!("- {l}\n"));
    }
    for l in disk.lines().filter(|l| !a.contains(l)) {
        out.push_str(&format!("+ {l}\n"));
    }
    if out.is_empty() {
        out.push_str(&strings::t("sweep_core.gates.policy_diff.1", &[]));
    }
    out
}

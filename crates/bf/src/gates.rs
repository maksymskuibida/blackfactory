//! The human's turns: which prompt is the human's, and what is recorded of it.

use crate::context::caller::origin::{expand_home, is_peer_mark, note_folder, origin_in, Origin};
use crate::events::{self};
use crate::refusal::R;
use crate::state::said_when::count_before;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use crate::words::done::{answers_of, SENT_WITH_DONE};
use crate::words::host::{host_form, machine_tag_prefix};
pub use crate::words::host::{
    machine_tag, payload_session, picked_answers, question_of, recorded_text_is_host,
    text_of_another_session, typed_words,
};
use crate::words::thread::{Press, FROM_THREAD};
use serde_json::{json, Value};
use std::path::Path;

/// The id the harness gave this prompt, when it gave one.
fn prompt_id(payload: &Value) -> Option<&str> {
    payload
        .get("prompt_id")
        .or_else(|| payload.get("promptId"))
        .and_then(|v| v.as_str())
        .filter(|p| !p.is_empty())
}

/// What the rows of this prompt say, when they can be found: the same prompt id and exactly this text. Which marks say
/// what is told by `context::caller::origin`. A row that decides nothing is as good as none, and the transcript may be
/// written after the hook runs.
fn transcript_origin(payload: &Value, prompt: &str) -> Option<Origin> {
    let tp = payload.get("transcript_path").and_then(|v| v.as_str())?;
    origin_in(Path::new(tp), prompt_id(payload)?, prompt)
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
    // A payload with no `session_id` is the human's message with no session id; the policy's list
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
        // A session in a git worktree's copy of the workspace speaks in the main checkout.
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

/// Why no press can be taken from what this payload holds: the place it comes from, or a policy that asks for a match with the
/// transcript, which has no line of the human for a press.
pub fn takes_no_press(p: &Project, payload: &Value) -> bool {
    p.policy.human.transcript_match == "strict"
        || refuse_place(payload, &p.root.to_string_lossy(), &p.policy.human).is_err()
}

/// Record a press that a session read in the thread of a page, in the spool like a typed message, with the id of the comment
/// and its own time. What Done sent lies whole beside its answers, so it approves no gate.
pub fn press_spooled(cx: &Cx, payload: &Value, press: &Press, artifact: &str) -> R<()> {
    let Some(sent) = press.sent() else {
        return Ok(());
    };
    let session = payload_session(payload);
    let mut fields = turn_fields(cx, session, &sent.answers, payload, "absent");
    let of = press.for_log(artifact, crate::util::now_secs());
    // What the human knew when they pressed is what the logs held then.
    let at = of["at"].as_u64().unwrap_or(0);
    fields["count"] = json!(count_before(&cx.workspace_log()?.events, at));
    // The id of the prompt is that of the turn in which the thread was read.
    fields["prompt_id"] = json!("");
    if !sent.is_press {
        fields[SENT_WITH_DONE] = json!(press.text);
    }
    fields[FROM_THREAD] = of;
    crate::turn_spool::put(cx.project(), "human.turn", fields, false)?;
    Ok(())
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

/// Whether an earlier turn of the same session id in the log the message is written to was given the
/// notice; for a message with no session id, an earlier message with no session id.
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
/// The fields of a recorded message: the words, the session id of the payload, the space and
/// the intent the session works on (none for a session tied to nothing), the count of the workspace
/// log, whether the notice was given with it, whether an earlier message of the same session in the
/// same log was given it, and the conductor mark of the session's file. It holds no mark of a tie: the
/// engine ties nothing on its own.
fn turn_fields(cx: &Cx, session: &str, text: &str, payload: &Value, transcript: &str) -> Value {
    let p = &cx.project().clone();
    // The conductor mark is read from the session's own file, never from a context resolved with no
    // session.
    let file = if session.is_empty() {
        None
    } else {
        crate::session::files::read(p, session).ok().flatten()
    };
    let conductor = file.as_ref().is_some_and(|f| f.conductor);
    let by_meaning = file.as_ref().is_some_and(|f| f.by_meaning);
    let has_intent = !p.intent().is_empty();
    // The log the message goes to is the log of the intent in hand: the message is of that intent.
    let (space, intent) = if has_intent {
        (p.space().to_string(), p.intent().to_string())
    } else {
        // Tied to no intent: a session tied to a space and no intent keeps the space, a session tied
        // to nothing, or a message with no session id, has none.
        let space = file.and_then(|f| f.space).unwrap_or_default();
        (space, String::new())
    };
    // The notice is given with every message recorded in the workspace log with no intent.
    let notice = !has_intent;
    let after_notice = earlier_notice(cx, session, has_intent);
    let mut fields = json!({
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
    });
    if by_meaning && has_intent {
        fields[crate::state::fold::BY_MEANING] = json!(true);
    }
    fields
}

/// The count of the workspace log as the message will find it: the events it holds and the messages
/// still in the spool for it, which lie in it before anything written later.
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
    if let Some(file) = payload["transcript_path"].as_str() {
        note_folder(p, file, payload_session(payload));
    }
    match classify_prompt(payload, &p.root.to_string_lossy(), &p.policy.human) {
        Ok((text, transcript)) => {
            let session = payload_session(payload);
            // The words of the app around what Done sent are not the human's.
            let answers = answers_of(&text);
            let said = answers.as_deref().unwrap_or(&text);
            let mut fields = turn_fields(cx, session, said, payload, transcript);
            if answers.is_some() {
                fields[SENT_WITH_DONE] = json!(text);
            }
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
    let written = crate::context::drain::drain_all(p)?;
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

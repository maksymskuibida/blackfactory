//! The engine's answers to the harness's other hooks (R-74, D-96, U-72): what would wait for the human
//! and is no tool call. A permission prompt and a tool server's request are answered no, an early stop
//! is turned back, the ask menu's answer to the release question releases or stays, a notice that the
//! session waits is journalled, and a session's start is told the flag. Each acts only while the run's
//! flag is on. The harness's names and the form of each answer are adapter data.

use crate::absent;
use crate::adapter::{HookEvent, DATA};
use crate::events;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::io::Write;

/// The cap on the lock waits of `bf hook <event>`, in milliseconds, or `None` for an event the adapter
/// does not name: a quarter of the hook's limit, for all its locks together on every thread, so a wait
/// never outlives the hook. A read whose wait ran out reads with no lock, as any read does.
pub fn wait_ms(event: &str) -> Option<u64> {
    let ev = DATA.hook_events.iter().find(|e| e.event == event)?;
    Some(u64::from(ev.timeout) * 1_000 / 4)
}

/// Set when a stop ended past its deadline: the hook prints its answer and ends the process at once.
static ENDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this process answered a stop past its deadline and must end now, with `bf next` still on its
/// thread.
pub fn ended() -> bool {
    ENDED.load(std::sync::atomic::Ordering::SeqCst)
}

fn journal_path(p: &Project) -> std::path::PathBuf {
    p.intent_state_file("waits.journal")
}

/// The events of the adapter that the harness has never called for this project.
pub fn unreached(p: &Project) -> Vec<&'static HookEvent> {
    let events: Vec<&'static str> = DATA.hook_events.iter().map(|e| e.event).collect();
    let never = crate::around::hooktable::unreached(&p.state_dir(), &events);
    DATA.hook_events
        .iter()
        .filter(|e| never.contains(&e.event))
        .collect()
}

/// The events never reached, as the words of a message: the engine's name and the harness's.
pub fn unreached_list(p: &Project) -> String {
    unreached(p)
        .iter()
        .map(|e| format!("{} ({})", e.event, e.harness))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The last lines of the journal of notices that a session waits for input.
pub fn journal_tail(p: &Project, n: usize) -> Vec<String> {
    let text = std::fs::read_to_string(journal_path(p)).unwrap_or_default();
    let lines: Vec<String> = text.lines().map(String::from).collect();
    lines[lines.len().saturating_sub(n)..].to_vec()
}

fn append_journal(p: &Project, line: &str) -> R<()> {
    std::fs::create_dir_all(journal_path(p).parent().unwrap())?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(journal_path(p))?;
    writeln!(f, "{}", line.replace('\n', " "))?;
    Ok(())
}

/// The harness's form of an answer, with the engine's text and the line for the human put in.
fn answer(ev: &HookEvent, text: &str, human: &str) -> Option<Value> {
    fn fill(v: &mut Value, text: &str, human: &str) {
        match v {
            Value::String(s) => {
                if s == "<text>" {
                    *s = text.to_string();
                } else if s == "<human>" {
                    *s = human.to_string();
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| fill(x, text, human)),
            Value::Object(m) => m.values_mut().for_each(|x| fill(x, text, human)),
            _ => {}
        }
    }
    if ev.answer.is_empty() {
        return None;
    }
    let mut v: Value = serde_json::from_str(ev.answer).ok()?;
    fill(&mut v, text, human);
    // A line for the human that is empty is left out.
    if human.is_empty() {
        if let Some(m) = v.as_object_mut() {
            m.remove("systemMessage");
        }
    }
    Some(v)
}

fn str_of<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim()
}

/// The seconds the harness gives the hook of an event, when the adapter names it.
pub(crate) fn limit_secs(event: &str) -> Option<u64> {
    let e = DATA.hook_events.iter().find(|e| e.event == event)?;
    Some(u64::from(e.timeout))
}

/// The event's answer with `text` in its place, or nothing when the event takes no answer.
pub(crate) fn answer_for(event: &str, text: &str) -> Option<Value> {
    let e = DATA.hook_events.iter().find(|e| e.event == event)?;
    answer(e, text, "")
}

/// Whether the adapter names the event, or it is one the dispatcher answers with nothing: a stop of the
/// unit map, or a wider event of the harness.
pub fn knows(event: &str) -> bool {
    DATA.hook_events.iter().any(|e| e.event == event)
}

/// What `bf hook <event>` prints for the payload, or `None` for nothing. The call is marked as reached
/// first, whether the flag is on or not.
pub fn run(cx: &mut Cx, event: &str, payload: &Value) -> R<Option<Value>> {
    let p = &cx.project().clone();
    let Some(ev) = DATA.hook_events.iter().find(|e| e.event == event) else {
        return Ok(None);
    };
    // A stop is turned back only by a reminder registered in the hook table. With the flag off no event has
    // an answer here, and the guard table, which every append renews, tells that without a read of the log.
    if event == "stop" || absent::off_by_the_table(p) {
        return Ok(None);
    }
    // The state a command left in the state folder, with the lines written since: the cost of a hook does not
    // grow with the log. A log that does not verify has no such state, and is read as it stands: the human is
    // still away.
    let kept = cx.state().cloned();
    let st = match kept {
        Ok(st) => st,
        Err(_) => cx.state_now()?.clone(),
    };
    if !absent::is_on(&st) {
        return Ok(None);
    }
    let session = str_of(payload, "session_id");
    match event {
        // A session tied to nothing, or to another intent, is given nothing of this intent's flag, no
        // answer to its permission or elicitation and no line of its idle message in the journal (D-51).
        "permission" | "elicitation" | "start" | "ask-answer" | "idle"
            if !session_in_this_intent(p, session) =>
        {
            Ok(None)
        }
        "permission" => Ok(answer(ev, &t("hooks.permission.denied", &[]), "")),
        "elicitation" => Ok(answer(ev, "", "")),
        "ask-answer" => ask_answer(cx, ev, &st, payload, session),
        "idle" => {
            let msg = str_of(payload, "message");
            let msg = if msg.is_empty() {
                t("hooks.journal.no_message", &[])
            } else {
                msg.to_string()
            };
            append_journal(
                p,
                &t(
                    "hooks.journal.line",
                    &[
                        ("at", &util::now()),
                        ("session", session),
                        ("message", &msg),
                    ],
                ),
            )?;
            Ok(None)
        }
        "start" => {
            let line = t(
                "absent_briefs.next.line",
                &[
                    ("since", &st.absent.since),
                    ("session", &st.absent.session),
                    ("instruction", &absent::instruction().replace('\n', " ")),
                ],
            );
            Ok(answer(
                ev,
                &t("hooks.start.context", &[("line", &line)]),
                "",
            ))
        }
        _ => Ok(None),
    }
}

/// Whether the session the payload names is tied to the intent of `p`, by its file; a payload with no
/// session id is the workspace's current intent's, which is the one `p` opens on (D-51).
fn session_in_this_intent(p: &Project, session: &str) -> bool {
    if session.is_empty() {
        return true;
    }
    let tied = crate::session::files::read(p, session).ok().flatten();
    tied.is_some_and(|f| {
        f.space.as_deref() == Some(p.space()) && f.intent.as_deref() == Some(p.intent())
    })
}

/// The answers the ask menu's reply carries for a question, lowercased.
fn replies(response: &Value, question: &str) -> Vec<String> {
    fn strings(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.trim().to_lowercase()),
            Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
            Value::Object(m) => m.values().for_each(|x| strings(x, out)),
            _ => {}
        }
    }
    let parsed;
    let response = match response {
        Value::String(s) => {
            parsed = serde_json::from_str::<Value>(s).unwrap_or(Value::Null);
            &parsed
        }
        other => other,
    };
    let mut out = Vec::new();
    if let Some(a) = response.get("answers").and_then(|a| a.get(question)) {
        strings(a, &mut out);
    }
    out
}

/// The ask menu's answer to the release question (R-72 acceptance 11).
fn ask_answer(
    cx: &mut Cx,
    ev: &HookEvent,
    st: &events::State,
    payload: &Value,
    session: &str,
) -> Result<Option<Value>, crate::refusal::Fail> {
    let tool = str_of(payload, "tool_name");
    if absent::is_subagent(payload)
        || session.is_empty()
        || st.absent_nested.contains(session)
        || !absent::returning(st, session)
        || !DATA.question_tools.iter().any(|q| q.tool == tool)
    {
        return Ok(None);
    }
    let qs = payload["tool_input"]["questions"].as_array();
    let Some([q]) = qs.map(|v| v.as_slice()) else {
        return Ok(None);
    };
    let question = q["question"].as_str().unwrap_or("").trim().to_string();
    if question != absent::legacy_question() {
        return Ok(None);
    }
    let got = replies(
        payload.get("tool_response").unwrap_or(&Value::Null),
        &question,
    );
    let yes = t("absent.answer_yes", &[]).to_lowercase();
    let stay = t("absent.answer_stay", &[]).to_lowercase();
    if got.len() != 1 {
        return Ok(None);
    }
    if got[0] == yes {
        events::append(
            cx.project(),
            "absent.release",
            json!({"session": session, "by": "ask"}),
        )?;
        crate::guardtable::write(cx)?;
        if absent::is_on(cx.state_now()?) {
            return Ok(None);
        }
        Ok(answer(
            ev,
            &t("absent.release.conductor", &[]),
            &t("absent.release.human", &[]),
        ))
    } else if got[0] == stay {
        let stay = json!({"session": session, "by": "ask"});
        events::append(cx.project(), "absent.stay", stay)?;
        crate::guardtable::write(cx)?;
        Ok(answer(
            ev,
            &t("absent.stay.conductor", &[]),
            &t("absent.stay.human", &[]),
        ))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hook_waits_for_its_locks_well_within_its_limit() {
        for ev in DATA.hook_events.iter() {
            let limit = u64::from(ev.timeout) * 1_000;
            let wait = wait_ms(ev.event).unwrap();
            assert!(wait * 2 <= limit, "{}", ev.event);
        }
        assert_eq!(wait_ms("no-such-event"), None);
    }
}

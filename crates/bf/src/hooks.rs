//! The engine's answers to the harness's other hooks (R-74, D-96, U-72): what would wait for the human
//! and is no tool call. A permission prompt and a tool server's request are answered no, an early stop
//! is turned back, the ask menu's answer to the release question releases or stays, a notice that the
//! session waits is journalled, and a session's start is told the flag. Each acts only while the run's
//! flag is on. The harness's names and the form of each answer are adapter data.

use crate::absent;
use crate::adapter::{HookEvent, DATA};
use crate::events;
use crate::refusal::R;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;

/// How many heads of the log a stop remembers.
const KEEP_HEADS: usize = 50;
/// How many stops at one head of the log are turned back while a judged step waits (R-75).
const JUDGED_STOPS: usize = 3;
/// The part of the stop hook's limit kept after its deadline, for the answer and the end of the process.
const STOP_MARGIN_MS: u64 = 6_000;
/// How long a stop past its deadline waits for a write of the log under way to end.
const STOP_CLOSE_MS: u64 = 2_000;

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

/// When, from the start of the process, the stop hook stops waiting for `bf next`.
fn stop_deadline_ms(limit_ms: u64) -> u64 {
    #[cfg(feature = "test_seam")]
    if let Some(ms) = std::env::var("BF_TEST_STOP_DEADLINE_MS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
    {
        return ms;
    }
    limit_ms.saturating_sub(STOP_MARGIN_MS)
}

fn marks_path(p: &Project) -> std::path::PathBuf {
    p.intent_state_file("hooks.json")
}

fn journal_path(p: &Project) -> std::path::PathBuf {
    p.intent_state_file("waits.journal")
}

#[derive(Default)]
struct Marks {
    reached: BTreeMap<String, String>,
    heads: Vec<String>,
}

fn read_marks(p: &Project) -> Marks {
    let v: Value = std::fs::read_to_string(marks_path(p))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);
    Marks {
        reached: v["reached"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default(),
        heads: v["heads"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Changes the marks under a lock of their own, so two hooks at once keep both changes.
fn update_marks(p: &Project, f: impl FnOnce(&mut Marks)) -> R<()> {
    let dir = p
        .intent_state_file("hooks.lock")
        .parent()
        .unwrap()
        .to_path_buf();
    std::fs::create_dir_all(&dir)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("hooks.lock"))?;
    let _ = lock.lock();
    let mut m = read_marks(p);
    f(&mut m);
    let v = json!({"reached": m.reached, "heads": m.heads});
    util::atomic_write(&marks_path(p), serde_json::to_string(&v)?.as_bytes())?;
    Ok(())
}

/// The events of the adapter that the harness has never called for this project.
pub fn unreached(p: &Project) -> Vec<&'static HookEvent> {
    let m = read_marks(p);
    DATA.hook_events
        .iter()
        .filter(|e| !m.reached.contains_key(e.event))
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

/// The head of the log: its length and last hash.
fn head_key(p: &Project) -> String {
    events::read_head(p)
        .map(|h| format!("{}:{}", h.count, h.last_hash))
        .unwrap_or_default()
}

fn str_of<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim()
}

/// What `bf hook <event>` prints for the payload, or `None` for nothing. The call is marked as reached
/// first, whether the flag is on or not.
pub fn run(p: &Project, event: &str, payload: &Value) -> R<Option<Value>> {
    let Some(ev) = DATA.hook_events.iter().find(|e| e.event == event) else {
        return Ok(None);
    };
    let at = util::now();
    update_marks(p, |m| {
        m.reached.insert(ev.event.to_string(), at);
    })?;
    let st = events::replay(p)?;
    if !absent::is_on(&st) {
        return Ok(None);
    }
    let session = str_of(payload, "session_id");
    match event {
        // A session tied to nothing, or to another intent, is given nothing of this intent's flag, no
        // answer to its permission or elicitation and no line of its idle message in the journal (D-51).
        "permission" | "elicitation" | "stop" | "start" | "ask-answer" | "idle"
            if !session_in_this_intent(p, session) =>
        {
            Ok(None)
        }
        "permission" => Ok(answer(ev, &t("hooks.permission.denied", &[]), "")),
        "elicitation" => Ok(answer(ev, "", "")),
        "stop" => stop(p, ev, &st, payload, session),
        "ask-answer" => ask_answer(p, ev, &st, payload, session),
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

/// The end of the conductor's turn: turned back once for each head of the log while `bf next` has a
/// step of any role but the human's (findings F-231, F-236), and up to `JUDGED_STOPS` times while one of them
/// is a judged step, which is never the human's to take (R-75).
fn stop(
    p: &Project,
    ev: &HookEvent,
    st: &events::State,
    payload: &Value,
    session: &str,
) -> R<Option<Value>> {
    if !p.policy.absent.stop_guard
        || absent::is_subagent(payload)
        || st.absent_nested.contains(session)
        || absent::returning(st, session)
    {
        return Ok(None);
    }
    let before = head_key(p);
    if read_marks(p).heads.contains(&before) {
        return Ok(None);
    }
    // `bf next` runs on a thread of its own, so the hook answers by its deadline however long it takes.
    let limit_ms = u64::from(ev.timeout) * 1_000;
    let deadline = crate::turn_spool::hook_start()
        + std::time::Duration::from_millis(stop_deadline_ms(limit_ms));
    let (tx, rx) = std::sync::mpsc::channel();
    let q = p.clone();
    std::thread::spawn(move || {
        #[cfg(feature = "test_seam")]
        if let Some(ms) = std::env::var("BF_TEST_STOP_NEXT_DELAY_MS")
            .ok()
            .and_then(|v| v.trim().parse().ok())
        {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
        let _ = tx.send(crate::run::next(&q));
    });
    let wait = deadline.saturating_duration_since(std::time::Instant::now());
    let next = match rx.recv_timeout(wait) {
        Ok(next) => next?,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return late_stop(p, ev, &before),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
    };
    let mine: Vec<&Value> = next["directives"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["role"] != "human")
        .collect();
    let judged = mine.iter().any(|d| {
        d["action"]
            .as_str()
            .is_some_and(|a| a.starts_with("judge-"))
    });
    let steps: Vec<String> = mine
        .iter()
        .map(|d| {
            let target = d["unit"]
                .as_str()
                .or(d["checkpoint"].as_str())
                .or(d["gate"].as_str())
                .or(d["gate_kind"].as_str())
                .unwrap_or("");
            t(
                "hooks.stop.step",
                &[
                    ("role", d["role"].as_str().unwrap_or("")),
                    ("action", d["action"].as_str().unwrap_or("")),
                    ("target", target),
                ],
            )
            .trim()
            .to_string()
        })
        .collect();
    if steps.is_empty() {
        return Ok(None);
    }
    // `bf next` may write to the log itself: both heads count as seen. A judged step marks a stop of its
    // own for each turn-back, and the head only after the last one.
    let after = head_key(p);
    update_marks(p, |m| {
        let mut seen = vec![before.clone(), after.clone()];
        if judged {
            let n = (0..JUDGED_STOPS)
                .take_while(|i| m.heads.contains(&format!("{before}+judged{i}")))
                .count();
            seen = if n + 1 < JUDGED_STOPS {
                vec![format!("{before}+judged{n}")]
            } else {
                vec![before.clone(), after.clone()]
            };
        }
        for h in seen {
            if !m.heads.contains(&h) {
                m.heads.push(h);
            }
        }
        let over = m.heads.len().saturating_sub(KEEP_HEADS);
        m.heads.drain(..over);
    })?;
    let key = if judged {
        "hooks.stop.reason_judged"
    } else {
        "hooks.stop.reason"
    };
    Ok(answer(ev, &t(key, &[("steps", &steps.join("; "))]), ""))
}

/// A stop whose `bf next` did not answer by the deadline: no write of the log starts any more and one under
/// way ends first, every brief of the run carries the flag's block (the step after a command that wrote
/// briefs is not reached), then the stop is turned back once for this head of the log with a reason that
/// names no step, and the process ends with the thread.
fn late_stop(p: &Project, ev: &HookEvent, before: &str) -> R<Option<Value>> {
    ENDED.store(true, std::sync::atomic::Ordering::SeqCst);
    events::ending::close(std::time::Duration::from_millis(STOP_CLOSE_MS));
    let briefs: Vec<std::path::PathBuf> = std::fs::read_dir(p.briefs_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|x| x.extension().and_then(|x| x.to_str()) == Some("md"))
        .collect();
    let _ = absent::stamp_briefs(&briefs);
    let after = head_key(p);
    update_marks(p, |m| {
        for h in [before.to_string(), after] {
            if !m.heads.contains(&h) {
                m.heads.push(h);
            }
        }
        let over = m.heads.len().saturating_sub(KEEP_HEADS);
        m.heads.drain(..over);
    })?;
    Ok(answer(ev, &t("hooks.stop.reason_late", &[]), ""))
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
    p: &Project,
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
            p,
            "absent.release",
            json!({"session": session, "by": "ask"}),
        )?;
        absent::clear_briefs(p)?;
        p.write_guard()?;
        if absent::is_on(&events::replay(p)?) {
            return Ok(None);
        }
        Ok(answer(
            ev,
            &t("absent.release.conductor", &[]),
            &t("absent.release.human", &[]),
        ))
    } else if got[0] == stay {
        events::append(p, "absent.stay", json!({"session": session, "by": "ask"}))?;
        p.write_guard()?;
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
            if ev.event == "stop" {
                // Every lock wait ends before the deadline, and the close of the writes fits after it.
                assert!(wait < stop_deadline_ms(limit), "{}", ev.event);
                assert!(
                    stop_deadline_ms(limit) + STOP_CLOSE_MS < limit,
                    "{}",
                    ev.event
                );
            }
        }
        assert_eq!(wait_ms("no-such-event"), None);
    }
}

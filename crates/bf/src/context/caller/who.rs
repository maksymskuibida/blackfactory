//! Who runs a command or makes a call, and whether that is somebody under another: an agent, or a session that
//! the log records as started by another session, or a session that stands on the cleanup list with a maker.
//! Every other session is taken for a lead, also one the engine cannot place. This can be wrong, and nothing is
//! built around it.

use super::origin::{is_typed_form, press_of, Recorded, Transcripts, Untyped};
use super::Caller;
use crate::log::kinds::flow::{CLEANUP_ADDED, CLEANUP_REMOVED};
use crate::log::taking::UNSEALED;
pub use crate::state::who::Who;
use crate::statecache::Cx;
use crate::words::host::{machine_tag, text_of_another_session};
use crate::words::thread::FROM_THREAD;
use serde_json::Value;

/// The caller the guard named for a command.
pub fn of_caller(c: &Caller) -> Who {
    Who {
        session: c.session.clone(),
        agent: c.agent.clone(),
        role: c.agent_type.clone(),
    }
}

/// Whether a line of the log holds a message of the session, or the note on its first one, and whether another
/// session sent it. The prompt hook leaves such a line in the log of the intent the session is tied to, or in the
/// workspace log, also for a message it does not take as the human's.
fn sent_by_another(line: &Value, session: &str) -> Option<bool> {
    // A press on a page says who pressed it, and not who started the session that read it.
    if line["session"].as_str() != Some(session) || line[FROM_THREAD].is_object() {
        return None;
    }
    let text = line["text"].as_str().unwrap_or("");
    match line["kind"].as_str()? {
        "human.turn" => Some(text_of_another_session(text)),
        "human.turn.rejected" => Some(line["by_session"] == true || text_of_another_session(text)),
        "absent.session" => Some(line["nested"] == true),
        _ => None,
    }
}

/// Who sent the first message of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum First {
    /// Another session: it started this one.
    Session,
    /// The human, or a script whose brief the engine cannot tell from the human's words.
    Human,
    /// No log holds a message of either.
    Unknown,
}

/// The sender of the first message of a session, in any of the logs. A later message never changes it: a brief that a
/// person pastes into a session of their own places nobody. A notification or a text of the harness is no message of
/// anybody. `marked` says of a recorded message whether the transcript names another session as its sender: the hook
/// runs before that row is written.
fn first_sender(lines: &[Value], session: &str, marked: &dyn Fn(&Value) -> bool) -> First {
    let of_session = |l| Some((at(l), l, sent_by_another(l, session)?));
    let mut sent: Vec<(&str, &Value, bool)> = lines.iter().filter_map(of_session).collect();
    sent.sort_by_key(|(at, ..)| *at);
    for same_time in sent.chunk_by(|a, b| a.0 == b.0) {
        // The words that start a session can read as a notification of the harness, so the transcript is asked of those too.
        let by_session = |(_, l, by): &(&str, &Value, bool)| *by || marked(l);
        if same_time.iter().any(by_session) {
            return First::Session;
        }
        if same_time.iter().any(|(_, l, _)| l["kind"] == "human.turn") {
            return First::Human;
        }
    }
    First::Unknown
}

fn at(line: &Value) -> &str {
    line["at"].as_str().unwrap_or("")
}

/// Whether a log holds a line of `listed` from before the first one of `maker`: whoever was there first was not made
/// by the other. The logs give whole seconds, and at the same second the listed one counts as first, so that a doubt
/// binds nobody.
fn was_there_first(lines: &[Value], listed: &str, maker: &str) -> bool {
    let first = |session: &str| {
        let of = |l: &&Value| {
            ["session", "who", "by"].iter().any(|k| {
                let name = l[*k].as_str().unwrap_or("");
                // An act of an agent is one of its session.
                name.split('/').next() == Some(session)
            })
        };
        lines.iter().filter(of).map(at).min()
    };
    match (first(listed), first(maker)) {
        (Some(listed), Some(maker)) => listed <= maker,
        (listed, _) => listed.is_some(),
    }
}

/// An entry of a cleanup list that names a session and its maker.
#[derive(Clone, Debug)]
struct Made {
    at: String,
    session: String,
    maker: String,
    /// The guard named the maker's own session as the one that wrote the entry: no agent of it, and no doubt.
    sure: bool,
    /// The maker's own session marked the entry done.
    done: bool,
}

/// The entries of one log that name a session, in its order.
fn made_in(log: &[Value]) -> Vec<Made> {
    let text = |l: &Value, k: &str| l[k].as_str().unwrap_or("").to_string();
    let of_kind = |kind: &'static str| log.iter().filter(move |l| l["kind"] == kind);
    of_kind(CLEANUP_ADDED)
        .filter(|l| l["thing"] == "session")
        .map(|l| {
            let by = text(l, "by");
            let maker = match by.split('/').next() {
                Some(session) if !session.is_empty() => session.to_string(),
                _ => text(l, "who"),
            };
            let key = text(l, "key");
            Made {
                at: text(l, "at"),
                session: text(l, "target"),
                sure: !maker.is_empty() && by == maker,
                done: !maker.is_empty()
                    && of_kind(CLEANUP_REMOVED)
                        .any(|d| text(d, "key") == key && text(d, "by") == maker),
                maker,
            }
        })
        .collect()
}

/// Whether the session is under another, by the entries of the cleanup lists in the order of their time: another one
/// started it, or an entry names its maker. The entry counts also once it is done, because the session was made all the
/// same.
///
/// No rule binds the human's own session, so a session whose first message reads as the human's is placed only by an
/// entry that its maker's own session wrote, not an agent of it, and has not marked done. A script that starts a worker
/// with its brief leaves such a message.
///
/// Two entries place nobody at all. One is of a maker that was itself under another by then: a worker cannot put the
/// lead under itself. The other lists a session that was there before its maker (`there_first`): a second session of
/// the human may list the first one, and does not bind it.
fn placed(
    made: &[Made],
    session: &str,
    first: &dyn Fn(&str) -> First,
    there_first: &dyn Fn(&str, &str) -> bool,
) -> bool {
    let human = match first(session) {
        First::Session => return true,
        First::Human => true,
        First::Unknown => false,
    };
    made.iter().enumerate().any(|(i, m)| {
        m.session == session
            && !m.maker.is_empty()
            && m.maker != session
            && (!human || (m.sure && !m.done))
            && !there_first(session, &m.maker)
            && !placed(&made[..i], &m.maker, first, there_first)
    })
}

/// What the logs of the workspace say of its sessions. A worker is usually tied to no intent, and its intent may be
/// archived by now, so the workspace log and the log of every intent are read: ask only when the answer changes something.
struct Logs {
    lines: Vec<Value>,
    /// The entries of the cleanup lists that name a session, in the order of their time. Only the sealed ones count.
    made: Vec<Made>,
    transcripts: Transcripts,
}

impl Logs {
    /// A log that does not read says nothing.
    fn of(cx: &mut Cx) -> Logs {
        let mut lines = cx.workspace_lines().unwrap_or_default();
        // The key of an entry is one of its own log, so each log is read by itself.
        let mut made = made_in(&lines);
        let intents: Vec<(String, String)> = cx
            .registry()
            .map(|r| r.intents.keys().cloned().collect())
            .unwrap_or_default();
        for (space, name) in intents {
            let Ok(mut other) = cx.of_intent(&space, &name) else {
                continue;
            };
            // The log of a run of the old flow places nobody.
            if crate::hook::shape::of(other.project()).is_closed() {
                continue;
            }
            let log = other.log_lines().unwrap_or_default();
            made.extend(made_in(&log));
            lines.extend(log);
        }
        made.sort_by(|a, b| a.at.cmp(&b.at));
        Logs {
            lines,
            made,
            transcripts: Transcripts::of(cx.project()),
        }
    }

    fn first(&self, session: &str) -> First {
        first_sender(&self.lines, session, &|line| {
            let message = Recorded::of_line(line);
            self.transcripts
                .sent_by_another_session(Recorded { session, ..message })
        })
    }
}

/// Whether the caller is under another. A log that does not read places nobody.
pub fn under_another(cx: &mut Cx, who: &Who) -> bool {
    if !who.agent.is_empty() {
        return true;
    }
    if who.session.is_empty() {
        return false;
    }
    let logs = Logs::of(cx);
    let there_first = |listed: &str, maker: &str| was_there_first(&logs.lines, listed, maker);
    let first = |session: &str| logs.first(session);
    placed(&logs.made, &who.session, &first, &there_first)
}

/// Whether the human typed a message in the caller's own session, so that they read what it prints. It says nothing of who
/// started the session, and gives no leave: a session under another stays under it. Never for an agent.
pub fn human_typed_in(cx: &mut Cx, who: &Who) -> bool {
    if !who.agent.is_empty() || who.session.is_empty() {
        return false;
    }
    let logs = Logs::of(cx);
    let typed = |line: &Value| logs.transcripts.says_typed(Recorded::of_line(line));
    typed_by_human(
        &logs.lines,
        &who.session,
        logs.first(&who.session) == First::Human,
        &typed,
    )
}

/// The field of a list that says whether the human had typed in its session before it.
pub const HUMAN_TYPED: &str = "human_typed";

/// The messages that read as typed by the human, by the logs of the workspace.
pub struct TypedTurns {
    /// Those whose words read as typed. The transcript of a session is asked only when the session is asked about.
    lines: Vec<Value>,
    transcripts: Transcripts,
}

impl TypedTurns {
    /// Those of every log. Ask only when the answer changes something, because it reads them all.
    pub fn of(cx: &mut Cx) -> TypedTurns {
        let logs = Logs::of(cx);
        TypedTurns::among(logs.lines, logs.transcripts)
    }

    /// Those of the intent's own log.
    pub fn here(cx: &mut Cx) -> TypedTurns {
        let lines = cx.log_lines().unwrap_or_default();
        TypedTurns::among(lines, Transcripts::of(cx.project()))
    }

    fn among(mut lines: Vec<Value>, transcripts: Transcripts) -> TypedTurns {
        lines.retain(reads_as_typed);
        TypedTurns { lines, transcripts }
    }

    fn in_session<'a>(&'a self, session: &'a Value) -> impl Iterator<Item = &'a Value> {
        let of_session = move |l: &&Value| l["session"] == *session;
        self.lines.iter().filter(of_session)
    }

    /// Whether the human typed this message, as far as this machine can tell. `elsewhere`: a session without a transcript here
    /// can be one of another machine, or of a time whose transcripts are gone.
    fn is_typed(&self, line: &Value, elsewhere: bool) -> bool {
        match self.transcripts.why_untyped(Recorded::of_line(line)) {
            None => true,
            Some(Untyped::NoFile) => elsewhere,
            Some(_) => false,
        }
    }

    /// Whether the human typed in the session, which runs on this machine: a message counts as one that decides does.
    pub fn any_in(&self, session: &str) -> bool {
        let session = Value::from(session);
        let typed = self.in_session(&session).any(|l| self.is_typed(l, false));
        typed
    }

    /// Whether the human had typed in the session of this line before it. `own` is the log of the line, where the order of the
    /// lines says it. Other logs give whole seconds, and the same second counts. A line with no session is of a list that is
    /// known to stand in front of the human.
    ///
    /// A list says itself whether they had ([`HUMAN_TYPED`]), because only the machine that prints it has the transcript. One of
    /// an engine up to 0.1.11 does not, and then the messages in the logs say it.
    pub fn before(&self, line: &Value, own: &[Value]) -> bool {
        if line["session"].is_null() {
            return true;
        }
        if let Some(typed) = line[HUMAN_TYPED].as_bool() {
            return typed;
        }
        let is_before = |l: &Value| match own.iter().find(|o| o["h"] == l["h"]) {
            Some(here) => here["seq"].as_u64() < line["seq"].as_u64(),
            None => at(l) <= at(line),
        };
        let mut typed = self.in_session(&line["session"]);
        typed.any(|l| is_before(l) && self.is_typed(l, true))
    }
}

/// Whether a line of a log holds a message that reads as typed by the human: no notification, no text of another session, no
/// press and no answer from a page or a box.
fn reads_as_typed(line: &Value) -> bool {
    let text = line["text"].as_str().unwrap_or("");
    is_typed_form(line)
        && press_of(line).is_none()
        && line[UNSEALED] != true
        && machine_tag(text).is_none()
        && !text_of_another_session(text)
}

/// The same by the lines of the logs. `typed` says of a message whether the transcript shows it as typed. When the first
/// message reads as the human's it can still be the brief of a script (`opens_with_brief`), so then only a later one counts.
fn typed_by_human(
    lines: &[Value],
    session: &str,
    opens_with_brief: bool,
    typed: &dyn Fn(&Value) -> bool,
) -> bool {
    let turns = || {
        let of_session = |l: &&Value| l["kind"] == "human.turn" && l["session"] == session;
        lines.iter().filter(of_session)
    };
    let brief = turns().filter(|l| !l[FROM_THREAD].is_object()).map(at);
    let brief = brief.min().filter(|_| opens_with_brief);
    // An older word that a new key left without a seal carries nothing new.
    let counts = |l: &&Value| {
        is_typed_form(l)
            && press_of(l).is_none()
            && l[UNSEALED] != true
            && brief.is_none_or(|brief| at(l) > brief)
    };
    turns().filter(counts).any(typed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started_by_another(lines: &[Value], session: &str, marked: &dyn Fn(&Value) -> bool) -> bool {
        first_sender(lines, session, marked) == First::Session
    }

    #[test]
    fn a_press_that_a_worker_read_does_not_make_it_the_session_of_a_human() {
        let of = |from: Value| serde_json::json!({"kind": "human.turn", "at": "1", "session": "w", "text": "x", FROM_THREAD: from});
        let press = of(serde_json::json!({"comment": "c-1"}));
        assert_eq!(first_sender(&[press], "w", &|_| false), First::Unknown);
        assert_eq!(
            first_sender(&[of(Value::Null)], "w", &|_| false),
            First::Human
        );
    }

    #[test]
    fn only_words_that_the_human_typed_in_the_session_itself_say_that_they_read_it() {
        let turn = |at: &str| serde_json::json!({"kind": "human.turn", "at": at, "session": "w", "text": "Go on."});
        let has = |lines: &[Value], brief: bool| typed_by_human(lines, "w", brief, &|_| true);
        assert!(has(&[turn("1")], false));
        // The transcript does not show it as typed.
        assert!(!typed_by_human(&[turn("1")], "w", false, &|_| false));
        // The first message of a session that reads as the human's can be the brief of a script.
        assert!(!has(&[turn("1")], true));
        assert!(has(&[turn("2"), turn("1")], true));
        for (field, value) in [
            ("kind", serde_json::json!("human.turn.rejected")),
            ("session", serde_json::json!("lead")),
            (
                "picked",
                serde_json::json!([{"question": "q", "answer": "a"}]),
            ),
            ("sent_with_done", serde_json::json!("x")),
            (FROM_THREAD, serde_json::json!({"comment": "c-1"})),
            (UNSEALED, serde_json::json!(true)),
        ] {
            let mut line = turn("1");
            line[field] = value;
            assert!(!has(&[line], false), "{field}");
        }
    }

    #[test]
    fn a_first_text_that_reads_as_a_notification_is_asked_of_the_transcript_too() {
        let line = |kind: &str, at: &str| serde_json::json!({"kind": kind, "at": at, "session": "w", "text": "<task-notification>\nBuild it.\n</task-notification>"});
        let (first, later) = (line("human.turn.rejected", "1"), line("human.turn", "2"));
        let seed = |l: &Value| l["at"] == "1";
        assert!(started_by_another(
            &[later.clone(), first.clone()],
            "w",
            &seed
        ));
        assert!(!started_by_another(&[first, later.clone()], "w", &|_| {
            false
        }));
        // Once the human wrote, no later text changes who started the session.
        let sent = line("human.turn.rejected", "3");
        assert!(!started_by_another(&[later, sent], "w", &|l| l["at"] == "3"));
    }

    /// An entry that `by` wrote, as the guard named it, or nobody for a slash alone.
    fn entry(key: &str, by: &str, session: &str) -> Value {
        serde_json::json!({"kind": "cleanup.added", "thing": "session", "key": key, "target": session,
            "who": by.split('/').next(), "by": by})
    }

    #[test]
    fn only_the_first_message_of_a_session_says_that_another_started_it() {
        let brief = "Task (from the session that started this one):\n\nBuild it.";
        let line = |kind: &str, at: &str, text: &str| serde_json::json!({"kind": kind, "at": at, "session": "w", "text": text});
        let no = |_: &Value| false;
        let started = line("human.turn.rejected", "2026-01-01T00:00:01Z", brief);
        let later = line("human.turn", "2026-01-01T00:00:02Z", "go on");
        assert!(started_by_another(
            &[later.clone(), started.clone()],
            "w",
            &no
        ));
        assert!(!started_by_another(
            std::slice::from_ref(&started),
            "x",
            &no
        ));
        let first = line("human.turn", "2026-01-01T00:00:00Z", "hello");
        assert!(!started_by_another(&[first, started, later], "w", &no));
        assert!(!started_by_another(&[], "w", &no));
    }

    #[test]
    fn a_first_message_that_another_session_sent_places_the_session_and_one_of_the_harness_does_not(
    ) {
        let no = |_: &Value| false;
        let rejected = |text: &str| serde_json::json!({"kind": "human.turn.rejected", "at": "1", "session": "w", "text": text});
        let sent =
            "<cross-session-message from-session=\"lead\">\nBuild it.\n</cross-session-message>";
        assert!(started_by_another(&[rejected(sent)], "w", &no));
        for own in [
            "<task-notification>\ndone\n</task-notification>",
            "<system-reminder>\nx\n</system-reminder>",
            "",
        ] {
            assert!(!started_by_another(&[rejected(own)], "w", &no), "{own}");
        }
        let mut row = rejected("Build it.");
        row["by_session"] = serde_json::json!(true);
        assert!(started_by_another(&[row], "w", &no));
        // A recorded message is asked of the transcript, and only the first one.
        let turn = |at: &str| serde_json::json!({"kind": "human.turn", "at": at, "session": "w", "text": "Build it."});
        assert!(started_by_another(&[turn("1")], "w", &|_| true));
        assert!(!started_by_another(&[turn("1"), turn("2")], "w", &|l| l
            ["at"]
            == "2"));
    }

    #[test]
    fn an_entry_of_the_cleanup_list_places_a_session_unless_its_maker_is_under_another() {
        let none = |_: &str| First::Unknown;
        let is = |lines: &[Value], session: &str, first: &dyn Fn(&str) -> First| {
            placed(&made_in(lines), session, first, &|_, _| false)
        };
        let one = [entry("C-1", "lead", "w")];
        assert!(is(&one, "w", &none));
        assert!(!is(&one, "lead", &none));
        // A session does not place itself, and an entry with no maker or of another kind places nobody.
        assert!(!is(
            &[entry("C-1", "w", "w"), entry("C-2", "", "w")],
            "w",
            &none
        ));
        let mut other = entry("C-1", "lead", "w");
        other["thing"] = serde_json::json!("process");
        assert!(!is(&[other], "w", &none));
        // A worker names the lead: it was under another by then, by an entry or by its brief.
        let back = [entry("C-1", "lead", "w"), entry("C-2", "w", "lead")];
        assert!(is(&back, "w", &none));
        assert!(!is(&back, "lead", &none));
        let brief = |s: &str| match s {
            "w" => First::Session,
            _ => First::Unknown,
        };
        assert!(!is(&back[1..], "lead", &brief));
        assert!(is(&[], "w", &brief));
    }

    #[test]
    fn a_session_whose_first_message_reads_as_the_humans_is_placed_only_by_a_sure_and_open_entry() {
        let is =
            |lines: &[Value], first: First| placed(&made_in(lines), "w", &|_| first, &|_, _| false);
        // The maker reads as unknown or human here, and is under nobody.
        let done = |key: &str, by: &str| serde_json::json!({"kind": "cleanup.removed", "key": key, "by": by});
        let sure = entry("C-1", "lead", "w");
        let mut untold = entry("C-1", "", "w");
        untold["who"] = serde_json::json!("lead");
        let mut older = untold.clone();
        older.as_object_mut().unwrap().remove("by");
        let by_agent = entry("C-1", "lead/a1", "w");
        assert!(is(std::slice::from_ref(&sure), First::Human));
        for doubt in [&untold, &older, &by_agent] {
            assert!(!is(std::slice::from_ref(doubt), First::Human), "{doubt}");
            assert!(is(std::slice::from_ref(doubt), First::Unknown), "{doubt}");
        }
        // Done by the maker's own session frees it. Done by anybody else, or another entry's end, does not.
        assert!(!is(&[sure.clone(), done("C-1", "lead")], First::Human));
        assert!(is(&[sure.clone(), done("C-1", "lead")], First::Unknown));
        for other in [
            done("C-1", ""),
            done("C-1", "w"),
            done("C-1", "lead/a1"),
            done("C-2", "lead"),
        ] {
            assert!(is(&[sure.clone(), other], First::Human));
        }
    }

    #[test]
    fn a_session_that_was_there_before_its_maker_is_not_placed_by_it() {
        let line = |key: &str, session: &str, at: &str| serde_json::json!({key: session, "at": at});
        let lines = [
            line("session", "main", "2026-01-01T00:00:01Z"),
            line("session", "second", "2026-01-01T00:00:05Z"),
            line("session", "beside", "2026-01-01T00:00:05Z"),
            line("by", "acts/a1", "2026-01-01T00:00:03Z"),
            line("who", "second", "2026-01-01T00:00:09Z"),
            line("target", "silent", "2026-01-01T00:00:00Z"),
        ];
        let first = |listed: &str, maker: &str| was_there_first(&lines, listed, maker);
        assert!(first("main", "second") && first("acts", "second"));
        assert!(!first("second", "main") && !first("second", "acts"));
        // In the same second the listed one counts as first, whichever it is.
        assert!(first("beside", "second") && first("second", "beside"));
        // An entry that names a session is no line of it.
        assert!(!first("silent", "main"));
        let made = made_in(&[entry("C-1", "second", "main")]);
        assert!(!placed(&made, "main", &|_| First::Unknown, &first));
    }
}

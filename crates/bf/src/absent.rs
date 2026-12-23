//! The human-absent flag (R-72, D-93, D-94): a set of events in the run's log that only the hook
//! writes, set and released only in a conductor session of the run, read from the run's state.

use crate::adapter::DATA;
use crate::events::{self, State};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::{raw, t};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// A stay or a release: when, in which session, and how (`message` or `ask`).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Act {
    pub at: String,
    pub session: String,
    pub by: String,
}

/// The run's flag, as the replay of the log leaves it.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Flag {
    pub on: bool,
    pub since: String,
    pub since_seq: u64,
    /// The session the flag was set in.
    pub session: String,
    /// Session -> the log position of the first human turn that marked the flag returning there.
    pub returning: BTreeMap<String, u64>,
    pub last_stay: Option<Act>,
    pub last_release: Option<Act>,
}

/// Whether the run's flag is on.
pub fn is_on(st: &State) -> bool {
    st.absent.on
}

/// Whether the guard table says that the flag of the intent in hand is off. Every append that can move the
/// flag renews the table. No table, or none with a row for the intent, says nothing.
pub fn off_by_the_table(p: &Project) -> bool {
    let table: Option<Value> = std::fs::read_to_string(p.guard_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    table
        .as_ref()
        .and_then(|t| t["sections"].as_array())
        .into_iter()
        .flatten()
        .find(|s| s["space"] == p.space() && s["intent"] == p.intent())
        .is_some_and(|s| s["absent"]["on"] == json!(false))
}

/// Whether the flag is returning in this session.
pub fn returning(st: &State, session: &str) -> bool {
    st.absent.on && st.absent.returning.contains_key(session)
}

fn is_command(text: &str) -> bool {
    let t = text.trim();
    DATA.absent_commands.contains(&t)
}

fn holds_command(text: &str) -> bool {
    DATA.absent_commands.iter().any(|c| text.contains(c))
}

/// Whether the whole text is a release word (`I'm here`, `I am here`, `im here`), in any case, with the
/// typographic apostrophe and the final punctuation ignored.
fn is_release_word(text: &str) -> bool {
    let norm = |s: &str| -> String {
        let s = s.replace(['\u{2019}', '\u{2018}'], "'");
        let s = s
            .trim()
            .trim_end_matches(['.', '!', '?', ',', ';', ':', '\u{2026}', ' ']);
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let text = norm(text);
    [
        "absent.release_word",
        "absent.release_word.am",
        "absent.release_word.im",
    ]
    .iter()
    .filter_map(|k| raw(k))
    .map(norm)
    .any(|w| !w.is_empty() && w == text)
}

/// Whether the text released the flag under the rule of an older engine: the whole text `yes`, in any case,
/// with one final `.` or `!`. Read only when a recorded release is replayed, so a run's history keeps its
/// meaning; a new `yes` never releases.
fn was_release_word(text: &str) -> bool {
    let word = raw("absent.answer_yes").unwrap_or("");
    let t = text.trim();
    let t = t.strip_suffix(['.', '!']).unwrap_or(t).trim_end();
    !word.is_empty() && t.to_lowercase() == word.to_lowercase()
}

pub(crate) fn nested_form(prompt: &str) -> bool {
    let p = prompt.trim_start();
    DATA.nested_forms.iter().any(|f| p.starts_with(f))
}

/// The replay of a recorded human turn: while the flag is on, the first turn of a conductor session
/// that is no command form marks the flag returning there.
pub fn replay_turn(st: &mut State, seq: u64) {
    if !st.absent.on {
        return;
    }
    let Some(turn) = st.turns.last() else { return };
    if turn.used || turn.session.is_empty() || st.absent_nested.contains(&turn.session) {
        return;
    }
    if is_command(&turn.text) {
        return;
    }
    let session = turn.session.clone();
    st.absent.returning.entry(session).or_insert(seq);
}

/// The index of a human turn of the session that nothing used and that came before `seq`.
fn turn_of(
    st: &State,
    ix: &HashMap<u64, usize>,
    tseq: u64,
    session: &str,
    seq: u64,
) -> Option<usize> {
    let i = *ix.get(&tseq)?;
    let t = &st.turns[i];
    (tseq < seq && !t.used && !session.is_empty() && t.session == session).then_some(i)
}

/// The flag as a word of the human moves it. It is the same flag the typed command and the release words
/// move, so either way sets it, either way ends it, and the status shows it.
pub fn by_word(st: &mut State, on: bool, session: String, seq: u64, at: &str) {
    if on == st.absent.on {
        return;
    }
    st.absent.on = on;
    st.absent.returning.clear();
    if on {
        st.absent.since = at.to_string();
        st.absent.since_seq = seq;
        st.absent.session = session;
    } else {
        st.absent.last_release = Some(Act {
            at: at.to_string(),
            session,
            by: "message".into(),
        });
    }
}

/// The replay of the events of the flag.
pub fn replay(st: &mut State, ix: &HashMap<u64, usize>, ev: &Value, seq: u64, at: &str) {
    let sv = |k: &str| ev.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let session = sv("session");
    let tseq = ev["turn"].as_u64().unwrap_or(0);
    match ev["kind"].as_str().unwrap_or("") {
        "absent.session" => {
            // The first mark of a session stands; a later one never changes it.
            if !session.is_empty()
                && st.absent_known.insert(session.clone())
                && ev["nested"] == true
            {
                st.absent_nested.insert(session);
            }
        }
        "absent.set" => {
            let ok = !st.absent.on
                && !st.absent_nested.contains(&session)
                && turn_of(st, ix, tseq, &session, seq)
                    .filter(|&i| is_command(&st.turns[i].text))
                    .is_some();
            if !ok {
                st.ignored
                    .push(t("absent.ignored.set", &[("seq", &seq.to_string())]));
                return;
            }
            st.turns[ix[&tseq]].used = true;
            st.absent.on = true;
            st.absent_moves.insert(seq, true);
            st.absent.since = at.to_string();
            st.absent.since_seq = seq;
            st.absent.session = session;
            st.absent.returning.clear();
        }
        "absent.stay" => {
            let by = sv("by");
            let ok = st.absent.on
                && match by.as_str() {
                    "message" => {
                        !st.absent_nested.contains(&session)
                            && turn_of(st, ix, tseq, &session, seq)
                                .filter(|&i| is_command(&st.turns[i].text))
                                .is_some()
                    }
                    "ask" => st.absent.returning.contains_key(&session),
                    _ => false,
                };
            if !ok {
                st.ignored
                    .push(t("absent.ignored.stay", &[("seq", &seq.to_string())]));
                return;
            }
            if by == "message" {
                st.turns[ix[&tseq]].used = true;
            }
            st.absent.returning.clear();
            st.absent_moves.insert(seq, true);
            st.absent.last_stay = Some(Act {
                at: at.to_string(),
                session,
                by,
            });
        }
        "absent.release" => {
            let by = sv("by");
            // A release word releases at once, also as the first message of a session; the answer to
            // the older release question still needs the session to be returning.
            let ok = st.absent.on
                && match by.as_str() {
                    "message" => {
                        !st.absent_nested.contains(&session)
                            && turn_of(st, ix, tseq, &session, seq)
                                .filter(|&i| {
                                    let w = &st.turns[i].text;
                                    is_release_word(w) || was_release_word(w)
                                })
                                .is_some()
                    }
                    "ask" => st.absent.returning.contains_key(&session),
                    _ => false,
                };
            if !ok {
                st.ignored
                    .push(t("absent.ignored.release", &[("seq", &seq.to_string())]));
                return;
            }
            if by == "message" {
                st.turns[ix[&tseq]].used = true;
            }
            st.absent.on = false;
            st.absent_moves.insert(seq, false);
            st.absent.returning.clear();
            st.absent.last_release = Some(Act {
                at: at.to_string(),
                session,
                by,
            });
        }
        _ => {}
    }
}

/// What the hook says: to the human on screen, and to the conductor in its context.
#[derive(Default, Debug)]
pub struct Say {
    pub human: Vec<String>,
    pub conductor: Vec<String>,
}

impl Say {
    /// Every text, for the output of a command, which Claude reads and the human may.
    pub fn all(&self) -> Vec<String> {
        [self.human.as_slice(), self.conductor.as_slice()].concat()
    }
    pub fn is_empty(&self) -> bool {
        self.human.is_empty() && self.conductor.is_empty()
    }
}

pub(crate) fn is_subagent(payload: &Value) -> bool {
    DATA.subagent_fields.iter().any(|k| {
        payload
            .get(*k)
            .map(|v| !v.is_null() && v != &json!(false) && v != &json!(""))
            .unwrap_or(false)
    })
}

pub(crate) fn release_question() -> String {
    t("absent.release_question", &[])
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

fn asked(say: &mut Say) {
    say.human.push(release_question());
    say.conductor.push(t("absent.ask.conductor", &[]));
}

fn set_say(p: &Project, payload: &Value, say: &mut Say) {
    say.human.push(t("absent.set.human", &[]));
    if let Some(mode) = payload.get("permission_mode").and_then(|v| v.as_str()) {
        if DATA.ask_modes.contains(&mode) {
            say.human.push(t("absent.set.mode", &[("mode", mode)]));
        }
    }
    let unreached = crate::hooks::unreached_list(p);
    if !unreached.is_empty() {
        say.human
            .push(t("absent.set.unreached", &[("events", &unreached)]));
    }
    say.human.push(t("absent.set.waits", &[]));
    say.human.push(t("absent.set.limits", &[]));
    say.conductor.push(t("absent.set.conductor", &[]));
}

/// A refused set names the turn it was refused for, so the turn's part runs once (`turn_spool`).
fn refuse_set(p: &Project, session: &str, reason: &str, turn: u64) -> R<()> {
    events::append(
        p,
        "absent.refused",
        json!({"session": session, "reason": reason, "turn": turn}),
    )?;
    Ok(())
}

/// Whether a recorded human turn changes what the guard table holds: only while the flag is on, when the
/// turn can mark its session as returning (`replay_turn`), which the guard reads. Otherwise a turn changes
/// no row of the table (the turns themselves are not in it).
pub fn turn_changes_guard(st: &State) -> bool {
    is_on(st)
}

/// `on_turn`, and whether the guard table still has to be renewed for the turn: the turn changed what
/// the table holds and this part did not renew it itself.
pub fn on_turn_with(
    cx: &mut Cx,
    payload: &Value,
    recorded: bool,
    turn_ev: &Value,
) -> R<(Say, bool)> {
    let p = &cx.project().clone();
    let mut say = Say::default();
    let session = payload
        .get("session_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    // The command, the release word and the brief form are read from the human's own words, what follows
    // the blocks the host puts in front of them.
    let prompt = crate::gates::typed_words(
        payload
            .get("prompt")
            .or_else(|| payload.get("user_prompt"))
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    let mut st = cx.state_now()?.clone();
    let mut wrote = false;
    if !session.is_empty() && !st.absent_known.contains(&session) {
        events::append(
            p,
            "absent.session",
            json!({"session": session, "nested": nested_form(prompt)}),
        )?;
        wrote = true;
        st = cx.state_now()?.clone();
    }
    let cmd = is_command(prompt);
    let nested = st.absent_nested.contains(&session);
    let enabled = p.policy.absent.enabled;
    let tseq = turn_ev["seq"].as_u64().unwrap_or(0);
    if !recorded || is_subagent(payload) {
        if holds_command(prompt) {
            let fallback = t("absent.reason.not_recorded", &[]);
            let why = turn_ev["reason"].as_str().unwrap_or(&fallback);
            refuse_set(p, &session, why, tseq)?;
            wrote = true;
        }
    } else if nested {
        if holds_command(prompt) {
            refuse_set(p, &session, &t("absent.reason.nested", &[]), tseq)?;
            wrote = true;
        }
        if cmd {
            say.human.push(t("absent.refused.nested", &[]));
        } else if is_on(&st) {
            say.human.push(t("absent.nested.human", &[]));
        }
    } else if cmd {
        if !enabled {
            refuse_set(p, &session, &t("absent.reason.disabled", &[]), tseq)?;
            wrote = true;
            say.human.push(t("absent.refused.disabled", &[]));
        } else if !is_on(&st) {
            events::append(p, "absent.set", json!({"session": session, "turn": tseq}))?;
            wrote = true;
            if is_on(cx.state_now()?) {
                set_say(p, payload, &mut say);
            }
        } else {
            events::append(
                p,
                "absent.stay",
                json!({"session": session, "by": "message", "turn": tseq}),
            )?;
            wrote = true;
            say.human.push(t("absent.stay.human", &[]));
            say.conductor.push(t("absent.stay.conductor", &[]));
        }
    } else if holds_command(prompt) {
        refuse_set(p, &session, &t("absent.reason.longer", &[]), tseq)?;
        wrote = true;
    }
    if recorded && !nested && !cmd && is_on(&st) && !session.is_empty() {
        if is_release_word(prompt) {
            events::append(
                p,
                "absent.release",
                json!({"session": session, "by": "message", "turn": tseq}),
            )?;
            wrote = true;
            say.human.push(t("absent.release.human", &[]));
            say.conductor.push(t("absent.release.conductor", &[]));
        } else {
            asked(&mut say);
        }
    }
    if wrote {
        crate::guardtable::write(cx)?;
    }
    Ok((say, recorded && !wrote && turn_changes_guard(&st)))
}

/// The instruction alone, for `bf next`.
pub fn instruction() -> String {
    t("absent_briefs.instruction", &[])
}

/// The flag as data, for `bf absent status`.
pub fn status_json(st: &State) -> Value {
    let act = |a: &Option<Act>| match a {
        Some(a) => json!({"at": a.at, "session": a.session, "by": a.by}),
        None => Value::Null,
    };
    json!({
        "on": st.absent.on,
        "since": if st.absent.on { json!(st.absent.since) } else { Value::Null },
        "session": if st.absent.on { json!(st.absent.session) } else { Value::Null },
        "returning": st.absent.returning.keys().collect::<Vec<_>>(),
        "last_stay": act(&st.absent.last_stay),
        "last_release": act(&st.absent.last_release),
    })
}

/// The flag as lines for the human.
pub fn status_text(st: &State) -> String {
    let a = &st.absent;
    let mut lines = Vec::new();
    if a.on {
        lines.push(t(
            "absent.status.on",
            &[("since", &a.since), ("session", &a.session)],
        ));
        if a.returning.is_empty() {
            lines.push(t("absent.status.not_returning", &[]));
        } else {
            let list = a.returning.keys().cloned().collect::<Vec<_>>().join(", ");
            lines.push(t("absent.status.returning", &[("sessions", &list)]));
        }
    } else {
        lines.push(t("absent.status.off", &[]));
    }
    if let Some(s) = &a.last_stay {
        lines.push(t(
            "absent.status.stay",
            &[("at", &s.at), ("session", &s.session)],
        ));
    }
    if let Some(r) = &a.last_release {
        lines.push(t(
            "absent.status.release",
            &[("at", &r.at), ("session", &r.session)],
        ));
    }
    lines.join("\n")
}

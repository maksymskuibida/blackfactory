//! The flag that says that the human is away: how the lines of the log set it, keep it and release it.

use super::fold::State;
use crate::adapter::DATA;
use crate::strings::{raw, t};
use serde_json::Value;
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

/// Whether the flag is returning in this session.
pub fn returning(st: &State, session: &str) -> bool {
    st.absent.on && st.absent.returning.contains_key(session)
}

pub(crate) fn is_command(text: &str) -> bool {
    let t = text.trim();
    DATA.absent_commands.contains(&t)
}

pub(crate) fn holds_command(text: &str) -> bool {
    DATA.absent_commands.iter().any(|c| text.contains(c))
}

/// Whether the whole text is a release word (`I'm here`, `I am here`, `im here`), in any case, with the
/// typographic apostrophe and the final punctuation ignored.
pub(crate) fn is_release_word(text: &str) -> bool {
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
pub(crate) fn was_release_word(text: &str) -> bool {
    let word = raw("absent.answer_yes").unwrap_or("");
    let t = text.trim();
    let t = t.strip_suffix(['.', '!']).unwrap_or(t).trim_end();
    !word.is_empty() && t.to_lowercase() == word.to_lowercase()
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
    // A press that was made before they left, and came since, does not say that they are back.
    let since = crate::util::secs_of(&st.absent.since);
    if turn.is_from_page() && since.is_some_and(|since| since >= turn.said_at) {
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

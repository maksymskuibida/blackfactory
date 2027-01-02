//! The human-absent flag: a set of events in the run's log that only the hook
//! writes, set and released only in a conductor session of the run, read from the run's state.

use crate::adapter::DATA;
use crate::refusal::R;
pub use crate::state::absent::{by_word, is_on, replay, replay_turn, returning, Act, Flag};
pub(crate) use crate::state::absent::{holds_command, is_command, is_release_word};
use crate::state::fold::State;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
pub(crate) use crate::words::host::{is_subagent, legacy_question, nested_form};
use serde_json::{json, Value};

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

pub(crate) fn release_question() -> String {
    t("absent.release_question", &[])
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
    let unreached = crate::state::reached::unreached_list(p);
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
    crate::context::record::append(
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
        crate::context::record::append(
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
        // Nothing here says yet whether a human typed this, because the line of the transcript comes later. `bf word` asks it.
        if cmd && !enabled {
            say.human.push(t("absent.refused.disabled", &[]));
        } else if is_on(&st) {
            let of = match cmd {
                true => ("absent.nested.still", "absent.stay.conductor"),
                false => ("absent.nested.human", "absent.ask.conductor"),
            };
            say.human.push(t(of.0, &[]));
            say.conductor.push(t(of.1, &[]));
        } else if cmd {
            let words = [("words", prompt.trim())];
            say.human.push(t("absent.nested.set", &[]));
            say.conductor.push(t("absent.nested.set.conductor", &words));
        }
    } else if cmd {
        if !enabled {
            refuse_set(p, &session, &t("absent.reason.disabled", &[]), tseq)?;
            wrote = true;
            say.human.push(t("absent.refused.disabled", &[]));
        } else if !is_on(&st) {
            crate::context::record::append(
                p,
                "absent.set",
                json!({"session": session, "turn": tseq}),
            )?;
            wrote = true;
            if is_on(cx.state_now()?) {
                set_say(p, payload, &mut say);
            }
        } else {
            crate::context::record::append(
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
            crate::context::record::append(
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

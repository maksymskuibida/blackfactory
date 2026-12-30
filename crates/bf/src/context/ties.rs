//! What a session and the workspace are tied to: the current intent and a session's move, each written with its line.
//! The files themselves are in `session::current` and `session::files`.

use super::used::{mark_used_cx, Said};
use crate::events::{self, Event, Scope};
use crate::refusal::{from_key, R};
use crate::session::current::{file_in, write as write_current, EVENT};
use crate::session::files::{locked, read, remove_old, write, Place, SessionFile, Words};
use crate::statecache::Cx;
use crate::store::Project;
use serde_json::{json, Value};

/// What a change rests on, written into its event.
pub enum Source<'a> {
    /// The message of the human whose words a switch with no session id used: its log and number, the
    /// quote and the name the words were read as.
    Words(&'a Said, &'a str),
    /// The event of the creation or the archiving that made the change, by its kind and number.
    Event(&'a str, u64),
}

/// Set the current intent, or none, and write the one `intent.current.set` event for it, at one step
/// under the workspace lock the caller holds.
pub fn set(p: &Project, to: Option<(&str, &str)>, source: Source) -> R<()> {
    set_cx(&mut Cx::uncached(p), to, source)
}

/// The same for a command that has its context.
pub fn set_cx(cx: &mut Cx, to: Option<(&str, &str)>, source: Source) -> R<()> {
    // The file and its event change together or not at all: an event that cannot be written gives the
    // file back as it was.
    if let Source::Words(said, _) = &source {
        mark_used_cx(
            cx,
            &said.log,
            said.seq,
            &said.decision,
            &said.thing,
            &said.hash,
        )?;
    }
    let p = cx.project();
    let file = file_in(&p.state_dir());
    let old = std::fs::read(&file).ok();
    write_current(p, to)?;
    let mut data = json!({
        "space": to.map(|t| t.0),
        "intent": to.map(|t| t.1),
        "set": to.is_some(),
    });
    match source {
        Source::Words(said, name) => {
            data["log"] = json!(said.log);
            data["message"] = json!(said.seq);
            data["quote"] = json!(said.quote);
            data["read_as"] = json!(name);
        }
        Source::Event(kind, seq) => {
            data["source"] = json!({"kind": kind, "seq": seq});
        }
    }
    if let Err(e) = crate::context::record::append_to(p, &Scope::Workspace, Event::new(EVENT, data))
    {
        let _ = match &old {
            Some(bytes) => crate::util::atomic_write(&file, bytes),
            None => std::fs::remove_file(&file),
        };
        return Err(e);
    }
    Ok(())
}

fn scope_of(place: &Option<Place>) -> Scope {
    match place {
        Some(Place {
            space,
            intent: Some(i),
        }) => Scope::Intent {
            space: space.clone(),
            intent: i.clone(),
        },
        _ => Scope::Workspace,
    }
}

fn place_json(place: &Option<Place>) -> Value {
    match place {
        Some(pl) => json!({"space": pl.space, "intent": pl.intent}),
        None => Value::Null,
    }
}

/// Write `session.switched` to the log the session leaves and to the one it enters (once when they
/// are the same), each with the log and the number of the message used.
fn write_switched(
    cx: &mut Cx,
    id: &str,
    from: &Option<Place>,
    to: &Option<Place>,
    words: &Option<Words>,
    key: Option<(&str, &str, &str)>,
    guess: Option<&Guess>,
) -> R<()> {
    let p = &cx.project().clone();
    let mut data = json!({
        "session": id,
        "from": place_json(from),
        "to": place_json(to),
        "log": words.as_ref().map(|w| w.log.clone()),
        "message": words.as_ref().map(|w| w.number),
    });
    // The words that a guess rests on are named beside it, because it does not use the message up.
    if let Some(Guess { said, .. }) = guess {
        data["by_meaning"] = json!({"log": said.log, "turn": said.seq, "quote": said.quote});
    }
    // The log a session with no intent leaves is the workspace log, where its messages lay.
    // An old run takes no line, and neither does a log that does not verify: what would go to one of them goes to the
    // workspace log. A session has to reach an intent whose log is damaged, or its human could never take that log.
    let kept = |s: Scope| -> R<Scope> {
        let Scope::Intent { space, intent } = &s else {
            return Ok(s);
        };
        let q = p.clone().with_intent(space, intent)?;
        let takes_a_line = !crate::project::runs::is_closed(&p.root, space, intent)
            && events::require_writable(&q, events::Place::Intent).is_ok();
        Ok(if takes_a_line { s } else { Scope::Workspace })
    };
    let (a, b) = (kept(scope_of(to))?, kept(scope_of(from))?);
    if [&a, &b].contains(&&Scope::Workspace) {
        events::require_writable(p, events::Place::Workspace)?;
    }
    // The message is marked used in its own log first, then the decision is written.
    if let Some(w) = words {
        // One mark for one message: a creation that moves the session already marked it.
        let thing = to
            .as_ref()
            .map(|t| match &t.intent {
                Some(i) => format!("intent:{}/{i}", t.space),
                None => format!("space:{}", t.space),
            })
            .unwrap_or_default();
        let (d, th, h) = key.unwrap_or(("switch", thing.as_str(), ""));
        mark_used_cx(cx, &w.log, w.number, d, th, h)?;
    }
    crate::context::record::append_to(p, &a, Event::new("session.switched", data.clone()))?;
    if a != b {
        crate::context::record::append_to(p, &b, Event::new("session.switched", data))?;
    }
    Ok(())
}

/// The same, with the kind of decision and the thing the message's mark holds when a decision of the
/// registry already took the message (a creation that moves the session).
pub fn switch_with(
    p: &Project,
    id: &str,
    to: &Place,
    words: Option<Words>,
    key: Option<(&str, &str, &str)>,
) -> R<SessionFile> {
    switch_with_cx(&mut Cx::uncached(p), id, to, words, key)
}

/// The same for a command that has its context.
pub fn switch_with_cx(
    cx: &mut Cx,
    id: &str,
    to: &Place,
    words: Option<Words>,
    key: Option<(&str, &str, &str)>,
) -> R<SessionFile> {
    let f = switch_locked(cx, id, to, words, key)?;
    let _ = crate::guardtable::write(cx);
    Ok(f)
}

fn switch_locked(
    cx: &mut Cx,
    id: &str,
    to: &Place,
    words: Option<Words>,
    key: Option<(&str, &str, &str)>,
) -> R<SessionFile> {
    let p = &cx.project().clone();
    locked(p, || {
        let cur = read(p, id)?.unwrap_or_default();
        let from = cur.place();
        let Some(words) = words else {
            let goes = format!("{} {}", to.space, to.intent.clone().unwrap_or_default());
            let goes = goes.trim();
            return Err(match from.as_ref().filter(|f| f.intent.is_some()) {
                Some(f) => {
                    let on = format!("{} {}", f.space, f.intent.clone().unwrap_or_default());
                    from_key("cli.refusal.move_no_words", &[("on", &on), ("to", goes)])
                }
                None => from_key(
                    "cli.refusal.tie_no_words",
                    &[
                        ("to", goes),
                        ("name", to.intent.as_deref().unwrap_or(&to.space)),
                    ],
                ),
            });
        };
        let mut f = cur;
        f.goes_to(Some(to.space.clone()), to.intent.clone());
        write_switched(cx, id, &from, &Some(to.clone()), &Some(words), key, None)?;
        write(p, id, &f)?;
        remove_old(p);
        Ok(read(p, id)?.unwrap_or(f))
    })
}

/// A tie on words that do not name the intent.
pub struct Guess<'a> {
    pub said: &'a Said,
    /// It moves the session away from such a tie that was a mistake.
    pub corrects: bool,
    /// The message is used up where it lies.
    pub uses_up: bool,
    /// The line that the human is shown.
    pub to_say: String,
}

/// Write such a tie. The caller holds the locks of the log that the message lies in.
pub fn guess_cx(cx: &mut Cx, id: &str, to: &Place, guess: &Guess) -> R<()> {
    let p = &cx.project().clone();
    locked(p, || {
        let mut f = read(p, id)?.unwrap_or_default();
        let from = f.place();
        let words = guess.uses_up.then(|| Words {
            log: guess.said.log.clone(),
            number: guess.said.seq,
        });
        f.goes_to(Some(to.space.clone()), to.intent.clone());
        (f.by_meaning, f.moved_by_meaning) = (true, guess.corrects);
        f.to_say = guess.to_say.clone();
        let to = Some(to.clone());
        write_switched(cx, id, &from, &to, &words, None, Some(guess))?;
        write(p, id, &f)?;
        remove_old(p);
        Ok(())
    })?;
    let _ = crate::guardtable::write(cx);
    Ok(())
}

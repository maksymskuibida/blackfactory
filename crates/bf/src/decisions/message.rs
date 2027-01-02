//! Which message of the human decides a creation, an archiving, a switch or a listed thing of a space, in which log it
//! lies, and what a used one was taken for.

use super::{holds_name, judge, only_typed, say_what_used_it, Decide, Kind, Named, Thing};
use crate::context::used::{hold_log_of, mark_used_cx, Hold, Said};
use crate::events;
use crate::refusal::{from_key, R};
use crate::session::files;
use crate::statecache::Cx;
use crate::store::layout;
use crate::store::Project;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// The place the session works in, from its file; with none, the context's own place.
pub fn session_place(
    p: &Project,
    ctx: &crate::session::Ctx,
) -> R<Option<(String, Option<String>)>> {
    if let Some(id) = ctx.session_id.as_deref() {
        if let Some(f) = files::read_in(&p.state_dir(), id)? {
            return Ok(f.place().map(|pl| (pl.space, pl.intent)));
        }
    }
    if ctx.no_space {
        return Ok(None);
    }
    // A session with an id and no file is tied to nothing: the engine ties nothing on its own, so it
    // works in no place, whatever the flags of this one call name and wherever the workspace's current
    // intent is.
    if ctx.session_id.is_some() {
        return Ok(None);
    }
    Ok(Some((ctx.space.clone(), ctx.intent.clone())))
}

/// The state of the log the session's messages lie in, with the messages that a decision or a move
/// already used marked. Returns the log's name too. A message that only a mark of `resend` took, and that
/// no decision of any log cites, is free again for that same decision: a resend completes it.
pub fn turns_of(
    cx: &Cx,
    place: &Option<(String, Option<String>)>,
    resend: Option<(&str, &str, &str)>,
) -> R<(String, crate::state::fold::State)> {
    let p = cx.project();
    let ws = cx.workspace_log()?;
    let Some((space, Some(intent))) = place else {
        return Ok(turns_in(p, &ws, resend));
    };
    let q = p.clone().with_intent(space, intent)?;
    let own = cx.at(&q).log()?;
    let st = crate::state::fold::replay_log_with(&own, &p.policy.human.words());
    let name = format!("{space}/{intent}");
    let mut used: BTreeSet<(String, u64)> = BTreeSet::new();
    for ev in ws.events.iter().chain(own.events.iter()) {
        if let Some(u) = used_mark(ev) {
            used.insert(u);
        }
    }
    Ok((name.clone(), mark_used_turns(st, &name, &used, resend)))
}

/// The same for the workspace log, read already.
pub fn turns_in(
    p: &Project,
    ws: &events::Log,
    resend: Option<(&str, &str, &str)>,
) -> (String, crate::state::fold::State) {
    let name = "workspace".to_string();
    let st = crate::state::fold::replay_log_with(ws, &p.policy.human.words());
    let used: BTreeSet<(String, u64)> = ws.events.iter().filter_map(used_mark).collect();
    let st = mark_used_turns(st, &name, &used, resend);
    (name, st)
}

/// The (log, message) pair an event marks used, if it marks one: a session switch or a move of the
/// current intent by the message it names, or any event that names a `turn` and a `log`.
pub fn used_mark(ev: &Value) -> Option<(String, u64)> {
    let kind = ev["kind"].as_str().unwrap_or("");
    let log = ev["log"].as_str().unwrap_or("");
    if kind == "session.switched" || kind == "intent.current.set" {
        ev["message"].as_u64().map(|n| (log.to_string(), n))
    } else if let Some(n) = ev["turn"].as_u64() {
        (!log.is_empty()).then(|| (log.to_string(), n))
    } else {
        None
    }
}

/// The turns of a log's state with the messages the `used` marks took, and a resend's own mark freed. The
/// marks come from the events of the workspace log and of the log itself (a command's context keeps
/// them as it folds).
pub fn mark_used_turns(
    mut st: crate::state::fold::State,
    name: &str,
    used: &BTreeSet<(String, u64)>,
    resend: Option<(&str, &str, &str)>,
) -> crate::state::fold::State {
    let name = name.to_string();
    for t in st.turns.iter_mut() {
        if used.contains(&(name.clone(), t.seq)) {
            t.used = true;
        } else if let (Some((d, th, h)), Some(m)) = (resend, st.marked_first.get(&t.seq)) {
            // An empty hash stands for the message's own text; a decision on a listed content gives it.
            let h = if h.is_empty() {
                crate::util::sha256_hex(t.text.as_bytes())
            } else {
                h.to_string()
            };
            if m.0 == d && m.1 == th && m.2 == h {
                t.used = false;
            }
        }
    }
    st
}

/// What the newest used message that fits was taken for, as a sentence: looked for in the workspace log and in the log
/// of every intent. None when no such message was used, or when the logs do not say for what.
pub(crate) fn taken_for(
    cx: &Cx,
    fits: &dyn Fn(&crate::state::fold::Turn) -> bool,
) -> Option<String> {
    let p = cx.project();
    let ws = cx.workspace_log().ok()?;
    let mut found: Option<(String, String)> = None;
    let mut look = |st: &crate::state::fold::State, lines: &[Value]| {
        for turn in st.turns.iter().filter(|t| t.used && fits(t)) {
            if found.as_ref().is_some_and(|(at, _)| *at > turn.at) {
                continue;
            }
            if let Some(what) = use_of(st, lines, turn.seq) {
                found = Some((turn.at.clone(), what));
            }
        }
    };
    look(&turns_in(p, &ws, None).1, &ws.events);
    for (space, intent) in layout::intents_of(&p.root) {
        let Ok(q) = p.clone().with_intent(&space, &intent) else {
            continue;
        };
        // The log of a run of the old flow is not replayed.
        if !crate::store::shape::writable(&q) {
            continue;
        }
        if let Ok(log) = cx.at(&q).log() {
            let words = p.policy.human.words();
            look(
                &crate::state::fold::replay_log_with(&log, &words),
                &log.events,
            );
        }
    }
    found.map(|(_, what)| what)
}

/// What the message `seq` of a log was taken for, as a sentence: from its mark, else from the line that counted.
fn use_of(st: &crate::state::fold::State, lines: &[Value], seq: u64) -> Option<String> {
    let said = |key: &str, values: &[(&str, &str)]| {
        Some(crate::strings::t(key, values)).filter(|s| !s.is_empty())
    };
    if let Some((decision, thing, _)) = st.marked_first.get(&seq) {
        let (space, name) = match thing.strip_prefix("space:") {
            Some(space) => (space, None),
            None => match thing
                .strip_prefix("intent:")
                .unwrap_or(thing)
                .split_once('/')
            {
                Some((space, name)) => (space, Some(name)),
                None => (thing.as_str(), None),
            },
        };
        let of = if name.is_some() { "intent" } else { "space" };
        let values = [("space", space), ("name", name.unwrap_or_default())];
        return said(&format!("decisions.used.{decision}.{of}"), &values);
    }
    let line = lines.iter().find(|l| {
        let word = l["kind"] == "word.recorded";
        let counted = !word
            || l["seq"]
                .as_u64()
                .is_some_and(|n| st.human_words.contains(&n));
        l["turn"].as_u64() == Some(seq) && counted
    })?;
    match line["kind"].as_str().unwrap_or("") {
        "word.recorded" => {
            let acts = crate::state::flow::acts_in(line);
            let acts: Vec<String> = acts.iter().map(super::acts::act_text).collect();
            said("decisions.used.word", &[("acts", &acts.join(" "))])
        }
        "head.accept" => said("decisions.used.head", &[]),
        "absent.set" | "absent.stay" => said("flowcmd.word.done.absent", &[]),
        "absent.release" => said("flowcmd.word.done.back", &[]),
        _ => None,
    }
}

/// Judge the quoted words of a creation, an archiving or an unarchiving through the one judge.
#[allow(clippy::too_many_arguments)]
pub fn decide(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    kind: Kind,
    quote: &str,
    space: &str,
    intent: Option<&str>,
    about_space: bool,
    ambiguous: bool,
) -> R<Said> {
    decide_listed(
        cx,
        ctx,
        kind,
        quote,
        space,
        intent,
        about_space,
        ambiguous,
        None,
        0,
    )
}

/// The same, for a decision that rests on a listed content: the mark holds that content's hash, and a
/// message a refusal left is free again only for the same content.
#[allow(clippy::too_many_arguments)]
pub fn decide_on(
    p: &Project,
    ctx: &crate::session::Ctx,
    kind: Kind,
    quote: &str,
    space: &str,
    intent: Option<&str>,
    about_space: bool,
    ambiguous: bool,
    content: Option<&str>,
) -> R<Said> {
    decide_listed(
        &mut Cx::uncached(p),
        ctx,
        kind,
        quote,
        space,
        intent,
        about_space,
        ambiguous,
        content,
        0,
    )
}

/// The same, for a thing the engine listed in the workspace log at event `listed_seq`: only a message
/// recorded after that event decides it, and the message must be of the session that runs the command
/// (the acceptance of a change of a space's files).
#[allow(clippy::too_many_arguments)]
pub fn decide_listed(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    kind: Kind,
    quote: &str,
    space: &str,
    intent: Option<&str>,
    about_space: bool,
    ambiguous: bool,
    content: Option<&str>,
    listed_seq: u64,
) -> R<Said> {
    decide_with(
        cx,
        ctx,
        kind,
        quote,
        space,
        intent,
        about_space,
        ambiguous,
        content,
        listed_seq,
        &|_| {},
    )
}

#[allow(clippy::too_many_arguments)]
fn decide_with(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    kind: Kind,
    quote: &str,
    space: &str,
    intent: Option<&str>,
    about_space: bool,
    ambiguous: bool,
    content: Option<&str>,
    listed_seq: u64,
    tweak: &dyn Fn(&mut Thing),
) -> R<Said> {
    let p = &cx.project().clone();
    let place = crate::project::runs::words_place(&p.root, session_place(p, ctx)?);
    let (decision, what) = mark_key(kind, space, intent);
    // The judge and the mark are one step under the lock of the log the message lies in, so no other
    // decision takes the same words between them.
    // The locks stay held until the decision's event is written, with the check that no decision cites
    // the message, so two resends of one decision never both complete.
    let hold = Hold::new(hold_log_of(cx, &place)?);
    require_logs(p, &place)?;
    let (log, st) = turns_of(cx, &place, Some((&decision, &what, content.unwrap_or(""))))?;
    let st = only_typed(p, &st, quote)?;
    let mut thing = Thing::new(&st, quote.trim(), space, intent);
    thing.decide = Decide::Approve;
    thing.about_space = about_space;
    thing.unarchive_ambiguous = ambiguous;
    thing.session = Some(ctx.session_id.clone().unwrap_or_default());
    thing.listed_seq = listed_seq;
    let name = intent.unwrap_or(space);
    thing.name_shared = cx.registry_now()?.named(name) > 1;
    thing.intents_open = cx
        .registry_now()?
        .intents
        .values()
        .filter(|i| !i.archived)
        .count();
    tweak(&mut thing);
    let turn =
        judge(&thing, kind, quote).map_err(|no| say_what_used_it(cx, &st, kind, quote, no))?;
    if !kind.in_intent() {
        refuse_another_named(cx, &turn, &[intent.unwrap_or(space), space])?;
    }
    let hash = content
        .map(str::to_string)
        .unwrap_or_else(|| crate::util::sha256_hex(turn.text.as_bytes()));
    mark_used_cx(cx, &log, turn.seq, &decision, &what, &hash)?;
    Ok(Said {
        log,
        seq: turn.seq,
        text: turn.text,
        question: turn.asked,
        quote: quote.trim().to_string(),
        decision,
        thing: what,
        hash,
        hold,
    })
}

/// Refuse an answer in a question box that names another intent or space of its question and not the one decided: "On lab" to "shall I
/// work on shop, or on lab?" is no yes to shop.
fn refuse_another_named(cx: &mut Cx, turn: &crate::state::fold::Turn, decided: &[&str]) -> R<()> {
    let says = |name: &str| holds_name(&turn.text, name);
    if !turn.picked || decided.iter().any(|d| says(d)) {
        return Ok(());
    }
    let reg = cx.registry_now()?;
    let mut names = reg
        .intents
        .keys()
        .flat_map(|(space, intent)| [intent, space]);
    if let Some(other) = names.find(|n| says(n) && holds_name(&turn.asked, n)) {
        return Err(from_key("decisions.turn.names_else", &[("other", other)]));
    }
    Ok(())
}

/// The kind of decision and the thing a mark holds for a decision of the registry.
fn mark_key(kind: Kind, space: &str, intent: Option<&str>) -> (String, String) {
    let thing = match intent {
        Some(i) => format!("{space}/{i}"),
        None => space.to_string(),
    };
    (format!("{kind:?}").to_lowercase(), thing)
}

/// The thing a switch's mark holds: the full target and its kind, so a space and an intent of one name, or
/// intents of two spaces, never take each other's mark.
pub fn switch_thing(target: &Named, in_space: &str) -> String {
    if target.space {
        format!("space:{}", target.name)
    } else {
        format!("intent:{in_space}/{}", target.name)
    }
}

/// Refuse a decision while the log it is written to, or the log its words lie in, does not verify. Asked before the
/// words are judged: a message that waits for a damaged log is in no log yet, and nothing is changed by halves.
fn require_logs(p: &Project, place: &Option<(String, Option<String>)>) -> R<()> {
    events::require_writable(p, events::Place::Workspace)?;
    if let Some((space, Some(intent))) = place {
        let q = p.clone().with_intent(space, intent)?;
        events::require_writable(&q, events::Place::Intent)?;
    }
    Ok(())
}

/// The words of a tie or a move of the session to an intent or a space, judged by the one judge as a
/// switch: a message of the same session, or with no session id for a command with none, in the
/// log the session's messages go to now, free, holding the target's name, and, for a session with no
/// intent, written after the notice. Returns the message's log and number.
pub fn judge_move(
    p: &Project,
    ctx: &crate::session::Ctx,
    target: &Named,
    in_space: &str,
    quote: &str,
) -> R<Said> {
    judge_move_cx(&mut Cx::uncached(p), ctx, target, in_space, quote)
}

/// The same for a command that has its context.
pub fn judge_move_cx(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    target: &Named,
    in_space: &str,
    quote: &str,
) -> R<Said> {
    let p = &cx.project().clone();
    let place = session_place(p, ctx)?;
    let (decision, what) = ("switch".to_string(), switch_thing(target, in_space));
    // Held to the decision's event, as a decision of the registry holds them.
    let lies = crate::project::runs::words_place(&p.root, place.clone());
    let hold = Hold::new(hold_log_of(cx, &lies)?);
    require_logs(p, &lies)?;
    let (log, st) = turns_of(cx, &lies, Some((&decision, &what, "")))?;
    let st = only_typed(p, &st, quote)?;
    let from = place
        .as_ref()
        .and_then(|(_, i)| i.clone())
        .unwrap_or_default();
    let mut thing = Thing::new(&st, &target.name, &ctx.space, Some(from.as_str()));
    thing.session = Some(ctx.session_id.clone().unwrap_or_default());
    thing.read_as = vec![target.clone()];
    // A tie of a session with no intent to an intent answers the notice; a move to a space is
    // not held by it, and neither is the move of a session already tied to an intent.
    thing.answer_needed = !target.space && from.is_empty();
    let turn = judge(&thing, Kind::Switch, quote)
        .map_err(|no| say_what_used_it(cx, &st, Kind::Switch, quote, no))?;
    refuse_another_named(cx, &turn, &[target.name.as_str(), in_space])?;
    Ok(Said {
        log,
        seq: turn.seq,
        hash: crate::util::sha256_hex(turn.text.as_bytes()),
        text: turn.text,
        question: turn.asked,
        quote: quote.trim().to_string(),
        decision,
        thing: what,
        hold,
    })
}

/// The fields every decision event of the registry holds: the message it rests on, the quote and the
/// whole message.
pub fn said_fields(said: &Said) -> Value {
    let mut v =
        json!({"log": said.log, "turn": said.seq, "quote": said.quote, "message": said.text});
    if !said.question.is_empty() {
        v["question"] = json!(said.question);
    }
    v
}

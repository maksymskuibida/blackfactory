//! The registry of spaces and intents (component: the registry, C-2): which spaces and intents exist,
//! the state of each, and the creating, archiving and unarchiving of an intent. The registry is the
//! replay of the workspace log, with the space `default` and the flat first intent of an old project
//! present with no event (R-9). The inside of an intent stays with the parts that own it.

use crate::around::waiting::{waiting, Wait};
use crate::decisions::{self, Decide, Kind, Named, Thing};
use crate::events::{self};
use crate::flowcmd::gather::{gather_any, gather_log, Want};
use crate::lock::guards;
use crate::reader::own;
use crate::refusal::{from_key, R};
use crate::session::files::{self, Words};
use crate::statecache::Cx;
use crate::store::layout::{self, DEFAULT_SPACE, FIRST_INTENT};
use crate::store::Project;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The state of an intent, derived from its own facts: `Design` until the human approved a design
/// gate, `Complete` when the intent is finished, `Old` for a run of the old flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Design,
    Building,
    Complete,
    Old,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            State::Design => "design",
            State::Building => "building",
            State::Complete => "complete",
            State::Old => "old",
        }
    }
}

/// One space of the registry.
#[derive(Clone, Debug, Default)]
pub struct SpaceInfo {
    pub archived: bool,
}

/// One intent of the registry.
#[derive(Clone, Debug, Default)]
pub struct IntentInfo {
    pub archived: bool,
    /// The flat first intent of an old project: it has no event.
    pub flat: bool,
}

/// The spaces and intents that exist.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub spaces: BTreeMap<String, SpaceInfo>,
    pub intents: BTreeMap<(String, String), IntentInfo>,
    /// Spaces holding a change of their files that waits.
    pub change_waits: BTreeSet<String>,
}

impl Registry {
    /// The replay of the workspace log, with `default` and the flat first intent added.
    pub fn load(p: &Project) -> R<Registry> {
        let ws = events::replay_workspace(p)?;
        Registry::from_state(p, &ws)
    }

    /// The registry a workspace state gives, with `default` and the flat first intent added: what `load`
    /// gives over the state it replays, for a command's context that holds the state already.
    pub fn from_state(p: &Project, ws: &events::WorkspaceState) -> R<Registry> {
        // A reader cannot check the seals, so it takes the log as it reads.
        if (!ws.chain_ok || ws.head_error.is_some()) && !crate::reader::is_reader(p) {
            let why = ws
                .chain_error
                .clone()
                .or_else(|| ws.head_error.clone())
                .unwrap_or_default();
            return Err(events::damaged(events::Place::Workspace, &why));
        }
        let mut r = Registry::default();
        r.spaces
            .insert(DEFAULT_SPACE.to_string(), SpaceInfo::default());
        for (name, s) in &ws.spaces {
            r.spaces.entry(name.clone()).or_default().archived = s.archived;
        }
        if p.layout.flat_exists {
            r.intents.insert(
                (DEFAULT_SPACE.to_string(), FIRST_INTENT.to_string()),
                IntentInfo {
                    archived: false,
                    flat: true,
                },
            );
        }
        for ((space, intent), st) in &ws.intents {
            let e = r
                .intents
                .entry((space.clone(), intent.clone()))
                .or_default();
            e.archived = st.archived;
        }
        r.change_waits = ws.waiting.keys().cloned().collect();
        Ok(r)
    }

    pub fn intent(&self, space: &str, name: &str) -> Option<&IntentInfo> {
        self.intents.get(&(space.to_string(), name.to_string()))
    }

    /// The intents of a space, not archived first by name.
    pub fn of_space(&self, space: &str) -> Vec<(String, IntentInfo)> {
        self.intents
            .iter()
            .filter(|((s, _), _)| s == space)
            .map(|((_, i), v)| (i.clone(), v.clone()))
            .collect()
    }
}

/// What an intent's own log says about it.
#[derive(Clone, Debug)]
pub struct Derived {
    pub state: State,
    /// The kinds of what it waits for, from its own state.
    pub waits: Vec<String>,
}

/// Derive the state of the intent `space`/`name` from its log, its records and the lines without a seal.
pub fn derive(cx: &Cx, space: &str, name: &str) -> R<Derived> {
    derive_at_cx(&mut cx.of_intent(space, name)?)
}

/// The same for the intent in hand.
pub fn derive_at(q: &Project) -> R<Derived> {
    derive_at_cx(&mut Cx::uncached(q))
}

fn derive_at_cx(cx: &mut Cx) -> R<Derived> {
    if crate::hook::shape::of(cx.project()) == crate::hook::shape::Shape::Old {
        return Ok(Derived {
            state: State::Old,
            waits: Vec::new(),
        });
    }
    // One record that does not read must not take the whole list away. The log alone still says how far the intent is,
    // and which promises changed is then not known.
    let (mut g, unread) = match gather_any(cx, Want::default()) {
        Ok(g) => (g, false),
        Err(_) => (gather_log(cx)?, true),
    };
    let now = own::standing(cx, &mut g)?;
    let on_human = waiting(&now, Vec::new());
    let mut waits = Vec::new();
    if on_human.iter().any(|w| matches!(w, Wait::Gate(_))) {
        waits.push("gate".to_string());
    }
    if on_human.iter().any(|w| match w {
        Wait::Change(_) => !unread,
        Wait::Entry(_) => true,
        _ => false,
    }) {
        waits.push("list".to_string());
    }
    if unread {
        waits.push("records".to_string());
    }
    Ok(Derived {
        state: if now.finished {
            State::Complete
        } else if now.design_approved {
            State::Building
        } else {
            State::Design
        },
        waits,
    })
}

// ---- the words of the human ----

/// The log a decision's message lies in and its number, with its words.
#[derive(Clone, Debug)]
pub struct Said {
    pub log: String,
    pub seq: u64,
    pub text: String,
    /// The question the message answers, when it was picked in a question box.
    pub question: String,
    pub quote: String,
    /// The kind of decision the message was taken for and the thing it decides, as its mark holds
    /// them (D-52).
    pub decision: String,
    pub thing: String,
    /// The hash its mark holds: of the thing's listed content when the decision rests on one, else of the
    /// message's text.
    pub hash: String,
    /// The locks of the log the message lies in, held until the decision's event is written, so the check
    /// that no decision cites the message and the event that cites it are one step (D-50, D-52).
    pub hold: Hold,
}

/// The locks a decision holds from its judge to its last event, and no longer: the decision lets them go
/// with `Said::release` right after that event, so the rest of the command (its print) holds none, and a
/// hook message sent meanwhile is recorded within its wait. Dropped with the decision's words when no
/// release came (a refusal).
#[derive(Clone)]
pub struct Hold(std::rc::Rc<std::cell::RefCell<Option<guards::Decision>>>);

impl Hold {
    fn new(held: guards::Decision) -> Hold {
        Hold(std::rc::Rc::new(std::cell::RefCell::new(Some(held))))
    }
}

impl Said {
    /// Let the decision's locks go: the check that no decision cites the message and the event that
    /// cites it were one step, and the decision's last event is written (D-50, D-52).
    pub fn release(&self) {
        let held = self.hold.0.borrow_mut().take();
        drop(held);
    }
}

impl std::fmt::Debug for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hold")
    }
}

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
    // intent is (D-51).
    if ctx.session_id.is_some() {
        return Ok(None);
    }
    Ok(Some((ctx.space.clone(), ctx.intent.clone())))
}

/// The state of the log the session's messages lie in, with the messages that a decision or a move
/// already used marked. Returns the log's name too. A message that only a mark of `resend` took, and that
/// no decision of any log cites, is free again for that same decision: a resend completes it (D-52).
pub fn turns_of(
    cx: &Cx,
    place: &Option<(String, Option<String>)>,
    resend: Option<(&str, &str, &str)>,
) -> R<(String, events::State)> {
    let p = cx.project();
    let ws = cx.workspace_log()?;
    let Some((space, Some(intent))) = place else {
        return Ok(turns_in(p, &ws, resend));
    };
    let q = p.clone().with_intent(space, intent)?;
    let own = cx.at(&q).log()?;
    let st = events::replay_log_with(&own, &events::Words::of(&p.policy.human));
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
) -> (String, events::State) {
    let name = "workspace".to_string();
    let st = events::replay_log_with(ws, &events::Words::of(&p.policy.human));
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
/// marks come from the events of the workspace log and of the log itself (C-49: a command's context keeps
/// them as it folds).
pub fn mark_used_turns(
    mut st: events::State,
    name: &str,
    used: &BTreeSet<(String, u64)>,
    resend: Option<(&str, &str, &str)>,
) -> events::State {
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
pub(crate) fn taken_for(cx: &Cx, fits: &dyn Fn(&events::Turn) -> bool) -> Option<String> {
    let p = cx.project();
    let ws = cx.workspace_log().ok()?;
    let mut found: Option<(String, String)> = None;
    let mut look = |st: &events::State, lines: &[Value]| {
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
        if !crate::hook::shape::writable(&q) {
            continue;
        }
        if let Ok(log) = cx.at(&q).log() {
            let words = events::Words::of(&p.policy.human);
            look(&events::replay_log_with(&log, &words), &log.events);
        }
    }
    found.map(|(_, what)| what)
}

/// What the message `seq` of a log was taken for, as a sentence: from its mark, else from the line that counted.
fn use_of(st: &events::State, lines: &[Value], seq: u64) -> Option<String> {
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
            let acts = crate::flowcmd::events::acts_in(line);
            let acts: Vec<String> = acts.iter().map(crate::flowcmd::word::act_text).collect();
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
/// message a refusal left is free again only for the same content (D-52).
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
/// (the acceptance of a change of a space's files, D-52, D-65).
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
    let place = crate::oldrun::words_place(&p.root, session_place(p, ctx)?);
    let (decision, what) = mark_key(kind, space, intent);
    // The judge and the mark are one step under the lock of the log the message lies in, so no other
    // decision takes the same words between them (D-52).
    // The locks stay held until the decision's event is written, with the check that no decision cites
    // the message, so two resends of one decision never both complete (D-50, D-52).
    let hold = Hold::new(hold_log_of(cx, &place)?);
    require_logs(p, &place)?;
    let (log, st) = turns_of(cx, &place, Some((&decision, &what, content.unwrap_or(""))))?;
    let st = decisions::only_typed(p, &st, quote)?;
    let mut thing = Thing::new(&st, quote.trim(), space, intent);
    thing.decide = Decide::Approve;
    thing.about_space = about_space;
    thing.unarchive_ambiguous = ambiguous;
    thing.session = Some(ctx.session_id.clone().unwrap_or_default());
    thing.listed_seq = listed_seq;
    thing.intents_open = cx
        .registry_now()?
        .intents
        .values()
        .filter(|i| !i.archived)
        .count();
    tweak(&mut thing);
    let turn = decisions::judge(&thing, kind, quote)
        .map_err(|no| decisions::say_what_used_it(cx, &st, kind, quote, no))?;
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
fn refuse_another_named(cx: &mut Cx, turn: &crate::events::Turn, decided: &[&str]) -> R<()> {
    let says = |name: &str| decisions::holds_name(&turn.text, name);
    if !turn.picked || decided.iter().any(|d| says(d)) {
        return Ok(());
    }
    let reg = cx.registry_now()?;
    let mut names = reg
        .intents
        .keys()
        .flat_map(|(space, intent)| [intent, space]);
    if let Some(other) = names.find(|n| says(n) && decisions::holds_name(&turn.asked, n)) {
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

/// The log a message lies in, as the scope that appends to it and the project that holds it.
fn scope_and_project(p: &Project, log: &str) -> R<(events::Scope, Project)> {
    Ok(match log.split_once('/') {
        Some((space, intent)) => (
            events::Scope::Intent {
                space: space.to_string(),
                intent: intent.to_string(),
            },
            p.clone().with_intent(space, intent)?,
        ),
        None => (events::Scope::Workspace, p.clone()),
    })
}

/// Hold the locks of the log a place's messages lie in: the workspace lock, then the intent's log lock.
fn hold_log_of(cx: &mut Cx, place: &Option<(String, Option<String>)>) -> R<guards::Decision> {
    let own = match place {
        Some((space, Some(intent))) => Some(cx.project().clone().with_intent(space, intent)?),
        _ => None,
    };
    locks_of(cx, own.as_ref())
}

fn locks_of(cx: &mut Cx, own: Option<&Project>) -> R<guards::Decision> {
    guards::decision(
        cx,
        own,
        &crate::strings::t("lock.step.write_workspace_log", &[]),
        &crate::strings::t("lock.step.write_run_log", &[]),
    )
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

/// Mark the message a decision of the registry, a tie or a move used, in the log the message lies in, before
/// the decision itself is written (D-52). The mark holds the kind of decision, the thing and the hash of
/// the message. The replay of that log reads it, so no other decision in that log can take the same
/// words. The check and the write are one step under the log's lock: words another decision used are
/// refused, and the same decision's own mark is found and kept, so a resend after a refusal completes
/// the decision and one message holds one mark.
pub fn mark_used(
    p: &Project,
    log: &str,
    seq: u64,
    decision: &str,
    thing: &str,
    content: &str,
) -> R<()> {
    mark_used_cx(&mut Cx::uncached(p), log, seq, decision, thing, content)
}

/// The same for a command that has its context.
pub fn mark_used_cx(
    cx: &mut Cx,
    log: &str,
    seq: u64,
    decision: &str,
    thing: &str,
    content: &str,
) -> R<()> {
    let p = &cx.project().clone();
    let (scope, q) = scope_and_project(p, log)?;
    let of_intent = matches!(scope, events::Scope::Intent { .. });
    let _held = locks_of(cx, of_intent.then_some(&q))?;
    let l = match of_intent {
        true => cx.at(&q).log()?,
        false => cx.workspace_log()?,
    };
    let words = events::Words::of(&p.policy.human);
    let st = events::replay_log_with(&l, &words);
    // A message the log does not hold has no hash; the mark is written as it was before.
    let turn = st.turns.iter().find(|t| t.seq == seq);
    let hash = if !content.is_empty() {
        content.to_string()
    } else {
        turn.map(|t| crate::util::sha256_hex(t.text.as_bytes()))
            .unwrap_or_default()
    };
    if turn.is_some_and(|t| t.used) {
        let mine = (decision.to_string(), thing.to_string(), hash);
        if st.marked_first.get(&seq) == Some(&mine) {
            return Ok(());
        }
        return Err(from_key("decisions.quote_used", &[]));
    }
    events::append_to(
        p,
        &scope,
        events::Event::new(
            "message.used",
            json!({"turn": seq, "decision": decision, "thing": thing, "hash": hash}),
        ),
    )?;
    Ok(())
}

/// The words of a tie or a move of the session to an intent or a space, judged by the one judge as a
/// switch (H-30): a message of the same session, or with no session id for a command with none, in the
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
    // Held to the decision's event, as a decision of the registry holds them (D-50, D-52).
    let lies = crate::oldrun::words_place(&p.root, place.clone());
    let hold = Hold::new(hold_log_of(cx, &lies)?);
    require_logs(p, &lies)?;
    let (log, st) = turns_of(cx, &lies, Some((&decision, &what, "")))?;
    let st = decisions::only_typed(p, &st, quote)?;
    let from = place
        .as_ref()
        .and_then(|(_, i)| i.clone())
        .unwrap_or_default();
    let mut thing = Thing::new(&st, &target.name, &ctx.space, Some(from.as_str()));
    thing.session = Some(ctx.session_id.clone().unwrap_or_default());
    thing.read_as = vec![target.clone()];
    // A tie of a session with no intent to an intent answers the notice (D-51); a move to a space is
    // not held by it, and neither is the move of a session already tied to an intent.
    thing.answer_needed = !target.space && from.is_empty();
    let turn = decisions::judge(&thing, Kind::Switch, quote)
        .map_err(|no| decisions::say_what_used_it(cx, &st, Kind::Switch, quote, no))?;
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

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(x), Some(y)) = (a.as_object_mut(), b.as_object()) {
        for (k, v) in y {
            x.insert(k.clone(), v.clone());
        }
    }
    a
}

/// The commit each repository's main branch stands at, as today's git layer reads it.
fn main_commits(p: &Project) -> Value {
    let mut m = serde_json::Map::new();
    for r in &p.repos {
        if let Ok(o) = crate::gitx::run(&r.path, &["rev-parse", &r.branch], &[]) {
            if o.ok && !o.stdout.is_empty() {
                m.insert(r.name.clone(), json!(o.stdout));
            }
        }
    }
    Value::Object(m)
}

/// The idea template of a space, when it has one.
pub fn idea_template(p: &Project, space: &str) -> Option<String> {
    let mut l = p.layout.clone();
    l.space = space.to_string();
    std::fs::read_to_string(l.space_git().join("templates/idea.md")).ok()
}

/// What a creation did.
#[derive(Clone, Debug)]
pub struct Created {
    pub space: String,
    pub name: String,
    pub said: Said,
    pub wrote_idea: bool,
    /// The intents whose work is not in the new one: (space, name, state word).
    pub not_included: Vec<(String, String, String)>,
}

/// Create an intent on the human's quoted words. The head is written with a count of zero under the
/// locks of the event that creates it, and the idea file once from the space's template (R-2, TH-9).
pub fn create(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    space: &str,
    name: &str,
    quote: &str,
    make_current: bool,
) -> R<Created> {
    let p = &cx.project().clone();
    layout::check_space(space)?;
    layout::check_intent(space, name)?;
    let reg = cx.registry_now()?.clone();
    match reg.spaces.get(space) {
        None => return Err(from_key("cli.intents.no_such_space", &[("space", space)])),
        Some(s) if s.archived => {
            return Err(from_key("cli.intents.space_archived", &[("space", space)]))
        }
        _ => {}
    }
    let taken = |reg: &Registry| reg.intent(space, name).is_some();
    if taken(&reg) {
        return Err(from_key(
            "cli.intents.name_taken",
            &[("space", space), ("name", name)],
        ));
    }
    let said = decide(
        cx,
        ctx,
        Kind::Create,
        quote,
        space,
        Some(name),
        false,
        false,
    )?;
    let q = p.clone().with_intent(space, name)?;
    let mut held = guards::workspace(cx, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    let cx = held.cx();
    // Another command may have taken the name while the words were judged.
    if taken(cx.registry()?) {
        return Err(from_key(
            "cli.intents.name_taken",
            &[("space", space), ("name", name)],
        ));
    }
    // The others, read before the new one exists.
    let mut not_included = Vec::new();
    for ((s, i), info) in &reg.intents {
        if info.archived {
            continue;
        }
        if let Ok(d) = derive(cx, s, i) {
            if d.state == State::Building {
                not_included.push((s.clone(), i.clone(), d.state.word().to_string()));
            }
        }
    }
    for d in ["records", "receipts", "evidence", "log"] {
        std::fs::create_dir_all(q.layout.intent_git().join(d))?;
    }
    events::create_head(&q)?;
    let mut wrote_idea = false;
    if let Some(t) = idea_template(p, space) {
        let f = q.layout.idea_file();
        if !f.exists() {
            crate::util::atomic_write(&f, t.as_bytes())?;
            wrote_idea = true;
        }
    }
    let created = events::append_to(
        p,
        &events::Scope::Workspace,
        events::Event::new(
            "intent.created",
            merge(
                said_fields(&said),
                json!({"space": space, "intent": name, "main": main_commits(p)}),
            ),
        ),
    )?;
    // Every creation makes its intent the workspace's current one, with one event that rests on the
    // creation's own; the flag leaves the current intent as it was and writes none (D-51, D-69).
    if make_current {
        crate::session::current::set_cx(
            cx,
            Some((space, name)),
            crate::session::current::Source::Event(
                "intent.created",
                created["seq"].as_u64().unwrap_or(0),
            ),
        )?;
    }
    // The new intent has its section, and its own folders are known to the guard (D-53).
    let _ = crate::guardtable::write(cx);
    drop(held);
    Ok(Created {
        space: space.to_string(),
        name: name.to_string(),
        said,
        wrote_idea,
        not_included,
    })
}

/// Archive an intent on the human's quoted words: it closes, its role tokens and the session files
/// tied to it go, nothing else is touched (R-7, TH-7).
pub fn archive(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    space: &str,
    name: &str,
    quote: &str,
    cleared: &mut bool,
) -> R<Said> {
    let p = &cx.project().clone();
    let reg = cx.registry_now()?.clone();
    let Some(info) = reg.intent(space, name) else {
        return Err(from_key(
            "cli.intents.unknown",
            &[("space", space), ("name", name)],
        ));
    };
    if info.archived {
        return Err(from_key(
            "cli.intents.already_archived",
            &[("space", space), ("name", name)],
        ));
    }
    let said = decide(
        cx,
        ctx,
        Kind::Archive,
        quote,
        space,
        Some(name),
        false,
        false,
    )?;
    {
        let mut held =
            guards::workspace(cx, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
        let cx = held.cx();
        let q = p.clone().with_intent(space, name)?;
        let lines = events::read_head(&q).map_or(0, |h| h.count);
        let archived = events::append_to(
            p,
            &events::Scope::Workspace,
            events::Event::new(
                "intent.archived",
                merge(
                    said_fields(&said),
                    json!({"space": space, "intent": name, (events::INTENT_LINES): lines}),
                ),
            ),
        )?;
        // Archiving the current intent leaves none current and picks no other (D-51).
        if crate::session::current::read_in(&p.state_dir())
            .is_some_and(|(s, i)| s == space && i == name)
        {
            crate::session::current::set_cx(
                cx,
                None,
                crate::session::current::Source::Event(
                    "intent.archived",
                    archived["seq"].as_u64().unwrap_or(0),
                ),
            )?;
            *cleared = true;
        }
        said.release();
        // An engine of before kept the text of tokens in this file.
        if q.tokens_path().exists() {
            let _ = crate::util::atomic_write(&q.tokens_path(), b"{}");
        }
        drop_sessions_of(p, space, name);
        crate::around::duties::drop_quick(p, space, name);
        // The section of an archived intent is dropped, so its working copies are closed (D-53).
        let _ = crate::guardtable::write(cx);
    }
    Ok(said)
}

/// Remove the session files tied to an intent (TH-7).
fn drop_sessions_of(p: &Project, space: &str, name: &str) {
    let dir = p.state_dir().join("sessions");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    for e in rd.flatten() {
        let Ok(t) = std::fs::read_to_string(e.path()) else {
            continue;
        };
        if let Ok(f) = serde_json::from_str::<files::SessionFile>(&t) {
            if f.space.as_deref() == Some(space) && f.intent.as_deref() == Some(name) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Where an intent of that name lies archived: the spaces.
pub fn archived_spaces_of(reg: &Registry, name: &str) -> Vec<String> {
    reg.intents
        .iter()
        .filter(|((_, i), v)| i == name && v.archived)
        .map(|((s, _), _)| s.clone())
        .collect()
}

/// Unarchive an intent on the human's quoted words. The space is named by the flag, or is the only
/// space where an archived intent of that name lies. Returns the space the intent is in.
pub fn unarchive(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    space: Option<&str>,
    name: &str,
    quote: &str,
) -> R<(String, Said)> {
    let p = &cx.project().clone();
    let reg = cx.registry_now()?.clone();
    let lies = archived_spaces_of(&reg, name);
    let space = match space {
        Some(s) => s.to_string(),
        None => match lies.len() {
            0 => {
                return Err(from_key("cli.intents.not_archived", &[("name", name)]));
            }
            1 => lies[0].clone(),
            _ => {
                return Err(from_key(
                    "cli.refusal.unarchive_names_space",
                    &[("name", name), ("spaces", &lies.join(", "))],
                ))
            }
        },
    };
    match reg.intent(&space, name) {
        None => {
            return Err(from_key(
                "cli.intents.unknown",
                &[("space", &space), ("name", name)],
            ))
        }
        Some(i) if !i.archived => {
            return Err(from_key("cli.intents.not_archived", &[("name", name)]))
        }
        _ => {}
    }
    if reg.spaces.get(&space).is_some_and(|s| s.archived) {
        return Err(from_key("cli.intents.space_archived", &[("space", &space)]));
    }
    let said = decide(
        cx,
        ctx,
        Kind::Unarchive,
        quote,
        &space,
        Some(name),
        false,
        lies.len() > 1,
    )?;
    let mut held = guards::workspace(cx, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    let cx = held.cx();
    events::append_to(
        p,
        &events::Scope::Workspace,
        events::Event::new(
            "intent.unarchived",
            merge(said_fields(&said), json!({"space": space, "intent": name})),
        ),
    )?;
    let _ = crate::guardtable::write(cx);
    Ok((space, said))
}

/// Move the session to an intent or a space of the registry on the human's words, through the
/// session's own call: every tie takes words (D-51).
pub fn move_session(
    p: &Project,
    ctx: &crate::session::Ctx,
    space: &str,
    intent: Option<&str>,
    said: &Said,
) -> R<()> {
    move_session_cx(&mut Cx::uncached(p), ctx, space, intent, said)
}

/// The same for a command that has its context.
pub fn move_session_cx(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    space: &str,
    intent: Option<&str>,
    said: &Said,
) -> R<()> {
    let Some(id) = ctx.session_id.as_deref() else {
        said.release();
        return Ok(());
    };
    let to = files::Place {
        space: space.to_string(),
        intent: intent.map(str::to_string),
    };
    files::switch_with_cx(
        cx,
        id,
        &to,
        Some(Words {
            log: said.log.clone(),
            number: said.seq,
        }),
        Some((
            said.decision.as_str(),
            said.thing.as_str(),
            said.hash.as_str(),
        )),
    )?;
    // The move is the decision's last event.
    said.release();
    Ok(())
}

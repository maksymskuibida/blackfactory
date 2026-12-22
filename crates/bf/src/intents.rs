//! The registry of spaces and intents (component: the registry, C-2): which spaces and intents exist,
//! the state of each, and the creating, archiving and unarchiving of an intent. The registry is the
//! replay of the workspace log, with the space `default` and the flat first intent of an old project
//! present with no event (R-9). The inside of an intent stays with the parts that own it.

use crate::decisions::{self, Decide, Kind, Named, Thing};
use crate::events::{self, Place};
use crate::refusal::{from_key, R};
use crate::session::files::{self, Words};
use crate::store::layout::{self, DEFAULT_SPACE, FIRST_INTENT};
use crate::store::Project;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The state of an intent, derived from its own log and plan (D-18).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Design,
    Building,
    Complete,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            State::Design => "design",
            State::Building => "building",
            State::Complete => "complete",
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
        if !ws.chain_ok || ws.head_error.is_some() {
            let why = ws
                .chain_error
                .clone()
                .or_else(|| ws.head_error.clone())
                .unwrap_or_default();
            return Err(from_key("cli.intents.log_broken", &[("why", &why)]));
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

/// What an intent's own log and plan say about it.
#[derive(Clone, Debug)]
pub struct Derived {
    pub state: State,
    pub merged: bool,
    /// The kinds of what it waits for, from its own state.
    pub waits: Vec<String>,
    /// The entries of what it waits for that its state alone gives, as data (C-10).
    pub entries: Vec<Value>,
    /// What the intent has spent, from its log.
    pub cost: f64,
    /// How many reports of work carried no cost (D-58).
    pub unknown: u64,
}

fn number_of(id: &str) -> u64 {
    id.rsplit('-')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Derive the state of the intent `space`/`name` from its log and its plan (R-3, D-18).
pub fn derive(p: &Project, space: &str, name: &str) -> R<Derived> {
    let q = p.clone().with_intent(space, name)?;
    let st = events::replay(&q)?;
    derive_from(&q, &st)
}

/// The file name of a checkpoint record: the only records the state of an intent reads.
pub fn is_checkpoint_file(name: &str) -> bool {
    name.starts_with("K-") && name.ends_with(".toml")
}

/// The ids of the plan's checkpoints, read from the checkpoint files alone (no other record is
/// opened), so the state costs the same however many records the plan holds.
fn checkpoint_ids(q: &Project) -> Vec<String> {
    let mut ids = Vec::new();
    if let Ok(rd) = std::fs::read_dir(q.records_dir()) {
        for e in rd.flatten() {
            if !is_checkpoint_file(&e.file_name().to_string_lossy()) {
                continue;
            }
            let v = std::fs::read_to_string(e.path())
                .ok()
                .and_then(|t| toml::from_str::<Value>(&t).ok());
            if let Some(v) = v.filter(|v| crate::store::s(v, "kind") == "checkpoint") {
                ids.push(crate::store::s(&v, "id").to_string());
            }
        }
    }
    ids
}

/// The same, from a state already replayed. `q` is the project with the intent in hand.
pub fn derive_from(q: &Project, st: &events::State) -> R<Derived> {
    let mut waits: Vec<String> = Vec::new();
    if st.gates.iter().any(|g| g.status == "open") {
        waits.push("gate".into());
    }
    if st.sync_open.is_some() {
        waits.push("merge".into());
    }
    let entries: Vec<Value> = crate::waits::state_entries(q.space(), q.intent(), st)
        .iter()
        .map(|e| e.to_json())
        .collect();
    if !st.gate_passed("plan", None) {
        return Ok(Derived {
            state: State::Design,
            merged: false,
            waits,
            entries,
            cost: st.cost,
            unknown: st.unknown_costs,
        });
    }
    let ids = checkpoint_ids(q);
    let all_closed = !ids.is_empty() && ids.iter().all(|k| st.closed.contains_key(k));
    let complete = all_closed && st.active_run().is_none();
    let last = ids.iter().max_by_key(|k| number_of(k));
    let merged = complete
        && last
            .and_then(|k| st.closed.get(k))
            .is_some_and(|c| c.merged);
    Ok(Derived {
        state: if complete {
            State::Complete
        } else {
            State::Building
        },
        merged,
        waits,
        entries,
        cost: st.cost,
        unknown: st.unknown_costs,
    })
}

// ---- the words of the human ----

/// The log a decision's message lies in and its number, with its words.
#[derive(Clone, Debug)]
pub struct Said {
    pub log: String,
    pub seq: u64,
    pub text: String,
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
pub struct Hold(std::rc::Rc<std::cell::RefCell<Option<Held>>>);

impl Hold {
    fn new(held: Held) -> Hold {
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
    p: &Project,
    place: &Option<(String, Option<String>)>,
    resend: Option<(&str, &str, &str)>,
) -> R<(String, events::State)> {
    let ws = events::load_workspace_log(p)?;
    let words = events::Words {
        approve: p.policy.human.approval_words.clone(),
        refuse: p.policy.human.refusal_words.clone(),
    };
    let (name, st, own) = match place {
        Some((space, Some(intent))) => {
            let q = p.clone().with_intent(space, intent)?;
            let log = events::load_log(&q)?;
            let st = events::replay_log_with(&log, &words);
            (format!("{space}/{intent}"), st, log.events)
        }
        _ => {
            let st = events::replay_log_with(&ws, &words);
            ("workspace".to_string(), st, Vec::new())
        }
    };
    let mut used: BTreeSet<(String, u64)> = BTreeSet::new();
    for ev in ws.events.iter().chain(own.iter()) {
        if let Some(u) = used_mark(ev) {
            used.insert(u);
        }
    }
    Ok((name.clone(), mark_used_turns(st, &name, &used, resend)))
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

/// Judge the quoted words of a creation, an archiving or an unarchiving through the one judge.
#[allow(clippy::too_many_arguments)]
pub fn decide(
    p: &Project,
    ctx: &crate::session::Ctx,
    kind: Kind,
    quote: &str,
    space: &str,
    intent: Option<&str>,
    about_space: bool,
    ambiguous: bool,
) -> R<Said> {
    decide_on(
        p,
        ctx,
        kind,
        quote,
        space,
        intent,
        about_space,
        ambiguous,
        None,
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
        p,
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

/// What a decision on proposed rules or on the retiring of rules tells the judge: the ids the command
/// decides, every other id of the space, the things of the workspace that wait and whether the command
/// decides all of them, in how many spaces they wait, and the log position of the newest event that
/// listed one of the ids (R-26, D-67, TH-2).
#[derive(Clone, Debug, Default)]
pub struct RulesFacts {
    pub read_as: Vec<Named>,
    pub others: Vec<Named>,
    pub waiting: Vec<String>,
    pub decides_all: bool,
    pub waiting_spaces: usize,
    pub listed_count: u64,
}

/// The words that decide proposed rules or retire rules of a space, judged with what the command knows.
pub fn decide_rules(
    p: &Project,
    ctx: &crate::session::Ctx,
    quote: &str,
    space: &str,
    facts: &RulesFacts,
) -> R<Said> {
    decide_with(
        p,
        ctx,
        Kind::Rules,
        quote,
        space,
        None,
        false,
        false,
        None,
        0,
        &|t: &mut Thing| {
            t.read_as = facts.read_as.clone();
            t.others = facts.others.clone();
            t.waiting = facts.waiting.clone();
            t.decides_all = facts.decides_all;
            t.waiting_spaces = facts.waiting_spaces;
            t.listed_count = facts.listed_count;
        },
    )
}

/// The same, for a thing the engine listed in the workspace log at event `listed_seq`: only a message
/// recorded after that event decides it, and the message must be of the session that runs the command
/// (the acceptance of a change of a space's files, D-52, D-65).
#[allow(clippy::too_many_arguments)]
pub fn decide_listed(
    p: &Project,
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
        p,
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
    p: &Project,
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
    let place = session_place(p, ctx)?;
    let (decision, what) = mark_key(kind, space, intent);
    // The judge and the mark are one step under the lock of the log the message lies in, so no other
    // decision takes the same words between them (D-52).
    // The locks stay held until the decision's event is written, with the check that no decision cites
    // the message, so two resends of one decision never both complete (D-50, D-52).
    let hold = Hold::new(hold_log_of(p, &place)?);
    let (log, st) = turns_of(p, &place, Some((&decision, &what, content.unwrap_or(""))))?;
    let mut thing = Thing::new(&st, quote.trim(), space, intent);
    thing.decide = Decide::Approve;
    thing.about_space = about_space;
    thing.unarchive_ambiguous = ambiguous;
    thing.session = Some(ctx.session_id.clone().unwrap_or_default());
    thing.listed_seq = listed_seq;
    thing.intents_open = Registry::load(p)?
        .intents
        .values()
        .filter(|i| !i.archived)
        .count();
    tweak(&mut thing);
    let turn = decisions::judge(&thing, kind, quote)?;
    let hash = content
        .map(str::to_string)
        .unwrap_or_else(|| crate::util::sha256_hex(turn.text.as_bytes()));
    mark_used(p, &log, turn.seq, &decision, &what, &hash)?;
    Ok(Said {
        log,
        seq: turn.seq,
        text: turn.text,
        quote: quote.trim().to_string(),
        decision,
        thing: what,
        hash,
        hold,
    })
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

type Held = (crate::lock::EngineLock, Option<crate::lock::EngineLock>);

/// Hold the locks of the log a place's messages lie in: the workspace lock, then the intent's log lock.
fn hold_log_of(p: &Project, place: &Option<(String, Option<String>)>) -> R<Held> {
    let ws = crate::lock::workspace(p, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    let own = match place {
        Some((space, Some(intent))) => {
            let q = p.clone().with_intent(space, intent)?;
            Some(crate::lock::intent_log(
                &q,
                &crate::strings::t("lock.step.write_run_log", &[]),
            )?)
        }
        _ => None,
    };
    Ok((ws, own))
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
    let (scope, q) = scope_and_project(p, log)?;
    let _ws = crate::lock::workspace(p, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    let _own = match scope {
        events::Scope::Intent { .. } => Some(crate::lock::intent_log(
            &q,
            &crate::strings::t("lock.step.write_run_log", &[]),
        )?),
        events::Scope::Workspace => None,
    };
    let l = match scope {
        events::Scope::Intent { .. } => events::load_log(&q)?,
        events::Scope::Workspace => events::load_workspace_log(p)?,
    };
    let words = events::Words {
        approve: p.policy.human.approval_words.clone(),
        refuse: p.policy.human.refusal_words.clone(),
    };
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
    let place = session_place(p, ctx)?;
    let (decision, what) = ("switch".to_string(), switch_thing(target, in_space));
    // Held to the decision's event, as a decision of the registry holds them (D-50, D-52).
    let hold = Hold::new(hold_log_of(p, &place)?);
    let (log, st) = turns_of(p, &place, Some((&decision, &what, "")))?;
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
    let turn = decisions::judge(&thing, Kind::Switch, quote)?;
    Ok(Said {
        log,
        seq: turn.seq,
        hash: crate::util::sha256_hex(turn.text.as_bytes()),
        text: turn.text,
        quote: quote.trim().to_string(),
        decision,
        thing: what,
        hold,
    })
}

/// The fields every decision event of the registry holds: the message it rests on, the quote and the
/// whole message.
pub fn said_fields(said: &Said) -> Value {
    json!({"log": said.log, "turn": said.seq, "quote": said.quote, "message": said.text})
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
    p: &Project,
    ctx: &crate::session::Ctx,
    space: &str,
    name: &str,
    quote: &str,
    make_current: bool,
) -> R<Created> {
    layout::check_space(space)?;
    layout::check_intent(space, name)?;
    let reg = Registry::load(p)?;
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
    let said = decide(p, ctx, Kind::Create, quote, space, Some(name), false, false)?;
    let q = p.clone().with_intent(space, name)?;
    let lock = crate::lock::workspace(p, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    // Another command may have taken the name while the words were judged.
    if taken(&Registry::load(p)?) {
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
        if let Ok(d) = derive(p, s, i) {
            if d.state != State::Design && !d.merged {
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
    // The check settings of the space's default, kept in the intent's own log (R-18).
    crate::policy::space::give_checks_default(p, space, name)?;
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
        crate::session::current::set(
            p,
            Some((space, name)),
            crate::session::current::Source::Event(
                "intent.created",
                created["seq"].as_u64().unwrap_or(0),
            ),
        )?;
    }
    // The new intent has its section, and its own folders are known to the guard (D-53).
    let _ = p.write_guard();
    drop(lock);
    Ok(Created {
        space: space.to_string(),
        name: name.to_string(),
        said,
        wrote_idea,
        not_included,
    })
}

/// The refusals that keep an intent from being archived: each unit between its start and its landing,
/// and a checkpoint fix, a sync or a wave check at work.
pub fn busy_parts(p: &Project, space: &str, name: &str) -> R<Vec<String>> {
    let q = p.clone().with_intent(space, name)?;
    let st = events::replay(&q)?;
    Ok(busy_from(&st))
}

/// The same, from a state already replayed.
pub fn busy_from(st: &events::State) -> Vec<String> {
    let mut out = Vec::new();
    for (id, u) in &st.units {
        if !matches!(u.state.as_str(), "landed" | "parked" | "") {
            out.push(crate::strings::t(
                "cli.intents.busy_part.unit",
                &[("id", id)],
            ));
        }
    }
    if let Some(f) = &st.ck_fix {
        out.push(crate::strings::t(
            "cli.intents.busy_part.fix",
            &[("id", &f.checkpoint)],
        ));
    }
    if let Some(s) = &st.sync_open {
        out.push(crate::strings::t(
            "cli.intents.busy_part.sync",
            &[("id", &s.checkpoint)],
        ));
    }
    for w in st.wave_runs.values() {
        if w.state == "running" {
            out.push(crate::strings::t(
                "cli.intents.busy_part.wave",
                &[("id", &w.checkpoint), ("wave", &w.wave.to_string())],
            ));
        }
    }
    out
}

/// Archive an intent on the human's quoted words: it closes, its role tokens and the session files
/// tied to it go, nothing else is touched (R-7, TH-7).
pub fn archive(
    p: &Project,
    ctx: &crate::session::Ctx,
    space: &str,
    name: &str,
    quote: &str,
    cleared: &mut bool,
) -> R<Said> {
    let reg = Registry::load(p)?;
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
        p,
        ctx,
        Kind::Archive,
        quote,
        space,
        Some(name),
        false,
        false,
    )?;
    {
        let _lock =
            crate::lock::workspace(p, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
        // The quiet point is judged under the lock of the event that archives.
        let busy = busy_parts(p, space, name)?;
        if !busy.is_empty() {
            return Err(from_key(
                "cli.intents.busy",
                &[("name", name), ("parts", &busy.join("; "))],
            ));
        }
        let archived = events::append_to(
            p,
            &events::Scope::Workspace,
            events::Event::new(
                "intent.archived",
                merge(said_fields(&said), json!({"space": space, "intent": name})),
            ),
        )?;
        // Archiving the current intent leaves none current and picks no other (D-51).
        if crate::session::current::read_in(&p.state_dir())
            .is_some_and(|(s, i)| s == space && i == name)
        {
            crate::session::current::set(
                p,
                None,
                crate::session::current::Source::Event(
                    "intent.archived",
                    archived["seq"].as_u64().unwrap_or(0),
                ),
            )?;
            *cleared = true;
        }
        said.release();
        let q = p.clone().with_intent(space, name)?;
        let _ = crate::util::atomic_write(&q.tokens_path(), b"{}");
        drop_sessions_of(p, space, name);
        // The section of an archived intent is dropped, so its working copies are closed (D-53).
        let _ = p.write_guard();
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
    p: &Project,
    ctx: &crate::session::Ctx,
    space: Option<&str>,
    name: &str,
    quote: &str,
) -> R<(String, Said)> {
    let reg = Registry::load(p)?;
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
        p,
        ctx,
        Kind::Unarchive,
        quote,
        &space,
        Some(name),
        false,
        lies.len() > 1,
    )?;
    let _lock =
        crate::lock::workspace(p, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    events::append_to(
        p,
        &events::Scope::Workspace,
        events::Event::new(
            "intent.unarchived",
            merge(said_fields(&said), json!({"space": space, "intent": name})),
        ),
    )?;
    let _ = p.write_guard();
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
    let Some(id) = ctx.session_id.as_deref() else {
        said.release();
        return Ok(());
    };
    let to = files::Place {
        space: space.to_string(),
        intent: intent.map(str::to_string),
    };
    files::switch_with(
        p,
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

/// The place of a log in the head module's terms, for a caller that appends.
pub fn workspace_place() -> Place {
    Place::Workspace
}

//! A tie of a session on words that do not name the intent. The human types no name: the session says which intent they mean,
//! and the engine takes it only where nothing speaks against it, and shows the human what it took.
//!
//! Such a tie approves nothing, archives nothing and leaves the message free. A yes in the same message counts only when the
//! message itself names the intent or a gate that waits there (`speaks`). It is made only by the main session, or by one under another
//! in which the human typed, which the caller of this module has checked. A move away from an intent takes its name or a pick, but for one: a tie of this kind that
//! was a mistake is moved once on words without a name, while nothing was decided in that intent.

use crate::context::ties::{self, Guess};
use crate::context::used::{hold_log_of, Hold, Said};
use crate::decisions::message::{session_place, switch_thing, turns_of};
use crate::decisions::{holds_space, only_questions, only_typed, only_typed_or_pressed, Named};
use crate::events;
use crate::refusal::{from_key, Fail, R};
use crate::session::files::{self, Place};
use crate::session::notice::{about, short};
use crate::session::Ctx;
use crate::standing::left_behind;
use crate::standing::summary::{self, State};
use crate::state::fold::{Turn, BY_MEANING, CARRIED_FROM};
use crate::state::said_when::{came_at, second_of};
use crate::statecache::Cx;
use crate::strings::t;
use crate::words::host::recorded_text_is_host;
use crate::words::meaning::{why_unsure, Choice, Unsure, Work};
use crate::words::names::{holds_name, names_intent, says_to_use, Instruction, Naming};
use serde_json::{json, Value};

/// How many intents a refusal lists.
const LISTED: usize = 12;

/// An intent with what it is about, in the words that started it.
#[derive(Clone, Debug)]
pub struct Known {
    pub space: String,
    pub name: String,
    pub about: String,
    pub is_unfinished: bool,
    /// Its log says that it is finished, and it is not archived.
    is_complete: bool,
}

impl Known {
    fn work(&self) -> Work<'_> {
        Work {
            name: &self.name,
            about: &self.about,
        }
    }

    /// As a choice in a question box: the name, with its space where another one has the name, and what it is about.
    fn choice(&self, with_space: bool) -> String {
        let of = [("name", self.name.as_str()), ("space", &self.space)];
        let name = match with_space {
            true => t("cli.refusal.which_intent.in_space", &of),
            false => self.name.clone(),
        };
        with_about(&name, &self.about)
    }
}

/// A name with what it is about, short enough for one line.
fn with_about(name: &str, about: &str) -> String {
    let line = short(about);
    match line.is_empty() {
        true => name.to_string(),
        false => format!("{name}: {line}"),
    }
}

/// Every intent that is not archived, and the archived ones as finished.
pub fn known(cx: &mut Cx) -> R<Vec<Known>> {
    let reg = cx.registry_now()?.clone();
    let lines = cx.workspace_lines()?;
    let all = reg.intents.iter().map(|((space, name), info)| {
        // One whose state does not read counts as unfinished: then the human is asked rather than passed over.
        let state = (!info.archived).then(|| summary::of(cx, space, name).map(|s| s.state()));
        let is_over = |s: State| matches!(s, State::Complete | State::Old);
        Known {
            space: space.clone(),
            name: name.clone(),
            about: about(&lines, space, name),
            is_complete: matches!(state, Some(Ok(State::Complete))),
            is_unfinished: state.is_some_and(|s| !s.is_ok_and(is_over)),
        }
    });
    Ok(all.collect())
}

/// What a tie of this kind rests on.
pub struct Tie {
    pub said: Said,
    /// It corrects one.
    pub corrects: bool,
    pub about: String,
}

/// The tie that these words allow without the name. None where only the name counts, so that the refusal of the name stands;
/// an error where the words speak against the choice. `as_of` says how old the list of intents is.
pub fn judge(
    cx: &mut Cx,
    ctx: &Ctx,
    (space, name): (&str, &str),
    quote: &str,
    as_of: &str,
) -> R<Option<Tie>> {
    let p = &cx.project().clone();
    let (Some(id), q) = (ctx.session_id.as_deref(), quote.trim()) else {
        return Ok(None);
    };
    let place = session_place(p, ctx)?;
    let from = place.as_ref().and_then(|(_, i)| i.clone());
    let corrects = from.is_some();
    let file = files::read(p, id)?.unwrap_or_default();
    let is_elsewhere = place.as_ref().is_some_and(|(s, _)| s != space);
    // A session of a space stays in it, and a tie to an intent holds, unless it was a guess that was not moved yet.
    if q.is_empty()
        || (!corrects && is_elsewhere)
        || (corrects && !(file.by_meaning && !file.moved_by_meaning))
    {
        return Ok(None);
    }
    let lies = crate::project::runs::words_place(&p.root, place.clone());
    let hold = Hold::new(hold_log_of(cx, &lies)?);
    events::require_writable(p, events::Place::Workspace)?;
    let (log, all) = turns_of(cx, &lies, None)?;
    let st = only_typed(p, &all, quote)?;
    let is_it = |x: &&Turn| {
        let is_own = x.session == id && x.intent == from.as_deref().unwrap_or("");
        let is_typed = !x.picked && !x.by_done() && !x.is_press();
        // The words that made the tie do not correct it.
        let is_new = !corrects || (x.by_meaning && !x.carried);
        is_own && is_typed && is_new && !x.used && !x.unsealed && x.text.contains(q)
    };
    let Some(turn) = st.turns.iter().rev().find(is_it).cloned() else {
        return Ok(None);
    };
    // The same message delivered twice is one, and a text of the harness is none.
    let is_said =
        |x: &&Turn| x.session == id && !recorded_text_is_host(&x.text) && x.text != turn.text;
    let last = all.turns.iter().rev().find(is_said).map(|x| x.seq);
    let newest = last.map(|n| n.max(turn.seq));
    let has_decided = |x: &Turn| x.session == id && x.used && (x.by_meaning || x.carried);
    if only_questions(&turn.text) || (corrects && all.turns.iter().any(has_decided)) {
        return Ok(None);
    }
    let all = known(cx)?;
    let is_chosen = |k: &&Known| k.name == name && k.space == space;
    let is_left = |k: &&Known| {
        let left = place.as_ref();
        corrects && left.is_some_and(|(s, i)| *s == k.space && i.as_deref() == Some(&k.name))
    };
    let Some(chosen) = all.iter().find(is_chosen).filter(|k| !is_left(k)) else {
        return Ok(None);
    };
    let left = all.iter().find(is_left);
    // A name alone does not tell apart two intents of two spaces.
    let has_twin = all
        .iter()
        .any(|k| k.name == name && k.space != space && k.is_unfinished);
    let is_twin_unclear = has_twin && !holds_space(&turn.text, space);
    let others: Vec<&Known> = all
        .iter()
        .filter(|k| k.is_unfinished && !is_chosen(k) && !is_left(k) && k.name != name)
        .collect();
    let works: Vec<Work> = others.iter().map(|k| k.work()).collect();
    let over = all.iter().filter(|k| !k.is_unfinished && !is_chosen(k));
    let over: Vec<&str> = over.map(|k| k.name.as_str()).collect();
    let choice = Choice {
        chosen: chosen.work(),
        others: &works,
        over: &over,
        leaves: left.map(Known::work),
        approvals: &p.policy.human.approval_words,
    };
    // Nobody is told that it is finished while it left worktrees behind, and it can be taken up to settle them. Beside
    // another intent it counts as over, so that it makes no message unclear.
    let is_over = !chosen.is_unfinished
        && !(chosen.is_complete
            && left_behind::said(cx, space, name, State::Complete) != State::Complete);
    let is_newest = newest.is_none_or(|n| n == turn.seq);
    let why = match is_over {
        _ if is_twin_unclear => Some(t(
            "cli.refusal.which_intent.why.twin",
            &[("name", name), ("space", space)],
        )),
        _ if !is_newest => Some(t("cli.refusal.which_intent.why.newer", &[])),
        false => why_unsure(&turn.text, &choice).map(|u| why_of(&u, name)),
        true => Some(t(
            "cli.refusal.which_intent.why.finished",
            &[("name", name)],
        )),
    };
    if let Some(why) = why {
        let offered = all
            .iter()
            .filter(|k| k.is_unfinished || is_chosen(k))
            .collect();
        return Err(ask_which(name, &why, offered, as_of));
    }
    Ok(Some(Tie {
        about: chosen.about.clone(),
        corrects,
        said: said_of(turn, log, (space, name), q, hold),
    }))
}

fn said_of(turn: Turn, log: String, (space, name): (&str, &str), quote: &str, hold: Hold) -> Said {
    Said {
        log,
        seq: turn.seq,
        hash: crate::util::sha256_hex(turn.text.as_bytes()),
        text: turn.text,
        question: turn.asked,
        quote: quote.to_string(),
        decision: "switch".to_string(),
        thing: switch_thing(&Named::id(name), space),
        hold,
    }
}

/// The press on the page of a gate that ties a session with no intent. Its sentence names the intent, the gate, the round and
/// the content, so it says itself what it is about. `is_open` tells whether the page is open now by the log of the intent.
/// None when the words are no press.
pub fn press(
    cx: &mut Cx,
    ctx: &Ctx,
    (space, name): (&str, &str),
    quote: &str,
    is_open: &dyn Fn(&str, &[Value]) -> bool,
) -> R<Option<Said>> {
    let p = &cx.project().clone();
    let (Some(id), q) = (ctx.session_id.as_deref(), quote.trim()) else {
        return Ok(None);
    };
    let place = session_place(p, ctx)?;
    let is_free = place
        .as_ref()
        .is_none_or(|(s, i)| i.is_none() && s == space);
    if q.is_empty() || !is_free {
        return Ok(None);
    }
    let hold = Hold::new(hold_log_of(cx, &None)?);
    events::require_writable(p, events::Place::Workspace)?;
    let (log, st) = turns_of(cx, &None, None)?;
    let is_it =
        |x: &&Turn| x.session == id && x.is_press() && !x.used && !x.unsealed && x.text.contains(q);
    if !st.turns.iter().any(|x| is_it(&x)) {
        return Ok(None);
    }
    let st = only_typed_or_pressed(p, &st, quote)?;
    let Some(turn) = st.turns.iter().rev().find(is_it).cloned() else {
        return Ok(None);
    };
    let lines = cx.of_intent(space, name)?.log_lines()?;
    if !is_open(&turn.text, &lines) {
        return Err(from_key(
            "cli.refusal.press_of_no_open_page",
            &[("name", name)],
        ));
    }
    Ok(Some(said_of(turn, log, (space, name), q, hold)))
}

/// Whether a message can decide something in the intent that it ties its session to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaks {
    /// It is a press on the open page of a gate.
    OfItsPage,
    /// It says to work on the intent.
    OfTheIntent,
    /// It names a gate that waits there, or the intent in passing. Its yes is held to the rules after a guess.
    OfAGate,
}

/// What a typed message that ties its session says of the intent. None when it names neither the intent nor a gate of it: then
/// a yes in it may be meant for another one.
pub fn speaks(cx: &Cx, (space, name): (&str, &str), said: &Said) -> Option<Speaks> {
    // Only a message of a session that worked on no intent lies in the workspace log, and a pick is asked again.
    if said.log != "workspace" || !said.question.is_empty() {
        return None;
    }
    if says_to_use(&said.text, name, Instruction::Use) {
        return Some(Speaks::OfTheIntent);
    }
    // Whether the sentence of the yes names it is looked at when the yes is used.
    if names_intent(&said.text, name, &[]) == Naming::Clearly {
        return Some(Speaks::OfAGate);
    }
    let mut own = cx.of_intent(space, name).ok()?;
    let gates = &own.state().ok()?.flow_positions.unapproved;
    let is_named = gates.keys().any(|g| holds_name(&said.text, g));
    is_named.then_some(Speaks::OfAGate)
}

/// Whether anything came after the message that it does not know: a newer message of its session, or a line in the log of the
/// intent, such as a gate that was opened or a no from another session. The logs give whole seconds, so what lies within one of
/// them counts as newer. A press names its page itself, so only what the human said is newer than it.
fn is_overtaken(workspace: &[Value], intent: &[Value], line: &Value, how: Speaks) -> bool {
    let (Some(at), Some(seq)) = (second_of(line), line["seq"].as_u64()) else {
        return true;
    };
    let is_said = |l: &Value| l["kind"] == "human.turn" || l["kind"] == "word.recorded";
    let is_next = |l: &Value| {
        is_said(l) && l["session"] == line["session"] && l["seq"].as_u64().is_some_and(|n| n > seq)
    };
    let is_newer = |l: &Value| {
        let counts = is_said(l) || (how != Speaks::OfItsPage && l["kind"] != "session.switched");
        counts && came_at(l).is_none_or(|then| then + 1 >= at)
    };
    workspace.iter().any(is_next) || intent.iter().any(is_newer)
}

/// Put the message that tied a session into the log of the intent, where it can decide what it names. Without this, words from
/// before a tie decide nothing. Left out where something came after it. Asked before the tie is written.
pub fn carried(cx: &Cx, (space, name): (&str, &str), seq: u64, how: Speaks) -> R<Option<Value>> {
    let log = cx.workspace_log()?;
    let Some(mut line) = log.events.iter().find(|l| l["seq"] == seq).cloned() else {
        return Ok(None);
    };
    // An old run and a log that does not verify take no line. The session reaches the intent all the same.
    let own = cx.project().clone().with_intent(space, name)?;
    if crate::project::runs::is_closed(&own.root, space, name)
        || events::require_writable(&own, events::Place::Intent).is_err()
    {
        return Ok(None);
    }
    let there = cx.of_intent(space, name)?.log_lines()?;
    if is_overtaken(&log.events, &there, &line, how) {
        return Ok(None);
    }
    if line["typed_at"].is_null() {
        line["typed_at"] = line["at"].clone();
    }
    if let Some(fields) = line.as_object_mut() {
        // What the log writes itself, and what was true only where the message came in.
        for own in [
            "seq",
            "at",
            "kind",
            "prev",
            "h",
            "spool",
            "notice",
            "after_notice",
        ] {
            fields.remove(own);
        }
    }
    line["space"] = json!(space);
    line["intent"] = json!(name);
    line["notice"] = json!(false);
    line[CARRIED_FROM] = json!(seq);
    if how == Speaks::OfAGate {
        line[BY_MEANING] = json!(true);
    }
    Ok(Some(line))
}

/// Write such a message to the log of the intent.
pub fn carry(cx: &Cx, (space, name): (&str, &str), line: Value) -> R<()> {
    let q = cx.project().clone().with_intent(space, name)?;
    crate::context::record::append(&q, "human.turn", line)?;
    Ok(())
}

fn why_of(unsure: &Unsure, name: &str) -> String {
    let of = |key: &str, word: &str| {
        let key = format!("cli.refusal.which_intent.why.{key}");
        t(&key, &[("word", word), ("name", name)])
    };
    match unsure {
        Unsure::Names(other) => of("names", other),
        Unsure::OtherWork(said) => of("other_work", said),
        Unsure::SaysNo => of("says_no", ""),
        Unsure::SaysNothing => of("says_nothing", ""),
        Unsure::Fits(other) => of("fits", other),
        Unsure::SaysYes(yes) => of("says_yes", yes),
    }
}

/// The question to the human, with what each intent is about.
fn ask_which(name: &str, why: &str, offered: Vec<&Known>, as_of: &str) -> Fail {
    let choices = offered.iter().take(LISTED);
    let has_twin = |k: &Known| {
        offered
            .iter()
            .any(|x| x.name == k.name && x.space != k.space)
    };
    let choice = |k: &&Known| format!("\"{}\"", k.choice(has_twin(k)));
    let choices: Vec<String> = choices.map(choice).collect();
    let of = [
        ("name", name),
        ("why", why),
        ("choices", &choices.join(", ")),
        ("as_of", as_of),
    ];
    from_key("cli.refusal.which_intent", &of)
}

/// Write the tie, with the line that the human is shown at the next hook.
/// `is_carried` says that the message goes on in the log of the intent, so that it is used up where it lies now.
pub fn tie(
    cx: &mut Cx,
    id: &str,
    (space, name): (&str, &str),
    tie: &Tie,
    as_of: &str,
    is_carried: bool,
) -> R<()> {
    let of = [
        ("name", with_about(name, &tie.about)),
        ("quote", short(&tie.said.quote)),
        ("as_of", as_of.to_string()),
    ];
    let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
    let to = Place {
        space: space.to_string(),
        intent: Some(name.to_string()),
    };
    let guess = Guess {
        said: &tie.said,
        corrects: tie.corrects,
        uses_up: tie.corrects || is_carried,
        to_say: t("cli.intents.by_meaning.human", &of),
    };
    ties::guess_cx(cx, id, &to, &guess)?;
    tie.said.release();
    Ok(())
}

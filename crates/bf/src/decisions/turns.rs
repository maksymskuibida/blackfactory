//! The one judge of whether quoted words may decide a thing, and the switch of a session.
//!
//! `judge` takes the thing to decide, the kind of decision and the quote, and answers with the turn to
//! use or a refusal: the quote is in the message, the message is of this intent, it was written after
//! the engine listed the thing, it is free for this use, and the content still has the hash its listing
//! stored. The marks and the names of the command are checked here and nowhere else.

use super::names::{
    asks_to_use, holds_name, holds_space, names_space_loosely, says_to_use, Instruction, Known,
};
use super::{only_questions, Decide};
use crate::refusal::{from_key, R};
use crate::state::fold::State;
use crate::state::fold::Turn;
use crate::strings::t;
use crate::words::leave;
use crate::words::opposite::{is_opposite, Does};

/// The kind of a decision, which sets what its message must hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Gate,
    Amend,
    Release,
    Finding,
    Merge,
    Fix,
    Budget,
    /// The set, the stay and the release of the human-absent flag: a decision of a turn like
    /// the others, in the intent the turn is recorded in.
    AbsentSet,
    AbsentStay,
    AbsentRelease,
    /// A policy of a space.
    Policy,
    /// Proposed rules accepted or declined, or rules retired.
    Rules,
    /// A change of a space's files.
    SpaceFiles,
    Archive,
    Unarchive,
    /// Creating an intent or a space: nothing is listed before it and the mark never binds it.
    Create,
    /// A tie or a switch of a session, or of the workspace's current intent with no session id, on the
    /// human's words: the target is `Thing::read_as[0]`, the session is `Thing::session` (none for a
    /// command with no session id) and `Thing::intent` is the intent the session leaves.
    Switch,
}

impl Kind {
    /// A decision of a space: a session tied to nothing decides none of them.
    pub fn of_space(self) -> bool {
        matches!(self, Kind::Policy | Kind::Rules | Kind::SpaceFiles)
    }
    /// A decision that settles a thing inside an intent.
    pub fn in_intent(self) -> bool {
        matches!(
            self,
            Kind::Gate
                | Kind::Amend
                | Kind::Release
                | Kind::Finding
                | Kind::Merge
                | Kind::Fix
                | Kind::Budget
                | Kind::AbsentSet
                | Kind::AbsentStay
                | Kind::AbsentRelease
        )
    }
    /// Whether the thing is listed before the human decides it.
    pub fn listed(self) -> bool {
        !matches!(
            self,
            Kind::Archive | Kind::Unarchive | Kind::Create | Kind::Switch
        )
    }
}

/// A name or an id a decision checks in the words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    /// A space's name counts with the word space beside it; any other name as a whole word.
    pub space: bool,
    /// Other ways the words may write the same id (`K-1 r1.2` for `K-1/r1.2`).
    pub alts: Vec<String>,
}

impl Named {
    pub fn id(name: &str) -> Named {
        Named {
            name: name.to_string(),
            space: false,
            alts: vec![],
        }
    }
    pub fn space(name: &str) -> Named {
        Named {
            name: name.to_string(),
            space: true,
            alts: vec![],
        }
    }
    fn held(&self, text: &str) -> bool {
        if self.space {
            holds_space(text, &self.name)
        } else {
            holds_name(text, &self.name) || self.alts.iter().any(|a| holds_name(text, a))
        }
    }
    fn held_loosely(&self, text: &str) -> bool {
        if self.space {
            names_space_loosely(text, &self.name)
        } else {
            self.held(text)
        }
    }
}

/// The thing to decide, with what the command knows of it.
pub struct Thing<'a> {
    pub st: &'a State,
    pub decide: Decide,
    /// What the thing is, for a refusal (a gate id, a finding id, a space).
    pub id: String,
    pub space: String,
    /// The intent the decision lies in; none for a decision of the workspace.
    pub intent: Option<String>,
    /// The log position of the event that listed the thing as waiting.
    pub listed_seq: u64,
    /// The hash the listing stored and the hash of the content now; both set means they must agree.
    pub listed_hash: Option<String>,
    pub current_hash: Option<String>,
    /// The session that runs the command (the acceptance of a change of a space's files).
    pub session: Option<String>,
    /// The ids and names the conductor read the human's words as, stored and shown with them.
    pub read_as: Vec<Named>,
    /// Every other thing of the kind that exists, for the check that a message names something else.
    pub others: Vec<Named>,
    /// How many intents are not archived.
    pub intents_open: usize,
    /// In how many intents the same step waits, and the `[human] name_same_wait` setting.
    pub same_wait: usize,
    pub name_same_wait: bool,
    /// For words that name none: what waits of the kind (ids or spaces) and whether the command
    /// decides every one of them.
    pub waiting: Vec<String>,
    pub decides_all: bool,
    /// Whether another intent or space has the name of the thing that is decided.
    pub name_shared: bool,
    /// Whether the thing decided is a space itself (an archiving or an unarchiving of a space).
    pub about_space: bool,
    /// For an unarchiving of an intent: its name and its space, and whether an archived intent of
    /// that name lies in more than one space (then the space's name is needed too).
    pub unarchive_ambiguous: bool,
    /// In how many spaces proposed rules wait (policy changes count by `waiting`).
    pub waiting_spaces: usize,
    /// For proposed rules: the position in the workspace log of the newest event that listed a thing the
    /// command decides. A message counts only when the workspace log held that many events when it was
    /// recorded, so it was written after the engine had listed each of them.
    pub listed_count: u64,
    /// For a switch: the tie takes a session with no intent into an intent, or sets the current intent
    /// while none is current, so its words must be an answer to the notice (`after_notice`).
    pub answer_needed: bool,
    /// For an answer picked in a question box: what the decision settles, each with the ways it may be named.
    /// The question or the answer must name every one of them.
    pub settles: Vec<Vec<String>>,
    /// The caller judges the words of refusal in the message itself.
    pub reads_refusal: bool,
    /// A no can be the word for it, as "No." to "Shall I build now?" holds the build, or the caller looks for one itself.
    pub takes_no: bool,
    /// What the command does. A picked yes to a question that asks for nothing but the opposite does not decide it.
    pub does: Option<Does>,
}

impl<'a> Thing<'a> {
    pub fn new(st: &'a State, id: &str, space: &str, intent: Option<&str>) -> Thing<'a> {
        Thing {
            st,
            decide: Decide::Approve,
            id: id.to_string(),
            space: space.to_string(),
            intent: intent.map(str::to_string),
            listed_seq: 0,
            listed_hash: None,
            current_hash: None,
            session: None,
            read_as: vec![],
            others: vec![],
            intents_open: 1,
            same_wait: 1,
            name_same_wait: false,
            waiting: vec![],
            decides_all: true,
            name_shared: false,
            about_space: false,
            unarchive_ambiguous: false,
            waiting_spaces: 0,
            listed_count: 0,
            answer_needed: false,
            settles: vec![],
            reads_refusal: false,
            takes_no: false,
            does: None,
        }
    }
}

fn shown(text: &str) -> String {
    text.chars().take(300).collect()
}

fn refusal(stem: &str, values: &[(&str, &str)]) -> crate::refusal::Fail {
    from_key(&format!("decisions.turn.{stem}"), values)
}

/// What an answer in a question box must name for this decision, each with the ways it may be named.
fn settled(thing: &Thing, kind: Kind) -> Vec<Vec<String>> {
    let words = |key: &str| vec![t(key, &[]).split('|').map(str::to_string).collect()];
    match kind {
        _ if !thing.settles.is_empty() => thing.settles.clone(),
        Kind::Create | Kind::Archive | Kind::Unarchive | Kind::SpaceFiles => {
            vec![vec![thing.intent.clone().unwrap_or(thing.space.clone())]]
        }
        Kind::Policy => words("decisions.asked.sync"),
        Kind::Release => words("decisions.asked.head"),
        _ => Vec::new(),
    }
}

/// What of these an answer in a question box does not name, in its question or itself. Without all of them it is about
/// something else, and neither its yes nor its no is about this.
pub(crate) fn left_unnamed<'a>(turn: &Turn, settles: &'a [Vec<String>]) -> Option<&'a Vec<String>> {
    let known = Known::new(settles.iter().flatten().cloned());
    let about = turn.about();
    settles.iter().find(|w| !known.holds(&about, w))
}

/// The refusal of a yes to the opposite question: what was understood, and a question that works.
pub(crate) fn asked_opposite(
    question: &str,
    answer: &str,
    does: Does,
    name: &str,
) -> crate::refusal::Fail {
    refusal(
        "opposite",
        &[
            ("question", &shown(question)),
            ("answer", &shown(answer)),
            ("ask", &does.example(name)),
        ],
    )
}

/// Why an answer in a question box cannot decide, or none when it may. It is about its question and nothing else,
/// so the two together name what is decided. Where only the question does, the answer has to be a yes.
fn why_not_picked(thing: &Thing, kind: Kind, turn: &Turn) -> Option<crate::refusal::Fail> {
    let settles = settled(thing, kind);
    let known = Known::new(settles.iter().flatten().cloned());
    if let Some(ways) = left_unnamed(turn, &settles) {
        let name = ways.first().map(String::as_str).unwrap_or("");
        return Some(refusal(
            "asked_else",
            &[("question", &shown(&turn.asked)), ("name", name)],
        ));
    }
    let does = thing.does.or(match kind {
        Kind::Create => Some(Does::Make),
        Kind::Archive => Some(Does::Archive),
        Kind::Unarchive => Some(Does::Unarchive),
        _ => None,
    });
    let names = settles.concat();
    if let Some(does) = does.filter(|does| is_opposite(&turn.asked, &turn.text, *does, &names)) {
        let name = names.first().map(String::as_str).unwrap_or("");
        return Some(asked_opposite(&turn.asked, &turn.text, does, name));
    }
    let by_the_question = settles.iter().any(|w| !known.holds(&turn.text, w));
    // A question that offers a redo beside something else is answered by the word, not by a yes to one of the two.
    let redo = thing.decide == Decide::Reject && asks_for_a_redo(thing.st, turn);
    let agrees = redo
        || ((thing.reads_refusal || holds_a_yes(thing.st, turn)) && !offers_a_redo(thing, turn));
    let refusing = by_the_question && !agrees;
    refusing.then(|| {
        refusal(
            "asked_no",
            &[
                ("question", &shown(&turn.asked)),
                ("answer", &shown(&turn.text)),
            ],
        )
    })
}

/// Whether the human said yes in a question box to a question that asks to use, or to bring back, the target. A question
/// that only mentions the name asks for nothing of the kind.
fn agreed_to(st: &State, turn: &Turn, target: &Named, how: Instruction) -> bool {
    turn.picked
        && asks_to_use(&turn.asked, &target.name, target.space, how)
        && holds_a_yes(st, turn)
}

/// Whether the question lets the human choose between a redo and something else.
fn offers_a_redo(thing: &Thing, turn: &Turn) -> bool {
    let holds = |key: &str| {
        let words = t(key, &[]);
        let mut all = words.split('|');
        all.any(|w| holds_name(&turn.asked, w))
    };
    thing.decide == Decide::Reject && holds("decisions.asked.redo") && holds("decisions.asked.or")
}

/// Whether an answer asks for a redo. The word is one of refusal for an approval, and here it is the yes. Another word
/// of refusal beside it takes it back.
fn asks_for_a_redo(st: &State, turn: &Turn) -> bool {
    let redo: Vec<String> = t("decisions.asked.redo", &[])
        .split('|')
        .map(str::to_string)
        .collect();
    let others: Vec<String> = st
        .words_refuse
        .iter()
        .filter(|w| !redo.contains(&w.to_lowercase()))
        .cloned()
        .collect();
    turn.text.split([',', ';', ':', '.', '!', '\n']).any(|c| {
        super::first_hit(&super::without(c, &st.words_harmless), &others).is_none()
            && redo
                .iter()
                .any(|r| super::first_hit(c, std::slice::from_ref(r)).is_some())
    })
}

/// Whether an answer is a yes: it holds no word of refusal or of putting off, wherever it stands.
fn holds_a_yes(st: &State, turn: &Turn) -> bool {
    let text = super::without(&turn.text, &st.words_harmless);
    super::first_hit(&text, &st.words_refuse).is_none()
}

/// The first reason a message with the quote cannot decide, or none when it may.
fn why_not(thing: &Thing, kind: Kind, turn: &Turn) -> Option<crate::refusal::Fail> {
    let intent = thing.intent.as_deref().unwrap_or("");
    if turn.used {
        return Some(from_key("decisions.quote_used", &[]));
    }
    // Of this intent: a turn with no intent is an older record and reads as the first intent's.
    if kind.in_intent() && !turn.intent.is_empty() && turn.intent != intent {
        return Some(refusal(
            "other_intent",
            &[("intent", &turn.intent), ("space", &turn.space)],
        ));
    }
    if kind == Kind::SpaceFiles {
        let session = thing.session.as_deref().unwrap_or("");
        if session.is_empty() || turn.session != session {
            return Some(refusal("not_this_session", &[]));
        }
        if !turn.intent.is_empty() || turn.conductor {
            return Some(refusal("space_files_place", &[]));
        }
    }
    if turn.picked {
        if let Some(f) = why_not_picked(thing, kind, turn) {
            return Some(f);
        }
    }
    // Proposed rules: the message was recorded after the log held the event that listed each of them.
    if kind == Kind::Rules && thing.listed_count > 0 && turn.count < thing.listed_count {
        return Some(from_key(
            "decisions.quote_early",
            &[("after_seq", &thing.listed_count.to_string())],
        ));
    }
    // After the engine asked.
    if kind.listed() && turn.seq <= thing.listed_seq {
        return Some(from_key(
            "decisions.quote_early",
            &[("after_seq", &thing.listed_seq.to_string())],
        ));
    }
    None
}

/// The messages of this session that hold the quote, the newest first.
fn that_hold<'a>(st: &'a State, kind: Kind, q: &str) -> R<Vec<&'a Turn>> {
    let holding: Vec<&Turn> = st
        .turns
        .iter()
        .rev()
        .filter(|x| super::own_turn(x) && x.text.contains(q))
        .collect();
    if holding.is_empty() && super::only_others_hold(st, q) {
        return Err(if kind == Kind::SpaceFiles {
            refusal("not_this_session", &[])
        } else {
            from_key("decisions.other_session", &[])
        });
    }
    if holding.is_empty() {
        let last: String = st
            .turns
            .iter()
            .rev()
            .find(|x| super::own_turn(x) && !x.used)
            .map(|x| shown(&x.text))
            .unwrap_or_default();
        if last.is_empty() {
            return Err(refusal("no_message", &[]));
        }
        return Err(from_key("decisions.quote_absent", &[("message", &last)]));
    }
    Ok(holding)
}

/// The newest message that is free and in place; else the reason the newest one fails.
fn newest_that_may<'a>(thing: &Thing, kind: Kind, holding: &[&'a Turn]) -> R<&'a Turn> {
    let mut first_fail = None;
    let mut chosen: Option<&Turn> = None;
    for tn in holding {
        match why_not(thing, kind, tn) {
            None => {
                chosen = Some(tn);
                break;
            }
            Some(f) => {
                if first_fail.is_none() {
                    first_fail = Some(f);
                }
            }
        }
    }
    chosen.ok_or_else(|| first_fail.unwrap_or_else(|| from_key("decisions.quote_used", &[])))
}

/// The words that unarchive an intent: they name it, or answer the question that does.
fn may_unarchive(thing: &Thing, turn: &Turn, tied_nothing: bool) -> R<()> {
    let target = Named::id(thing.intent.as_deref().unwrap_or(&thing.id));
    let agreed_back = agreed_to(thing.st, turn, &target, Instruction::BringBack);
    // An unarchiving of an intent: the words hold the intent's name, and the space's name with the
    // word space beside it when an archived intent of that name lies in more than one space.
    let intent = thing.intent.as_deref().unwrap_or(&thing.id);
    if !holds_name(&turn.text, intent) && !agreed_back {
        return Err(refusal(
            "name_needed",
            &[
                ("name", intent),
                ("kind", &t("decisions.turn.word.intent", &[])),
            ],
        ));
    }
    if thing.unarchive_ambiguous && !holds_space(&turn.about(), &thing.space) {
        return Err(refusal(
            "name_needed",
            &[
                ("name", &thing.space),
                ("kind", &t("decisions.turn.word.space", &[])),
            ],
        ));
    }
    // The unarchiving of an intent that takes a session tied to nothing into it is an answer to the
    // notice, as a tie is, or words written before it that say to bring back or use that intent.
    let back = thing.intent.as_deref().unwrap_or(&thing.id);
    if tied_nothing
        && !turn.after_notice
        && !agreed_back
        && !says_to_use(&turn.text, back, Instruction::BringBack)
    {
        return Err(from_key(
            "cli.refusal.tie_before_notice",
            &[("intent", back)],
        ));
    }
    Ok(())
}

/// A message with no session id decides a thing only with the name of the thing in its words, whatever
/// the number of open intents. A creation and a switch are not held by it.
fn names_the_thing(thing: &Thing, kind: Kind, turn: &Turn) -> R<()> {
    // Archiving an intent is held as unarchiving it is: its words hold the intent's name.
    if kind.in_intent() || (kind == Kind::Archive && !thing.about_space) {
        if let Some(i) = &thing.intent {
            if !holds_name(&turn.text, i) {
                return Err(from_key(
                    "cli.refusal.no_id_needs_name",
                    &[("name", i), ("kind", &t("decisions.turn.word.intent", &[]))],
                ));
            }
        }
    } else if (kind.of_space()
        || (thing.about_space && matches!(kind, Kind::Archive | Kind::Unarchive)))
        && !holds_space(&turn.text, &thing.space)
    {
        return Err(from_key(
            "cli.refusal.no_id_needs_name",
            &[
                ("name", &thing.space),
                ("kind", &t("decisions.turn.word.space", &[])),
            ],
        ));
    }
    Ok(())
}

/// After a tie with no words: only a log an unreleased build wrote holds a mark.
fn holds_after_a_tie(thing: &Thing, kind: Kind, turn: &Turn) -> R<()> {
    if kind.of_space() {
        let ids_held = kind == Kind::Rules
            && !thing.read_as.is_empty()
            && thing.read_as.iter().all(|n| n.held(&turn.text));
        if !ids_held && !holds_space(&turn.text, &thing.space) {
            return Err(from_key(
                "cli.refusal.session_moved",
                &[("space", &thing.space)],
            ));
        }
    } else if kind.in_intent() && thing.intents_open > 1 {
        if let Some(i) = &thing.intent {
            if !holds_name(&turn.text, i) {
                return Err(from_key(
                    "cli.refusal.session_moved_intent",
                    &[("intent", i)],
                ));
            }
        }
    }
    Ok(())
}

/// Refuses a message that names something else, or names none where more than one waits.
fn names_nothing_else(thing: &Thing, kind: Kind, turn: &Turn) -> R<()> {
    // A message that names something else.
    let about = turn.about();
    if let Some(other) = thing.others.iter().find(|o| o.held_loosely(&about)) {
        if !thing.read_as.iter().all(|n| n.held_loosely(&about)) || thing.read_as.is_empty() {
            return Err(refusal("names_else", &[("other", &other.name)]));
        }
    }
    // Words that name none.
    if kind.of_space() && !thing.waiting.is_empty() {
        let names_one = thing.read_as.iter().any(|n| n.held(&turn.text))
            || thing
                .waiting
                .iter()
                .any(|w| holds_name(&turn.text, w) || holds_space(&turn.text, w));
        // One message decides the things of one space only: when policy changes or proposed rules wait
        // in more than one space, words that name none are refused, whatever the command decides.
        let spaces = match kind {
            Kind::Policy => thing.waiting.len(),
            Kind::Rules => thing.waiting_spaces,
            _ => 0,
        };
        if !names_one && (spaces > 1 || !thing.decides_all) {
            return Err(refusal(
                "names_none",
                &[("waiting", &thing.waiting.join(", "))],
            ));
        }
    }
    Ok(())
}

fn intent_of<'a>(thing: &'a Thing) -> &'a str {
    thing.intent.as_deref().unwrap_or(&thing.space)
}

/// The one judge. See the module's text.
pub fn judge(thing: &Thing, kind: Kind, quote: &str) -> R<Turn> {
    let q = quote.trim();
    if q.is_empty() {
        return Err(from_key("decisions.quote_missing", &[]));
    }
    let st = thing.st;
    if kind == Kind::Switch {
        let id = Named::id(&thing.id);
        let target = thing.read_as.first().unwrap_or(&id);
        return switch_turn_for(
            st,
            thing.session.as_deref().unwrap_or(""),
            thing.intent.as_deref().unwrap_or(""),
            target,
            quote,
            thing.answer_needed,
        );
    }
    super::no_own_turn(st)?;
    let holding = that_hold(st, kind, q)?;
    let turn = newest_that_may(thing, kind, &holding)?;
    may_decide(thing, kind, turn, q)?;
    Ok(turn.clone())
}

/// A sentence that gives leave to this very command when the human says it, for an act that has one. It is judged as their
/// next message in the session would be, so none is given that is refused again: the name of a thing can hold a no itself.
fn saying(thing: &Thing, kind: Kind, turn: &Turn) -> Option<String> {
    if kind != Kind::Archive {
        return None;
    }
    let key = match (thing.about_space, thing.name_shared) {
        (true, _) => "decisions.turn.say.archive_space",
        (false, true) => "decisions.turn.say.archive_one",
        (false, false) => "decisions.turn.say.archive",
    };
    let values = [("name", intent_of(thing)), ("space", &thing.space)];
    let text = t(key, &values);
    let next = Turn {
        text: text.clone(),
        asked: String::new(),
        picked: false,
        carried: false,
        ..turn.clone()
    };
    may_decide(thing, kind, &next, &text).ok()?;
    Some(text)
}

/// The "no" to a message that is only a no, with a sentence that works where there is one.
fn only_no(thing: &Thing, kind: Kind, turn: &Turn) -> crate::refusal::Fail {
    let words = shown(&turn.text);
    match saying(thing, kind, turn) {
        Some(say) => refusal("only_no_say", &[("words", &words), ("say", &say)]),
        None => refusal("only_no", &[("words", &words)]),
    }
}

/// Whether the words of a message that is free and in place give leave to the act.
fn may_decide(thing: &Thing, kind: Kind, turn: &Turn, q: &str) -> R<()> {
    // The words themselves: an approval is not a question, a grant speaks of a test.
    if let Err(why) = super::judge_words(&turn.text, thing.decide, q) {
        return Err(from_key(
            "decisions.check_failed",
            &[("why", &why), ("message", &shown(&turn.text))],
        ));
    }
    // A picked no was refused with its question above.
    let name = intent_of(thing);
    let names = [name, thing.id.as_str()];
    let closes = matches!(kind, Kind::Archive | Kind::Unarchive);
    let refuses = || match closes {
        true => leave::is_no_to_approval(&turn.text, false),
        false => leave::is_no(&turn.text),
    };
    let is_no = || refuses() || leave::is_order_not_to(&turn.text, &names);
    if !thing.takes_no && is_no() {
        return Err(only_no(thing, kind, turn));
    }
    // The content shown: a thing that changed since it was listed is listed again.
    if let (Some(a), Some(b)) = (&thing.listed_hash, &thing.current_hash) {
        if a != b {
            return Err(refusal("changed", &[("thing", &thing.id)]));
        }
    }
    // A session tied to nothing decides nothing of a space.
    // It archives no intent and no space and unarchives no space; it unarchives an intent by its name.
    let tied_nothing = !turn.session.is_empty() && turn.space.is_empty();
    if (kind.of_space() || kind == Kind::Archive || (thing.about_space && kind == Kind::Unarchive))
        && tied_nothing
    {
        return Err(refusal("tied_to_nothing", &[("space", &thing.space)]));
    }
    // From before the tie: it can approve a gate that it names, and decides nothing else.
    if turn.carried && kind != Kind::Gate {
        return Err(refusal("before_the_tie", &[("intent", intent_of(thing))]));
    }
    // Where the engine was not told the intent by its name, "archive it" can mean another one.
    if kind == Kind::Archive && turn.by_meaning {
        let name = thing.intent.as_deref().unwrap_or(&thing.space);
        let about = turn.about();
        let is_named = match thing.about_space {
            true => holds_space(&about, name),
            false => holds_name(&about, name),
        };
        if !is_named {
            return Err(refusal("archive_unnamed", &[("name", name)]));
        }
    }
    if kind == Kind::Unarchive && !thing.about_space {
        may_unarchive(thing, turn, tied_nothing)?;
    }
    if turn.no_id && !matches!(kind, Kind::Create | Kind::Switch) {
        names_the_thing(thing, kind, turn)?;
    }
    if turn.mark && kind != Kind::Create {
        holds_after_a_tie(thing, kind, turn)?;
    }
    // The stricter setting.
    if thing.name_same_wait && thing.same_wait > 1 && kind.in_intent() {
        if let Some(i) = &thing.intent {
            // A pick names it by its question too, because the human types no name.
            if !holds_name(&turn.about(), i) {
                return Err(refusal("same_wait", &[("intent", i)]));
            }
        }
    }
    names_nothing_else(thing, kind, turn)
}

/// The words of a tie or a switch: a message of the same session (of a message with no session id, for
/// a command with no session id), in the log the session's messages go to now, that no decision used,
/// that is not only a question and that holds the target's name; and, when `answer_needed`, one written
/// after the hook gave the notice with an earlier message, or one that says to use the intent, as in
/// use intent first.
pub fn switch_turn_for(
    st: &State,
    session: &str,
    from_intent: &str,
    target: &Named,
    quote: &str,
    answer_needed: bool,
) -> R<Turn> {
    let q = quote.trim();
    if q.is_empty() {
        return Err(from_key("decisions.quote_missing", &[]));
    }
    let name = target.name.as_str();
    let kindword = if target.space {
        t("decisions.turn.word.space", &[])
    } else {
        t("decisions.turn.word.intent", &[])
    };
    let mut best: Option<crate::refusal::Fail> = None;
    let mut keep = |f: crate::refusal::Fail| {
        if best.is_none() {
            best = Some(f);
        }
    };
    for tn in st.turns.iter().rev().filter(|x| x.text.contains(q)) {
        let own = if session.is_empty() {
            tn.no_id
        } else {
            tn.session == session
        };
        if !own {
            keep(refusal("switch_session", &[]));
            continue;
        }
        if tn.intent != from_intent {
            keep(refusal("switch_log", &[]));
            continue;
        }
        if tn.used {
            keep(from_key("decisions.quote_used", &[]));
            continue;
        }
        if only_questions(&tn.text) {
            keep(refusal("switch_question", &[]));
            continue;
        }
        // In a question box the question may name the target, and the answer then holds the yes.
        let by_the_question = agreed_to(st, tn, target, Instruction::Use);
        if !target.held(&tn.text) && !by_the_question {
            keep(refusal(
                "name_not_held",
                &[("name", name), ("kind", &kindword)],
            ));
            continue;
        }
        if answer_needed
            && !tn.after_notice
            && !by_the_question
            && (target.space || !says_to_use(&tn.text, name, Instruction::Use))
        {
            keep(from_key(
                "cli.refusal.tie_before_notice",
                &[("intent", name)],
            ));
            continue;
        }
        return Ok(tn.clone());
    }
    Err(best.unwrap_or_else(|| from_key("decisions.quote_absent", &[("message", "")])))
}

/// What a switch of a session needs: the intent or the space it moves to.
pub fn switch_turn(
    st: &State,
    session: &str,
    from_intent: &str,
    target: &Named,
    quote: &str,
) -> R<Turn> {
    switch_turn_for(st, session, from_intent, target, quote, false)
}

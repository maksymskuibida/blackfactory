//! The one judge of whether quoted words may decide a thing (C-5, D-52), and the switch of a session.
//!
//! `judge` takes the thing to decide, the kind of decision and the quote, and answers with the turn to
//! use or a refusal: the quote is in the message, the message is of this intent, it was written after
//! the engine listed the thing, it is free for this use, and the content still has the hash its listing
//! stored. The marks of D-52 and the names of the command are checked here and nowhere else.

use super::names::{holds_name, holds_space, names_space_loosely, says_to_use, Instruction};
use super::{only_questions, Decide};
use crate::events::{State, Turn};
use crate::refusal::{from_key, R};
use crate::strings::t;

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
    /// The set, the stay and the release of the human-absent flag (U-67): a decision of a turn like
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
    /// command with no session id) and `Thing::intent` is the intent the session leaves (D-51, D-52).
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
    /// An id with the other ways the words may write it.
    pub fn id_with(name: &str, alts: Vec<String>) -> Named {
        Named {
            alts,
            ..Named::id(name)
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
    /// Whether the thing decided is a space itself (an archiving or an unarchiving of a space).
    pub about_space: bool,
    /// For an unarchiving of an intent: its name and its space, and whether an archived intent of
    /// that name lies in more than one space (then the space's name is needed too).
    pub unarchive_ambiguous: bool,
    /// In how many spaces proposed rules wait (policy changes count by `waiting`).
    pub waiting_spaces: usize,
    /// For proposed rules: the position in the workspace log of the newest event that listed a thing the
    /// command decides. A message counts only when the workspace log held that many events when it was
    /// recorded, so it was written after the engine had listed each of them (R-26, D-52).
    pub listed_count: u64,
    /// For a switch: the tie takes a session with no intent into an intent, or sets the current intent
    /// while none is current, so its words must be an answer to the notice (`after_notice`).
    pub answer_needed: bool,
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
            about_space: false,
            unarchive_ambiguous: false,
            waiting_spaces: 0,
            listed_count: 0,
            answer_needed: false,
        }
    }
}

fn shown(text: &str) -> String {
    text.chars().take(300).collect()
}

fn refusal(stem: &str, values: &[(&str, &str)]) -> crate::refusal::Fail {
    from_key(&format!("decisions.turn.{stem}"), values)
}

/// The first reason a message with the quote cannot decide, or none when it may.
fn why_not(thing: &Thing, kind: Kind, turn: &Turn) -> Option<crate::refusal::Fail> {
    let intent = thing.intent.as_deref().unwrap_or("");
    if turn.used && super::batch_turn() != Some(turn.seq) {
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
    // The newest message that is free and in place; else the reason the newest one fails.
    let mut first_fail = None;
    let mut chosen: Option<&Turn> = None;
    for tn in &holding {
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
    let Some(turn) = chosen else {
        return Err(first_fail.unwrap_or_else(|| from_key("decisions.quote_used", &[])));
    };
    // The words themselves: an approval is not a question, a grant speaks of a test.
    if let Err(why) = super::judge_words(&turn.text, thing.decide, q) {
        return Err(from_key(
            "decisions.check_failed",
            &[("why", &why), ("message", &shown(&turn.text))],
        ));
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
    // An unarchiving of an intent: the words hold the intent's name, and the space's name with the
    // word space beside it when an archived intent of that name lies in more than one space.
    if kind == Kind::Unarchive && !thing.about_space {
        let intent = thing.intent.as_deref().unwrap_or(&thing.id);
        if !holds_name(&turn.text, intent) {
            return Err(refusal(
                "name_needed",
                &[
                    ("name", intent),
                    ("kind", &t("decisions.turn.word.intent", &[])),
                ],
            ));
        }
        if thing.unarchive_ambiguous && !holds_space(&turn.text, &thing.space) {
            return Err(refusal(
                "name_needed",
                &[
                    ("name", &thing.space),
                    ("kind", &t("decisions.turn.word.space", &[])),
                ],
            ));
        }
    }
    // The unarchiving of an intent that takes a session tied to nothing into it is an answer to the
    // notice, as a tie is, or words written before it that say to bring back or use that intent
    // (D-51, D-52).
    let back = thing.intent.as_deref().unwrap_or(&thing.id);
    if kind == Kind::Unarchive
        && !thing.about_space
        && tied_nothing
        && !turn.after_notice
        && !says_to_use(&turn.text, back, Instruction::BringBack)
    {
        return Err(from_key(
            "cli.refusal.tie_before_notice",
            &[("intent", back)],
        ));
    }
    // A message with no session id decides a thing only with the name of the thing in its words, whatever
    // the number of open intents (D-51, D-52, TH-4). A creation and a switch are not held by it.
    if turn.no_id && !matches!(kind, Kind::Create | Kind::Switch) {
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
    }
    // After a tie with no words: only a log a build of the unclosed checkpoint K-11 wrote holds a mark.
    if turn.mark && kind != Kind::Create {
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
    }
    // The stricter setting.
    if thing.name_same_wait && thing.same_wait > 1 && kind.in_intent() {
        if let Some(i) = &thing.intent {
            if !holds_name(&turn.text, i) {
                return Err(refusal("same_wait", &[("intent", i)]));
            }
        }
    }
    // A message that names something else.
    if let Some(other) = thing.others.iter().find(|o| o.held_loosely(&turn.text)) {
        if !thing.read_as.iter().all(|n| n.held_loosely(&turn.text)) || thing.read_as.is_empty() {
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
    Ok(turn.clone())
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

/// The words of a tie or a switch: a message of the same session (of a message with no session id, for
/// a command with no session id), in the log the session's messages go to now, that no decision used,
/// that is not only a question and that holds the target's name; and, when `answer_needed`, one written
/// after the hook gave the notice with an earlier message, or one that says to use the intent, as in
/// use intent first (D-51, D-52, TH-4).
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
        if !target.held(&tn.text) {
            keep(refusal(
                "name_not_held",
                &[("name", name), ("kind", &kindword)],
            ));
            continue;
        }
        if answer_needed
            && !tn.after_notice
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

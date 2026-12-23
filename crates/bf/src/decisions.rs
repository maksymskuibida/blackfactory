//! The choosing of the human's turn that decides something (component: human turns and decisions).
//!
//! `judge_words` checks the words of a message, with the quote taken from it, for a kind of decision;
//! `judge` (in `turns`) is the one judge of a thing, a kind and a quote. Every command that decides on
//! the human's words asks `decide_turn`, which chooses the turn as `pick_turn` always did and then
//! asks `judge`. The replay of a decision in `events.rs` asks `decision_turn_ok`, which keeps to the
//! position and the words: the intent registry and the per-intent logs the other checks need are not
//! there at replay (a later unit).

pub mod audit;
pub(crate) mod names;
mod turns;

pub use names::{holds_name, holds_space, name_places, names_space_loosely};
pub use turns::{judge, switch_turn, switch_turn_for, Kind, Named, Thing};
// (Judging is defined below.)

use crate::events::{State, Turn};
use crate::refusal::{refuse_owned, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::{raw, t};
use std::collections::HashMap;

/// What a human act decides, which sets the words it must hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decide {
    Approve,
    Reject,
}

/// The policy's word lists, as the engine reads a message.
#[derive(Clone, Debug, Default)]
pub struct Words {
    pub approve: Vec<String>,
    pub refuse: Vec<String>,
    /// Phrases that are no refusal though they hold such a word.
    pub harmless: Vec<String>,
}

impl Words {
    pub fn of(human: &crate::policy::HumanPol) -> Words {
        Words {
            approve: human.approval_words.clone(),
            refuse: human.refusal_words.clone(),
            harmless: human.harmless_phrases.clone(),
        }
    }

    /// The first word of refusal in a text, with the harmless phrases taken out of it before.
    pub fn refusal_in(&self, text: &str) -> Option<String> {
        first_hit(&without(text, &self.harmless), &self.refuse)
    }
}

/// The text as the lists are compared with it: small letters, one kind of apostrophe, one space between words of a line.
fn plain(text: &str) -> String {
    let lower = text.replace('\u{2019}', "'").to_lowercase();
    let mut out = String::with_capacity(lower.len());
    for c in lower.chars() {
        match c {
            '\n' => out.push('\n'),
            c if c.is_whitespace() => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Where a phrase stands in a plain text with whole words. A sign between its words parts them: "no, changes needed"
/// does not hold "no changes needed".
fn phrase_at(text: &str, phrase: &str) -> Option<usize> {
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '\'');
    text.match_indices(phrase).map(|(i, _)| i).find(|i| {
        !joins(text[..*i].chars().next_back()) && !joins(text[i + phrase.len()..].chars().next())
    })
}

/// A text without these phrases, the longest first. A sign stands in the place of each, so nothing new is joined.
pub(crate) fn without(text: &str, phrases: &[String]) -> String {
    let mut text = plain(text);
    let mut phrases: Vec<String> = phrases.iter().map(|p| plain(p.trim())).collect();
    // A phrase of signs alone says nothing, and the sign put in its place would be found again without end.
    phrases.retain(|p| p.contains(char::is_alphanumeric));
    phrases.sort_by_key(|p| std::cmp::Reverse(p.len()));
    for p in &phrases {
        while let Some(i) = phrase_at(&text, p) {
            text.replace_range(i..i + p.len(), ",");
        }
    }
    text
}

fn tokens_of(text: &str) -> Vec<String> {
    text.replace('\u{2019}', "'")
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

/// The first listed word (or phrase) found in the text.
pub(crate) fn first_hit(text: &str, list: &[String]) -> Option<String> {
    let lower = plain(text);
    let toks = tokens_of(text);
    for w in list {
        let w = w.to_lowercase();
        if w.contains(' ') {
            if phrase_at(&lower, &w).is_some() {
                return Some(w);
            }
        } else if toks.contains(&w) {
            return Some(w);
        }
    }
    // "isn't" and its like hold a "not", so they belong to a list that has that word and to no other.
    let refuses = list.iter().any(|w| w.eq_ignore_ascii_case("not"));
    let short = |t: &&String| refuses && t.ends_with("n't");
    toks.iter().find(short).cloned()
}

/// The sentences of a message, each trimmed, with its closing punctuation.
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?' | '\n') {
            if !cur.trim().is_empty() {
                out.push(cur.trim().to_string());
            }
            cur.clear();
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// A message that is only questions asks; it does not decide.
pub(crate) fn only_questions(text: &str) -> bool {
    let ss = sentences(text);
    !ss.is_empty() && ss.iter().all(|s| s.trim_end().ends_with('?'))
}

/// A visible caution, never a refusal: the message also holds a word that points the other way
/// ("the message also contains: not"). Shown with the approval and by
/// `bf gate show`, so that whoever reads it sees what was read as a decision.
pub fn caution(text: &str, kind: Decide, w: &Words) -> String {
    let (hit, what) = match kind {
        Decide::Approve => (w.refusal_in(text), "decisions.caution.can_mean_no"),
        Decide::Reject => (
            first_hit(text, &w.approve),
            "decisions.caution.can_mean_yes",
        ),
    };
    match hit {
        Some(h) => t(
            "decisions.caution.line",
            &[("what", &t(what, &[])), ("word", &h)],
        ),
        None => String::new(),
    }
}

/// The one judge of the human's words. `thing` is the human's whole message, `quote` the words the
/// conductor took as the decision. The engine checks only what it can check: the quote is in the
/// message, and an approval is not a question. It does not
/// decide what the human meant; the quote and the message are stored and shown (see `caution`).
pub fn judge_words(thing: &str, kind: Decide, quote: &str) -> Result<(), String> {
    let q = quote.trim();
    if q.is_empty() || !thing.contains(q) {
        return Err(t("decisions.judge.not_in_message", &[]));
    }
    match kind {
        Decide::Approve => {
            if q.ends_with('?') {
                return Err(t("decisions.judge.question_not_approval", &[]));
            }
            if only_questions(thing) {
                return Err(t("decisions.judge.only_questions", &[]));
            }
            Ok(())
        }
        Decide::Reject => Ok(()),
    }
}

/// A decision is valid only if its turn exists, is unused, comes in the right place, and the quote
/// and the message pass the decision rules.
#[allow(clippy::too_many_arguments)]
pub(crate) fn decision_turn_ok(
    event_kind: &str,
    st: &State,
    ix: &HashMap<u64, usize>,
    tseq: u64,
    after: u64,
    before: u64,
    quote: &str,
    kind: Decide,
) -> bool {
    // The one tie of the list: a replay path that judges a turn for a kind outside `judges_turn` stops
    // here, so the recheck under the log's lock never skips it (K-11 findings r5.1, f1.1, f1.2).
    assert!(
        judges_turn(event_kind),
        "the replay judges a turn for `{event_kind}`, which is not in TURN_JUDGED_KINDS"
    );
    let Some(&i) = ix.get(&tseq) else {
        return false;
    };
    let t: &Turn = &st.turns[i];
    !t.used && t.seq > after && t.seq < before && judge_words(&t.text, kind, quote).is_ok()
}

/// The text of a key with its `{message}` place filled by the human's words as they are (the
/// strings' own fill strips control characters, which the human's message may hold).
fn with_message(key: &str, message: &str) -> String {
    raw(key).unwrap_or("").replace("{message}", message)
}

fn steps_of(stem: &str, n: usize) -> Vec<String> {
    (1..=n)
        .map(|i| t(&format!("{stem}.do_this.{i}"), &[]))
        .collect()
}

/// The session whose messages a quote check reads: the command's own session id, none for a command
/// with no session id, which reads every message of the log as before (J17).
pub(crate) fn asking_session() -> Option<String> {
    crate::session::current_if_resolved()
        .and_then(|r| r.id.clone())
        .filter(|id| !id.is_empty())
}

/// Is the message one of the asking session's? Every message is, for a command with no session id. A
/// message another session recorded never decides for this one, and is never shown in its refusal.
pub(crate) fn own_turn(t: &Turn) -> bool {
    !t.unsealed && asking_session().is_none_or(|id| t.session == id)
}

/// A command of a session that has no recorded message of its own, in a log that holds other sessions'
/// messages, is refused plainly: those are not its human's words for it (J17). A log with no message at
/// all keeps the refusals that say so.
pub(crate) fn no_own_turn(st: &State) -> R<()> {
    if asking_session().is_some() && !st.turns.is_empty() && !st.turns.iter().any(own_turn) {
        return Err(crate::refusal::from_key("decisions.no_own_turn", &[]));
    }
    Ok(())
}

/// Do the words lie only in messages of other sessions than the asking one? The refusal then says so,
/// and shows none of those messages (J17).
pub(crate) fn only_others_hold(st: &State, q: &str) -> bool {
    asking_session().is_some()
        && !st.turns.iter().any(|t| own_turn(t) && t.text.contains(q))
        && st.turns.iter().any(|t| !own_turn(t) && t.text.contains(q))
}

/// Choose the human turn that decides something. It must come after `after_seq`, be unused and hold
/// the quote; the decision rules above apply. Returns (seq, text).
pub fn pick_turn(st: &State, after_seq: u64, kind: Decide, quote: &str) -> R<(u64, String)> {
    let q = quote.trim();
    if q.is_empty() {
        return Err(refuse_owned(
            t("decisions.quote_missing.refused", &[]),
            t("decisions.quote_missing.because", &[]),
            steps_of("decisions.quote_missing", 1),
            t("decisions.quote_missing.worked_when", &[]),
        ));
    }
    no_own_turn(st)?;
    let mut candidates = st
        .turns
        .iter()
        .filter(|t| own_turn(t))
        .rev()
        .filter(|t| t.seq > after_seq && !t.used)
        .peekable();
    if !candidates.clone().any(|t| t.text.contains(q)) {
        if only_others_hold(st, q) {
            return Err(crate::refusal::from_key("decisions.other_session", &[]));
        }
        if st
            .turns
            .iter()
            .filter(|t| own_turn(t))
            .any(|t| t.used && t.text.contains(q) && !crate::gates::recorded_text_is_host(&t.text))
        {
            return Err(refuse_owned(
                t("decisions.quote_used.refused", &[]),
                t("decisions.quote_used.because", &[]),
                steps_of("decisions.quote_used", 2),
                t("decisions.quote_used.worked_when", &[]),
            ));
        }
        if after_seq > 0
            && st
                .turns
                .iter()
                .filter(|t| own_turn(t))
                .any(|t| t.seq <= after_seq && !t.used && t.text.contains(q))
        {
            return Err(refuse_owned(
                t("decisions.quote_early.refused", &[]),
                t(
                    "decisions.quote_early.because",
                    &[("after_seq", &after_seq.to_string())],
                ),
                steps_of("decisions.quote_early", 2),
                t("decisions.quote_early.worked_when", &[]),
            ));
        }
    }
    if candidates.peek().is_none() {
        let cause = st.human_turns_note();
        let mut steps: Vec<String> = Vec::new();
        if let Some(c) = &cause {
            steps.push(c.clone());
        }
        steps.push(t("decisions.no_turn.step_ask", &[]));
        steps.push(t("decisions.no_turn.step_hook", &[]));
        steps.push(t("decisions.no_turn.step_quote", &[]));
        return Err(refuse_owned(
            t("decisions.no_turn.refused", &[]),
            if cause.is_some() {
                t("decisions.no_turn.because_hook", &[])
            } else {
                t("decisions.no_turn.because_wait", &[])
            },
            steps,
            t("decisions.no_turn.worked_when", &[]),
        ));
    }
    let Some(t_) = candidates.find(|t| t.text.contains(q)) else {
        let last = st
            .turns
            .iter()
            .filter(|t| own_turn(t))
            .rev()
            .find(|t| t.seq > after_seq && !t.used)
            .map(|t| t.text.clone())
            .unwrap_or_default();
        let shown: String = last.chars().take(300).collect();
        return Err(refuse_owned(
            t("decisions.quote_absent.refused", &[]),
            with_message("decisions.quote_absent.because", &shown),
            steps_of("decisions.quote_absent", 1),
            t("decisions.quote_absent.worked_when", &[]),
        ));
    };
    if let Err(why) = judge_words(&t_.text, kind, q) {
        let shown: String = t_.text.chars().take(300).collect();
        let because = raw("decisions.check_failed.because")
            .unwrap_or("")
            .replace("{why}", &why)
            .replace("{message}", &shown);
        return Err(refuse_owned(
            t("decisions.check_failed.refused", &[]),
            because,
            steps_of("decisions.check_failed", 2),
            t("decisions.check_failed.worked_when", &[]),
        ));
    }
    Ok((t_.seq, t_.text.clone()))
}

/// How many intents of the one flow have a gate of this kind in front of the human, this intent counted. A run of
/// the old flow is history and waits for nothing here.
pub fn same_light_gate_waiting(p: &Project, kind: &str) -> usize {
    same_waiting(p, |st| st.flow_positions.waits(kind))
}

/// This intent counted, plus every other intent whose own state satisfies `waits`.
fn same_waiting(p: &Project, waits: impl Fn(&State) -> bool) -> usize {
    let mut n = 1;
    for (space, intent) in crate::store::layout::intents_of(&p.root) {
        if space == p.space() && intent == p.intent() {
            continue;
        }
        let Ok(other) = p.clone().with_intent(&space, &intent) else {
            continue;
        };
        if !crate::hook::shape::writable(&other) {
            continue;
        }
        if let Ok(st) = crate::statecache::loaded::replay_of_intent(&other) {
            if waits(&st) {
                n += 1;
            }
        }
    }
    n
}

/// What a caller knows of the thing it decides, for the judge: the intents it waits in, the hash its
/// listing stored with the hash of its content now, and the ids it settles with the others that exist.
pub struct Judging {
    pub same_wait: usize,
    pub hashes: Option<(String, String)>,
    pub read_as: Vec<Named>,
    pub others: Vec<Named>,
    /// What an answer of a question box must name, in its question or itself (`Thing::settles`).
    pub settles: Vec<Vec<String>>,
    /// The caller judges the words of refusal in the message itself, by what its command leaves out.
    pub reads_refusal: bool,
}

impl Default for Judging {
    fn default() -> Judging {
        Judging {
            same_wait: 1,
            hashes: None,
            read_as: vec![],
            others: vec![],
            settles: vec![],
            reads_refusal: false,
        }
    }
}

/// The intent whose log holds a message with these words, when this intent's log does not (R-8): the
/// refusal then names the intent the message belongs to.
fn intent_of_message(p: &Project, quote: &str) -> Option<(String, String)> {
    let q = quote.trim();
    if q.is_empty() {
        return None;
    }
    for (space, intent) in crate::store::layout::intents_of(&p.root) {
        if space == p.space() && intent == p.intent() {
            continue;
        }
        let Ok(other) = p.clone().with_intent(&space, &intent) else {
            continue;
        };
        // The log of a run of the old flow is not replayed.
        if !crate::hook::shape::writable(&other) {
            continue;
        }
        if let Ok(st) = crate::statecache::loaded::replay_of_intent(&other) {
            if st.turns.iter().any(|t| own_turn(t) && t.text.contains(q)) {
                return Some((space, intent));
            }
        }
    }
    None
}

/// The "no" to a quote, with what its message decided already when that is the reason. The message may lie in another
/// log than the one that was judged: the creation of an intent takes the session to the new one, whose log does not
/// hold the words that made it. This only words a refusal, and no message is free again by it.
pub(crate) fn say_what_used_it(
    cx: &Cx,
    st: &State,
    kind: Kind,
    quote: &str,
    no: crate::refusal::Fail,
) -> crate::refusal::Fail {
    let q = quote.trim();
    if q.is_empty() || !matches!(no, crate::refusal::Fail::Refused(_)) {
        return no;
    }
    // A move with no session id takes only a message with none.
    let own =
        |t: &Turn| own_turn(t) && (kind != Kind::Switch || asking_session().is_some() || t.no_id);
    // A free message with these words was refused for a reason of its own. One that has them in other letters is
    // what the quote was meant to copy.
    let meant = q.to_lowercase();
    let free = |t: &Turn| own(t) && !t.used && t.text.to_lowercase().contains(&meant);
    if st.turns.iter().any(free) {
        return no;
    }
    let Some(what) = crate::intents::taken_for(cx, &|t| own(t) && t.text.contains(q)) else {
        return no;
    };
    let mut no = crate::refusal::from_key("decisions.quote_used", &[]);
    if let crate::refusal::Fail::Refused(r) = &mut no {
        r.because = t(
            "decisions.used.why",
            &[("because", &r.because), ("what", &what)],
        );
    }
    no
}

/// The one entry every command takes to choose the turn that decides a thing: today's choosing of
/// `pick_turn` (its refusals keep their texts), then the one judge over a thing built from the
/// project: the message is of this intent, free, after the engine asked, past the marks of a tie with
/// no words and `[human] name_same_wait`. Returns (seq, text).
pub fn decide_turn(
    cx: &mut Cx,
    st: &State,
    after_seq: u64,
    decide: Decide,
    kind: Kind,
    quote: &str,
) -> R<(u64, String)> {
    decide_turn_in(cx, st, after_seq, decide, kind, quote, Judging::default())
}

/// `decide_turn` with all the command knows of the thing.
pub fn decide_turn_in(
    cx: &mut Cx,
    st: &State,
    after_seq: u64,
    decide: Decide,
    kind: Kind,
    quote: &str,
    j: Judging,
) -> R<(u64, String)> {
    let p = &cx.project().clone();
    let st = &only_typed(p, st, quote)?;
    if let Err(e) = pick_turn(st, after_seq, decide, quote) {
        // Words recorded for another intent decide nothing here, and the refusal names that intent.
        let here = st
            .turns
            .iter()
            .any(|t| own_turn(t) && t.text.contains(quote.trim()));
        if let Some((space, intent)) = intent_of_message(p, quote).filter(|_| !here) {
            return Err(crate::refusal::from_key(
                "decisions.turn.other_intent",
                &[("intent", &intent), ("space", &space)],
            ));
        }
        return Err(say_what_used_it(cx, st, kind, quote, e));
    }
    let intent = (!p.intent().is_empty()).then(|| p.intent().to_string());
    let mut thing = Thing::new(st, quote.trim(), p.space(), intent.as_deref());
    thing.decide = decide;
    thing.listed_seq = after_seq;
    // The count a marked message reads leaves archived intents out (K-11 finding r2.1).
    thing.intents_open = intents_open_cx(cx);
    thing.same_wait = j.same_wait;
    thing.name_same_wait = p.policy.human.name_same_wait;
    if let Some((listed, now)) = j.hashes {
        thing.listed_hash = Some(listed);
        thing.current_hash = Some(now);
    }
    thing.read_as = j.read_as;
    thing.others = j.others;
    thing.settles = j.settles;
    thing.reads_refusal = j.reads_refusal;
    let turn =
        judge(&thing, kind, quote).map_err(|no| say_what_used_it(cx, st, kind, quote, no))?;
    Ok((turn.seq, turn.text))
}

/// The state without the messages that hold the quote and that the harness marks as written by itself or sent by
/// another session: they decide nothing, so an older message the human typed is taken in their place. With none left
/// the refusal names the mark. Every way to take the human's words asks this before the judge, because the mark is
/// often not there yet when the prompt hook runs.
pub fn only_typed(p: &Project, st: &State, quote: &str) -> R<State> {
    let mut out = st.clone();
    let mut mark = None;
    let holds = |t: &crate::events::Turn| !t.used && t.text.contains(quote.trim());
    for turn in out.turns.iter_mut().filter(|t| holds(t)) {
        let found = crate::gates::not_typed(p, &turn.session, &turn.prompt, &turn.text);
        turn.used = found.is_some();
        mark = found.or(mark);
    }
    match mark {
        Some(mark) if !out.turns.iter().any(holds) => Err(crate::refusal::from_key(
            "decisions.turn.not_typed",
            &[("mark", &mark)],
        )),
        _ => Ok(out),
    }
}

/// The kinds whose event the replay judges against the human's turn it cites. The one list: the recheck
/// under the log's lock (`events::refuse_used_message`) reads it through `judges_turn`, and
/// `decision_turn_ok` asserts that its caller's kind is in it (K-11 finding r5.1, R-42).
pub(crate) const TURN_JUDGED_KINDS: &[&str] = &[
    "absent.set",
    "absent.stay",
    "absent.release",
    "head.accept",
    "word.recorded",
];

/// Does the replay judge the human's turn an event of this kind cites?
pub(crate) fn judges_turn(kind: &str) -> bool {
    TURN_JUDGED_KINDS.contains(&kind)
}

/// `intents_open`, asking the command's context for the registry.
pub fn intents_open_cx(cx: &mut Cx) -> usize {
    cx.registry()
        .map(|r| r.intents.values().filter(|i| !i.archived).count())
        .unwrap_or_else(|_| crate::store::layout::intents_of(&cx.project().root).len())
        .max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_harmless_phrase_is_taken_out_only_as_it_stands_in_the_list() {
        let words = Words::of(&crate::policy::HumanPol::default());
        for fine in [
            "No problem, go ahead.",
            "Yes, no  changes needed.",
            "Not bad!",
            "Approve the changes",
            "nothing to fix",
            "Exchange items",
        ] {
            assert_eq!(words.refusal_in(fine), None, "{fine}");
        }
        for (text, word) in [
            ("No. Problem: it is slow", "no"),
            ("No, changes needed", "no"),
            ("No\nproblem", "no"),
            ("No problem, but not now", "not"),
            ("Not badly made, no", "not"),
            ("Please change  it", "change it"),
            ("It needs changes", "needs changes"),
            ("Fix N-1", "fix"),
        ] {
            assert_eq!(words.refusal_in(text).as_deref(), Some(word), "{text}");
        }
    }

    #[test]
    fn a_harmless_phrase_with_no_letter_and_no_digit_is_passed_over() {
        let human = crate::policy::HumanPol {
            harmless_phrases: [",", " . ", "-", "no problem"].map(String::from).into(),
            ..Default::default()
        };
        let words = Words::of(&human);
        assert_eq!(words.refusal_in("Fine, no problem, go on."), None);
        assert_eq!(
            words.refusal_in("Fine, but not now.").as_deref(),
            Some("not")
        );
    }

    /// The tie of the list (K-11 finding f1.2): a replay path that judges a turn for a kind outside the
    /// list stops at `decision_turn_ok`; a listed kind does not.
    #[test]
    #[should_panic(expected = "TURN_JUDGED_KINDS")]
    fn judging_a_turn_for_a_kind_outside_the_list_stops() {
        let st = State::default();
        decision_turn_ok(
            "no.such.kind",
            &st,
            &HashMap::new(),
            1,
            0,
            9,
            "q",
            Decide::Approve,
        );
    }

    #[test]
    fn the_two_kinds_of_finding_f1_1_are_in_the_list_and_a_listed_kind_is_judged() {
        let st = State::default();
        for k in TURN_JUDGED_KINDS {
            assert!(!decision_turn_ok(
                k,
                &st,
                &HashMap::new(),
                1,
                0,
                9,
                "q",
                Decide::Approve
            ));
        }
    }
}

//! The choosing of the human's turn that decides something (component: human turns and decisions).
//!
//! `judge_words` checks the words of a message, with the quote taken from it, for a kind of decision;
//! `judge` (in `turns`) is the one judge of a thing, a kind and a quote. Every command that decides on
//! the human's words asks `decide_turn`, which chooses the turn as `pick_turn` always did and then
//! asks `judge`. The replay of a decision in `events.rs` asks `decision_turn_ok`, which keeps to the
//! position and the words: the intent registry and the per-intent logs the other checks need are not
//! there at replay (a later unit).

pub mod audit;
mod names;
mod turns;

pub use names::{holds_name, holds_space, names_space_loosely};
pub use turns::{judge, switch_turn, switch_turn_for, Kind, Named, Thing};
// (Judging is defined below.)

use crate::events::{State, Turn};
use crate::refusal::{refuse_owned, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::{raw, t};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// What a human act decides, which sets the words it must hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decide {
    Approve,
    Reject,
    /// A test-mode grant: an approval that also has to speak of a test run.
    Grant,
}

/// The policy's word lists, as the engine reads a message.
#[derive(Clone, Debug, Default)]
pub struct Words {
    pub approve: Vec<String>,
    pub refuse: Vec<String>,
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
fn first_hit(text: &str, list: &[String]) -> Option<String> {
    let lower = text.replace('\u{2019}', "'").to_lowercase();
    let toks = tokens_of(text);
    for w in list {
        let w = w.to_lowercase();
        if w.contains(' ') {
            if lower.contains(&w) {
                return Some(w);
            }
        } else if toks.contains(&w) {
            return Some(w);
        }
    }
    toks.iter().find(|t| t.ends_with("n't")).cloned()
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
/// ("the message also contains: not"). Shown beside the decision in `bf gate status` and on the gate
/// page, so the human can see what the conductor read as a decision.
pub fn caution(text: &str, kind: Decide, w: &Words) -> String {
    let (list, what) = match kind {
        Decide::Approve | Decide::Grant => (&w.refuse, "decisions.caution.can_mean_no"),
        Decide::Reject => (&w.approve, "decisions.caution.can_mean_yes"),
    };
    match first_hit(text, list) {
        Some(h) => t(
            "decisions.caution.line",
            &[("what", &t(what, &[])), ("word", &h)],
        ),
        None => String::new(),
    }
}

/// The one judge of the human's words. `thing` is the human's whole message, `quote` the words the
/// conductor took as the decision. The engine checks only what it can check: the quote is in the
/// message, an approval is not a question, and a test-mode grant speaks of a test run. It does not
/// decide what the human meant; the quote and the message are stored and shown (see `caution`).
pub fn judge_words(thing: &str, kind: Decide, quote: &str) -> Result<(), String> {
    let q = quote.trim();
    if q.is_empty() || !thing.contains(q) {
        return Err(t("decisions.judge.not_in_message", &[]));
    }
    match kind {
        Decide::Approve | Decide::Grant => {
            if q.ends_with('?') {
                return Err(t("decisions.judge.question_not_approval", &[]));
            }
            if only_questions(thing) {
                return Err(t("decisions.judge.only_questions", &[]));
            }
            if kind == Decide::Grant {
                let lower = thing.to_lowercase();
                if !(lower.contains("test") || lower.contains("simulat")) {
                    return Err(t("decisions.judge.grant_needs_test", &[]));
                }
            }
            Ok(())
        }
        Decide::Reject => Ok(()),
    }
}

/// Is this message, with this quote, a decision of the given kind? Today's entry of the judge, kept
/// for the callers that pass the word lists (the lists change nothing in the judging).
pub fn check_decision(text: &str, quote: &str, kind: Decide, _w: &Words) -> Result<(), String> {
    judge_words(text, kind, quote)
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

/// One message of the human that settles several findings at once (R-30, D-13, D-25): while a command
/// holds it, the message it names may be used by each decision of that command, and the judge reads the
/// ids of the whole message as what the words are read as.
#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub turn: u64,
    /// The ids the words are read as, as an event stores them.
    pub read_as: Vec<String>,
    /// The same ids as the judge checks them in the words.
    pub read_named: Vec<Named>,
    pub others: Vec<Named>,
}

thread_local! {
    static BATCH: std::cell::RefCell<Option<Batch>> = const { std::cell::RefCell::new(None) };
}

/// The log position of the message the command in hand settles several findings with, if any.
pub fn batch_turn() -> Option<u64> {
    BATCH.with(|b| b.borrow().as_ref().map(|x| x.turn))
}

fn batch_get() -> Option<Batch> {
    BATCH.with(|b| b.borrow().clone())
}

/// The ids the words are read as, as an event stores them: those of the whole message, each naming its
/// review (`K-1/r1.2`), while a command settles several findings with one message; else the command's own.
pub fn read_as_stored(own: &[String]) -> Vec<String> {
    batch_get()
        .map(|b| b.read_as)
        .unwrap_or_else(|| own.to_vec())
}

/// Run `f` with the message of `batch` open to every decision it takes.
pub fn with_batch<T>(batch: Batch, f: impl FnOnce() -> T) -> T {
    BATCH.with(|b| *b.borrow_mut() = Some(batch));
    let r = f();
    BATCH.with(|b| *b.borrow_mut() = None);
    r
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
    asking_session().is_none_or(|id| t.session == id)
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
    let open_batch = batch_turn();
    let mut candidates = st
        .turns
        .iter()
        .filter(|t| own_turn(t))
        .rev()
        .filter(|t| t.seq > after_seq && (!t.used || open_batch == Some(t.seq)))
        .peekable();
    if !candidates.clone().any(|t| t.text.contains(q)) {
        if only_others_hold(st, q) {
            return Err(crate::refusal::from_key("decisions.other_session", &[]));
        }
        if st.turns.iter().filter(|t| own_turn(t)).any(|t| {
            t.used
                && open_batch != Some(t.seq)
                && t.text.contains(q)
                && !crate::gates::recorded_text_is_host(&t.text)
        }) {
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

/// How many intents wait with the same open gate kind as this one, this intent counted (D-57).
pub fn same_gate_waiting(p: &Project, gate_kind: &str) -> usize {
    same_waiting(p, |st| {
        st.gates
            .iter()
            .any(|g| g.kind == gate_kind && g.status == "open")
    })
}

/// How many intents hold a merge waiting for the human (a checkpoint sync that is open or parked),
/// this intent counted.
pub fn same_merge_waiting(p: &Project) -> usize {
    same_waiting(p, |st| st.sync_open.is_some())
}

/// How many intents hold any of these findings open in a parked unit, this intent counted.
pub fn same_finding_waiting(p: &Project, ids: &[String]) -> usize {
    same_waiting(p, |st| {
        st.units
            .values()
            .any(|u| u.open_findings.iter().any(|f| ids.contains(f)))
    })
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
}

impl Default for Judging {
    fn default() -> Judging {
        Judging {
            same_wait: 1,
            hashes: None,
            read_as: vec![],
            others: vec![],
        }
    }
}

impl Judging {
    /// The ids a command settles, as what the words are read as, and every other id that exists, as
    /// the ones the message may not name instead (D-52, TH-6).
    pub fn for_ids<I: IntoIterator<Item = String>>(settles: &[String], all: I) -> Judging {
        let others: std::collections::BTreeSet<String> = all
            .into_iter()
            .filter(|id| !id.is_empty() && !settles.contains(id))
            .collect();
        Judging {
            read_as: settles.iter().map(|s| Named::id(s)).collect(),
            others: others.iter().map(|s| Named::id(s)).collect(),
            ..Judging::default()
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
        if let Ok(st) = crate::statecache::loaded::replay_of_intent(&other) {
            if st.turns.iter().any(|t| own_turn(t) && t.text.contains(q)) {
                return Some((space, intent));
            }
        }
    }
    None
}

/// The one entry every command takes to choose the turn that decides a thing: today's choosing of
/// `pick_turn` (its refusals keep their texts), then the one judge over a thing built from the
/// project: the message is of this intent, free, after the engine asked, past the marks of a tie with
/// no words and `[human] name_same_wait`. Returns (seq, text).
pub fn decide_turn(
    p: &Project,
    st: &State,
    after_seq: u64,
    decide: Decide,
    kind: Kind,
    quote: &str,
) -> R<(u64, String)> {
    decide_turn_in(p, st, after_seq, decide, kind, quote, Judging::default())
}

/// `decide_turn` for a step that waits in `same_wait` intents at once (this one counted).
pub fn decide_turn_with(
    p: &Project,
    st: &State,
    after_seq: u64,
    decide: Decide,
    kind: Kind,
    quote: &str,
    same_wait: usize,
) -> R<(u64, String)> {
    let j = Judging {
        same_wait,
        ..Judging::default()
    };
    decide_turn_in(p, st, after_seq, decide, kind, quote, j)
}

/// `decide_turn` with all the command knows of the thing. This is the thin form of C-66: it builds a
/// context with no cache for its one call, until the callers of it take the command's context.
pub fn decide_turn_in(
    p: &Project,
    st: &State,
    after_seq: u64,
    decide: Decide,
    kind: Kind,
    quote: &str,
    j: Judging,
) -> R<(u64, String)> {
    let mut cx = Cx::uncached(p);
    decide_turn_in_cx(&mut cx, st, after_seq, decide, kind, quote, j)
}

/// `decide_turn_in`, asking the command's context for the intents that are open.
pub fn decide_turn_in_cx(
    cx: &mut Cx,
    st: &State,
    after_seq: u64,
    decide: Decide,
    kind: Kind,
    quote: &str,
    mut j: Judging,
) -> R<(u64, String)> {
    let p = &cx.project().clone();
    if let Some(b) = batch_get() {
        j.read_as = b.read_named;
        j.others = b.others;
    }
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
        return Err(e);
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
    let turn = judge(&thing, kind, quote)?;
    Ok((turn.seq, turn.text))
}

/// What the replay of a decision event leaves for the loop of `replay_log_with`.
pub(crate) enum Flow {
    /// The event is taken in.
    Done,
    /// The event is ignored: the loop goes to the next one.
    Skip,
}

/// The kinds whose event the replay judges against the human's turn with `decision_turn_ok` (events.rs).
/// The one list: the recheck under the log's lock (`events::refuse_used_message`) reads it through
/// `judges_turn`, and `decision_turn_ok` asserts that its caller's kind is in it (K-11 finding r5.1, R-42).
pub(crate) const TURN_JUDGED_KINDS: &[&str] = &[
    "gate.approve",
    "gate.reject",
    "testmode.grant",
    "wave.set",
    "unitchecks.set",
    "checks.set",
    "unit.scope.revert",
    "checkpoint.sync.open",
    "checkpoint.sync.release",
    "checkpoint.check.accept",
    "checkpoint.check.rerun",
    "checkpoint.check.human_skip",
    "checkpoint.check.flaky",
    "checkpoint.sync",
    "checkpoint.fix.open",
    "checkpoint.fix.release",
    "checkpoint.fix.design.approve",
    "checkpoint.fix.design.redo",
    "checkpoint.fix.abort",
    "checkpoint.fix.add",
    "checkpoint.finding.settle",
    "checkpoint.fix.finding.settle",
    "unit.finding.accept",
    "checkpoint.review.release",
    "checkpoint.review.ask",
    "gate.skip",
    "legal.accept",
    "designer.lift",
    "review.finding.accept",
    "design-review.release",
    "unit.release",
    "tokens.reset",
    "policy.accept",
    "head.accept",
    "checkpoint.review.done",
    "mockup.unreadable",
];

/// Does the replay judge the human's turn this event cites? True for the kinds of `TURN_JUDGED_KINDS`
/// and for the kinds `replays` takes.
pub(crate) fn judges_turn(kind: &str) -> bool {
    TURN_JUDGED_KINDS.contains(&kind) || replays(kind)
}

/// Does the replay judge the human's turn this one event cites? The kinds of `judges_turn`, except that a
/// review round's end judges a turn only when the human aborted it (K-11 finding r6.1).
pub(crate) fn judges_event(kind: &str, data: &Value) -> bool {
    if kind == "checkpoint.review.done" {
        return data["aborted_by_human"].as_bool().unwrap_or(false);
    }
    // The abort of a fix with no built round cites no turn (R-40).
    if kind == "checkpoint.fix.abort" {
        return data.get("turn").is_some();
    }
    judges_turn(kind)
}

/// The kinds `replay` takes: the events of absence (U-67), the judge's events on amendments and on
/// findings (U-74) and the approval of an amendment, by the human or by the judge.
pub(crate) fn replays(kind: &str) -> bool {
    matches!(
        kind,
        "absent.session"
            | "absent.set"
            | "absent.stay"
            | "absent.release"
            | "amend.judge"
            | "amend.judge.token"
            | "amend.judge.failed"
            | "amend.judge.seen"
            | "amend.approve"
            | "finding.judge.token"
            | "finding.judge"
            | "finding.judge.failed"
            | "finding.judge.seen"
            | "release.judge.token"
            | "release.judge"
            | "release.judge.failed"
    )
}

/// The one replay entry of the decision events: the loop of `replay_log_with` hands each event of
/// `replays` kind here. The behaviour is the loop's own, moved as it was.
pub(crate) fn replay(
    st: &mut State,
    turn_ix: &HashMap<u64, usize>,
    ev: &Value,
    seq: u64,
    at: &String,
) -> Flow {
    let sv = |k: &str| ev.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    match ev["kind"].as_str().unwrap_or("") {
        "absent.session" | "absent.set" | "absent.stay" | "absent.release" => {
            let was_on = st.absent.on;
            crate::absent::replay(st, turn_ix, ev, seq, at);
            if was_on && !st.absent.on {
                crate::judge::void_absent_turns(st);
            }
        }
        "amend.judge" => {
            let id = sv("amend");
            let verdict = sv("verdict");
            let fp = sv("fingerprint");
            let ok = st.amends.iter().any(|a| {
                a.id == id
                    && a.status == "narrowed"
                    && a.fingerprint == fp
                    && !a.from_design
                    && !a.human_only
                    && crate::judge::turn_mode_ok(st, a, &fp)
            }) && matches!(verdict.as_str(), "go" | "ask");
            if !ok {
                st.ignored.push(crate::strings::t(
                    "events.k2.ignored.judge_verdict",
                    &[("seq", &seq.to_string())],
                ));
                return Flow::Skip;
            }
            if let Some(a) = st.amends.iter_mut().find(|a| a.id == id) {
                a.verdict = Some(json!({
                    "verdict": verdict, "reasons": ev["reasons"], "model": ev["model"],
                    "seq": seq, "fingerprint": fp,
                }));
            }
            crate::judge::end_turn(st, &id, &fp, verdict == "go");
        }
        "amend.judge.token" => {
            let id = sv("amend");
            let mode = if sv("mode") == crate::judge::MODE_ABSENT && st.absent.on {
                crate::judge::MODE_ABSENT
            } else {
                ""
            };
            if let Some(a) = st.amends.iter_mut().find(|a| a.id == id) {
                let ids: Vec<String> = a
                    .changes
                    .iter()
                    .filter_map(|c| c["id"].as_str().map(String::from))
                    .collect();
                a.judge_turns
                    .push(json!({"fingerprint": sv("fingerprint"), "seq": seq,
                    "at": at, "mode": mode, "limit": ev["limit"].as_u64().unwrap_or(0),
                    "ids": ids}));
            } else {
                st.ignored.push(crate::strings::t(
                    "events.k2.ignored.judge_token",
                    &[("seq", &seq.to_string())],
                ));
            }
        }
        "amend.judge.failed" => {
            let id = sv("amend");
            let fp = sv("fingerprint");
            if let Some(a) = st.amends.iter_mut().find(|a| a.id == id) {
                a.failed = Some(json!({
                    "fingerprint": fp, "reason": sv("reason"), "seq": seq,
                }));
                crate::judge::end_turn(st, &id, &fp, false);
            } else {
                st.ignored.push(crate::strings::t(
                    "events.k2.ignored.judge_failed",
                    &[("seq", &seq.to_string())],
                ));
            }
        }
        "amend.judge.seen" => {
            let tseq = ev["turn"].as_u64().unwrap_or(0);
            let mut ids: Vec<String> = crate::store::str_list(ev, "amends");
            if ids.is_empty() {
                ids.push(sv("amend"));
            }
            // The latest verdict or failure of any of them: the human's words come after it.
            let mut after: Option<u64> = Some(0);
            for id in &ids {
                let one = st
                    .amends
                    .iter()
                    .find(|a| a.id == *id)
                    .map(|a| {
                        [
                            a.verdict.as_ref().and_then(|v| v["seq"].as_u64()),
                            a.failed.as_ref().and_then(|v| v["seq"].as_u64()),
                        ]
                        .into_iter()
                        .flatten()
                        .max()
                    })
                    .unwrap_or(None);
                after = match (after, one) {
                    (Some(x), Some(y)) => Some(x.max(y)),
                    _ => None,
                };
            }
            let Some(after) = after else {
                st.ignored.push(crate::strings::t(
                    "events.k2.ignored.judge_seen_none",
                    &[("seq", &seq.to_string())],
                ));
                return Flow::Skip;
            };
            if !decision_turn_ok(
                ev["kind"].as_str().unwrap_or(""),
                st,
                turn_ix,
                tseq,
                after,
                seq,
                &sv("quote"),
                Decide::Approve,
            ) {
                st.ignored.push(crate::strings::t(
                    "events.k2.ignored.judge_seen_turn",
                    &[("seq", &seq.to_string())],
                ));
                return Flow::Skip;
            }
            st.turns[turn_ix[&tseq]].used = true;
            for id in &ids {
                if let Some(a) = st.amends.iter_mut().find(|a| a.id == *id) {
                    a.seen = true;
                }
                st.judged_unseen.retain(|x| x != id);
                st.asked.retain(|_, a| a != id);
            }
        }
        "amend.approve" => {
            let id = sv("amend");
            let tseq = ev["turn"].as_u64().unwrap_or(0);
            let by_judge = sv("by") == "judge";
            let changed = st
                .amends
                .iter()
                .find(|a| a.id == id)
                .map(|a| a.changed_seq)
                .unwrap_or(0);
            if by_judge {
                // Counts only where the judge module says so (a stub that says no until its unit).
                if !crate::judge::approve_counts(st, ev) {
                    st.ignored.push(crate::strings::t(
                        "events.k2.ignored.judge_approve",
                        &[("seq", &seq.to_string())],
                    ));
                    return Flow::Skip;
                }
            } else if !decision_turn_ok(
                ev["kind"].as_str().unwrap_or(""),
                st,
                turn_ix,
                tseq,
                changed,
                seq,
                &sv("quote"),
                Decide::Approve,
            ) {
                st.ignored.push(crate::strings::t(
                    "events.k2.ignored.amend_approve_turn",
                    &[("seq", &seq.to_string())],
                ));
                return Flow::Skip;
            }
            if let Some(a) = st
                .amends
                .iter_mut()
                .find(|a| a.id == id && a.status == "narrowed")
            {
                a.status = "approved".into();
                st.amend_approved_seq = seq;
                if by_judge {
                    a.judged = true;
                    a.seen = false;
                    st.judged_unseen.push(id.clone());
                    if st.absent.on {
                        st.judged_absent.insert(id.clone());
                    }
                }
                if let Some(c) = ev.get("content").and_then(|c| c.as_object()) {
                    let m: BTreeMap<String, Value> =
                        c.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                    for (k, v) in &m {
                        st.approved_content.insert(k.clone(), (seq, v.clone()));
                    }
                    a.approved = Some(m);
                }
                if !by_judge {
                    st.turns[turn_ix[&tseq]].used = true;
                }
                // The findings it answers wait for the units it re-opens or adds to land again (R-38).
                let answers = st
                    .amends
                    .iter()
                    .find(|x| x.id == id)
                    .map(|x| x.answers.clone())
                    .unwrap_or_default();
                if !answers.is_empty() {
                    let mut units = crate::store::str_list(ev, "reopen_units");
                    // A unit the amendment names or lists among its changes that has not landed is one it adds.
                    if let Some(a) = st.amends.iter().find(|x| x.id == id) {
                        let named = a.ids.iter().cloned().chain(
                            a.changes
                                .iter()
                                .filter_map(|c| c["id"].as_str().map(String::from)),
                        );
                        for u in named.filter(|u| u.starts_with("U-")) {
                            let landed = st.units.get(&u).is_some_and(|x| {
                                matches!(x.state.as_str(), "landed" | "reviewed" | "review")
                            });
                            if !landed {
                                units.push(u);
                            }
                        }
                    }
                    units.sort();
                    units.dedup();
                    st.amend_pending.push(crate::events::AmendPending {
                        amend: id.clone(),
                        answers,
                        units,
                        done: false,
                    });
                }
                // The approved amendment re-opens what it touches: the units go back to work (what
                // they landed stays in the log), the checkpoints open again, and the receipts for
                // the changed checks that exist now stop counting.
                for uid in crate::store::str_list(ev, "reopen_units") {
                    if let Some(u) = st.units.get_mut(&uid) {
                        if matches!(u.state.as_str(), "landed" | "reviewed" | "review") {
                            u.state = "running".into();
                        }
                        u.rounds = 0;
                        u.attempts = 0;
                        u.reopened_by = id.clone();
                        u.last_seq = seq;
                        u.last_at = at.clone();
                    }
                }
                crate::scope::unblock::replay(st, ev, &id, seq, at);
                for k in crate::store::str_list(ev, "reopen_checkpoints") {
                    st.closed.remove(&k);
                }
                let floor = ev["receipt_floor"].as_u64().unwrap_or(0);
                for c in crate::store::str_list(ev, "reopen_checks") {
                    let e = st.reopen_floor.entry(c.clone()).or_insert(0);
                    if floor >= *e {
                        st.reopen_by.insert(c, id.clone());
                    }
                    *e = (*e).max(floor);
                }
            }
        }
        "finding.judge.token" => crate::judge::findings::replay_token(st, ev, seq),
        "finding.judge" => crate::judge::findings::replay_verdict(st, ev, seq),
        "finding.judge.failed" => crate::judge::findings::replay_failed(st, ev, seq),
        "finding.judge.seen" => crate::judge::findings::replay_seen(st, turn_ix, ev, seq),
        "release.judge.token" => crate::judge::release::replay_token(st, ev, seq),
        "release.judge" => crate::judge::release::replay_verdict(st, ev, seq),
        "release.judge.failed" => crate::judge::release::replay_failed(st, ev, seq),
        _ => {}
    }
    Flow::Done
}

/// The intents not archived: the count a message that carries a mark reads (K-11 finding r2.1).
/// This is the thin form of C-66: it builds a context with no cache for its one call.
pub fn intents_open(p: &Project) -> usize {
    intents_open_cx(&mut Cx::uncached(p))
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
        assert!(judges_turn("checkpoint.fix.finding.settle"));
        assert!(judges_turn("unit.finding.accept"));
    }
}

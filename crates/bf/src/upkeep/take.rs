//! Taking a log as it stands, on the human's words: what does not verify is sealed again under this machine's key.

use super::told;
use crate::context::record::{append, append_to, write_waiting};
use crate::decisions::Decide;
use crate::events::hooklog;
use crate::log::append::{Event, Scope};
use crate::log::damage::is_short;
use crate::log::load::{load_log, load_log_at, load_log_unlocked, load_whole, Log};
use crate::log::seals::{chain_again, Seals};
use crate::log::taking::{
    damaged_lines, settled, settled_log, Settled, DAMAGED, REPLACED, REPLACED_AT, TAKING, UNSEALED,
};
use crate::project::head::{lock_repos, write_head, write_head_at, write_note_accepted};
use crate::refusal::R;
use crate::state::fold::{replay_log, replay_log_with};
use crate::state::rulefiles::in_force as rulefile;
use crate::statecache::Cx;
use crate::store::head::{self, read_head, read_head_at, Head, Place, RepoHead};
use crate::store::Project;
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The message that takes the logs, by its number, when it lies in the workspace log or waits for it: a session that works
/// on no intent names one on the command, and its messages go there. None when the intent's log has words of this session.
fn words_in_the_workspace(cx: &Cx, quote: &str, faults: &mut [told::Fault]) -> R<Option<u64>> {
    let p = cx.project();
    let Some(me) = crate::decisions::asking_session() else {
        return Ok(None);
    };
    let own = |e: &Value| e["kind"] == "human.turn" && e["session"] == me.as_str();
    let of = |q: &Project, place: Place| -> R<Log> {
        Ok(with_waiting(
            q,
            &settled_log(q, place, &load_whole(q, place)?)?,
        ))
    };
    let in_the_intent = of(p, Place::Intent)?;
    if in_the_intent.events.iter().any(own) {
        return Ok(None);
    }
    let mut w = p.clone();
    w.layout.intent = None;
    let then = of(&w, Place::Workspace)?;
    if !then.events.iter().any(own) {
        return Ok(None);
    }
    let (_, st) = crate::decisions::message::turns_in(&w, &then, None);
    let kind = crate::decisions::Kind::Release;
    let (turn, _) =
        crate::decisions::decide_turn(&mut cx.at(&w), &st, 0, Decide::Approve, kind, quote)?;
    told::words_take_a_log(p, &st, turn, faults)?;
    told::answers(p, &message_of(&then, turn), faults)?;
    write_waiting(&w, Place::Workspace)?;
    Ok(Some(turn))
}

/// The log as it would stand with the messages that wait in the spool written after it.
fn with_waiting(p: &Project, log: &Log) -> Log {
    let mut then = log.clone();
    for mut e in crate::turn_spool::spooled_for(p, log) {
        e["seq"] = json!(then.events.len() as u64 + 1);
        then.events.push(e);
    }
    then
}

/// The message of the human that takes the log of `place` as it stands and that no taking used yet, as they typed it. It
/// waits for that log, or it lies in any log of the project and came after its session was told of this one: the messages of
/// a session go to the log that the session works on. Each log is judged by itself, as a taking judges it, so what the
/// human says in another one sets no word aside.
pub(crate) fn word_that_takes(p: &Project, place: Place) -> R<Option<String>> {
    let mut logs = vec![(p.clone(), Place::Workspace)];
    for (space, intent) in crate::store::layout::intents_of(&p.root) {
        logs.push((p.clone().with_intent(&space, &intent)?, Place::Intent));
    }
    let here = place.log_path(p);
    // An intent whose whole folder is gone is in no list.
    if !logs.iter().any(|(q, place)| place.log_path(q) == here) {
        logs.push((p.clone(), place));
    }
    // Where they cannot be told, as in a clone without the whole history, the sentence alone still counts.
    let faults = told::faults(p).unwrap_or_default();
    for (q, of) in logs {
        // A run of the old flow is history, and no session of this flow writes to it.
        let is_old = crate::hook::shape::of_log(&of.log_path(&q)) == crate::hook::shape::Shape::Old;
        if of == Place::Intent && is_old {
            continue;
        }
        let log = settled_log(&q, of, &load_whole(&q, of)?)?;
        let then = with_waiting(&q, &log);
        let waits_for_it = of.log_path(&q) == here;
        let counts = |i: usize, e: &Value| {
            let waits = waits_for_it && i >= log.events.len();
            e["kind"] == "human.turn" && (waits || told::came_after_it_was_told(p, place, e))
        };
        let all = then.events.iter().enumerate();
        let words: Vec<&Value> = all.filter(|(i, e)| counts(*i, e)).map(|(_, e)| e).collect();
        if words.is_empty() {
            continue;
        }
        let st = replay_log(&then);
        let takes = |e: &&&Value| {
            let seq = e["seq"].as_u64().unwrap_or(0);
            told::words_take_a_log(p, &st, seq, &faults).is_ok()
        };
        if let Some(word) = words.iter().rev().find(takes) {
            return Ok(Some(word["text"].as_str().unwrap_or("").trim().to_string()));
        }
    }
    Ok(None)
}

/// The line of a message, by the number that a replay of this log gives it.
fn message_of(log: &Log, turn: u64) -> Value {
    let at = turn as usize - 1;
    log.events.get(at).cloned().unwrap_or_default()
}

/// The message whose words take the log of the intent, by its number, and whether it lies in the workspace log. It stands
/// in its log after this, and `log` is read again when it was written to it.
fn words_that_take(
    cx: &Cx,
    quote: &str,
    log: &mut Log,
    faults: &mut [told::Fault],
) -> R<(u64, bool)> {
    let p = cx.project();
    let judge = |log: &Log, faults: &[told::Fault]| {
        let kind = crate::decisions::Kind::Release;
        let st = replay_log(log);
        let turn =
            crate::decisions::decide_turn(&mut cx.at(p), &st, 0, Decide::Approve, kind, quote)?;
        told::words_take_a_log(p, &st, turn.0, faults)?;
        R::Ok(turn)
    };
    // A log that is shorter than its head takes no message, so the words that accept it wait in the spool. They
    // are judged there first: a message that decides nothing keeps its place until the file is put back.
    let elsewhere = words_in_the_workspace(cx, quote, faults)?;
    if elsewhere.is_some() {
        // They were judged there.
    } else if is_short(p, Place::Intent, log) {
        let then = with_waiting(p, &settled_log(p, Place::Intent, log)?);
        let turn = judge(&then, faults)?.0;
        told::answers(p, &message_of(&then, turn), faults)?;
        write_waiting(p, Place::Intent)?;
        *log = load_log(p)?;
    } else {
        let log = settled_log(p, Place::Intent, log)?;
        let turn = judge(&log, faults)?.0;
        told::answers(p, &message_of(&log, turn), faults)?;
    }
    let turn = match elsewhere {
        Some(turn) => turn,
        None => judge(&settled_log(p, Place::Intent, log)?, faults)?.0,
    };
    Ok((turn, elsewhere.is_some()))
}

/// The human also accepts where each repository's main branch stands now, under the branch name
/// the config files give.
fn main_branches_now(p: &Project, old: &Head) -> BTreeMap<String, RepoHead> {
    let mut repos = old.repos.clone();
    for r in &p.repos {
        let e = repos.entry(r.name.clone()).or_default();
        e.branch = Some(r.configured.clone());
        if crate::gitx::branch_exists(&r.path, &r.configured) {
            if let Ok(c) = crate::gitx::must(&r.path, &["rev-parse", &r.configured]) {
                e.commit = Some(c);
            }
        }
    }
    repos
}

/// `bf head accept`: the human takes the log as it now stands. The whole log is chained again under
/// the current key and the head is set to its end. Receipts sealed with a key that is gone must be run again.
pub fn accept_head(cx: &Cx, quote: &str) -> R<Value> {
    let p = cx.project();
    let _kept = crate::gitx::remember();
    // The log of a run of the old flow is history: nothing here reads it as this flow's, or writes it again.
    let is_old = crate::hook::shape::of_log(&p.log_path()) == crate::hook::shape::Shape::Old;
    if is_old && told::first_line_unread(p)?.is_none() {
        return Err(crate::refusal::from_key("events.old_run", &[]));
    }
    let mut faults = told::faults_to_take(p)?;
    let mut log = load_log(p)?;
    let was = replaced_by(p, Place::Intent, &log, false);
    // The words take away what stands behind the last line break when they are written, so it is read before.
    let mut damaged = damaged_lines(p, Place::Intent)?;
    let (turn, is_elsewhere) = words_that_take(cx, quote, &mut log, &mut faults)?;
    let key = p.read_key().ok_or_else(|| crate::reader::no_write(p))?;
    let _repo_locks = if crate::lock::repo_held() {
        Vec::new()
    } else {
        lock_repos(p, &p.repos, "lock.step.note_main_branch")?
    };
    // The workspace log is one of the logs a command needs whole, so it is taken in the same step. Its lock
    // ranks before the lock of the intent's log.
    let text_of = |place: Place| {
        let one = faults.iter().find(|f| f.place == place);
        one.map(told::Fault::text)
    };
    let workspace = accept_workspace(p, &key, text_of(Place::Workspace))?;
    let lock = Place::Intent.lock(p)?;
    let hold = crate::loadstats::hold();
    let more = damaged_lines(p, Place::Intent)?;
    damaged.extend(
        more.into_iter()
            .filter(|l| !damaged.contains(l))
            .collect::<Vec<_>>(),
    );
    let taken = settled(p, Place::Intent, &key, &log.events)?;
    let (checks, ends) = checks_unproven(&taken);
    let unsealed = taken.taken_out;
    log.events = taken.events;
    add_lines(p, Place::Intent, &mut log, ends);
    if !(damaged.is_empty() && unsealed.is_empty()) {
        crate::project::kept::keep_whole(p, &Place::Intent.log_path(p))?;
    }
    let prev = chain_again(p, Place::Intent, &log, &key)?;
    crate::log::open_copy::forget(p, Place::Intent);
    let old = read_head(p).unwrap_or_default();
    let repos = main_branches_now(p, &old);
    write_note_accepted(p, &old.repos, &repos)?;
    write_head(
        p,
        &Head {
            count: log.events.len() as u64,
            last_hash: prev,
            repos,
            policy_hash: old.policy_hash.clone(),
            policy_at: old.policy_at,
            ..Default::default()
        },
    )?;
    drop(hold);
    drop(lock);
    let mut line = json!({"turn": turn, "quote": quote, "events": log.events.len(), "head_was": old.count,
        "problem": text_of(Place::Intent).or(log.head_error).or(log.chain_error),
        "workspace_events": workspace.as_ref().map(|w| w.events),
        "workspace_problem": workspace.as_ref().map(|w| w.problem.clone())});
    join_fields(&mut line, was);
    if !damaged.is_empty() {
        line[DAMAGED] = json!(damaged);
    }
    if !unsealed.is_empty() {
        line[UNSEALED] = json!(unsealed);
    }
    if is_elsewhere {
        line["log"] = json!(head::WORKSPACE_WORD);
    }
    let ev = append(p, "head.accept", line)?;
    damaged.extend(workspace.iter().flat_map(|w| w.damaged.clone()));
    Ok(
        json!({"accepted": true, "problems": faults.iter().map(told::Fault::text).collect::<Vec<_>>(),
        "events": log.events.len() + 1, "event": ev["seq"],
        "workspace_events": workspace.as_ref().map(|w| w.events),
        DAMAGED: damaged.len(),
        "checks_ended": checks,
        "rules_taken": workspace.as_ref().map(|w| w.rules.clone()).unwrap_or_default(),
        "rules_later": workspace.as_ref().map(|w| w.rules_later.clone()).unwrap_or_default(),
        "hooks_ended": workspace.map(|w| w.ended).unwrap_or_default()}),
    )
}

/// `bf head accept` in a session that works on no intent: the human takes the workspace log alone, with words of
/// that session, which lie in the workspace log. The logs of the intents are taken in a session of each.
pub fn accept_workspace_log(cx: &Cx, quote: &str) -> R<Value> {
    let p = cx.project();
    let mut faults = told::faults_to_take(p)?;
    // A log that does not verify takes no message, so the words wait in the spool and are judged there first.
    let log = load_whole(p, Place::Workspace)?;
    let then = with_waiting(p, &settled_log(p, Place::Workspace, &log)?);
    let (place, st) = crate::decisions::message::turns_in(p, &then, None);
    let kind = crate::decisions::Kind::Release;
    let (turn, _) =
        crate::decisions::decide_turn(&mut cx.at(p), &st, 0, Decide::Approve, kind, quote)?;
    told::words_take_a_log(p, &st, turn, &faults)?;
    told::answers(p, &message_of(&then, turn), &mut faults)?;
    let Some(key) = p.read_key() else {
        return Err(crate::reader::no_write(p));
    };
    let TakenLog {
        events,
        problem,
        ended,
        rules,
        rules_later,
        damaged,
        ..
    } = {
        // The words lie in the log before it is sealed anew.
        write_waiting(p, Place::Workspace)?;
        accept_workspace(p, &key, faults.first().map(told::Fault::text))?.unwrap_or_default()
    };
    append_to(
        p,
        &Scope::Workspace,
        Event::new(
            "head.accept",
            json!({"turn": turn, "log": place, "quote": quote, "events": events, "problem": problem, TAKING: true}),
        ),
    )?;
    Ok(
        json!({"accepted": true, "problems": faults.iter().map(told::Fault::text).collect::<Vec<_>>(),
        "workspace_events": events, "hooks_ended": ended,
        DAMAGED: damaged.len(), "rules_taken": rules, "rules_later": rules_later}),
    )
}

/// The workspace log as the human took it.
#[derive(Default)]
pub(crate) struct TakenLog {
    pub(crate) events: usize,
    /// What was wrong with it.
    problem: String,
    /// The entries of the hook table that were ended, each with what it ran.
    pub(crate) ended: Vec<String>,
    /// The checks and the commands of duties that were ended, each with what it ran.
    pub(crate) checks: Vec<String>,
    /// The rule files whose accepted text this machine's key had not sealed.
    pub(crate) rules: Vec<String>,
    /// Those that only a turn on the state branch brings on the human's list.
    pub(crate) rules_later: Vec<String>,
    /// The text of each line that could not be read.
    pub(crate) damaged: Vec<String>,
}

fn join_fields(line: &mut Value, more: Value) {
    if let (Some(line), Value::Object(more)) = (line.as_object_mut(), more) {
        line.extend(more);
    }
}

/// What a `head.accept` line says of the log it replaces.
fn replaced_by(p: &Project, place: Place, log: &Log, was_told: bool) -> Value {
    let seal = log.events.last().and_then(|e| e["h"].as_str());
    let mut out = json!({});
    if let Some(seal) = seal {
        out[REPLACED] = json!(seal);
    }
    match crate::history::witness::commits_known(p, place, was_told).as_slice() {
        [] => {}
        [one] => out[REPLACED_AT] = json!(one),
        all => out[REPLACED_AT] = json!(all),
    }
    out
}

/// Take the workspace log as it stands when it does not verify, as after `bf init --new-key`: how many events
/// it holds and what was wrong. A workspace log that verifies, or that does not exist, is left alone.
fn accept_workspace(p: &Project, key: &str, told: Option<String>) -> R<Option<TakenLog>> {
    if !workspace_is_known(p) {
        return Ok(None);
    }
    let _lock = Place::Workspace.lock(p)?;
    let _hold = crate::loadstats::hold();
    let mut log = load_log_unlocked(p, Place::Workspace)?;
    let Some(problem) = log.chain_error.clone().or(log.head_error.clone()) else {
        return Ok(None);
    };
    let problem = told.unwrap_or(problem);
    // Every line gets this machine's seal below. An entry that would run something here on the strength of that
    // seal alone is ended in the same write.
    let copy = crate::state::hooks::read_copy(&p.state_dir());
    let (last_hash, taken) = seal_log_anew(
        p,
        Place::Workspace,
        key,
        &mut log,
        problem,
        copy.as_ref(),
        (&Value::Null, false),
    )?;
    // The copies first: a command cut off in between leaves a log that still has to be taken.
    hooklog::write_copy(p, &log.events)?;
    rulefile::write_copies(p, &log.events)?;
    let old = read_head_at(p, Place::Workspace).unwrap_or_default();
    write_head_at(
        p,
        Place::Workspace,
        &Head {
            count: log.events.len() as u64,
            last_hash,
            ..old
        },
    )?;
    Ok(Some(taken))
}

/// The checks and the commands of duties that this machine's key did not seal, in words, and the lines that end them. The
/// taking gives every line a seal, and that alone lets nothing run. They are read from the log as the taking leaves it: a
/// line that it takes out ends nothing, and one that had no number has one.
fn checks_unproven(taken: &Settled) -> (Vec<String>, Vec<(String, Value)>) {
    let why = strings::t("checks.why.unproven", &[]);
    crate::state::checks::unproven(&taken.events, &taken.held, &why)
}

/// Take over what one look at the hook table found: what it says, and its lines but for those about an entry that `more`
/// ends already.
fn add_new(
    said: &mut Vec<String>,
    more: &mut Vec<(String, Value)>,
    (names, lines): (Vec<String>, Vec<(String, Value)>),
) {
    for name in names {
        if !said.contains(&name) {
            said.push(name);
        }
    }
    for (kind, line) in lines {
        if !more.iter().any(|(_, l)| l["id"] == line["id"]) {
            more.push((kind, line));
        }
    }
}

/// Put lines behind a log that is sealed anew.
fn add_lines(p: &Project, place: Place, log: &mut Log, more: Vec<(String, Value)>) {
    for (kind, mut line) in more {
        line["kind"] = json!(kind);
        line["at"] = json!(util::now());
        if let Some(name) = place.seal_name(p) {
            line[head::PLACE_KEY] = json!(name);
        }
        log.events.push(line);
    }
}

/// Seal every line of a log anew under this machine's key, and end it with the lines that say what that did. Gives the
/// last seal. The lock of the log is held.
fn seal_log_anew(
    p: &Project,
    place: Place,
    key: &str,
    log: &mut Log,
    problem: String,
    copy: Option<&crate::state::hooks::QuickCopy>,
    (taking, was_told): (&Value, bool),
) -> R<(String, TakenLog)> {
    // An entry that would run something here on the strength of that seal alone is ended in the same write.
    let (mut taken, mut more) = (TakenLog::default(), Vec::new());
    // The line that rests on the human's words may lie in another log, so this one says it here.
    let mut line = json!({"events": log.events.len(), "problem": problem});
    join_fields(&mut line, replaced_by(p, place, log, was_told));
    if !taking.is_null() {
        line[TAKING] = taking.clone();
    }
    taken.damaged = damaged_lines(p, place)?;
    if !taken.damaged.is_empty() {
        line[DAMAGED] = json!(taken.damaged);
    }
    let settled = settled(p, place, key, &log.events)?;
    if place == Place::Workspace {
        // The log as it lay names what the human saw in it, also where the taking takes the line out.
        let mut seals = Seals::new(key);
        let held = log.events.iter().filter(|e| seals.hold(e));
        let held: Vec<u64> = held.filter_map(|e| e["seq"].as_u64()).collect();
        // The log as the taking leaves it: a line that it takes out has ended nothing there.
        let lay = (log.events.as_slice(), held.as_slice());
        let left = (settled.events.as_slice(), settled.held.as_slice());
        for (events, held) in [lay, left] {
            let hooks = hooklog::unproven(events, held, copy);
            add_new(&mut taken.ended, &mut more, hooks);
        }
        let rules = rulefile::unproven(p, lay, left);
        (taken.rules, taken.rules_later) = (rules.named, rules.later);
        more.extend(rules.lines);
    }
    if place == Place::Intent {
        let (ended, ends) = checks_unproven(&settled);
        more.extend(ends);
        taken.checks = ended;
    }
    let unsealed = settled.taken_out;
    log.events = settled.events;
    if !unsealed.is_empty() {
        line[UNSEALED] = json!(unsealed);
    }
    more.push(("head.accept".to_string(), line));
    add_lines(p, place, log, more);
    if !(taken.damaged.is_empty() && unsealed.is_empty()) {
        crate::project::kept::keep_whole(p, &place.log_path(p))?;
    }
    let last_hash = chain_again(p, place, log, key)?;
    crate::log::open_copy::forget(p, place);
    (taken.events, taken.problem) = (log.events.len(), problem);
    Ok((last_hash, taken))
}

/// Take a log on a machine whose state folder still has to be made again: nothing but the log is written.
/// Its lock is held.
/// `was_told` says whether the "no" to it named the good lines that the human gives up.
pub(crate) fn seal_anew(
    p: &Project,
    place: Place,
    key: &str,
    problem: &str,
    taking: &Value,
    was_told: bool,
) -> R<TakenLog> {
    let mut log = load_whole(p, place)?;
    let problem = problem.to_string();
    let sealed = seal_log_anew(p, place, key, &mut log, problem, None, (taking, was_told));
    sealed.map(|(_, taken)| taken)
}

/// The place, among the messages that wait for the rebuild, of the one whose words take the logs as they stand.
pub(crate) fn judge_the_taking(
    cx: &Cx,
    waiting: &[Value],
    quote: &str,
    faults: &[told::Fault],
) -> R<u64> {
    let log = Log {
        events: waiting.to_vec(),
        chain_ok: true,
        chain_error: None,
        head_error: None,
        last_hash: String::new(),
        valid_len: 0,
        file_len: 0,
    };
    let kind = crate::decisions::Kind::Release;
    // Nothing can say yet who wrote the policy, so it takes no words away and adds none that take a log.
    let mut p = cx.project().clone();
    p.policy = crate::store::programs::unchecked(&p.policy);
    let p = &p;
    let st = replay_log_with(&log, &p.policy.human.words());
    let (turn, _) =
        crate::decisions::decide_turn(&mut cx.at(p), &st, 0, Decide::Approve, kind, quote)?;
    told::words_take_a_log(p, &st, turn, faults)?;
    Ok(turn)
}

/// Whether there is a workspace log, or was one that the head still knows.
pub fn workspace_is_known(p: &Project) -> bool {
    p.workspace_log_path().is_file() || told::gone(p, Place::Workspace).is_some()
}

/// What is wrong with the workspace log, or none when it verifies or does not exist.
pub fn workspace_problem(p: &Project) -> R<Option<String>> {
    if !workspace_is_known(p) {
        return Ok(None);
    }
    let log = load_log_at(p, Place::Workspace)?;
    Ok(log.chain_error.or(log.head_error))
}

/// The one line that `bf status` gives when the workspace log does not verify. None on a machine that cannot check it,
/// which says so itself.
pub fn workspace_line(p: &Project) -> Option<String> {
    if crate::reader::is_reader(p) {
        return None;
    }
    let why = match workspace_problem(p) {
        Ok(why) => {
            let why = why?;
            told::spoke();
            why
        }
        Err(e) => e.to_string(),
    };
    Some(strings::t("events.workspace_log.status", &[("why", &why)]))
}

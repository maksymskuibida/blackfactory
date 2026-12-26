//! What stays of a log when the human takes it as it stands.

use super::before_the_key;
use super::kinds::lead::{CHECK_ADDED, DUTY_ADDED, FIRST_SEAL, LINE_TAKEN_OUT};
use super::load::{whole_text, Log};
use super::seals::lines_that_hold;
use crate::refusal::R;
use crate::store::head::{self, Place};
use crate::store::shape::INTENT_BEGUN;
use crate::store::Project;
use serde_json::{json, Map, Value};
use std::collections::VecDeque;

/// In `head.accept`: the last seal of the log that the human replaced with the one that stood there, and the newest
/// commit of the remote's state branch whose lines were here then, or a list with those of all branches that were asked.
/// The history up to them is no witness any more.
pub const REPLACED: &str = "replaced";
pub const REPLACED_AT: &str = "replaced_at";

/// The commits that the line of a taking names, one or a list. Anything that is no whole id of a commit is left out: on a
/// machine without the key nobody vouches for the line, and what it holds goes to git.
pub(crate) fn commits_named(line: &Value) -> Vec<String> {
    let all = match &line[REPLACED_AT] {
        Value::Array(all) => all.iter().collect(),
        one => vec![one],
    };
    let is_id = |s: &&str| {
        matches!(s.len(), 40 | 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    };
    let texts = all.into_iter().filter_map(Value::as_str);
    texts.filter(is_id).map(str::to_string).collect()
}

/// In `head.accept`: the message whose words took the log, by its name in the spool, in the line of each log that was
/// taken and in the one that rests on the words. That one says nothing of what it replaced: the others do.
pub const TAKING: &str = "taking";

/// In `head.accept`: the text of each line that could not be read. It is in the log nowhere else.
pub const DAMAGED: &str = "damaged";

/// In `rulefile.accepted`: the human took a log in which this machine's key had not sealed this text.
pub const TAKEN: &str = "taken";

/// The field of a taking that holds what the lines without a good seal said, and the mark `true` on an older word of the
/// human that a new key left without one.
pub const UNSEALED: &str = "unsealed";

/// The lines that say what a log or an intent is. They give no leave and rest on no word, and without them the log could not
/// be read as what it is, so a taking keeps them, each with these fields alone. Anything else on such a line, a text that
/// it accepts for one, would be a right that the line does not have.
const KEPT: &[(&str, &[&str])] = &[
    (INTENT_BEGUN, &["format"]),
    ("project.init", &["project"]),
    ("intent.created", &["space", "intent"]),
    ("space.created", &["space"]),
];

/// What a taking keeps of a line without a good seal, or none when it takes the line out. A line that begins a log is one
/// only where it is the `first`. A name that no space and no intent can have is made by nobody but a forger.
pub(crate) fn kept_of(e: &Value, first: bool) -> Option<Value> {
    let kind = e["kind"].as_str()?;
    let (_, fields) = KEPT.iter().find(|(k, _)| *k == kind)?;
    if !first && matches!(kind, INTENT_BEGUN | "project.init") {
        return None;
    }
    let is_name = |k: &str| {
        e[k].as_str()
            .is_some_and(crate::store::layout::name_rule_ok)
    };
    let mut names = ["space", "intent"]
        .into_iter()
        .filter(|k| fields.contains(k));
    if !names.all(is_name) {
        return None;
    }
    let mut out = json!({"kind": kind, "at": e["at"].as_str().unwrap_or("")});
    for field in fields.iter().filter(|k| !e[**k].is_null()) {
        out[*field] = e[*field].clone();
    }
    // A strict judge stays strict. A line that nobody sealed makes none less strict.
    if e["judge_mode"] == "strict" && kind == INTENT_BEGUN {
        out["judge_mode"] = json!("strict");
    }
    Some(out)
}

/// A log as a taking leaves it, before it is sealed anew.
pub(crate) struct Settled {
    pub events: Vec<Value>,
    /// The lines that were taken out, as text.
    pub taken_out: Vec<String>,
    /// The numbers, in `events`, of the lines that this machine's key had sealed.
    pub held: Vec<u64>,
}

/// The lines of a log as a taking leaves them, and what the others said. Every line that counts keeps its number, because
/// other lines, here and in other logs, name it by that. A line that does not count is taken out, and an empty one stands
/// where a number would be missing. So a taking turns no line without a good seal into one that counts. The lines from before
/// a new key was made have none through no fault of theirs, and stay. Nothing new can rest on a word of the human
/// among them.
pub(crate) fn settled(p: &Project, place: Place, key: &str, events: &[Value]) -> R<Settled> {
    let holds = lines_that_hold(p, place, key, events);
    let old = before_the_key::lines_of(p, place)?;
    let name = place.seal_name(p);
    let mut out: Vec<Value> = Vec::new();
    let mut held: Vec<u64> = Vec::new();
    let (mut kept, mut taken_out) = (VecDeque::new(), Vec::new());
    for (i, (e, holds)) in events.iter().zip(holds).enumerate() {
        let mut e = e.clone();
        if !holds && i >= old {
            taken_out.push(e.to_string());
            kept.extend(kept_of(&e, out.is_empty() && kept.is_empty()));
            continue;
        }
        if !holds && e["kind"] == "human.turn" {
            e[UNSEALED] = json!(true);
        }
        // Receipts name the line of a check or of a duty by its seal, and this line gets a new one.
        let is_named = [CHECK_ADDED, DUTY_ADDED]
            .iter()
            .any(|kind| e["kind"] == *kind);
        if holds && is_named && e.get(FIRST_SEAL).is_none() {
            e[FIRST_SEAL] = e["h"].clone();
        }
        let number = e["seq"].as_u64().unwrap_or(0) as usize;
        if holds || number <= out.len() + events.len() {
            while out.len() + 1 < number {
                let empty = || json!({"kind": LINE_TAKEN_OUT, "at": e["at"]});
                out.push(kept.pop_front().unwrap_or_else(empty));
            }
        }
        out.push(e);
        if holds {
            held.push(out.len() as u64);
        }
    }
    out.extend(kept);
    // The number of a line at the end that was taken out is not given to another one.
    while out.len() < events.len() {
        let at = events.last().map_or(Value::Null, |e| e["at"].clone());
        out.push(json!({"kind": LINE_TAKEN_OUT, "at": at}));
    }
    for (i, e) in out.iter_mut().enumerate() {
        e["seq"] = json!(i as u64 + 1);
        if let Some(name) = &name {
            e[head::PLACE_KEY] = json!(name);
        }
    }
    Ok(Settled {
        events: out,
        taken_out,
        held,
    })
}

/// The log as a taking leaves it, for a judge of the words that take it.
pub(crate) fn settled_log(p: &Project, place: Place, log: &Log) -> R<Log> {
    let mut log = log.clone();
    if let Some(key) = p.read_key() {
        log.events = settled(p, place, &key, &log.events)?.events;
    }
    Ok(log)
}

/// The lines of a log on the disk that cannot be read, an unfinished last one included: sealing the log anew leaves
/// them out.
pub(crate) fn damaged_lines(p: &Project, place: Place) -> R<Vec<String>> {
    let (text, _) = whole_text(p, place)?;
    let text = String::from_utf8_lossy(&text);
    let is_bad =
        |l: &&str| !l.trim().is_empty() && serde_json::from_str::<Map<String, Value>>(l).is_err();
    let mut out: Vec<String> = text.lines().filter(is_bad).map(str::to_string).collect();
    let tail = text.rsplit('\n').next().unwrap_or("");
    if !tail.trim().is_empty() && !out.iter().any(|l| l == tail) {
        out.push(tail.to_string());
    }
    Ok(out)
}

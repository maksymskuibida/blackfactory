//! The rules a lead sets with the refusing entries of the hook table: what an entry stops, in words, and what the
//! lines of the workspace log say of them (`events::hooklog` writes those lines).

use crate::around::checklist::{self, Line};
use crate::around::hooktable::{Action, Entry};
use crate::around::setters::{open_logs, said_by};
use crate::context::caller::who::{under_another, Who};
use crate::events::{
    DUTY_ADDED, DUTY_DROPPED, HOOK_ADDED, HOOK_REMOVED, SETTER_ADDED, SETTER_DROPPED,
};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// What an entry stops, in words.
pub fn what(e: &Entry) -> String {
    let part = |key: &str, value: &str| {
        (!value.is_empty()).then(|| t(&format!("around.limits.what.{key}"), &[("value", value)]))
    };
    [
        part("tool", &e.tool),
        part("command", &e.command),
        part("path", &e.path),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(&t("around.limits.what.and", &[]))
}

/// The entries that were set on the human's word.
pub fn on_word(lines: &[Value]) -> BTreeSet<String> {
    let set = lines.iter().filter(|l| l["kind"] == HOOK_ADDED);
    set.filter(|l| l["word"].is_object())
        .filter_map(|l| l["id"].as_str().map(str::to_string))
        .collect()
}

/// A reason with a full stop, so that a sentence can follow it.
pub fn sentence(why: &str) -> String {
    let why = why.trim();
    match why.ends_with(['.', '!', '?', '\u{2026}']) {
        true => why.to_string(),
        false => format!("{why}."),
    }
}

/// Every rule that was set or taken off, limits and duties, with who, when and why, the oldest first.
pub(crate) fn history(cx: &mut Cx) -> Vec<Value> {
    if crate::reader::holds_key(cx.project()) {
        // A line that cannot be written now is written by the next command.
        let _ = crate::context::hook_table::settle(cx.project());
    }
    let mut lines = cx.workspace_lines().unwrap_or_default();
    lines.extend(cx.log_lines().unwrap_or_default());
    let mut out: Vec<Value> = lines.iter().filter_map(change).collect();
    out.sort_by_key(|c| c["at"].as_str().unwrap_or("").to_string());
    out
}

/// One change of a rule as data, or none for a line of another kind.
fn change(l: &Value) -> Option<Value> {
    let kind = l["kind"].as_str()?;
    let change = match kind {
        HOOK_ADDED | DUTY_ADDED => "set",
        // The one who takes an entry off stands in the line, also as nobody known. One that ended has none.
        HOOK_REMOVED if l["by"].is_null() => "ended",
        HOOK_REMOVED | DUTY_DROPPED => "taken_off",
        SETTER_ADDED => "setter_named",
        SETTER_DROPPED => "setter_dropped",
        _ => return None,
    };
    let entry = serde_json::from_value::<Entry>(l["entry"].clone()).ok();
    let is_limit = matches!(kind, HOOK_ADDED | HOOK_REMOVED);
    // A line of the second kind of rules, or one of another part, is no change of a limit.
    if is_limit && !entry.as_ref().is_some_and(Entry::is_refusal) {
        return None;
    }
    let first = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| l[*k].as_str())
            .unwrap_or("")
            .to_string()
    };
    let reason = match &entry {
        Some(e) => match &e.action {
            Action::Refuse { text } => text.clone(),
            _ => String::new(),
        },
        None => String::new(),
    };
    // The line of an entry carried over from an older table names nobody: the entry does.
    let carried = entry
        .as_ref()
        .filter(|_| kind == HOOK_ADDED && l["by"].is_null());
    let by = carried.map_or_else(|| first(&["by"]), |e| e.by.clone());
    Some(json!({
        "at": carried.map_or(l["at"].clone(), |e| json!(e.at)),
        "change": change,
        "rule": first(&["id", "name", "session"]),
        "what": entry.as_ref().map_or_else(|| first(&["what"]), what),
        // Why it was set stands in the entry, and why it was taken off in the line.
        "why": if kind == HOOK_ADDED { reason } else { first(&["why"]) },
        "told": change == "ended" || !by.is_empty(),
        "by": by,
        "on_the_humans_word": l["word"]["quote"],
    }))
}

/// How long the lead is told of a rule after a lead first saw the line. An agent of the lead reads the checklist
/// too, and the engine cannot tell the two apart, so one look does not end it.
const TOLD_SECS: u64 = 24 * 60 * 60;
/// When a lead first saw each line, by the log and the number of the line.
const SEEN: &str = "rules.seen.json";

/// What the lead is told of the rules that others took off, or set on the human's word. Empty for a worker.
#[derive(Clone, Debug, Default)]
pub(crate) struct TakenOff {
    /// Rules that a caller the engine could not tell took off.
    pub untold: Vec<String>,
    /// Rules that such a caller, or somebody under another, set or took off on the human's word, with that word.
    pub on_word: Vec<String>,
    /// The lines this rests on, for `seen`.
    lines: Vec<String>,
}

impl TakenOff {
    /// The lines of the checklist.
    pub fn sentences(&self) -> Vec<String> {
        let untold = (!self.untold.is_empty()).then(|| Line::TakenOffUntold(self.untold.clone()));
        let on_word = self.on_word.iter().cloned().map(Line::TakenOffOnWord);
        untold
            .into_iter()
            .chain(on_word)
            .map(|l| checklist::sentence(&l))
            .collect()
    }
}

type Seen = BTreeMap<String, u64>;

fn seen_before(p: &Project) -> Seen {
    let text = std::fs::read_to_string(p.state_dir().join(SEEN)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// Remember that a lead saw them now. Called by what prints them for a session.
pub(crate) fn seen(p: &Project, who: &Who, off: &TakenOff) {
    let mut all = seen_before(p);
    let is_new = |l: &&String| !all.contains_key(*l);
    let new: Vec<String> = off.lines.iter().filter(is_new).cloned().collect();
    if new.is_empty() || who.session.is_empty() || crate::reader::is_reader(p) {
        return;
    }
    let now = crate::util::now_secs();
    all.extend(new.into_iter().map(|l| (l, now)));
    if let Ok(text) = serde_json::to_string(&all) {
        let _ = crate::util::atomic_write(&p.state_dir().join(SEEN), text.as_bytes());
    }
}

/// Whether the line `x` sets the duty again that the line `dropped` took off. Set again by somebody known, the loss
/// is made good. By nobody known, the lead still hears of it.
fn set_again(dropped: &Value, x: &Value) -> bool {
    x["kind"] == DUTY_ADDED
        && x["name"] == dropped["name"]
        && (x["by"] != "" || !x["word"].is_null())
        && x["seq"].as_u64() > dropped["seq"].as_u64()
}

pub(crate) fn taken_off(cx: &mut Cx, who: &Who) -> TakenOff {
    let mut out = TakenOff::default();
    let before = seen_before(cx.project());
    let now = crate::util::now_secs();
    let mut logs = vec![(
        "workspace".to_string(),
        cx.workspace_lines().unwrap_or_default(),
    )];
    logs.extend(open_logs(cx));
    let lines = logs
        .iter()
        .flat_map(|(n, ls)| ls.iter().map(move |l| (n, ls, l)));
    for (log, all, l) in lines {
        let is_set = matches!(l["kind"].as_str(), Some(HOOK_ADDED | DUTY_ADDED));
        let rule = match l["kind"].as_str() {
            Some(HOOK_ADDED | HOOK_REMOVED) => {
                let entry = serde_json::from_value::<Entry>(l["entry"].clone()).ok();
                let Some(e) = entry.filter(Entry::is_refusal) else {
                    continue;
                };
                let key = if is_set {
                    "around.limits.set"
                } else {
                    "around.limits.off"
                };
                t(key, &[("id", &e.id), ("what", &what(&e))])
            }
            Some(DUTY_DROPPED) if all.iter().any(|x| set_again(l, x)) => continue,
            Some(DUTY_ADDED | DUTY_DROPPED) => l["what"].as_str().unwrap_or("").to_string(),
            _ => continue,
        };
        let line = format!("{log}:{}", l["seq"]);
        let is_old = before.get(&line).is_some_and(|at| at + TOLD_SECS < now);
        let is_untold = l["by"] == "";
        // A rule that nobody known set stands in the list with that word. One set on the human's word is told.
        if is_set && l["word"].is_null() {
            continue;
        }
        if is_old || !(is_untold || l["under"] == true) {
            continue;
        }
        if let Some(quote) = l["word"]["quote"].as_str() {
            let by = said_by(l["by"].as_str().unwrap_or(""), false);
            // A "Yes" says nothing without its question.
            let quote = match l["word"]["question"].as_str().unwrap_or("") {
                "" => format!("\"{quote}\""),
                question => {
                    let values = [("quote", quote), ("question", question)];
                    t("around.limits.answer", &values)
                }
            };
            let values = [("rule", rule.as_str()), ("by", &by), ("quote", &quote)];
            let key = if is_set {
                "around.limits.set_on_word"
            } else {
                "around.limits.off_on_word"
            };
            out.on_word.push(t(key, &values));
        } else {
            out.untold.push(rule);
        }
        out.lines.push(line);
    }
    // Who asks is looked up only when there is something to say.
    if out.lines.is_empty() || under_another(cx, who) {
        return TakenOff::default();
    }
    out
}

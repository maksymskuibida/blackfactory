//! Why the last list of an intent did not count as shown, for the refusal of words that rest on it. The log holds no line of
//! such a list, so a note in the state folder of this machine says it. It decides nothing.

use super::listing::shown_of;
use crate::context::caller::who::HUMAN_TYPED;
use crate::flow::decide::{OpenChange, Shown};
use crate::refusal::Fail;
use crate::state::flow::{changes_of, LIST_SHOWN};
use crate::store::Project;
use crate::strings::t;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const NOTE: &str = "lists.uncounted.json";

/// The name of the reason for a list that an agent printed.
pub(super) const OF_AN_AGENT: &str = "agent";
/// The same for one of a session in which the human had typed nothing. Its line says it in the log.
const UNTYPED: &str = "untyped";

/// What the list printed that nobody had been shown before, and why it did not count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Uncounted {
    pub why: String,
    pub changes: Vec<Shown>,
    pub entries: Vec<String>,
}

impl Uncounted {
    /// The list with what it held, which is taken out of the line that it would have written.
    pub fn new(why: &str, changes: &mut Vec<Shown>, entries: &mut Vec<String>) -> Uncounted {
        Uncounted {
            why: why.to_string(),
            changes: std::mem::take(changes),
            entries: std::mem::take(entries),
        }
    }
}

fn all(p: &Project) -> BTreeMap<String, Uncounted> {
    let text = std::fs::read_to_string(p.state_dir().join(NOTE)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

fn of(p: &Project) -> String {
    [p.space(), p.intent()].join("/")
}

/// Keep what this list was. One of an agent takes no place of another on the same things, which says more.
pub(super) fn keep(p: &Project, list: Uncounted) {
    if list.changes.is_empty() && list.entries.is_empty() {
        return;
    }
    let mut lists = all(p);
    let last = lists.get(&of(p));
    let says_more = |l: &Uncounted| l.changes == list.changes && l.entries == list.entries;
    if last == Some(&list) || (list.why == OF_AN_AGENT && last.is_some_and(says_more)) {
        return;
    }
    lists.insert(of(p), list);
    save(p, &lists);
}

/// A list wrote this line, so what it held is out of the note: it counts now, or the line says why it does not.
pub(super) fn written(p: &Project, line: &Value) {
    let mut lists = all(p);
    let Some(list) = lists.get_mut(&of(p)) else {
        return;
    };
    let was = list.clone();
    let (changes, entries) = held(line);
    list.changes.retain(|c| !changes.contains(c));
    list.entries.retain(|id| !entries.contains(id));
    if *list != was {
        save(p, &lists);
    }
}

fn save(p: &Project, lists: &BTreeMap<String, Uncounted>) {
    if let Ok(text) = serde_json::to_string(lists) {
        let _ = crate::util::atomic_write(&p.state_dir().join(NOTE), text.as_bytes());
    }
}

/// The changes and the entries that the line of a list names.
fn held(line: &Value) -> (Vec<Shown>, Vec<String>) {
    let ids = ["entries", "unsealed"].map(|key| line[key].as_array().cloned().unwrap_or_default());
    let ids = ids.concat().into_iter();
    let ids = ids.filter_map(|id| id.as_str().map(str::to_string));
    (changes_of(line), ids.collect())
}

/// The sentence on the last list that held one of these as it is now, behind a space. Empty when it counted or there was none.
fn sentence(p: &Project, lines: &[Value], holds: impl Fn(&[Shown], &[String]) -> bool) -> String {
    let in_log = || {
        let mut lists = lines.iter().rev().filter(|l| l["kind"] == LIST_SHOWN);
        let last = lists.find(|l| {
            let (changes, entries) = held(l);
            holds(&changes, &entries)
        });
        last.filter(|l| l[HUMAN_TYPED] == false)
            .map(|_| UNTYPED.to_string())
    };
    let note = all(p).remove(&of(p));
    let note = note.filter(|list| holds(&list.changes, &list.entries));
    match note.map(|list| list.why).or_else(in_log) {
        Some(why) => [" ", &t(&["flowcmd.word.uncounted.", &why].concat(), &[])].concat(),
        None => String::new(),
    }
}

/// The "no" to words on changes that no list showed.
pub(super) fn refuse_changes(p: &Project, lines: &[Value], changes: &[&OpenChange]) -> Fail {
    let ids: Vec<&str> = changes.iter().map(|c| c.id.as_str()).collect();
    let why = sentence(p, lines, |held, _| {
        let mut shown = changes.iter().map(|c| shown_of(c));
        shown.any(|c| held.contains(&c))
    });
    let values = [("ids", ids.join(", ")), ("why", why)];
    let values = values.each_ref().map(|(k, v)| (*k, v.as_str()));
    crate::refusal::from_key("flowcmd.word.not_shown", &values)
}

/// The same for the list as seen, when it had shown none of these entries.
pub(super) fn refuse_entries(p: &Project, lines: &[Value], ids: &[String]) -> Fail {
    let why = sentence(p, lines, |_, held| ids.iter().any(|id| held.contains(id)));
    let said = crate::state::own_words::entries(ids);
    crate::refusal::from_key("flowcmd.word.list_later", &[("ids", &said), ("why", &why)])
}

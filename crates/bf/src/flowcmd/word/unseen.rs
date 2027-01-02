//! An entry whose id the records have too. A project can number its promises `P-1`, `P-2` as the engine numbers the edits of
//! the policy, so words with such an id can be about the promise. They close the entry only when the human could read of it:
//! on a list of the session that they write in or of another one where they had typed before it, or on the page of a gate.
//!
//! Words on the whole list name no entry at all. They close only what such a list or a page had shown, whatever its id.

use super::acts::refuse_entries;
use super::asked::Asked;
use super::names::items_ever;
use crate::context::caller::who::{TypedTurns, HUMAN_TYPED};
use crate::flow::decide::{
    decide, in_ranges, Act, Ev, GateKind, Open, OpenChange, Shown, Standing,
};
use crate::flowcmd::gather::{gather_any, gather_log, Gathered, Want};
use crate::flowcmd::listing::shown_of;
use crate::flowcmd::renamed::Renamed;
use crate::flowcmd::uncounted;
use crate::refusal::{from_key, R};
use crate::rulefiles::list::joins;
use crate::rulefiles::seen::Seen;
use crate::standing::openlist::filed_entry;
use crate::state::flow::{
    changes_of, decode_with, put_before, GATE_OPENED, LIST_SHOWN, PAGE_PUBLISHED,
};
use crate::state::own_words;
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The open entries whose id the records have too and that no list showed where the human had typed: an edit of the policy whose
/// text every list so far left out, or an entry that only a session without them printed. None where the records do not read: a
/// list is printed all the same.
pub(in crate::flowcmd) fn not_listed(cx: &mut Cx, st: &Standing) -> Vec<String> {
    let open = st.open_list.iter().filter_map(|o| match o {
        Open::Entry(id) => Some(id.clone()),
        _ => None,
    });
    let mut open: Vec<String> = open.collect();
    if open.is_empty() {
        return open;
    }
    let (Ok(own), Ok(g)) = (cx.log_lines(), gather_any(cx, Want::default())) else {
        return Vec::new();
    };
    let items = items_ever(&g, st);
    open.retain(|id| items.contains(id));
    if open.is_empty() {
        return open;
    }
    let typed = TypedTurns::of(cx);
    let lists = Renamed {
        own: &own,
        workspace: &[],
    };
    open.retain(|id| !lists.shown_by(id, None, &|list| typed.before(list, &own)));
    open
}

/// Those of these entries that a list of this session writes down. One line is enough while the human typed nothing there.
/// `with_text`: only a line that says that their text was shown counts.
pub(in crate::flowcmd) fn to_write(
    cx: &mut Cx,
    ids: Vec<String>,
    session: &str,
    with_text: bool,
) -> Vec<String> {
    let Ok(own) = cx.log_lines() else {
        return Vec::new();
    };
    if ids.is_empty() || typed_in(cx, session) {
        return ids;
    }
    let lists = Renamed {
        own: &own,
        workspace: &[],
    };
    let is_written = |id: &String| {
        let counts =
            |list: &Value| list["session"] == session && (!with_text || shows_text(list, id));
        lists.shown_by(id, None, &counts)
    };
    let new = ids.into_iter().filter(|id| !is_written(id));
    new.collect()
}

/// Whether the human typed in this session of this machine. Most often the log of the intent says it.
pub(in crate::flowcmd) fn typed_in(cx: &mut Cx, session: &str) -> bool {
    TypedTurns::here(cx).any_in(session) || TypedTurns::of(cx).any_in(session)
}

/// The fields of a list that name the entries whose text it showed.
const WITH_TEXT: [&str; 2] = ["entries", "unsealed"];

fn shows_text(list: &Value, id: &str) -> bool {
    let ids = |key: &&str| list[*key].as_array().into_iter().flatten();
    WITH_TEXT.iter().flat_map(ids).any(|x| x == id)
}

/// The log as the human knows it: a list that nobody read shows no entry. None when every list on the open entries was read.
/// The lists of `session` count, because whoever writes there reads them.
fn as_read(cx: &mut Cx, st: &Standing, lines: &[Value], session: &Value) -> Option<Vec<Value>> {
    let is_on_open = |l: &&Value| {
        let mut open = st.open_list.iter();
        open.any(|o| matches!(o, Open::Entry(id) if shows_text(l, id)))
    };
    let elsewhere =
        |l: &&Value| l["kind"] == LIST_SHOWN && !l["session"].is_null() && l["session"] != *session;
    let lists = lines.iter().filter(elsewhere).filter(is_on_open);
    let mut unread: Vec<&Value> = lists.collect();
    // The log of the intent nearly always says it, and the others are read only when it does not.
    for typed_in in [TypedTurns::here, TypedTurns::of] {
        if unread.is_empty() {
            return None;
        }
        let typed = typed_in(cx);
        unread.retain(|list| !typed.before(list, lines));
    }
    if unread.is_empty() {
        return None;
    }
    Some(without(lines, &seqs(unread.into_iter())))
}

/// The open entries that lists showed and that the human read on none of them, nor on a page. A list says so once more.
pub(in crate::flowcmd) fn never_read(cx: &mut Cx, st: &Standing) -> Vec<String> {
    let Ok(lines) = cx.log_lines() else {
        return Vec::new();
    };
    let Some(read) = as_read(cx, st, &lines, &Value::Null) else {
        return Vec::new();
    };
    let Ok(mut g) = gather_log(cx) else {
        return Vec::new();
    };
    g.log.events = events_of(cx, &read);
    let now = decide(&g.input());
    let (known, was) = (Seen::of(&read), Seen::of(&lines));
    let open = st.open_list.iter().filter_map(|o| match o {
        Open::Entry(id) => Some(id),
        _ => None,
    });
    let is_unread = |id: &&String| match joins(id) {
        true => was.ever(id) && !known.ever(id),
        false => now.unshown.contains(id) && !st.unshown.contains(id),
    };
    open.filter(is_unread).cloned().collect()
}

fn events_of(cx: &mut Cx, lines: &[Value]) -> Vec<Ev> {
    match cx.state() {
        Ok(st) => decode_with(lines, &st.human_words, &st.absent_moves).events,
        Err(_) => Vec::new(),
    }
}

/// What the words on the whole list would close although the human could read it nowhere before the message at `turn`.
pub(super) fn by_the_list(
    cx: &mut Cx,
    asked: &Asked,
    unsealed: &[String],
    turn: u64,
) -> BTreeSet<String> {
    let said = |l: &&Value| l["seq"].as_u64() == Some(turn);
    let Some(said) = asked.lines.iter().find(said) else {
        return BTreeSet::new();
    };
    let Some(read) = as_read(cx, &asked.before, &asked.lines, &said["session"]) else {
        return BTreeSet::new();
    };
    let all = asked.standing(turn);
    let events = events_of(cx, &read);
    let as_read = asked.standing_on(events, turn);
    // What the command keeps by its id is not closed by the list (`refuse_unread`).
    let kept = |id: &String| {
        let mut acts = asked.acts.iter();
        acts.any(|a| matches!(a, Act::Keep { entries, .. } if entries.contains(id)))
    };
    let known = Seen::of(&read);
    let unsealed = unsealed.iter().filter(|id| !known.before(id, turn, &[]));
    let entries = as_read.open_list.iter().filter_map(|o| match o {
        Open::Entry(id) if !all.open_list.contains(o) => Some(id),
        _ => None,
    });
    let unread = entries.chain(unsealed).filter(|id| !kept(id));
    unread.cloned().collect()
}

/// Refuse to keep an entry that the message does not name, and to approve a change, when only lists showed it of which their own
/// line says that the human had not typed there. A list of an engine up to 0.1.11 does not say it, and such an engine writes no
/// line when the human's own session prints the same after that, so there the words count.
///
/// One order of two engines refuses words on what the human read: this engine lists for a session without them, then such an older
/// one prints the same in their own session and writes no line. The next list and a new message settle it.
pub(super) fn refuse_unread(cx: &mut Cx, asked: &Asked, turn: u64) -> R<()> {
    let Some(said) = asked.lines.iter().find(|l| l["seq"].as_u64() == Some(turn)) else {
        return Ok(());
    };
    let (mut kept, mut changes): (Vec<String>, Vec<&String>) = Default::default();
    for a in &asked.acts {
        match a {
            Act::Keep { entries, named } => {
                kept.extend(entries.iter().filter(|id| !named.contains(id)).cloned());
            }
            Act::ApproveChanges { items } => changes.extend(items.iter().map(|(id, _)| id)),
            _ => {}
        }
    }
    let is_unread = |l: &&Value| {
        l["kind"] == LIST_SHOWN
            && l[HUMAN_TYPED] == false
            && l["session"] != said["session"]
            && (kept.iter().any(|id| shows_text(l, id))
                || changes.iter().any(|id| shows_change(l, id)))
    };
    let unread: BTreeSet<u64> = seqs(asked.lines.iter().filter(is_unread));
    if unread.is_empty() {
        return Ok(());
    }
    let read = without(&asked.lines, &unread);
    let all = asked.standing(turn);
    let events = events_of(cx, &read);
    let as_read = asked.standing_on(events, turn);
    let (known, was) = (Seen::of(&read), Seen::of(&asked.lines));
    let waits = |o: Open| as_read.open_list.contains(&o) && !all.open_list.contains(&o);
    let is_left = |id: &String| match joins(id) {
        true => was.before(id, turn, &[]) && !known.before(id, turn, &[]),
        false => waits(Open::Entry(id.clone())),
    };
    let left: Vec<String> = kept.iter().filter(|id| is_left(id)).cloned().collect();
    if !left.is_empty() {
        return Err(refuse_entries("flowcmd.word.entry_later", &left));
    }
    let open = asked.before.open_changes.iter();
    let left = open.filter(|c| changes.contains(&&c.id) && waits(Open::Change(c.id.clone())));
    let left: Vec<&OpenChange> = left.collect();
    match left.is_empty() {
        true => Ok(()),
        false => Err(uncounted::refuse_changes(cx.project(), &asked.lines, &left)),
    }
}

/// Whether a list showed a change of this promise. One that says that a change is gone shows none.
fn shows_change(list: &Value, id: &str) -> bool {
    let mut changes = list["changes"].as_array().into_iter().flatten();
    changes.any(|c| c["id"] == id && c["from"] != c["to"])
}

/// The open changes that lists showed of which their line says that the human had not typed there, and no other. A list says so
/// once more.
pub(in crate::flowcmd) fn changes_never_read(cx: &mut Cx, st: &Standing) -> Vec<Shown> {
    let Ok(lines) = cx.log_lines() else {
        return Vec::new();
    };
    let listed = || st.open_changes.iter().filter(|c| c.listed);
    let is_unread = |l: &&Value| {
        l["kind"] == LIST_SHOWN
            && l[HUMAN_TYPED] == false
            && listed().any(|c| shows_change(l, &c.id))
    };
    let unread = seqs(lines.iter().filter(is_unread));
    if unread.is_empty() {
        return Vec::new();
    }
    let Ok(mut g) = gather_any(cx, Want::default()) else {
        return Vec::new();
    };
    g.log.events = events_of(cx, &without(&lines, &unread));
    let now = decide(&g.input());
    let hidden = |id: &str| now.open_changes.iter().any(|c| c.id == id && !c.listed);
    listed().filter(|c| hidden(&c.id)).map(shown_of).collect()
}

/// Those of these changes that a list of this session writes down, as [`to_write`] does for the entries.
pub(in crate::flowcmd) fn changes_to_write(
    cx: &mut Cx,
    mut changes: Vec<Shown>,
    session: &str,
) -> Vec<Shown> {
    if changes.is_empty() || typed_in(cx, session) {
        return changes;
    }
    let lines = cx.log_lines().unwrap_or_default();
    let is_own = |l: &&Value| l["kind"] == LIST_SHOWN && l["session"] == session;
    let written: Vec<Shown> = lines.iter().filter(is_own).flat_map(changes_of).collect();
    changes.retain(|c| !written.contains(c));
    changes
}

fn seqs<'a>(lines: impl Iterator<Item = &'a Value>) -> BTreeSet<u64> {
    lines.filter_map(|l| l["seq"].as_u64()).collect()
}

/// The log without what these lists showed. That a change is gone stays in them.
fn without(lines: &[Value], unread: &BTreeSet<u64>) -> Vec<Value> {
    let mut read = lines.to_vec();
    for l in &mut read {
        if l["seq"].as_u64().is_some_and(|seq| unread.contains(&seq)) {
            for key in WITH_TEXT {
                l[key] = json!([]);
            }
            if let Some(changes) = l["changes"].as_array_mut() {
                changes.retain(|c| c["from"] == c["to"]);
            }
        }
    }
    read
}

/// The acts as the log holds them, so that every engine that reads the line leaves these entries open. An entry that is left
/// out of a yes to a final gate makes the yes one on another work, so beside such a gate the line names what was closed.
pub(super) fn recorded(asked: &Asked, turn: u64, unread: &BTreeSet<String>) -> Vec<Act> {
    let mut acts = asked.acts.clone();
    if unread.is_empty() {
        return acts;
    }
    let of_final = |a: &Act| {
        let opened = || asked.g.log.opened.iter().rev();
        let kind = |gate: &String| opened().find(|o| &o.gate == gate).map(|o| o.kind);
        matches!(a, Act::ApproveGate { gate, .. } if kind(gate) == Some(GateKind::Final))
    };
    if !acts.iter().any(of_final) {
        let entries = unread.iter().cloned().collect();
        acts.push(Act::LeaveOpen { entries });
        return acts;
    }
    let then = asked.standing(turn);
    let closed = asked.before.open_list.iter().filter_map(|o| match o {
        Open::Entry(id) if !then.open_list.contains(o) => Some(id),
        _ => None,
    });
    let closed = closed.filter(|id| !joins(id) && !unread.contains(*id));
    let entries: Vec<String> = closed.cloned().collect();
    acts.retain(|a| *a != Act::Seen);
    if !entries.is_empty() {
        let named = Vec::new();
        acts.push(Act::Keep { entries, named });
    }
    acts
}

/// Refuse to close an entry by an id that the records have too, when nothing had shown it before the message at `turn`.
pub(super) fn refuse(cx: &mut Cx, asked: &Asked, turn: u64) -> R<()> {
    let kept = asked.acts.iter().flat_map(|a| match a {
        Act::Keep { entries, .. } => entries.as_slice(),
        _ => &[],
    });
    let is_open = |id: &&String| {
        let open = &asked.before.open_list;
        open.contains(&Open::Entry(id.to_string()))
    };
    let mut kept = kept.filter(is_open).peekable();
    let Some(said) = asked
        .lines
        .iter()
        .find(|l| l["seq"].as_u64() == Some(turn))
        .filter(|_| kept.peek().is_some())
    else {
        return Ok(());
    };
    let items = items_ever(&asked.g, &asked.before);
    let lists = Renamed {
        own: &asked.lines,
        workspace: &[],
    };
    let known = Some((said, false));
    let is_own = |list: &Value| list["session"].is_null() || list["session"] == said["session"];
    let is_unseen = |id: &&String| {
        items.contains(*id)
            && !lists.shown_by(id, known, &is_own)
            && !on_a_page(&asked.lines, id, said)
    };
    let left: Vec<&String> = kept.filter(is_unseen).collect();
    if left.is_empty() {
        return Ok(());
    }
    let typed = TypedTurns::of(cx);
    let in_another = |list: &Value| typed.before(list, &asked.lines);
    let unseen = left
        .into_iter()
        .find(|id| !lists.shown_by(id, known, &in_another));
    match unseen {
        Some(id) => Err(from_key("flowcmd.word.unseen", &both(asked, id).each())),
        None => Ok(()),
    }
}

/// Whether the page of a gate showed the entry and had its link before the message.
fn on_a_page(lines: &[Value], id: &str, said: &Value) -> bool {
    let seq = |l: &Value| l["seq"].as_u64().unwrap_or(u64::MAX);
    let unknown = put_before(said);
    let known = lines
        .iter()
        .filter(|l| seq(l) < seq(said) && !in_ranges(&unknown, seq(l)));
    let mut opened: BTreeMap<String, &Value> = BTreeMap::new();
    for l in known {
        let name = |key: &str| l[key].as_str().unwrap_or("").to_string();
        match l["kind"].as_str() {
            Some(GATE_OPENED) => {
                opened.insert(["gate", &name("gate")].join("-"), l);
            }
            Some(PAGE_PUBLISHED) => {
                // The page of an opening that the line did not know is another one.
                let later = put_before(l);
                let page = opened.get(&name("name"));
                let page = page.filter(|page| !in_ranges(&later, seq(page)));
                let ids = page.into_iter().flat_map(|page| {
                    let keys = ["shown", "without_text"].into_iter();
                    keys.flat_map(|key| page[key].as_array().into_iter().flatten())
                });
                if ids.into_iter().any(|x| x == id) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// The two things of one id in words.
struct Both {
    id: String,
    entry: String,
    what: String,
    item: String,
    text: String,
}

impl Both {
    fn each(&self) -> [(&str, &str); 5] {
        [
            ("id", &self.id),
            ("entry", &self.entry),
            ("what", &self.what),
            ("item", &self.item),
            ("text", &self.text),
        ]
    }
}

fn both(asked: &Asked, id: &str) -> Both {
    let g: &Gathered = &asked.g;
    let first = |text: &str| text.lines().next().unwrap_or("").trim().to_string();
    let mut items = g.pages.iter().flat_map(|p| &p.items);
    let now = items.find(|i| i.id == id).map(|i| i.sentence.as_str());
    let mut pages = g.log.opened.iter().rev().flat_map(|o| &o.snapshot);
    let was = pages.find(|s| s.id == id);
    let is_promise = g.promises.iter().any(|p| p.id == id) || was.is_some();
    // A page keeps the whole line of the records: id, kind, sentence.
    let was = was.and_then(|s| s.text.splitn(3, '|').nth(2));
    let key = match is_promise {
        true => "flowcmd.word.unseen.promise",
        false => "flowcmd.word.unseen.item",
    };
    Both {
        id: id.to_string(),
        entry: own_words::entry(id),
        what: first(&filed_entry(id, g.log.entries.get(id), false).sentence),
        item: t(key, &[("id", id)]),
        text: first(now.or(was).unwrap_or("")),
    }
}

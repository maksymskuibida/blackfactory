//! An entry whose id the records have too. A project can number its promises `P-1`, `P-2` as the engine numbers the edits of
//! the policy, so words with such an id can be about the promise. They close the entry only when the human could read of it:
//! on a list of the session that they write in or of another one where they had typed before it, or on the page of a gate.

use super::asked::Asked;
use super::names::items_ever;
use crate::context::caller::who::TypedTurns;
use crate::flow::decide::{in_ranges, Act, Open, Standing};
use crate::flowcmd::gather::{gather_any, Gathered, Want};
use crate::flowcmd::renamed::Renamed;
use crate::refusal::{from_key, R};
use crate::standing::openlist::filed_entry;
use crate::state::flow::{put_before, GATE_OPENED, PAGE_PUBLISHED};
use crate::state::own_words;
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::Value;
use std::collections::BTreeMap;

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
pub(in crate::flowcmd) fn to_write(cx: &mut Cx, ids: Vec<String>, session: &str) -> Vec<String> {
    let Ok(own) = cx.log_lines() else {
        return Vec::new();
    };
    if TypedTurns::of(cx).any_in(session) {
        return ids;
    }
    let lists = Renamed {
        own: &own,
        workspace: &[],
    };
    let new = ids.into_iter().filter(|id| !lists.shown(id, session, None));
    new.collect()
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

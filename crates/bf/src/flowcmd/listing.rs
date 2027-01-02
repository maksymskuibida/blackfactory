//! What a list shows is written down once, so that a later word of the human can cover it.
//!
//! The log holds no line for an edit of a record. So when a list first shows an open change that no verdict and
//! no gate named, an entry as it was filed or redone last, or a line without a seal, one `list.shown` line says so. A message of the human covers
//! only what stood before it. The same line says when a change that was shown is gone, so that words from before
//! do not cover it when it returns. A line is written only for what is new, never on a machine without the key
//! and never in a run of the old flow. Only a list for a reader's eyes counts, never the data form.
//!
//! A list is shown to the human in the main session, and in a session under another once they typed a message there. Any
//! other list of such a session, and every one of an agent, was shown to nobody but them, so it writes no line. The guard names the caller of the call. A call the engine cannot
//! place writes no line either: a list that counts by mistake would let a word close what the human never saw. That
//! a shown change is gone is noted whoever finds it, because that shows nothing and only ends older words.

use super::events::{list_shown, LIST_SHOWN, POLICY_NOTICED};
use super::gather::append;
use super::renamed::Renamed;
use super::uncounted::{self, Uncounted};
use super::word::unseen;
use crate::base::args::Args;
use crate::context::caller::who::{human_typed_in, of_caller, under_another, HUMAN_TYPED};
use crate::context::caller::{told, Told};
use crate::flow::decide::{Open, OpenChange, Shown, Standing};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::Value;
use std::collections::BTreeSet;

/// An open change as the log names it.
pub fn shown_of(c: &OpenChange) -> Shown {
    (c.id.clone(), c.approved.clone(), c.now.clone())
}

/// Record what the list of this standing shows for the first time. The command that shows it only reads, so it goes
/// on when the line cannot be written; a later word on what was shown then says what to do.
///
/// The answer has a line for the list when it holds something new and does not count, so that nobody asks the human
/// about a list that covers nothing. An agent needs none: the human reads another.
pub fn note(args: &Args, cx: &mut Cx, st: &Standing, prints: Prints) -> Noted {
    let counts = write(cx, st, prints, &|cx| who_prints(args, cx));
    let counts = counts.unwrap_or(Counts::Yes);
    let line = match counts {
        Counts::Yes | Counts::OfAnAgent => None,
        Counts::NobodyTyped => Some(t("flowcmd.listing.nobody_typed", &[])),
        Counts::Contested => Some(t("flowcmd.listing.contested", &[])),
        Counts::Untold => Some(t("flowcmd.listing.untold", &[])),
    };
    Noted {
        counts: counts == Counts::Yes,
        line,
    }
}

/// What came of noting a list.
pub struct Noted {
    /// Whether the list counts as shown to the human.
    pub counts: bool,
    /// The line that says why a list with something new does not count.
    pub line: Option<String>,
}

/// The same for a list that is known to stand in front of the human.
pub fn note_shown(cx: &mut Cx, st: &Standing, prints: Prints) {
    let session = crate::decisions::asking_session().unwrap_or_default();
    let _ = write(cx, st, prints, &|_| (Counts::Yes, session.clone()));
}

/// What a list prints of the entries that wait for the human.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prints {
    /// Their names alone. That shows an open change, whose texts stand with it, and no entry.
    Names,
    /// Their words. Of an edit of the policy's text these say only that there is one.
    Words,
    /// Their words, and the text of the policy.
    WordsAndPolicy,
}

/// Whether a list counts as shown to the human.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Counts {
    Yes,
    /// An agent prints it.
    OfAnAgent,
    /// A session under another prints it, and the human typed nothing there.
    NobodyTyped,
    /// Somebody else has a line with the same command under way.
    Contested,
    Untold,
}

impl Counts {
    /// The name of the reason why the list does not count, which the strings have.
    fn why(self) -> Option<&'static str> {
        match self {
            Counts::Yes => None,
            Counts::OfAnAgent => Some(uncounted::OF_AN_AGENT),
            Counts::NobodyTyped => Some("nobody_typed"),
            Counts::Contested => Some("contested"),
            Counts::Untold => Some("untold"),
        }
    }
}

/// Whether the list counts, and the session that shows it.
fn who_prints(args: &Args, cx: &mut Cx) -> (Counts, String) {
    let counts = match told(cx.project(), args) {
        Told::By(caller) if !caller.agent.is_empty() => Counts::OfAnAgent,
        Told::By(caller) => {
            let who = of_caller(&caller);
            match under_another(cx, &who) && !human_typed_in(cx, &who) {
                true => Counts::NobodyTyped,
                false => return (Counts::Yes, caller.session),
            }
        }
        Told::Contested { .. } => Counts::Contested,
        Told::Untold => Counts::Untold,
    };
    (counts, String::new())
}

/// The ids that stood for another entry before a sync, of the kinds that this list shows: whoever reads it knows from then
/// on what they stand for. One that is closed is among them, because it is not on the list any more. The hook table has a
/// list of its own.
fn renamed_ids(cx: &mut Cx) -> R<Vec<String>> {
    let (own, workspace) = (cx.log_lines()?, cx.workspace_lines()?);
    let all = Renamed {
        own: &own,
        workspace: &workspace,
    };
    let is_here = |id: &String| ["D-", "P-", "V-", "RP-"].iter().any(|k| id.starts_with(k));
    Ok(all.ids().into_iter().filter(is_here).collect())
}

/// The entries that say that the policy's text was edited.
fn of_the_policy(cx: &mut Cx) -> R<BTreeSet<String>> {
    let lines = cx.log_lines()?;
    let noticed = lines.iter().filter(|l| l["kind"] == POLICY_NOTICED);
    Ok(noticed
        .filter_map(|l| l["id"].as_str().map(str::to_string))
        .collect())
}

/// The entries of these edits whose text no list can show.
fn without_text(cx: &mut Cx) -> R<BTreeSet<String>> {
    let lines = cx.log_lines()?;
    Ok(crate::rulefiles::policy_edits_without_text(
        cx.project(),
        &lines,
    ))
}

/// Whether an entry on an edit of the policy's text waits to be shown. One whose text is missing waits for its own id.
pub fn policy_is_new(cx: &mut Cx, st: &Standing) -> bool {
    let ids = of_the_policy(cx).unwrap_or_default();
    let gone = without_text(cx).unwrap_or_default();
    let mut new = st.unshown.iter().filter(|id| !gone.contains(*id));
    new.any(|id| ids.contains(id))
}

fn append_line(cx: &mut Cx, line: Value) -> R<()> {
    uncounted::written(cx.project(), &line);
    append(cx, vec![(LIST_SHOWN.to_string(), line)])?;
    Ok(())
}

fn write(
    cx: &mut Cx,
    st: &Standing,
    prints: Prints,
    counts: &dyn Fn(&mut Cx) -> (Counts, String),
) -> R<Counts> {
    let p = cx.project();
    if crate::reader::is_reader(p) || !crate::hook::shape::writable(p) {
        return Ok(Counts::Yes);
    }
    let texts = prints != Prints::Names;
    let mut changes: Vec<Shown> = st
        .open_changes
        .iter()
        .filter(|c| !c.listed)
        .map(shown_of)
        .collect();
    let mut entries: Vec<String> = match texts {
        true => st.unshown.clone(),
        false => Vec::new(),
    };
    if prints == Prints::Words && !entries.is_empty() {
        let policy = of_the_policy(cx)?;
        entries.retain(|id| !policy.contains(id));
    }
    let gone = without_text(cx)?;
    entries.retain(|id| !gone.contains(id));
    // The human knows what such an id stands for, and has not seen its text.
    let mut ids_alone: Vec<String> = Vec::new();
    let on_list: Vec<String> = st
        .open_list
        .iter()
        .filter(|_| texts)
        .filter_map(|o| match o {
            Open::Entry(id) if crate::rulefiles::list::joins(id) => Some(id.clone()),
            _ => None,
        })
        .collect();
    let mut unsealed: Vec<String> = if on_list.is_empty() {
        on_list
    } else {
        let known = crate::rulefiles::seen::Seen::of(&cx.log_lines()?);
        let new = on_list.into_iter().filter(|id| !known.ever(id));
        new.collect()
    };
    let mut renamed = match texts {
        true => renamed_ids(cx)?,
        false => Vec::new(),
    };
    if prints == Prints::Words && !renamed.is_empty() {
        let policy = of_the_policy(cx)?;
        let is_open = |id: &String| st.open_list.contains(&Open::Entry(id.clone()));
        renamed.retain(|id| !(policy.contains(id) && is_open(id)));
    }
    // An entry whose id the records have too is written down also where its text is not printed: a word closes it only then.
    let shared = match texts {
        true => unseen::not_listed(cx, st),
        false => Vec::new(),
    };
    // So is one that so far only lists showed which the human did not read, and here only with its text.
    let mut unread = match texts {
        true => unseen::never_read(cx, st),
        false => Vec::new(),
    };
    if !unread.is_empty() {
        let policy = of_the_policy(cx)?;
        let has_text = |id: &String| !(prints == Prints::Words && policy.contains(id));
        unread.retain(|id| has_text(id) && !gone.contains(id) && !entries.contains(id));
    }
    let mut unread_changes = unseen::changes_never_read(cx, st);
    let is_new =
        !(changes.is_empty() && entries.is_empty() && unsealed.is_empty() && renamed.is_empty());
    // Asked only when it changes something, because it reads every log.
    let (counted, session) =
        match is_new || !(shared.is_empty() && unread.is_empty() && unread_changes.is_empty()) {
            true => counts(cx),
            false => (Counts::Yes, String::new()),
        };
    // An id that a sync gave to another entry is written down again for each session that shows it.
    if !renamed.is_empty() && !session.is_empty() {
        let own = cx.log_lines()?;
        let all = Renamed {
            own: &own,
            workspace: &[],
        };
        renamed.retain(|id| !all.shown(id, &session, None));
        for id in renamed {
            let to = match crate::rulefiles::list::joins(&id) {
                true => &mut unsealed,
                false if gone.contains(&id) => &mut ids_alone,
                false => &mut entries,
            };
            if !to.contains(&id) {
                to.push(id);
            }
        }
    }
    let waiting = [&shared[..], &unread].concat();
    if !shared.is_empty() && counted == Counts::Yes {
        let policy = of_the_policy(cx)?;
        for id in unseen::to_write(cx, shared, &session, false) {
            let is_alone = gone.contains(&id) || prints == Prints::Words && policy.contains(&id);
            let to = match crate::rulefiles::list::joins(&id) {
                true => &mut unsealed,
                false if is_alone => &mut ids_alone,
                false => &mut entries,
            };
            if !to.contains(&id) {
                to.push(id);
            }
        }
    }
    if !unread.is_empty() && counted == Counts::Yes {
        for id in unseen::to_write(cx, unread, &session, true) {
            let to = match crate::rulefiles::list::joins(&id) {
                true => &mut unsealed,
                false => &mut entries,
            };
            if !to.contains(&id) {
                to.push(id);
            }
        }
    }
    if counted == Counts::Yes {
        unread_changes = unseen::changes_to_write(cx, unread_changes, &session);
    }
    changes.append(&mut unread_changes);
    if let Some(why) = counted.why() {
        entries.append(&mut unsealed);
        entries.extend(waiting);
        let list = Uncounted::new(why, &mut changes, &mut entries);
        uncounted::keep(cx.project(), list);
        ids_alone.clear();
    }
    changes.extend(st.shown_gone.iter().cloned());
    let nothing = changes.is_empty() && entries.is_empty() && unsealed.is_empty();
    if nothing && ids_alone.is_empty() {
        return Ok(counted);
    }
    let mut line = list_shown(&changes, &entries, &unsealed);
    if !ids_alone.is_empty() {
        line["without_text"] = serde_json::json!(ids_alone);
    }
    if !session.is_empty() {
        line["session"] = serde_json::json!(session);
        line[HUMAN_TYPED] = serde_json::json!(unseen::typed_in(cx, &session));
    }
    append_line(cx, line)?;
    Ok(counted)
}

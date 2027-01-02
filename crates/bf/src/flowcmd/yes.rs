//! What a yes to a gate closes on the list for the human: the note on the page that says it before, and the lines of
//! `bf word` that say it after.

use super::gather::Gathered;
use super::openlist::{change_entry, filed_entry, Lists};
use super::pagedata::Entry;
use super::snapshot::{take, Snap};
use crate::flow::decide::{Act, Open, Standing};
use crate::refusal::Fail;
use crate::rulefiles::list::{is_outside, joins, proposed};
use crate::standing::openlist::CHANGE_PREFIX;
use crate::standing::waiting::waits_for_you;
use crate::state::own_words;
use crate::store::Project;
use crate::strings::t;

/// For each row of the open list whether a yes to the gate closes it.
pub(super) struct Closes(Vec<Row>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Closed,
    /// A change of a rule file by hand: the question is closed and the new text is not accepted.
    NotAccepted,
    /// It needs an answer of its own.
    Stays,
    /// The human asked for a redo, so it stays and waits for Claude.
    Redo,
    /// An edit of the policy whose text the page cannot show. It needs an answer of its own too.
    WithoutText,
    /// A line of the engine's own that asks nothing.
    AsksNothing,
}

impl Closes {
    /// The lists hold the rows under the ids they were filed with. A proposed rule, an entry that waits for a redo, and a
    /// change of a promise whose text is not on the page need an answer of their own.
    /// `removed`: the promises that the page says are gone, with their words.
    pub(super) fn of(
        p: &Project,
        lists: &Lists,
        st: &Standing,
        (page, removed): (&[Snap], &[String]),
    ) -> Closes {
        let proposed = proposed(p);
        let is_on_page = |id: &String| {
            let mut changes = st.open_changes.iter().filter(|c| &c.id == id);
            changes.any(|c| {
                let same = |s: &Snap| &s.id == id && c.now.as_ref() == Some(&s.fp);
                page.iter().any(same)
            })
        };
        let row = |e: &Entry| {
            let bare = e.id.strip_prefix(CHANGE_PREFIX);
            let found = st.open_list.iter().find(|o| match o {
                Open::Change(id) => bare == Some(id),
                Open::Entry(id) | Open::Redo(id) => *id == e.id,
            });
            match found {
                None => Row::AsksNothing,
                Some(Open::Redo(_)) => Row::Redo,
                Some(Open::Change(id)) if is_on_page(id) || removed.contains(id) => Row::Closed,
                Some(Open::Entry(id)) if is_outside(id) => Row::NotAccepted,
                Some(Open::Entry(id)) if lists.without_text.contains(id) => Row::WithoutText,
                Some(Open::Entry(id)) if !proposed.contains_key(id) => Row::Closed,
                Some(_) => Row::Stays,
            }
        };
        Closes(lists.open.iter().map(row).collect())
    }

    /// Say on each row that needs an answer of its own that it waits for the human. A page never hides such a row.
    pub(super) fn mark(&self, open: &mut [Entry]) {
        for (e, row) in open.iter_mut().zip(&self.0) {
            if matches!(row, Row::Stays | Row::WithoutText | Row::NotAccepted) {
                mark_waiting(e);
            }
        }
    }

    /// The note of the open list. `open` holds the same rows with the ids that the page shows.
    pub(super) fn note(&self, open: &[Entry]) -> String {
        // The human's words need the id that the entry was filed with.
        let filed = |e: &Entry| {
            let shown = e.parts.iter().find(|(name, _)| name == "id");
            shown.map_or(e.id.clone(), |(_, filed)| filed.clone())
        };
        let rows = || open.iter().zip(&self.0);
        let stay = rows().filter_map(|(e, row)| match row {
            Row::Stays | Row::Redo => Some(e.id.clone()),
            Row::WithoutText => {
                let ids = [("id", e.id.as_str()), ("filed", &filed(e))];
                Some(t("flowcmd.page.open.without_text", &ids))
            }
            _ => None,
        });
        let stay = stay.collect::<Vec<_>>().join(", ");
        let closes = |row: &Row| matches!(row, Row::Closed | Row::NotAccepted);
        let key = match (self.0.iter().any(closes), stay.is_empty()) {
            (true, true) => "flowcmd.page.open.note",
            (true, false) => "flowcmd.page.open.note_but",
            (false, false) if self.0.contains(&Row::WithoutText) => {
                "flowcmd.page.open.note_none_but"
            }
            (false, false) => "flowcmd.page.open.note_none",
            (false, true) => "flowcmd.page.open.none",
        };
        let mut note = t(key, &[("ids", &stay)]);
        for (e, _) in rows().filter(|(_, row)| **row == Row::NotAccepted) {
            let by_hand = t("flowcmd.page.open.by_hand", &[("id", &filed(e))]);
            note = [note, by_hand].join(" ");
        }
        note
    }
}

/// Give an entry the part `waits: you`, as an item of a record says it.
pub(super) fn mark_waiting(e: &mut Entry) {
    if !waits_for_you(&e.parts) {
        e.parts.push(("waits".into(), "you".into()));
    }
}

/// What a word that approves a gate or says that the list was seen closed besides it: the id of each entry as the lists show it, and its first line.
/// What the command names itself is left out, because the answer says that already.
pub(super) fn closed_beside(
    g: &Gathered,
    acts: &[Act],
    before: &Standing,
    then: &Standing,
    unsealed: &[String],
) -> Vec<(String, String)> {
    if !acts
        .iter()
        .any(|a| matches!(a, Act::ApproveGate { .. } | Act::Seen))
    {
        return Vec::new();
    }
    let is_named = |o: &Open| {
        acts.iter().any(|a| match (a, o) {
            (Act::ApproveChanges { items }, Open::Change(id)) => items.iter().any(|(x, _)| x == id),
            (Act::Keep { entries, .. }, Open::Entry(id)) => entries.contains(id),
            _ => false,
        })
    };
    let is_left = |id: &String| {
        let mut left = then.open_list.iter();
        left.any(|o| matches!(o, Open::Entry(x) | Open::Redo(x) if x == id))
    };
    let now = take(&g.pages).unwrap_or_default();
    let row = |o: &Open| match o {
        Open::Change(id) if !then.open_list.contains(o) => {
            let change = before.open_changes.iter().find(|c| &c.id == id)?;
            Some(change_entry(g, &now, change))
        }
        // The function does not know what joins the list after it ran: the word itself names what it covers of that.
        Open::Entry(id) if !is_left(id) && (!joins(id) || unsealed.contains(id)) => {
            Some(filed_entry(id, g.log.entries.get(id), false))
        }
        _ => None,
    };
    let closed = before.open_list.iter().filter(|o| !is_named(o));
    let first_line = |e: Entry| {
        let line = e.sentence.lines().next().unwrap_or_default().to_string();
        (e.id, line)
    };
    closed.filter_map(row).map(first_line).collect()
}

/// A refusal that also says what was closed all the same.
pub(super) fn refused_beside(mut no: Fail, closed: &[(String, String)]) -> Fail {
    if let (Fail::Refused(r), false) = (&mut no, closed.is_empty()) {
        r.do_this.insert(0, closed_lines(closed).join("\n"));
    }
    no
}

/// The lines of `bf word` about them.
pub(super) fn closed_lines(closed: &[(String, String)]) -> Vec<String> {
    if closed.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![t("flowcmd.word.done.closed", &[])];
    lines.extend(closed.iter().map(|(id, line)| {
        t(
            "flowcmd.word.done.closed_one",
            &[("entry", &own_words::at_start(id)), ("line", line)],
        )
    }));
    let by_hand = closed.iter().filter(|(id, _)| is_outside(id));
    lines.extend(by_hand.map(|(id, _)| t("flowcmd.word.done.not_accepted", &[("id", id)])));
    lines
}

//! A promise that is gone, and the yes to a gate. The yes covers it when the page that it was given on says that the promise is
//! gone and shows the words that it had. Else the word has to name it.

use super::asked::{Asked, Message};
use super::by_gate::Reader;
use crate::flow::decide::{Act, ChangeKind, OpenChange};
use crate::flowcmd::gather::Gathered;
use crate::flowcmd::kept_page;
use crate::refusal::{from_key, Fail, R};
use crate::standing::openlist::words_before;
use crate::strings::t;
use crate::words::build_later::without_the_pick;
use std::collections::BTreeSet;

/// The changes the page of the gate's newest opening held as removed.
pub(super) fn removed_on_page(g: &Gathered, gate: &str) -> Vec<String> {
    let at = g.log.opened.iter().rposition(|o| o.gate == gate);
    at.and_then(|i| g.log.shown_changes.get(i))
        .into_iter()
        .flatten()
        .filter(|(_, _, to)| to.is_none())
        .map(|(id, _, _)| id.clone())
        .collect()
}

/// The gate that the acts approve, and the promises that its page held as removed, that are still gone and that no act answers.
fn unsaid(asked: &Asked) -> Option<(String, Vec<OpenChange>)> {
    let (gate, except) = asked.acts.iter().find_map(|a| match a {
        Act::ApproveGate { gate, except } => Some((gate, except)),
        _ => None,
    })?;
    let of_page = removed_on_page(&asked.g, gate);
    let settled = named_in(&asked.acts);
    let is_unsaid = |c: &&OpenChange| {
        c.kind == ChangeKind::Removed
            && of_page.contains(&c.id)
            && !except.contains(&c.id)
            && !settled.contains(&c.id)
    };
    let open = asked.before.open_changes.iter().filter(is_unsaid);
    Some((gate.clone(), open.cloned().collect()))
}

/// Refuse typed words that are more than a yes while such a promise is open. "Approved, but keep the printing." can be about it without
/// its id, so the session reads the words and the command says what they decide.
pub(super) fn refuse_more_than_a_yes(asked: &Asked, m: &Message, reader: &Reader) -> R<()> {
    let found = unsaid(asked).filter(|(_, unsaid)| !m.is_press && !unsaid.is_empty());
    let Some((gate, unsaid)) = found else {
        return Ok(());
    };
    let words = match m.picked {
        true => without_the_pick(&m.text),
        false => &m.text,
    };
    let said = reader.read(words, &gate);
    if said.is_plain && !said.own.trim().is_empty() {
        return Ok(());
    }
    let unsaid: Vec<&OpenChange> = unsaid.iter().collect();
    Err(refusal("flowcmd.word.removed_more", &gate, &unsaid))
}

/// Let the yes to a gate cover the removed promises of its page, where that page showed them. Refuses the yes while one is left
/// that neither the page nor the command answers.
pub(super) fn cover(asked: &mut Asked, m: &Message) -> R<()> {
    let Some((gate, unsaid)) = unsaid(asked).filter(|(_, unsaid)| !unsaid.is_empty()) else {
        return Ok(());
    };
    let press = m.is_press.then_some(m.text.as_str());
    let shown = kept_page::removed_shown(&asked.lines, &gate, m.turn, press);
    let covered = unsaid.iter().filter(|c| shown.contains(&c.id));
    let items: Vec<_> = covered.map(|c| (c.id.clone(), None)).collect();
    if !items.is_empty() {
        asked.acts.push(Act::ApproveChanges { items });
    }
    // The function decides what the word covers. What it leaves open was shown in another way since, or not at all.
    let then = asked.standing(m.turn).open_changes;
    let is_left = |c: &&OpenChange| {
        let mut still = then.iter();
        still.any(|x| x.id == c.id && x.kind == ChangeKind::Removed)
    };
    let left: Vec<&OpenChange> = unsaid.iter().filter(is_left).collect();
    if left.is_empty() {
        return Ok(());
    }
    let key = match m.is_press {
        true => "flowcmd.word.removed_pressed",
        false => "flowcmd.word.removed_unsaid",
    };
    let mut no = refusal(key, &gate, &left);
    // A page can show the words of a promise only where the log holds them.
    let can_show = left.iter().all(|c| words_before(&asked.g, c).is_some());
    if let (Fail::Refused(r), true) = (&mut no, can_show) {
        r.do_this
            .push(t("flowcmd.word.removed_on_page", &[("name", &gate)]));
    }
    Err(no)
}

/// The promises whose change the command names itself.
fn named_in(acts: &[Act]) -> BTreeSet<String> {
    let of = |a: &Act| match a {
        Act::ApproveChanges { items } | Act::RedoChanges { items } => {
            items.iter().map(|(id, _)| id.clone()).collect()
        }
        _ => Vec::new(),
    };
    acts.iter().flat_map(of).collect()
}

fn refusal(key: &str, gate: &str, changes: &[&OpenChange]) -> Fail {
    let ids: Vec<&str> = changes.iter().map(|c| c.id.as_str()).collect();
    let of = [
        ("name", gate),
        ("ids", &ids.join(", ")),
        ("list", &ids.join(",")),
        ("said", &ids.join(&t("flowcmd.on_commit.and", &[]))),
    ];
    from_key(key, &of)
}

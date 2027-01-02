//! A promise that is gone, and the yes to a gate. The yes covers it when the page that it was given on says that the promise is
//! gone and shows the words that it had. Else the word has to name it. A picked yes covers no promise that
//! its question plainly keeps.

use super::asked::{Asked, Message};
use super::by_gate::Reader;
use super::names::id_forms;
use crate::decisions::first_hit;
use crate::decisions::names::Known;
use crate::flow::decide::{Act, ChangeKind, OpenChange};
use crate::flowcmd::clauses::{phrases, split_at};
use crate::flowcmd::gather::Gathered;
use crate::flowcmd::kept_page;
use crate::refusal::{from_key, Fail, R};
use crate::standing::openlist::words_before;
use crate::strings::t;
use crate::words::build_later::without_the_pick;
use crate::words::meaning::stems;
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
        let is_kept = |c: &&OpenChange| m.picked && asks_to_keep(&m.question, asked, c, &gate);
        let kept: Vec<&OpenChange> = unsaid.iter().filter(is_kept).collect();
        return match kept.is_empty() {
            true => Ok(()),
            false => Err(refusal("flowcmd.word.removed_asked", &gate, &kept)),
        };
    }
    let unsaid: Vec<&OpenChange> = unsaid.iter().collect();
    Err(refusal("flowcmd.word.removed_more", &gate, &unsaid))
}

/// Whether a question plainly says that this very promise is kept: "Approve the gate plan, and keep the printing?" It does where a
/// part of a sentence that asks has a word of keeping, and every other word that tells something is the id or a word of the
/// promise. Any other word is a doubt, and then the yes covers the removal and the answer says so.
fn asks_to_keep(question: &str, asked: &Asked, gone: &OpenChange, gate: &str) -> bool {
    let list = |name: &str| phrases(&format!("flowcmd.word.removed_asked.{name}"));
    let (keep, against, choice) = (list("keep"), list("against"), list("choice"));
    let was = stems(&sentence_before(&asked.g, gone));
    let beside = [&keep.join(" "), &list("plain").join(" "), gate, &gone.id].map(stems);
    let id = Known::new(id_forms(&gone.id));
    let is_kept = |part: &str| {
        let mut said = stems(part);
        said.retain(|w| w.chars().count() > 2 && !beside.iter().any(|b| b.contains(w)));
        let is_named = !said.is_empty() || id.holds(part, &id_forms(&gone.id));
        first_hit(part, &keep).is_some()
            && first_hit(part, &against).is_none()
            && is_named
            && said.is_subset(&was)
    };
    // The sentences that do not ask can tell what was before. "Or keep the printing?" is the side that was not picked.
    let asks = |(at, s): &(usize, &str)| {
        question[at + s.len()..].starts_with('?') && first_hit(s, &choice).is_none()
    };
    let asking = split_at(question, ".!?").into_iter().filter(asks);
    let clauses = asking.flat_map(|(_, s)| split_at(s, ",;:"));
    let joint = |w: &str| ["and", "but"].contains(&w.to_lowercase().as_str());
    clauses.into_iter().any(|(_, clause)| {
        let words: Vec<&str> = clause.split_whitespace().collect();
        words
            .split(|w| joint(w))
            .any(|part| is_kept(&part.join(" ")))
    })
}

/// The sentence that a promise had before it went, where the log holds it. It is kept as its line in the record:
/// `- ID | kind | The sentence.`
fn sentence_before(g: &Gathered, gone: &OpenChange) -> String {
    let was = words_before(g, gone).unwrap_or_default();
    was.splitn(3, '|').last().unwrap_or("").trim().to_string()
}

/// The promises that the yes to a gate lets go, each with the sentence that it had.
pub(super) fn let_go(asked: &Asked) -> Vec<(String, String)> {
    let is_yes = |a: &Act| matches!(a, Act::ApproveGate { .. });
    if !asked.acts.iter().any(is_yes) {
        return Vec::new();
    }
    let agreed = asked.acts.iter().flat_map(|a| match a {
        Act::ApproveChanges { items } => items.iter().map(|(id, _)| id).collect(),
        _ => Vec::new(),
    });
    let agreed: BTreeSet<&String> = agreed.collect();
    let gone = asked.before.open_changes.iter();
    let gone = gone.filter(|c| c.kind == ChangeKind::Removed && agreed.contains(&c.id));
    gone.map(|c| {
        let was = sentence_before(&asked.g, c);
        (c.id.clone(), was.lines().next().unwrap_or("").to_string())
    })
    .collect()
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

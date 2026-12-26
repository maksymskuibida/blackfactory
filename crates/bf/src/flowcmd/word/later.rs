//! A newer message that takes an older yes back: "Approved.", then "Wait, not yet."
//!
//! It is looked for when the yes is used, to approve a gate or a change, to keep an entry, to close the list as seen or to
//! allow a less strict judge, and only among the messages of the same session, typed or picked. What is approved stays so. An
//! answer to a proposed rule has a reading of its own. What the words do not read as a no is missed, and stands in
//! `docs/engine.md` under the known limits.

use super::acts::settles;
use super::asked::{Asked, Message};
use super::names::{ids_ever, is_said, Names};
use super::refusals::{is_bare_no, takes_back};
use super::{record, WordIn};
use crate::decisions::left_unnamed;
use crate::decisions::names::holds_name;
use crate::flow::decide::{decide, Act, NoWhy, Open};
use crate::flowcmd::clauses::{clauses_of, phrases, split_at};
use crate::flowcmd::gather::Gathered;
use crate::refusal::{from_key, R};
use crate::rulefiles::list as rules;
use crate::state::fold::Turn;
use crate::statecache::Cx;
use crate::strings::t;
use crate::words::host::recorded_text_is_host;
use std::collections::BTreeSet;

/// Refuse a yes when the human wrote a newer message that takes it back. For a gate that message is recorded as a no to it, so
/// that no other older yes counts and the next page says it.
pub(super) fn refuse_older_yes(
    cx: &mut Cx,
    w: &WordIn,
    asked: &Asked,
    yes: &Message,
    all_ids: &BTreeSet<String>,
    names: &Names,
) -> R<()> {
    let agreed = agreed(&asked.acts);
    if agreed.is_empty() {
        return Ok(());
    }
    let gate = w.gate.as_ref().map(|(gate, _)| gate);
    let recorded = gate
        .map(|gate| recorded_no(cx, gate, yes.turn))
        .transpose()?;
    let no = match recorded.flatten() {
        Some(no) => no,
        None => {
            let Some(no) = newest_no(cx, asked, &agreed, yes.turn, all_ids, names)? else {
                return Ok(());
            };
            if let Some(gate) = gate {
                // One that settled something else is used up. It takes the yes back all the same.
                let _ = record(cx, &as_a_no(gate, &no.text));
            }
            no
        }
    };
    let short = |s: &str| -> String { s.trim().chars().take(300).collect() };
    let words = match no.picked {
        true => t(
            "flowcmd.word.taken_back.picked",
            &[
                ("answer", &short(&no.text)),
                ("question", &short(&no.asked)),
            ],
        ),
        false => short(&no.text),
    };
    Err(match gate {
        Some(gate) => from_key(
            "flowcmd.word.taken_back",
            &[("name", gate), ("words", &words)],
        ),
        None => from_key(
            "flowcmd.word.taken_back_beside",
            &[("what", &said_of(&agreed)), ("words", &words)],
        ),
    })
}

/// The acts that need a yes, without what they say of proposed rules.
fn agreed(acts: &[Act]) -> Vec<Act> {
    let own = |ids: &[String]| -> Vec<String> {
        let own = ids.iter().filter(|id| !rules::joins(id));
        own.cloned().collect()
    };
    let of = |a: &Act| match a {
        Act::Keep { entries, named } => {
            let entries = own(entries);
            let named = own(named);
            (!entries.is_empty()).then_some(Act::Keep { entries, named })
        }
        Act::ApproveGate { .. } | Act::ApproveChanges { .. } | Act::Seen | Act::LoosenMode => {
            Some(a.clone())
        }
        Act::TurnDown { .. }
        | Act::LeaveOpen { .. }
        | Act::Redo { .. }
        | Act::RedoChanges { .. }
        | Act::SetAbsent { .. } => None,
    };
    acts.iter().filter_map(of).collect()
}

/// The ids that the acts name.
fn ids_of(acts: &[Act]) -> Vec<&String> {
    let mut all = Vec::new();
    for a in acts {
        match a {
            Act::ApproveChanges { items } => all.extend(items.iter().map(|(id, _)| id)),
            Act::Keep { entries, .. } => all.extend(entries),
            _ => {}
        }
    }
    all
}

/// What the acts agree to, for the refusal.
fn said_of(acts: &[Act]) -> String {
    let ids: Vec<String> = ids_of(acts).into_iter().cloned().collect();
    let mut all = Vec::new();
    if !ids.is_empty() {
        all.push(ids.join(", "));
    }
    if acts.contains(&Act::Seen) {
        all.push(t("flowcmd.word.taken_back_beside.seen", &[]));
    }
    if acts.contains(&Act::LoosenMode) {
        all.push(t("flowcmd.word.taken_back_beside.loosen", &[]));
    }
    all.join(", ")
}

/// Before a gate is opened again: record a no that came after a yes which was recorded and did not count, so that the page names
/// the human's last answer. Whether it recorded one.
pub(in crate::flowcmd) fn note_no(cx: &mut Cx, g: &Gathered, gate: &str) -> R<bool> {
    let standing = decide(&g.input());
    let mut gates = standing.gates.iter();
    if !gates.any(|i| i.name == gate && i.outdated.is_some()) {
        return Ok(false);
    }
    let Some(yes) = g.log.said.get(gate).map(|s| s.turn) else {
        return Ok(false);
    };
    let asked = Asked::of(cx, &as_a_no(gate, ""))?;
    let all_ids = ids_ever(&asked.g, &asked.before, &asked.others);
    let names = Names::new(all_ids.iter(), rules::FileNames::of(cx.project()));
    let yes_to_it = [Act::ApproveGate {
        gate: gate.to_string(),
        except: Vec::new(),
    }];
    let Some(no) = newest_no(cx, &asked, &yes_to_it, yes, &all_ids, &names)? else {
        return Ok(false);
    };
    Ok(record(cx, &as_a_no(gate, &no.text)).is_ok())
}

fn as_a_no(gate: &str, message: &str) -> WordIn {
    WordIn {
        quote: message.to_string(),
        turn_down: Some((gate.to_string(), NoWhy::TakenBack)),
        ..WordIn::default()
    }
}

/// The newest message after the one with the yes that is on record as a no to the gate, whatever made it one.
fn recorded_no(cx: &mut Cx, gate: &str, yes: u64) -> R<Option<Turn>> {
    let st = cx.state()?;
    let noes = st.flow_positions.turned_down.iter();
    let newest = noes.filter(|(at, of)| *at > yes && of == gate).map(|n| n.0);
    let newest = newest.max();
    Ok(newest.and_then(|at| st.turns.iter().find(|x| x.seq == at).cloned()))
}

/// The newest message after the one with the yes that takes it back. A part of it that names
/// something else, and nothing that the yes is for, is about that.
fn newest_no(
    cx: &mut Cx,
    asked: &Asked,
    agreed: &[Act],
    yes: u64,
    all_ids: &BTreeSet<String>,
    names: &Names,
) -> R<Option<Turn>> {
    let p = cx.project().clone();
    let human = &p.policy.human;
    let turns = &cx.state()?.turns;
    let Some(yes) = turns.iter().find(|x| x.seq == yes) else {
        return Ok(None);
    };
    let is_newer = |x: &&Turn| {
        x.seq > yes.seq
            && x.session == yes.session
            && !x.unsealed
            && !recorded_text_is_host(&x.text)
    };
    // A picked answer takes back only what it could have approved.
    let settled = settles(agreed);
    let could_approve = |x: &Turn| {
        let mut each = settled.chunks(1);
        each.any(|one| left_unnamed(x, one).is_none())
    };
    let is_of_other = |text: &str| is_of_other(text, asked, agreed, all_ids, names);
    let gate = agreed.iter().find_map(|a| match a {
        Act::ApproveGate { gate, .. } => Some(gate),
        _ => None,
    });
    let is_no = |x: &&Turn| {
        if !x.picked && only_no_to_another(&x.text, gate, asked).is_some() {
            return false;
        }
        // The question of a picked answer was looked at by what it could approve.
        let (own, names_another) = without_others(&x.text, &is_of_other);
        (!x.picked || could_approve(x))
            && takes_back(&own, names_another, all_ids, names, human)
            && crate::decisions::is_not_marked(&p, x)
    };
    let mut newer = turns.iter().rev().filter(is_newer);
    Ok(newer.find(is_no).cloned())
}

/// A message without its parts about something else, and whether there were any. A part goes from one sign to the next. One
/// that leads to a colon, as in "look: not yet, wait.", takes its sentence along.
fn without_others(message: &str, is_of_other: &dyn Fn(&str) -> bool) -> (String, bool) {
    let mut own = String::new();
    let mut names_another = false;
    for (at, sentence) in split_at(message, ".!?") {
        let end = at + sentence.len();
        let sign = message[end..]
            .chars()
            .next()
            .map_or("", |c| &message[end..end + c.len_utf8()]);
        let parts = split_at(sentence, ",;");
        let leads = parts[0].1.contains(':') && is_of_other(parts[0].1);
        if leads && is_of_other(sentence) {
            names_another = true;
        } else {
            for (from, part) in parts {
                // With the sign before it, so that only the start of a sentence reads as one.
                let start = from.saturating_sub(1);
                if is_of_other(&sentence[start..from + part.len()]) {
                    names_another = true;
                } else {
                    own.push_str(&sentence[start..from + part.len()]);
                }
            }
        }
        own.push_str(sign);
    }
    (own, names_another)
}

/// Whether a text names something that waits, and nothing that the acts are for.
fn is_of_other(
    text: &str,
    asked: &Asked,
    agreed: &[Act],
    all_ids: &BTreeSet<String>,
    names: &Names,
) -> bool {
    let gate = agreed.iter().find_map(|a| match a {
        Act::ApproveGate { gate, .. } => Some(gate),
        _ => None,
    });
    if gate.is_some_and(|gate| holds_name(text, gate)) {
        return false;
    }
    let waiting = asked.waiting();
    let mut others = waiting.iter().filter(|other| Some(*other) != gate);
    let names_a_gate = others.any(|other| is_named_as_gate(text, other));
    if gate.is_some() {
        return names_a_gate;
    }
    let mut own = ids_of(agreed);
    if agreed.contains(&Act::Seen) {
        own.extend(asked.before.open_list.iter().map(|o| match o {
            Open::Change(id) | Open::Entry(id) | Open::Redo(id) => id,
        }));
    }
    let is_named = |id: &String| is_said(names, text, id);
    // What a message says of a rule is passed over where its words are read.
    let mut ids = all_ids.iter().filter(|id| !rules::joins(id));
    !own.into_iter().any(is_named) && (names_a_gate || ids.any(is_named))
}

/// The other gate, when a message says a plain no to it and nothing else: "No. The gate look is not approved." Behind any
/// bare "No" at its start, each part names that gate beside words of a short list alone. A word that is not on the list, such as "and", "this" or
/// "until", can tie the no to more, so the message is then read as any other. For a yes to a gate the other one can be in
/// any state, also before its page is linked.
pub(super) fn only_no_to_another(
    message: &str,
    gate: Option<&String>,
    asked: &Asked,
) -> Option<String> {
    if message.contains('?') || gate.is_some_and(|gate| holds_name(message, gate)) {
        return None;
    }
    let others = match gate {
        Some(_) => asked.before.gates.iter().map(|i| i.name.clone()).collect(),
        None => asked.waiting(),
    };
    let is_only = |other: &String| {
        // "look: not yet." is one part.
        let text = message.trim().to_lowercase().replace('\u{2019}', "'");
        let text = match text.strip_prefix(&format!("{}:", other.to_lowercase())) {
            Some(rest) => ["gate", other, rest].join(" "),
            None => text,
        };
        let parts = clauses_of(&text);
        // A bare "No" behind the part on the other gate is the last word of the message, and can be about this one.
        let mut noes = parts.iter().skip_while(|part| is_bare_no(part)).peekable();
        noes.peek().is_some() && noes.all(|part| is_plain_no_to(part, other))
    };
    others.into_iter().find(is_only)
}

/// Whether a part of a message names a gate as one and says no to it, in words of the short list alone.
fn is_plain_no_to(part: &str, gate: &str) -> bool {
    let plain = phrases("flowcmd.word.plain_no.words");
    let noes = phrases("flowcmd.word.plain_no.noes");
    let is_in = |list: &[String], word: &str| list.iter().any(|w| w == word);
    let inside = |c: char| c.is_alphanumeric() || "-_'".contains(c);
    let words = part.split(|c| !inside(c)).map(|w| w.trim_matches('\''));
    let gate = gate.to_lowercase();
    let mut words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    let Some(at) = words.iter().position(|w| *w == gate) else {
        return false;
    };
    words.remove(at);
    is_named_as_gate(part, &gate)
        && words.iter().filter(|w| is_in(&noes, w)).count() == 1
        && words.iter().filter(|w| **w == "gate").count() == 1
        && words.iter().all(|w| is_in(&plain, w) || is_in(&noes, w))
}

/// Whether a text names a gate as one: "gate look", "the look gate", or the name alone at the start of a sentence before a
/// colon. The name of a gate can be an everyday word, so "have a look" names none.
fn is_named_as_gate(text: &str, gate: &str) -> bool {
    let (text, gate) = (text.to_lowercase(), gate.to_lowercase());
    let is_quote = |c: char| "`\"'\u{201c}\u{201d}\u{2018}\u{2019}".contains(c);
    let in_word = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    let is_gate = |word: Option<&str>| matches!(word, Some("gate" | "gates"));
    text.match_indices(&gate).any(|(at, _)| {
        let (before, after) = (&text[..at], &text[at + gate.len()..]);
        if before.ends_with(in_word) || after.starts_with(in_word) {
            return false;
        }
        let before = before
            .trim_end_matches(is_quote)
            .trim_end_matches([' ', '\t']);
        let after = after.trim_start_matches(is_quote).trim_start();
        let starts = before.is_empty() || before.ends_with(['.', '!', '?', '\n']);
        is_gate(before.rsplit(|c| !in_word(c)).next())
            || is_gate(after.split(|c| !in_word(c)).next())
            || (starts && after.starts_with(':'))
    })
}

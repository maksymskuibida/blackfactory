//! A newer message that takes an older yes back: "Approved.", then "Wait, not yet."
//!
//! It is looked for when the yes is used, to approve a gate or a change, to keep an entry, to close the list as seen or to
//! allow a less strict judge, and only among the messages of the same session, typed or picked. What is approved stays so. An
//! answer to a proposed rule has a reading of its own. What the words do not read as a no is missed, and stands in
//! `docs/engine.md` under the known limits.

use super::acts::settles;
use super::asked::{Asked, Message};
use super::by_gate::is_named_as_gate;
use super::names::{id_forms, ids_ever, is_said, Names};
use super::press::known_press;
use super::refusals::{is_bare_no, takes_back};
use super::sent::{no_beside, without_page_lines, Lines, Typed};
use super::{record, WordIn};
use crate::decisions::left_unnamed;
use crate::decisions::names::holds_name;
use crate::flow::decide::{decide, Act, NoWhy, Open};
use crate::flowcmd::clauses::{clauses_of, phrases, split_at};
use crate::flowcmd::events::WORD_RECORDED;
use crate::flowcmd::gather::Gathered;
use crate::policy::HumanPol;
use crate::refusal::{from_key, R};
use crate::rulefiles::list as rules;
use crate::state::flow::acts_in;
use crate::state::fold::Turn;
use crate::state::said_when::is_newer_no;
use crate::statecache::Cx;
use crate::strings::t;
use crate::words::host::recorded_text_is_host;
use serde_json::Value;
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
    let human = cx.project().policy.human.clone();
    let turns = &cx.state()?.turns;
    let yes_at = turns.iter().find(|x| x.seq == yes.turn);
    let yes_at = yes_at.map_or(0, |x| x.said_at);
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
                // One that settled something else is used up. It takes the yes back all the same. One that approves another
                // gate too is left for the command on that gate, which records both.
                let reader = asked.reader(all_ids, names, &human);
                if super::elsewhere::may_be_of_another(cx, asked, gate, &no) {
                    // It takes the yes back, and says nothing sure of this page.
                } else if no.picked
                    || asked
                        .yes_to_another(&reader, &no.text, gate, no.seq)
                        .is_none()
                {
                    let _ = record(cx, &as_a_no(gate, &no.text));
                }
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
        false => match gate.and_then(|gate| line_of(&no, asked, gate, all_ids, names, &human)) {
            Some(line) => line,
            None => short(&no.text),
        },
    };
    // A press can be older than the yes and came after it. Then nobody took back a yes, and it is asked for once more. A typed
    // message has its second counted up, so one second apart says nothing.
    let is_unsure = no.is_from_page() && no.new_lines().is_empty() && no.said_at + 1 < yes_at;
    Err(match gate {
        Some(gate) if is_unsure => from_key(
            "flowcmd.press.read_after_yes",
            &[("name", gate), ("words", &words)],
        ),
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
        Act::ApproveGate { .. }
        | Act::Build { .. }
        | Act::ApproveChanges { .. }
        | Act::Seen
        | Act::LoosenMode => Some(a.clone()),
        Act::TurnDown { .. }
        | Act::BuildWaits { .. }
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
    let builds = acts.iter().filter_map(|a| match a {
        Act::Build { gate } => Some(gate.as_str()),
        _ => None,
    });
    all.extend(builds.map(|gate| t("flowcmd.word.taken_back_beside.build", &[("name", gate)])));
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
    let files = rules::FileNames::of(cx.project());
    let names = Names::of(&asked.g, &asked.before, &asked.others, files);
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
    let turn = |at: u64| st.turns.iter().find(|x| x.seq == at);
    let Some(yes) = turn(yes) else {
        return Ok(None);
    };
    let noes = noes.filter(|(_, of)| of == gate).filter_map(|n| turn(n.0));
    // The replay takes no yes from before a no that is on record, so none is taken here either.
    let newer = noes.filter(|no| no.seq > yes.seq || is_newer_no(no, yes));
    Ok(newer.max_by_key(|no| no.seq).cloned())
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
    let st = cx.state()?;
    let turns = &st.turns;
    let Some(yes) = turns.iter().find(|x| x.seq == yes) else {
        return Ok(None);
    };
    let is_newer = |x: &&Turn| {
        // Any session can read the thread of a page, so a press is not of the session alone that read it.
        let is_of_session = x.session == yes.session || x.is_from_page() || yes.is_from_page();
        is_newer_no(x, yes) && is_of_session && !x.unsealed && !recorded_text_is_host(&x.text)
    };
    // A picked answer takes back only what it could have approved.
    let settled = settles(agreed);
    let could_approve = |x: &Turn| {
        let mut each = settled.chunks(1);
        each.any(|one| left_unnamed(x, one).is_none())
    };
    let gate = agreed.iter().find_map(|a| match a {
        Act::ApproveGate { gate, .. } => Some(gate),
        _ => None,
    });
    let answers = gate.map(|gate| Lines {
        gate,
        all_ids,
        names,
        human,
    });
    let says_no = |x: &Turn| {
        // Words that only let the build wait take no yes to the design back.
        if gate.is_some_and(|gate| asked.is_only_of_the_build(gate, x)) {
            return false;
        }
        if let Some(press) = known_press(x, &asked.lines) {
            let is_no = !press.approves && gate == Some(&press.gate);
            return is_no || no_beside(&x.new_lines(), all_ids, names, human).is_some();
        }
        // Answers to questions and entries speak for those, by the same short forms typed and sent with Done.
        if let Some(answers) = answers.as_ref().filter(|_| !x.picked) {
            if x.by_done() {
                // The human can have written a line below what the page sent.
                return answers.sent_take_back(&x.text).is_some()
                    || no_beside(&x.new_lines(), all_ids, names, human).is_some();
            }
            match answers.typed(&x.text) {
                Typed::Stands => return false,
                Typed::TakesBack(_) => return true,
                Typed::Whole => {}
            }
        }
        let said = match x.picked {
            true => x.text.clone(),
            false => without_page_lines(&x.text),
        };
        let is_redo = || is_only_a_redo(&x.text, agreed, &redone_by(asked, x.seq));
        !(gate.is_none() && is_redo())
            && whole_says_no(&said, x.picked, asked, agreed, all_ids, names, human)
    };
    let is_no = |x: &&Turn| {
        // The question of a picked answer was looked at by what it could approve.
        (!x.picked || could_approve(x)) && says_no(x) && crate::decisions::is_not_marked(&p, x)
    };
    let mut newer = turns.iter().rev().filter(is_newer);
    Ok(newer.find(is_no).cloned())
}

/// Whether a message that is read as a whole takes back a yes to what the acts are for.
fn whole_says_no(
    text: &str,
    picked: bool,
    asked: &Asked,
    agreed: &[Act],
    all_ids: &BTreeSet<String>,
    names: &Names,
    human: &HumanPol,
) -> bool {
    let gate = agreed.iter().find_map(|a| match a {
        Act::ApproveGate { gate, .. } => Some(gate),
        _ => None,
    });
    let reader = asked.reader(all_ids, names, human);
    let said = gate
        .filter(|_| !picked)
        .map(|gate| (gate, reader.read(text, gate)));
    if let Some((gate, said)) = said.filter(|(_, said)| !said.others.is_empty()) {
        return takes_back(&said.own, false, all_ids, names, human)
            || reader.plain_no(&said, gate).is_some();
    }
    // A message that is not divided by gates.
    if gate.is_none() && !picked && only_no_to_another(text, asked).is_some() {
        return false;
    }
    let is_of_other = |text: &str| is_of_other(text, asked, agreed, all_ids, names);
    let (own, names_another) = without_others(text, &is_of_other);
    takes_back(&own, names_another, all_ids, names, human)
}

/// The line that took a yes to the gate back, for the refusal, with the message it stands in. None for a message of one line,
/// and where no line does it alone.
fn line_of(
    no: &Turn,
    asked: &Asked,
    gate: &str,
    all_ids: &BTreeSet<String>,
    names: &Names,
    human: &HumanPol,
) -> Option<String> {
    let message: String = no.text.trim().chars().take(300).collect();
    let alone = |line: &str| {
        let of = [("line", line.trim()), ("message", message.as_str())];
        t("flowcmd.word.taken_back.line", &of)
    };
    // The sentence of a button that approves is no no: the line beside it is.
    if known_press(no, &asked.lines).is_some_and(|press| press.approves) {
        return no_beside(&no.new_lines(), all_ids, names, human).map(|line| alone(line));
    }
    // So is one below what Done sent, when its answers say no no.
    let (around, answers) = (
        no.new_lines(),
        Lines {
            gate,
            all_ids,
            names,
            human,
        },
    );
    let says_none = || no.by_done() && answers.sent_take_back(&no.text).is_none();
    if let Some(line) = no_beside(&around, all_ids, names, human).filter(|_| says_none()) {
        return Some(alone(line));
    }
    let lines = no.text.lines().filter(|l| !l.trim().is_empty());
    if lines.count() < 2 {
        return None;
    }
    if no.by_done() {
        return answers.sent_take_back(&no.text).map(|line| alone(&line));
    }
    if let Typed::TakesBack(line) = answers.typed(&no.text) {
        return Some(alone(&line));
    }
    let agreed = [Act::ApproveGate {
        gate: gate.to_string(),
        except: Vec::new(),
    }];
    let is_no = |line: &str| whole_says_no(line, false, asked, &agreed, all_ids, names, human);
    let (line, beside) = answers.line_of_whole(&no.text, &is_no)?;
    let Some(beside) = beside else {
        return Some(alone(line));
    };
    let of = [("line", line), ("beside", beside), ("message", &message)];
    Some(t("flowcmd.word.taken_back.beside", &of))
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

/// What a message was recorded to have redone.
fn redone_by(asked: &Asked, message: u64) -> Vec<String> {
    let of_message = |l: &&Value| l["kind"] == WORD_RECORDED && l["turn"].as_u64() == Some(message);
    let words = asked.lines.iter().filter(of_message);
    let ids = |act: Act| match act {
        Act::Redo { entries } => entries,
        Act::RedoChanges { items } => items.into_iter().map(|(id, _)| id).collect(),
        _ => Vec::new(),
    };
    words.flat_map(acts_in).flat_map(ids).collect()
}

/// Whether a message says nothing but the redo that was recorded from it: "Please redo D-2 and D-3." That is settled, and
/// the list as seen leaves the redo open. Any other word can be about the rest of the list, and a wrong close hides an
/// entry, so then the message is read as any other.
fn is_only_a_redo(message: &str, agreed: &[Act], redone: &[String]) -> bool {
    let is_kept = ids_of(agreed).into_iter().any(|id| redone.contains(id));
    if redone.is_empty() || !agreed.contains(&Act::Seen) || is_kept || message.contains('?') {
        return false;
    }
    let words = message.split(|c: char| c.is_whitespace() || c == ',');
    let words = words.map(|w| {
        w.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    });
    let said: Vec<String> = words.filter(|w| !w.is_empty()).collect();
    let is_id = |word: &String, id: &String| {
        let forms = id_forms(id);
        forms.iter().any(|form| form.to_lowercase() == *word)
    };
    let plain = phrases("flowcmd.word.only_redo");
    said.contains(&"redo".to_string())
        && redone.iter().all(|id| said.iter().any(|w| is_id(w, id)))
        && said
            .iter()
            .all(|w| plain.contains(w) || redone.iter().any(|id| is_id(w, id)))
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
/// "until", can tie the no to more, so the message is then read as any other. It is asked for a yes that approves no gate.
fn only_no_to_another(message: &str, asked: &Asked) -> Option<String> {
    if message.contains('?') {
        return None;
    }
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
    asked.waiting().into_iter().find(is_only)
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

//! What in a message speaks against the acts that the command takes from it.

use super::acts::{refuse_entries, refuse_ids};
use super::names::{is_said, named_beside, shown_as, Names};
use super::WordIn;
use crate::decisions::names::holds_name;
use crate::decisions::{first_hit, only_questions, without};
use crate::flow::decide::{Act, NoWhy, Open, Standing};
use crate::flowcmd::clauses::{clauses_of, phrases, says_keep, seen_words};
use crate::flowcmd::declined;
use crate::flowcmd::declined::Declined;
use crate::flowcmd::gather::Gathered;
use crate::refusal::{from_key, R};
use crate::rulefiles::list::joins;
use crate::strings::t;
use crate::words::asks::Asks;
use crate::words::leave;
use crate::words::refuses::Refuses;
use std::collections::BTreeSet;

/// Refuse a message that names another thing than the command settles and not all of what it settles: "N-2 is
/// fine" says nothing of N-1. A message that names nothing is about what it answers. The ids and the gates are
/// looked at apart, because one message can approve a gate and answer a line of the list.
pub(super) fn refuse_other_names(
    text: &str,
    acts: &[Act],
    g: &Gathered,
    all_ids: &BTreeSet<String>,
    names: &Names,
    waiting: &[String],
) -> R<()> {
    let mut ids: BTreeSet<String> = BTreeSet::new();
    let mut gates: BTreeSet<String> = BTreeSet::new();
    let mut left_out: BTreeSet<String> = BTreeSet::new();
    for a in acts {
        match a {
            Act::BuildWaits { gate } | Act::Build { gate } => {
                gates.insert(gate.clone());
            }
            Act::ApproveGate { gate, except } => {
                gates.insert(gate.clone());
                left_out.extend(except.iter().cloned());
                // The words may speak of any promise on the page they approve.
                let page = g.log.opened.iter().rev().find(|o| &o.gate == gate);
                left_out.extend(
                    page.into_iter()
                        .flat_map(|o| &o.snapshot)
                        .map(|p| p.id.clone()),
                );
            }
            Act::ApproveChanges { items } | Act::RedoChanges { items } => {
                ids.extend(items.iter().map(|(id, _)| id.clone()));
            }
            Act::Keep { entries, .. } | Act::Redo { entries } => {
                ids.extend(entries.iter().cloned())
            }
            Act::LeaveOpen { entries } => left_out.extend(entries.iter().cloned()),
            Act::TurnDown { .. } | Act::Seen | Act::LoosenMode | Act::SetAbsent { .. } => {}
        }
    }
    let named = |id: &String| is_said(names, text, id);
    let mut all_ids = all_ids.clone();
    all_ids.retain(|id| !left_out.contains(id));
    let all_gates: BTreeSet<String> = waiting.iter().cloned().collect();
    for (settled, all) in [(&ids, &all_ids), (&gates, &all_gates)] {
        if settled.is_empty() || settled.iter().all(named) {
            continue;
        }
        if let Some(other) = all.iter().find(|id| !settled.contains(*id) && named(id)) {
            let other = shown_as(names, text, other);
            return Err(from_key("decisions.turn.names_else", &[("other", &other)]));
        }
    }
    Ok(())
}

/// Refuse a command that settles more ids than the message names, once it names one: "N-1 is fine" is no yes to
/// N-2, and "keep D-1" says nothing of D-2. A message that names none of them is about what it answers.
pub(super) fn refuse_unnamed(words: &str, acts: &[Act], names: &Names) -> R<()> {
    let (named, left): (Vec<String>, Vec<String>) = acts
        .iter()
        .filter_map(|a| match a {
            Act::ApproveChanges { items } | Act::RedoChanges { items } => {
                Some(items.iter().map(|(id, _)| id.clone()).collect())
            }
            Act::Keep { entries, .. } | Act::Redo { entries } => Some(entries.clone()),
            _ => None,
        })
        .flat_map(|ids: Vec<String>| ids)
        .partition(|id| is_said(names, words, id));
    if named.is_empty() || left.is_empty() {
        return Ok(());
    }
    let [named, left] = [named, left].map(|ids| ids.iter().map(|id| names.in_words(id)).collect());
    let (named, left): (Vec<String>, Vec<String>) = (named, left);
    Err(from_key(
        "flowcmd.word.only_some",
        &[("named", &named.join(", ")), ("ids", &left.join(", "))],
    ))
}

/// Refuse to take words on some ids as words about the whole list: "D-1 is fine" does not close D-2. Words that say
/// apart from any id that the list was seen are about all of it, whatever else the message names. `closed` are the
/// entries that `--seen` takes off the list.
pub(super) fn refuse_seen_beyond(
    message: &str,
    acts: &[Act],
    g: &Gathered,
    closed: &[&String],
    all_ids: &BTreeSet<String>,
    names: &Names,
) -> R<()> {
    let seen = seen_words();
    // An id that is left out or taken back says nothing about the rest, and those of the page are about the gate. One that
    // is agreed to limits the message to it.
    let mut left_out = page_ids(acts, g);
    let mut agreed: BTreeSet<&String> = BTreeSet::new();
    for a in acts {
        match a {
            Act::ApproveGate { except: ids, .. } | Act::LeaveOpen { entries: ids } => {
                left_out.extend(ids.iter().cloned());
            }
            Act::RedoChanges { items } => left_out.extend(items.iter().map(|(id, _)| id.clone())),
            Act::Redo { entries } => left_out.extend(entries.iter().cloned()),
            Act::ApproveChanges { items } => agreed.extend(items.iter().map(|(id, _)| id)),
            Act::Keep { entries, .. } => agreed.extend(entries),
            Act::TurnDown { .. }
            | Act::BuildWaits { .. }
            | Act::Build { .. }
            | Act::Seen
            | Act::LoosenMode
            | Act::SetAbsent { .. } => {}
        }
    }
    // Words that name the list itself speak of all of it, also beside an entry that the command keeps.
    let list = phrases("flowcmd.word.the_list");
    let of_all = |c: &&str| {
        let mut ids = all_ids.iter().filter(|id| is_said(names, c, id)).peekable();
        let of_list = first_hit(c, &list).is_some() && ids.clone().all(|id| agreed.contains(id));
        first_hit(c, &seen).is_some() && (ids.peek().is_none() || of_list)
    };
    if clauses_of(message).iter().any(of_all) {
        return Ok(());
    }
    let named = named_beside(names, message, all_ids, &left_out);
    let is_left =
        |id: &&&String| !named.contains(**id) && !left_out.contains(**id) && !agreed.contains(**id);
    let left = closed.iter().filter(is_left);
    let left: Vec<String> = left.map(|id| names.in_words(id)).collect();
    if named.is_empty() || left.is_empty() {
        return Ok(());
    }
    declined::refuse_as_seen(&named)?;
    let named = named.into_iter().map(|id| shown_as(names, message, id));
    let named: Vec<String> = named.collect();
    Err(from_key(
        "flowcmd.word.only_some",
        &[("named", &named.join(", ")), ("ids", &left.join(", "))],
    ))
}

/// The ids of the page of the gate of these acts.
fn page_ids(acts: &[Act], g: &Gathered) -> BTreeSet<String> {
    let gate = acts.iter().find_map(|a| match a {
        Act::ApproveGate { gate, .. } => Some(gate),
        _ => None,
    });
    let page = gate.and_then(|n| g.log.opened.iter().rev().find(|o| &o.gate == n));
    page.into_iter()
        .flat_map(|o| &o.snapshot)
        .map(|p| p.id.clone())
        .collect()
}

/// What in a message speaks against a yes.
pub(super) struct Against {
    /// The word of refusal, or the words that ask for a change.
    pub word: String,
    /// The text it stands in.
    pub text: String,
    /// It asks for a change to what the page of a gate shows.
    pub asks_change: bool,
    /// It refuses the approval in a phrase of the engine's own.
    pub refuses_yes: bool,
}

/// The words of refusal in a message, and for a gate the words that ask for a change to its page, each with the text it stands in: its clause, and the clauses of nothing but ids on
/// either side. "N-1, N-2: no" and "redo N-1, N-2" say it of both. A clause with a word of either list of the policy
/// is more than ids.
pub(super) fn refusals_in(
    message: &str,
    all_ids: &BTreeSet<String>,
    names: &Names,
    human: &crate::policy::HumanPol,
    is_gate: bool,
) -> Vec<Against> {
    let clauses = clauses_of(message);
    let lists = human.words();
    let asks = is_gate.then(Asks::new);
    let read = |c: &str| -> Option<(String, bool)> {
        let Some(asks) = &asks else {
            return lists.refusal_in(c).map(|w| (w, false));
        };
        // An answer to a rule is about no page, and it has a reading of its own.
        let names_id = |c: &str| {
            let mut ids = all_ids.iter().filter(|id| !joins(id));
            ids.any(|id| is_said(names, c, id))
        };
        match asks.asks(c, &names_a_rule, &names_id) {
            true => Some((c.trim().to_string(), true)),
            false => lists.refusal_in(&asks.without_plain(c)).map(|w| (w, false)),
        }
    };
    let refuses = Refuses::new(message, &lists);
    let refusing = |c: &str| {
        let refused = || refuses.hit(c).map(|w| (w, false, true));
        let of_lists = read(c).map(|(w, asks)| (w, asks, false));
        of_lists.or_else(refused)
    };
    let only_ids = |c: &&str| {
        let answers = refusing(c).is_some() || says_a_yes(c, human).is_some();
        // What stands between ids is short: "and", "und", "&".
        let mut words = c
            .split_whitespace()
            .filter(|w| !w.contains(|x: char| x.is_ascii_digit()) && !names.files.is_file(w));
        !answers
            && words.all(|w| w.chars().count() <= 3)
            && all_ids.iter().any(|id| is_said(names, c, id))
    };
    let mut out = Vec::new();
    for (i, clause) in clauses.iter().enumerate() {
        let Some((word, asks_change, refuses_yes)) = refusing(clause) else {
            continue;
        };
        let mut beside: Vec<&str> = clauses[..i]
            .iter()
            .rev()
            .take_while(|c| only_ids(c))
            .copied()
            .collect();
        beside.push(clause);
        beside.extend(clauses[i + 1..].iter().take_while(|c| only_ids(c)));
        out.push(Against {
            word,
            text: beside.join(" "),
            asks_change,
            refuses_yes,
        });
    }
    out
}

/// A yes that a no beside it takes back. The engine's own words of approval are among them whatever the project's list
/// says: a word taken out of that list may not hide a no.
pub(super) fn says_a_yes(text: &str, human: &crate::policy::HumanPol) -> Option<String> {
    let own = || crate::policy::HumanPol::default().approval_words;
    first_hit(text, &human.approval_words).or_else(|| first_hit(text, &own()))
}

/// Why a message is a no to the page of a gate, with the words. They ask for a change, or they hold back
/// or question a yes that the message has too. `half` are the ids that the command leaves out of the yes or has redone: words that
/// name one of them ask for a change to it.
pub(super) fn no_to_gate(
    message: &str,
    half: &[&String],
    all_ids: &BTreeSet<String>,
    names: &Names,
    human: &crate::policy::HumanPol,
) -> Option<(NoWhy, String)> {
    let against = refusals_in(message, all_ids, names, human, true);
    // "Yes, except N-1." takes a part of the page out, whatever the command says.
    let out = phrases("flowcmd.word.asks.takes_out");
    let ids = |c: &str| all_ids.iter().any(|id| !joins(id) && is_said(names, c, id));
    let of_half = |c: &&str| {
        half.iter().any(|id| is_said(names, c, id)) || (first_hit(c, &out).is_some() && ids(c))
    };
    let asked = against.iter().find(|a| a.asks_change);
    let asked = asked.map(|a| a.word.clone()).or_else(|| {
        let clause = clauses_of(message).into_iter().find(of_half);
        clause.map(|c| c.trim().to_string())
    });
    if let Some(words) = asked {
        return Some((NoWhy::Change, words));
    }
    // A message without a yes takes none back.
    says_a_yes(message, human)?;
    let held = against
        .into_iter()
        .find(|a| !is_of_rule(&a.text, all_ids, names));
    if let Some(held) = held {
        return Some((NoWhy::HeldBack, held.word));
    }
    let asks = only_questions(message);
    asks.then(|| (NoWhy::Question, message.trim().to_string()))
}

/// Whether a text is about a rule, and so about no page. The file of one can stand for it.
fn is_of_rule(text: &str, all_ids: &BTreeSet<String>, names: &Names) -> bool {
    let mut rules = all_ids.iter().filter(|id| joins(id));
    names_a_rule(text) || rules.any(|id| is_said(names, text, id))
}

/// Whether a message takes back a yes from before it: it asks for a change, refuses or puts off. What it says of a rule does
/// not count, nor a "No" that stands alone beside that or beside a part on something else, which is left out here (`names_another`). A question counts only when it asks for a change or puts off.
pub(super) fn takes_back(
    message: &str,
    names_another: bool,
    all_ids: &BTreeSet<String>,
    names: &Names,
    human: &crate::policy::HumanPol,
) -> bool {
    let of_rule = |text: &str| is_of_rule(text, all_ids, names);
    let asks = only_questions(message);
    let answers_another = names_another || of_rule(message);
    let bare = message.trim().trim_end_matches(['.', '!']);
    if leave::is_no(message) && !(answers_another && is_bare_no(bare)) {
        return true;
    }
    let counts = |a: &Against| {
        let puts_off = || {
            let text = without(&a.text, &human.harmless_phrases);
            first_hit(&text, &phrases("flowcmd.word.puts_off")).is_some()
        };
        !of_rule(&a.text)
            && !(answers_another && is_bare_no(&a.text))
            && (a.asks_change || !asks || puts_off())
    };
    let against = refusals_in(message, all_ids, names, human, true);
    against.iter().any(counts)
}

/// Whether a part of a message is a "No" that stands alone.
pub(super) fn is_bare_no(text: &str) -> bool {
    let word = text.trim().to_lowercase();
    ["no", "nope", "nein", "non"].contains(&word.as_str())
}

/// Whether a text names a rule by the form of its id ("RP-1", "RP 1", "RP1"). One that is answered is on no list any more.
fn names_a_rule(text: &str) -> bool {
    let low = text.to_uppercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let of = |w: &str| {
        w.strip_prefix("RP")
            .or(w.strip_prefix("RC"))
            .map(str::to_string)
    };
    let is_number = |w: &str| w.starts_with(|c: char| c.is_ascii_digit());
    words.iter().enumerate().any(|(i, w)| match of(w) {
        Some(rest) if rest.is_empty() => {
            words.get(i + 1).is_some_and(|n| is_number(n) || *w == "RC")
        }
        Some(rest) => is_number(&rest),
        None => false,
    })
}

/// Whether one of the acts approves, closes or loosens something.
pub(super) fn agrees(acts: &[Act]) -> bool {
    acts.iter().any(|a| {
        !matches!(
            a,
            Act::Redo { .. }
                | Act::TurnDown { .. }
                | Act::BuildWaits { .. }
                | Act::RedoChanges { .. }
                | Act::LeaveOpen { .. }
                | Act::SetAbsent { .. }
        )
    })
}

/// The ids that the acts of a command name.
struct Parts<'a> {
    /// Those that are left out, left open or asked to be redone.
    left: BTreeSet<&'a String>,
    /// Those that are agreed to.
    agreed: BTreeSet<&'a String>,
    /// The gate, the list as seen and a looser judge cover more than the ids the command names.
    covers_rest: bool,
}

impl Parts<'_> {
    fn of(acts: &[Act]) -> Parts<'_> {
        let mut left: BTreeSet<&String> = BTreeSet::new();
        let mut agreed: BTreeSet<&String> = BTreeSet::new();
        let mut covers_rest = false;
        for a in acts {
            match a {
                Act::ApproveGate { except, .. } => {
                    covers_rest = true;
                    left.extend(except);
                }
                Act::Seen | Act::LoosenMode | Act::Build { .. } => covers_rest = true,
                Act::RedoChanges { items } => left.extend(items.iter().map(|(id, _)| id)),
                Act::Redo { entries } | Act::LeaveOpen { entries } => left.extend(entries),
                Act::ApproveChanges { items } => agreed.extend(items.iter().map(|(id, _)| id)),
                Act::Keep { entries, .. } => agreed.extend(entries),
                Act::TurnDown { .. } | Act::BuildWaits { .. } | Act::SetAbsent { .. } => {}
            }
        }
        Parts {
            left,
            agreed,
            covers_rest,
        }
    }
}

/// The one rule for words that approve, close or loosen: the whole message holds none of the policy's words of refusal
/// or of putting off. A message that holds one counts only through a command that leaves out every id beside such a word,
/// in `--except` or `--redo`, and only with a word of approval in it. A word of refusal beside no id
/// refuses the whole, and one beside an id that `--change` or `--keep` agrees to refuses that. Beside those two the word
/// "change" only says what they are about; with no id beside it that takes a word of approval.
/// With `--except` or `--redo` the word of approval is needed whether or not the message holds a word of refusal.
/// The engine reads no further into a sentence than this.
pub(super) fn refuse_refusing(
    message: &str,
    acts: &[Act],
    w: &WordIn,
    all_ids: &BTreeSet<String>,
    names: &Names,
    human: &crate::policy::HumanPol,
    no: &Declined,
) -> R<()> {
    let open_gate = no.open_gate;
    let Parts {
        left,
        agreed,
        covers_rest,
    } = Parts::of(acts);
    if !agrees(acts) {
        return Ok(());
    }
    // "Drop it." can be the yes to a change that drops something.
    let discards = w.gate.is_some() && w.changes.is_empty();
    if leave::is_no_to_approval(message, discards) && !acts.iter().all(|a| is_declined(a, w)) {
        let of = [("word", message.trim())];
        return Err(from_key("flowcmd.word.refusing", &of));
    }
    // No words of refusal of the default list, but a project may have them in its own.
    let about = ["change", "changes"];
    // For the list alone, the words that say it was seen are the yes.
    let says_seen = w.seen && first_hit(message, &seen_words()).is_some();
    let holds_keep = !w.keep.is_empty() && says_keep(message);
    let says_keep = holds_keep && open_gate.is_none();
    // Beside `--keep` the word "keep" is the yes, while no gate is open that it could be about. Each of the two covers
    // what its option names and no more, so what another option agrees to needs a word of approval. The list as seen
    // holds the entries that are kept, but no change.
    let keeps_change = acts.iter().any(|a| matches!(a, Act::ApproveChanges { .. }));
    let own_words = match (w.seen, w.keep.is_empty()) {
        (true, true) => says_seen,
        (true, false) => says_seen && (says_keep || !keeps_change),
        (false, _) => says_keep,
    };
    let others = w.gate.is_some() || !w.changes.is_empty() || w.loosen_mode;
    let approving = first_hit(message, &human.approval_words).is_some() || (own_words && !others);
    let mut refused = None;
    for against in refusals_in(message, all_ids, names, human, w.gate.is_some()) {
        let Against {
            word,
            text,
            refuses_yes,
            ..
        } = against;
        let beside: Vec<&String> = all_ids
            .iter()
            .filter(|id| is_said(names, &text, id))
            .collect();
        if no.says(&beside, &agreed) {
            continue;
        }
        no.refuse_unnamed(&beside)?;
        let of_agreed = match beside.is_empty() {
            true => !covers_rest && approving,
            false => beside.iter().all(|id| agreed.contains(*id)),
        };
        let others = human
            .refusal_words
            .iter()
            .filter(|w| !about.contains(&w.to_lowercase().as_str()));
        let others: Vec<String> = others.cloned().collect();
        if of_agreed
            && !refuses_yes
            && first_hit(&without(&text, &human.harmless_phrases), &others).is_none()
        {
            continue;
        }
        if beside.is_empty() || !beside.iter().all(|id| left.contains(*id)) {
            let mut no = from_key("flowcmd.word.refusing", &[("word", &word)]);
            let missing = beside.iter().filter(|id| !left.contains(**id));
            let missing: Vec<String> = missing.map(|id| shown_as(names, &text, id)).collect();
            if let (crate::refusal::Fail::Refused(r), false) = (&mut no, missing.is_empty()) {
                let ids = missing.join(", ");
                r.do_this
                    .push(t("flowcmd.word.beside_refusal", &[("ids", &ids)]));
            }
            return Err(no);
        }
        refused = Some(word);
    }
    match refused {
        Some(word) if !approving => {
            let mut no = from_key("flowcmd.word.only_refusing", &[("word", &word)]);
            if let (crate::refusal::Fail::Refused(r), Some(gate)) = (&mut no, open_gate) {
                if holds_keep {
                    let step = t("flowcmd.word.keep_beside_gate", &[("name", gate)]);
                    r.do_this.push(step);
                }
            }
            Err(no)
        }
        // Words on what is left out say nothing of the rest, also with no word of refusal among them.
        None if !approving && !left.is_empty() => {
            let ids: Vec<String> = left.into_iter().cloned().collect();
            Err(refuse_entries("flowcmd.word.only_left_out", &ids))
        }
        _ => Ok(()),
    }
}

/// The answer to a proposed rule that the command declines is a no as it should be.
fn is_declined(act: &Act, w: &WordIn) -> bool {
    let Act::Keep { entries, .. } = act else {
        return matches!(act, Act::SetAbsent { .. });
    };
    entries.iter().all(|id| w.decline.contains(id))
}

/// Refuse to take words about a part as words about a whole gate: "N-2 is fine" approves none. Every id the message
/// names must be one the command carries, or it names every promise of the page, but for those left out or taken back. When
/// all it names is agreed to by another option, the gate needs a yes of its own.
pub(super) fn refuse_part_only(
    words: &str,
    acts: &[Act],
    g: &Gathered,
    before: &Standing,
    all_ids: &BTreeSet<String>,
    names: &Names,
    approval_words: &[String],
) -> R<()> {
    let on_page = page_ids(acts, g);
    let off_page = |ids: Vec<&String>| -> Vec<String> {
        let ids = ids.into_iter().filter(|id| !on_page.contains(*id));
        ids.cloned().collect()
    };
    let mut carried: BTreeSet<String> = BTreeSet::new();
    let mut agreed: BTreeSet<String> = BTreeSet::new();
    let mut gate_name = None;
    for a in acts {
        match a {
            Act::ApproveGate { gate, except } => {
                gate_name = Some(gate);
                carried.extend(except.iter().cloned());
            }
            Act::RedoChanges { items } => carried.extend(items.iter().map(|(id, _)| id.clone())),
            Act::ApproveChanges { items } => {
                agreed.extend(off_page(items.iter().map(|(id, _)| id).collect()));
            }
            Act::Keep { entries, .. } => agreed.extend(off_page(entries.iter().collect())),
            Act::Redo { entries } | Act::LeaveOpen { entries } => {
                carried.extend(off_page(entries.iter().collect()));
            }
            Act::TurnDown { .. }
            | Act::BuildWaits { .. }
            | Act::Build { .. }
            | Act::Seen
            | Act::LoosenMode
            | Act::SetAbsent { .. } => {}
        }
    }
    let Some(gate) = gate_name else {
        return Ok(());
    };
    carried.extend(agreed.iter().cloned());
    let mut named = named_beside(names, words, all_ids, &carried);
    let every = named.iter().all(|id| on_page.contains(*id))
        && on_page
            .iter()
            .all(|id| named.contains(id) || carried.contains(id));
    if named.is_empty() {
        // Words on what another option agrees to are no yes to the gate. It needs a yes of its own: apart from any id,
        // or a word of approval with the name of the gate, also beside an id that is agreed to.
        let of_gate = |c: &&str| {
            let (named, yes) = (holds_name(c, gate), first_hit(c, approval_words).is_some());
            let mut ids = all_ids.iter().filter(|id| is_said(names, c, id)).peekable();
            match ids.peek() {
                None => named || yes,
                Some(_) => named && yes && ids.all(|id| agreed.contains(id)),
            }
        };
        if clauses_of(words).iter().any(of_gate) {
            return Ok(());
        }
        let of_agreed = |id: &&String| agreed.contains(*id) && is_said(names, words, id);
        named = all_ids.iter().filter(of_agreed).collect();
        if named.is_empty() {
            return Ok(());
        }
    } else if every {
        return Ok(());
    }
    let ids: Vec<String> = named.into_iter().cloned().collect();
    let shown: Vec<String> = ids.iter().map(|id| shown_as(names, words, id)).collect();
    let mut no = refuse_ids("flowcmd.word.part_only", &shown);
    // The step that records words on a part alone works only for what is open.
    let (mut change, mut keep) = (Vec::new(), Vec::new());
    for id in ids {
        if before.open_changes.iter().any(|c| c.id == id) {
            change.push(id);
        } else if before.open_list.contains(&Open::Entry(id.clone())) {
            keep.push(id);
        }
    }
    if let crate::refusal::Fail::Refused(r) = &mut no {
        for (flag, ids) in [("--change", change), ("--keep", keep)] {
            if !ids.is_empty() {
                let places = [("flag", flag), ("ids", &ids.join(", "))];
                r.do_this.push(t("flowcmd.word.part_alone", &places));
            }
        }
    }
    Err(no)
}

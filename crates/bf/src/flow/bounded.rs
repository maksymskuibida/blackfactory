//! The fixed rules of the deciding function, checked on every log up to a length.
//!
//! `props.rs` draws random logs. Here nothing is drawn: a [`World`] names a start of the log and a small set of
//! lines, and every log that adds up to `depth` of those lines, in every order and with repeats, is decided and
//! checked. So a rule that passes here holds for all logs of that world up to that length, and a rule that fails
//! prints the shortest log that breaks it, because shorter logs are checked first.
//!
//! The rules are written against the log alone. None of them calls an internal of `decide`.
//!
//! The depths of the default run are small. `BF_BOUND_EXTRA=1` checks one line more in every world.

use super::decide::*;
use super::fingerprint::{hash_pairs, promise_set_hash, Promise};
use super::gen::{content, promise};
use std::sync::atomic::{AtomicU64, Ordering};

// ---- reading the log ----

/// The place of a word and what it carried.
struct Spoken<'a> {
    at: usize,
    turn: u64,
    /// Where the human's message stands: at its own line, or at the word when it has none.
    said: usize,
    acts: &'a [Act],
}

impl Spoken<'_> {
    fn has(&self, wanted: impl Fn(&Act) -> bool) -> bool {
        self.acts.iter().any(wanted)
    }

    fn approves(&self, gate: &str) -> bool {
        self.has(|a| matches!(a, Act::ApproveGate { gate: g, .. } if g == gate))
    }

    /// The word leaves this promise out of the gates it approves.
    fn leaves_out(&self, id: &str) -> bool {
        self.has(|a| match a {
            Act::ApproveGate { except, .. } => except.iter().any(|x| x == id),
            Act::RedoChanges { items } => items.iter().any(|(x, _)| x == id),
            _ => false,
        })
    }
}

/// The recorded words of the human: each turn counts once, at its first word that is the human's.
fn words(events: &[Ev]) -> Vec<Spoken<'_>> {
    let mut out: Vec<Spoken> = Vec::new();
    for (at, e) in events.iter().enumerate() {
        let Ev::Word {
            turn,
            human: true,
            acts,
        } = e
        else {
            continue;
        };
        if out.iter().any(|w| w.turn == *turn) {
            continue;
        }
        let said = events[..at]
            .iter()
            .position(|e| matches!(e, Ev::Said { turn: t } if t == turn))
            .unwrap_or(at);
        out.push(Spoken {
            at,
            turn: *turn,
            said,
            acts,
        });
    }
    out
}

/// A gate as the word at `word` met it: its newest opening before the word, with the page linked before the
/// human spoke.
struct Page<'a> {
    at: usize,
    kind: GateKind,
    snapshot: &'a [(Id, Fp)],
    shown: &'a [EntryId],
}

fn page_before<'a>(events: &'a [Ev], gate: &str, word: &Spoken) -> Option<Page<'a>> {
    let at = events[..word.at]
        .iter()
        .rposition(|e| matches!(e, Ev::GateOpened { gate: g, .. } if g == gate))?;
    let linked = events[at..word.at]
        .iter()
        .position(|e| matches!(e, Ev::PageLinked { gate: g } if g == gate))?
        + at;
    let Ev::GateOpened {
        kind,
        snapshot,
        shown,
        ..
    } = &events[at]
    else {
        return None;
    };
    (linked < word.said).then_some(Page {
        at,
        kind: *kind,
        snapshot,
        shown,
    })
}

/// Whether a word of the human approved a design gate on its linked page, before the place `before`.
fn design_approved(events: &[Ev], before: usize) -> bool {
    words(events).iter().any(|w| {
        w.at < before
            && w.acts.iter().any(|a| match a {
                Act::ApproveGate { gate, .. } => {
                    page_before(events, gate, w).is_some_and(|p| p.kind == GateKind::Design)
                }
                _ => false,
            })
    })
}

/// The first record of verification `n` that counts: after its first start, by the holder of the token, who is
/// not the one that asked, and on the content of the start.
fn record(events: &[Ev], n: u64) -> Option<(usize, &Content, &str, &[VerifyItem])> {
    let (at, asker, started, given) = events.iter().enumerate().find_map(|(i, e)| match e {
        Ev::VerifyStarted {
            n: m,
            asker,
            content,
            set_hash,
        } if *m == n => Some((i, asker, content, set_hash)),
        _ => None,
    })?;
    for (i, e) in events.iter().enumerate().skip(at + 1) {
        match e {
            Ev::VerifyAbandoned { n: m, .. } if *m == n => return None,
            Ev::VerifyRecorded {
                n: m,
                holder,
                holds_token: true,
                content,
                set_hash,
                items,
            } if *m == n && holder != asker && content.same_as(started) => {
                // A record of other promises than those of the start is of no set at all.
                let set = if set_hash == given { set_hash } else { "" };
                return Some((i, content, set, items));
            }
            _ => {}
        }
    }
    None
}

/// The verification that was started last and was not given up, when it is recorded.
fn newest(events: &[Ev]) -> Option<(&Content, &str, &[VerifyItem])> {
    let mut order: Vec<u64> = Vec::new();
    for e in events {
        if let Ev::VerifyStarted { n, .. } = e {
            if !order.contains(n) {
                order.push(*n);
            }
        }
    }
    let given_up = |n: u64| {
        let start = events
            .iter()
            .position(|e| matches!(e, Ev::VerifyStarted { n: m, .. } if *m == n));
        let up = |e: &Ev| matches!(e, Ev::VerifyAbandoned { n: m, .. } if *m == n);
        record(events, n).is_none() && start.is_some_and(|s| events[s..].iter().any(up))
    };
    let last = order.into_iter().rev().find(|n| !given_up(*n))?;
    record(events, last).map(|(_, c, s, i)| (c, s, i))
}

/// Whether the newest verification of a log is a passing one of exactly this content and these promises.
fn verified(events: &[Ev], content: &Content, set: &[(&str, &str)]) -> bool {
    newest(events).is_some_and(|(c, hash, items)| {
        c.same_as(content)
            && hash == hash_pairs(set)
            && items.len() == set.len()
            && set.iter().all(|(id, _)| {
                let mut mine = items.iter().filter(|i| i.id == *id);
                mine.next().is_some_and(|i| i.pass && i.receipts_ok) && mine.next().is_none()
            })
    })
}

fn pairs(set: &[Promise]) -> Vec<(&str, &str)> {
    set.iter().map(|p| (p.id.as_str(), p.fp.as_str())).collect()
}

/// Whether a redo that a word of the human asked for is not recorded done, at the place `before`.
fn redo_waits(events: &[Ev], before: usize) -> bool {
    let events = &events[..before];
    words(events).iter().any(|w| {
        w.acts.iter().any(|a| match a {
            Act::Redo { entries } => entries.iter().any(|id| {
                let filed = |e: &Ev| match e {
                    Ev::Decision {
                        id: x,
                        important: true,
                    }
                    | Ev::PolicyEdited { id: x } => x == id,
                    _ => false,
                };
                let done = |e: &Ev| matches!(e, Ev::Redone { entry } if entry == id);
                events[..w.at].iter().any(filed) && !events[w.at..].iter().any(done)
            }),
            _ => false,
        })
    })
}

/// Whether the word approves the final gate `gate` on exactly what its page showed: all of it, with no redo in the
/// same word and none waiting from before.
fn final_word(events: &[Ev], gate: &str, w: &Spoken) -> bool {
    let Some(page) = page_before(events, gate, w).filter(|p| p.kind == GateKind::Final) else {
        return false;
    };
    let set: Vec<(&str, &str)> = page
        .snapshot
        .iter()
        .map(|(i, f)| (i.as_str(), f.as_str()))
        .collect();
    let read = events[..w.at].iter().rev().find_map(|e| match e {
        Ev::Reread {
            turn,
            gate: g,
            content,
            set_hash,
        } if *turn == w.turn && g == gate => Some((content.as_ref(), set_hash)),
        _ => None,
    });
    let Some((Some(there), hash)) = read else {
        return false;
    };
    let whole = page.snapshot.iter().all(|(id, fp)| {
        let newest = text_shown_last(events, w.said, id);
        !w.leaves_out(id) && newest.as_ref() == Some(fp)
    });
    let redo = |a: &Act| matches!(a, Act::Redo { .. } | Act::RedoChanges { .. });
    w.approves(gate)
        && whole
        && !w.has(redo)
        && !redo_waits(events, w.at)
        && !redo_waits(events, w.said)
        && page
            .shown
            .iter()
            .all(|id| filed_last(&events[..w.at], id).is_none_or(|filed| filed < page.at))
        && there.clean
        && *hash == hash_pairs(&set)
        && design_approved(events, w.at)
        && verified(&events[..page.at], there, &set)
        && verified(&events[..w.at], there, &set)
}

/// Whether the final gate that was opened last has the human's word on what its page showed.
fn final_counts(events: &[Ev]) -> bool {
    let last = events.iter().enumerate().rev().find_map(|(i, e)| match e {
        Ev::GateOpened {
            gate,
            kind: GateKind::Final,
            ..
        } => Some((i, gate)),
        _ => None,
    });
    let Some((at, gate)) = last else { return false };
    // The same name opened again as another kind is no final gate any more.
    let replaced = events[at + 1..]
        .iter()
        .any(|e| matches!(e, Ev::GateOpened { gate: g, .. } if g == gate));
    !replaced
        && words(events)
            .iter()
            .any(|w| w.at > at && final_word(events, gate, w))
}

/// What the human's words cover, read word by word: for each promise the text the last of them covered.
fn covered(events: &[Ev]) -> Vec<(Id, Fp)> {
    let mut out: Vec<(Id, Fp)> = Vec::new();
    // A gate is approved once for each opening.
    let mut used: Vec<usize> = Vec::new();
    for w in words(events) {
        for a in w.acts {
            match a {
                Act::ApproveGate { gate, .. } => {
                    let Some(page) = page_before(events, gate, &w) else {
                        continue;
                    };
                    let counts = match page.kind {
                        GateKind::Final => design_approved(events, w.at),
                        _ => true,
                    };
                    if !counts || used.contains(&page.at) {
                        continue;
                    }
                    if page.kind != GateKind::Final || final_word(events, gate, &w) {
                        used.push(page.at);
                    }
                    for (id, fp) in page.snapshot {
                        // A yes to the page is not about a text that a newer list replaced.
                        let newest = text_shown_last(events, w.said, id);
                        if !w.leaves_out(id) && newest.as_ref() == Some(fp) {
                            out.retain(|(x, _)| x != id);
                            out.push((id.clone(), fp.clone()));
                        }
                    }
                }
                Act::ApproveChanges { items } => {
                    for (id, fp) in items {
                        let was = out.iter().find(|(x, _)| x == id).map(|(_, f)| f.clone());
                        if shown_last(events, w.said, id) == Some((was, fp.clone())) {
                            out.retain(|(x, _)| x != id);
                            out.extend(fp.clone().map(|fp| (id.clone(), fp)));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The text of a promise that was put in front of the human last before `before`. A list line that only says that a
/// difference is gone holds the same text twice and shows none.
fn text_shown_last(events: &[Ev], before: usize, id: &str) -> Option<Fp> {
    let shown = |e: &Ev| match e {
        Ev::Listed { changes, .. } => changes.iter().any(|(x, from, to)| x == id && from != to),
        Ev::PageLinked { .. } => true,
        _ => false,
    };
    let mut at = before;
    while let Some(i) = events[..at].iter().rposition(shown) {
        if let Some((_, to)) = shown_at(events, i, id) {
            return to;
        }
        at = i;
    }
    None
}

/// The pair of texts of a promise, approved and new, that a list or a linked page named last before `before`.
fn shown_last(events: &[Ev], before: usize, id: &str) -> Option<(Option<Fp>, Option<Fp>)> {
    (0..before).rev().find_map(|i| shown_at(events, i, id))
}

/// The pair of texts of a promise that the line at `i` names, when it is a list or the first link of a page.
fn shown_at(events: &[Ev], i: usize, id: &str) -> Option<(Option<Fp>, Option<Fp>)> {
    match &events[i] {
        Ev::Listed { changes, .. } => {
            let mine = changes.iter().rev().find(|(x, _, _)| x == id);
            mine.map(|(_, from, to)| (from.clone(), to.clone()))
        }
        Ev::PageLinked { gate } => {
            let of = |e: &Ev| matches!(e, Ev::GateOpened { gate: g, .. } if g == gate);
            let linked = |e: &Ev| matches!(e, Ev::PageLinked { gate: g } if g == gate);
            let open = events[..i].iter().rposition(of)?;
            let Ev::GateOpened { snapshot, .. } = &events[open] else {
                return None;
            };
            // Only the first link of an opening puts the page in front of the human.
            if events[open..i].iter().any(linked) {
                return None;
            }
            let (_, to) = snapshot.iter().find(|(x, _)| x == id)?;
            // The page shows the text beside the one that was approved when it was linked.
            let from = covered(&events[..i]).into_iter().find(|(x, _)| x == id);
            Some((from.map(|(_, f)| f), Some(to.clone())))
        }
        _ => None,
    }
}

/// The judge mode in force: stricter always, less strict only by a word of the human that was not used yet and
/// that was given after the last time the mode was made strict.
fn mode_now(events: &[Ev], start: JudgeMode) -> JudgeMode {
    let (mut mode, mut allowed) = (start, false);
    let spoken = words(events);
    for (at, e) in events.iter().enumerate() {
        match e {
            Ev::ModeSet {
                to: JudgeMode::Strict,
            } => (mode, allowed) = (JudgeMode::Strict, false),
            Ev::ModeSet { .. } if allowed => (mode, allowed) = (JudgeMode::Normal, false),
            _ => {}
        }
        if spoken
            .iter()
            .any(|w| w.at == at && w.has(|a| *a == Act::LoosenMode))
        {
            allowed = true;
        }
    }
    mode
}

/// Where an entry for the human was filed last: as a decision, as an edit of the policy, as a verification that
/// was given up, or as redone after the human asked for a redo. None when it is no entry for the human.
fn filed_last(events: &[Ev], id: &str) -> Option<usize> {
    let mut found = None;
    let mut asked = false;
    let spoken = words(events);
    for (at, e) in events.iter().enumerate() {
        match e {
            Ev::Decision {
                id: x,
                important: true,
            }
            | Ev::PolicyEdited { id: x }
                if x == id =>
            {
                found = Some(at)
            }
            Ev::Redone { entry } if entry == id && asked => (found, asked) = (Some(at), false),
            Ev::VerifyAbandoned { n, .. } if abandoned_entry(*n) == id => {
                let started = |e: &Ev| matches!(e, Ev::VerifyStarted { n: m, .. } if m == n);
                // Given up once, and only while it was under way.
                if found.is_none()
                    && events[..at].iter().any(started)
                    && record(&events[..at], *n).is_none()
                {
                    found = Some(at)
                }
            }
            _ => {}
        }
        let redo = |a: &Act| matches!(a, Act::Redo { entries } if entries.iter().any(|x| x == id));
        if found.is_some() && spoken.iter().any(|w| w.at == at && w.has(redo)) {
            asked = true;
        }
    }
    found
}

/// Whether a word of the human closed an entry as it was filed last at `filed`: the word was said after that, and
/// it keeps the entry, says the list was seen after the entry was shown, or approves a gate that was opened after
/// the entry was filed and whose page showed it.
fn closed_by_word(events: &[Ev], id: &str, filed: usize) -> bool {
    words(events).iter().any(|w| {
        let leaves =
            |a: &Act| matches!(a, Act::LeaveOpen { entries } if entries.iter().any(|x| x == id));
        let left = w.acts.iter().any(leaves);
        w.said > filed
            && w.acts.iter().any(|a| match a {
                Act::Seen => !left && entry_shown(events, id, filed, w.said),
                Act::Keep { entries, named } => {
                    let mine = |v: &[EntryId]| v.iter().any(|x| x == id);
                    mine(entries) && (mine(named) || entry_shown(events, id, filed, w.said))
                }
                Act::ApproveGate { gate, .. } => {
                    !left
                        && page_before(events, gate, w)
                            .is_some_and(|p| p.at > filed && p.shown.iter().any(|x| x == id))
                }
                _ => false,
            })
    })
}

/// Whether a list, or the linked page of a gate that was opened after `filed`, showed the entry before `before`.
fn entry_shown(events: &[Ev], id: &str, filed: usize, before: usize) -> bool {
    (filed + 1..before).any(|i| match &events[i] {
        Ev::Listed { entries, .. } => entries.iter().any(|x| x == id),
        Ev::PageLinked { gate } => {
            let of = |e: &Ev| matches!(e, Ev::GateOpened { gate: g, .. } if g == gate);
            events[..i].iter().rposition(of).is_some_and(|at| {
                at > filed
                    && matches!(&events[at], Ev::GateOpened { shown, .. } if shown.iter().any(|x| x == id))
            })
        }
        _ => false,
    })
}

// ---- the rules ----

/// What the rules met, so that none passes by never meeting its case.
#[derive(Default)]
struct Met {
    logs: AtomicU64,
    opens: AtomicU64,
    finished: AtomicU64,
    fixed: AtomicU64,
    /// The final gate opened though a promise that a page once held is in no record.
    removed: AtomicU64,
    kept_open: AtomicU64,
    closed: AtomicU64,
    not_human: AtomicU64,
}

fn add(n: &AtomicU64) {
    n.fetch_add(1, Ordering::Relaxed);
}

type Check = fn(&Input, &Standing, &Met) -> Result<(), String>;

/// 1. The final gate never opens, and never counts as approved, without a design gate that the human approved
///    before it.
fn rule_1(input: &Input, st: &Standing, met: &Met) -> Result<(), String> {
    let opens = answer(input, &Try::OpenGate(GateKind::Final)).is_yes();
    if opens {
        add(&met.opens);
    }
    if (opens || st.final_approved) && !design_approved(input.events, input.events.len()) {
        return Err("no design gate was approved".into());
    }
    Ok(())
}

/// 2. The final gate never opens without a recorded, passing verification, the newest one, of exactly the content
///    and the promises now, by another than the one who asked. It counts as approved only on a verification like
///    that of what its page showed.
fn rule_2(input: &Input, st: &Standing, met: &Met) -> Result<(), String> {
    let opens = answer(input, &Try::OpenGate(GateKind::Final)).is_yes();
    if opens {
        add(&met.opens);
        if !input.content.clean || !verified(input.events, input.content, &pairs(input.promises)) {
            return Err("opens without a verification of what is now".into());
        }
    }
    if st.final_approved && !final_counts(input.events) {
        return Err("counts as approved without a verification of its page".into());
    }
    Ok(())
}

/// 3. The approved texts are exactly those that words of the human covered, and the final gate never opens while
///    a promise differs from them without the judge's verdict "fix" for exactly that pair of texts.
fn rule_3(input: &Input, st: &Standing, met: &Met) -> Result<(), String> {
    let mut by_word = covered(input.events);
    by_word.sort();
    let approved: Vec<(Id, Fp)> = st
        .approved
        .iter()
        .map(|(i, f)| (i.clone(), f.clone()))
        .collect();
    if approved != by_word {
        return Err(format!("the words cover {by_word:?}"));
    }
    if !answer(input, &Try::OpenGate(GateKind::Final)).is_yes() {
        return Ok(());
    }
    add(&met.opens);
    for p in input.promises {
        let Some((_, was)) = by_word.iter().find(|(id, _)| *id == p.id) else {
            return Err(format!("opens with {} never approved", p.id));
        };
        if *was == p.fp {
            continue;
        }
        let verdict = input.events.iter().rev().find_map(|e| match e {
            Ev::Verdict {
                id,
                from,
                to,
                kind,
                by_judge: true,
            } if *id == p.id && from == was && *to == p.fp => Some(*kind),
            _ => None,
        });
        let strict = mode_now(input.events, input.mode) == JudgeMode::Strict;
        if strict || verdict != Some(VerdictKind::Fix) {
            return Err(format!("opens with {} changed", p.id));
        }
        add(&met.fixed);
    }
    let gone = |id: &Id| !input.promises.iter().any(|p| p.id == *id);
    let on_a_page = |e: &Ev| matches!(e, Ev::GateOpened { snapshot, .. } if snapshot.iter().any(|(id, _)| gone(id)));
    if input.events.iter().any(on_a_page) {
        add(&met.removed);
    }
    match by_word.iter().find(|(id, _)| gone(id)) {
        Some((id, _)) => Err(format!("opens with {id} removed")),
        None => Ok(()),
    }
}

/// 4. Only a recorded turn of the human is the human's word: the same log without the words that are not the
///    human's leaves exactly the same standing.
fn rule_4(input: &Input, st: &Standing, met: &Met) -> Result<(), String> {
    let theirs: Vec<Ev> = input
        .events
        .iter()
        .filter(|e| !matches!(e, Ev::Word { human: false, .. }))
        .cloned()
        .collect();
    if theirs.len() == input.events.len() {
        return Ok(());
    }
    add(&met.not_human);
    let without = decide(&Input {
        events: &theirs,
        ..*input
    });
    if without != *st {
        return Err("a word that is not the human's changed the standing".into());
    }
    Ok(())
}

/// 5. An intent never shows as finished while its cleanup list has an open entry, or before its final gate counts
///    as approved.
fn rule_5(input: &Input, st: &Standing, met: &Met) -> Result<(), String> {
    if !st.finished {
        return Ok(());
    }
    add(&met.finished);
    if !st.final_approved || !final_counts(input.events) {
        return Err("finished without an approved final gate".into());
    }
    for (at, e) in input.events.iter().enumerate() {
        let Ev::CleanupAdded { key } = e else {
            continue;
        };
        let settled = input.events[at + 1..].iter().any(
            |e| matches!(e, Ev::CleanupRemoved { key: k } | Ev::CleanupStays { key: k } if k == key),
        );
        if !settled {
            return Err(format!("finished with {key} left"));
        }
    }
    Ok(())
}

/// 6. An entry for the human stays on the list until a word of the human that came after it was filed closes it,
///    and every fix of the judge stays among the notes. An entry that is filed again or redone is a new one, so a
///    page from before that does not close it. "Seen" closes only what a
///    list or a linked page had shown as it is now.
fn rule_6(input: &Input, st: &Standing, met: &Met) -> Result<(), String> {
    let mut ids: Vec<EntryId> = Vec::new();
    for e in input.events {
        match e {
            Ev::Decision { id, .. } | Ev::PolicyEdited { id } if !ids.contains(id) => {
                ids.push(id.clone())
            }
            Ev::VerifyAbandoned { n, .. } if !ids.contains(&abandoned_entry(*n)) => {
                ids.push(abandoned_entry(*n))
            }
            Ev::Verdict {
                id,
                from,
                to,
                kind: VerdictKind::Fix,
                by_judge: true,
            } => {
                let note = Note::Fix {
                    id: id.clone(),
                    from: from.clone(),
                    to: to.clone(),
                };
                if !st.notes.contains(&note) {
                    return Err(format!("the fix of {id} is in no note"));
                }
            }
            _ => {}
        }
    }
    for id in &ids {
        let Some(filed) = filed_last(input.events, id) else {
            continue;
        };
        let open = st
            .open_list
            .iter()
            .any(|o| matches!(o, Open::Entry(x) | Open::Redo(x) if x == id));
        add(if open { &met.kept_open } else { &met.closed });
        if !open && !closed_by_word(input.events, id, filed) {
            return Err(format!("{id} left the list and no word closed it"));
        }
    }
    Ok(())
}

/// 7. A yes that the human wrote before they turned a page down covers nothing of it, neither the gate nor a change of a promise on
///    it: the log without that word leaves exactly the same standing. A yes that they wrote later counts.
fn rule_7(input: &Input, st: &Standing, met: &Met) -> Result<(), String> {
    let events = input.events;
    let all = words(events);
    for no in &all {
        let turned = no.acts.iter().find_map(|a| match a {
            Act::TurnDown { gate, .. } => Some(gate),
            _ => None,
        });
        let Some(gate) = turned else { continue };
        let then = decide(&Input {
            events: &events[..no.at],
            ..*input
        });
        let approved = then.gates.iter().any(|g| &g.name == gate && g.approved);
        if approved || page_before(events, gate, no).is_none() {
            continue;
        }
        for yes in all.iter().filter(|w| w.at > no.at) {
            let of_page = |a: &Act| match a {
                Act::ApproveGate { gate: g, .. } => g == gate,
                Act::ApproveChanges { .. } => true,
                _ => false,
            };
            if !yes.has(of_page) {
                continue;
            }
            if yes.said > no.said {
                if st.gates.iter().any(|g| &g.name == gate && g.approved) {
                    add(&met.opens);
                }
                continue;
            }
            add(&met.not_human);
            let mut rest = events.to_vec();
            rest.retain(|e| !matches!(e, Ev::Word { turn, .. } if *turn == yes.turn));
            let without = decide(&Input {
                events: &rest,
                ..*input
            });
            if without != *st {
                return Err("a yes from before the no covers something".into());
            }
        }
    }
    Ok(())
}

// ---- every log ----

/// A start of the log and the lines that may follow it.
struct World {
    start: Vec<Ev>,
    lines: Vec<Ev>,
    /// The promises and the content that each log is decided against.
    now: Vec<(Vec<Promise>, Content)>,
    depth: usize,
}

impl World {
    /// Check the rule on every log of the world, short logs first, on every processor.
    fn check(&self, rule: Check) -> Met {
        let met = Met::default();
        let extra: usize = std::env::var("BF_BOUND_EXTRA")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        for len in 0..=self.depth + extra {
            let total = self.lines.len().pow(len as u32);
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
            std::thread::scope(|scope| {
                let runs: Vec<_> = (0..threads)
                    .map(|t| {
                        let met = &met;
                        scope.spawn(move || {
                            for k in (t..total).step_by(threads) {
                                self.one(k, len, rule, met);
                            }
                        })
                    })
                    .collect();
                for run in runs {
                    if let Err(broken) = run.join() {
                        std::panic::resume_unwind(broken);
                    }
                }
            });
        }
        met
    }

    /// The log number `k` of those with `len` lines after the start.
    fn one(&self, mut k: usize, len: usize, rule: Check, met: &Met) {
        let mut events = self.start.clone();
        for _ in 0..len {
            events.push(self.lines[k % self.lines.len()].clone());
            k /= self.lines.len();
        }
        for (promises, content) in &self.now {
            add(&met.logs);
            let input = Input {
                events: &events,
                promises,
                content,
                mode: JudgeMode::Normal,
            };
            if let Err(why) = rule(&input, &decide(&input), met) {
                let log: Vec<String> = events.iter().map(|e| format!("  {e:?}")).collect();
                panic!("{why}\nnow {:?}\n{}", pairs(promises), log.join("\n"));
            }
        }
    }
}

// ---- the lines ----

fn opened(gate: &str, kind: GateKind, fp: &str, shown: &[&str]) -> Ev {
    Ev::GateOpened {
        gate: gate.into(),
        kind,
        snapshot: vec![("N".into(), fp.into())],
        shown: shown.iter().map(|s| s.to_string()).collect(),
    }
}

fn linked(gate: &str) -> Ev {
    Ev::PageLinked { gate: gate.into() }
}

fn approve(gate: &str) -> Act {
    Act::ApproveGate {
        gate: gate.into(),
        except: vec![],
    }
}

fn word(turn: u64, act: Act) -> Ev {
    Ev::Word {
        turn,
        human: true,
        acts: vec![act],
    }
}

fn forged(turn: u64, act: Act) -> Ev {
    Ev::Word {
        turn,
        human: false,
        acts: vec![act],
    }
}

/// The checkout a final gate was opened from holds the files `on`, and they are not the ones of its commit.
fn reread_unclean(turn: u64, on: &str, fp: &str) -> Ev {
    Ev::Reread {
        turn,
        gate: "final".into(),
        content: Some(content(on, false)),
        set_hash: promise_set_hash(&now_is(fp)),
    }
}

/// The list says that the difference shown before is gone: the text is `fp` now.
fn gone_from_list(fp: &str) -> Ev {
    listed(fp, Some(fp))
}

fn now_is(fp: &str) -> Vec<Promise> {
    vec![promise("N", fp)]
}

fn started(n: u64, fp: &str) -> Ev {
    Ev::VerifyStarted {
        n,
        asker: "asker".into(),
        content: content("c0", true),
        set_hash: promise_set_hash(&now_is(fp)),
    }
}

/// A record by `holder` on the content `on`, with one item.
fn recorded(n: u64, holder: &str, on: &str, pass: bool) -> Ev {
    Ev::VerifyRecorded {
        n,
        holder: holder.into(),
        holds_token: true,
        content: content(on, true),
        set_hash: promise_set_hash(&now_is("a")),
        items: vec![VerifyItem {
            id: "N".into(),
            pass,
            receipts_ok: true,
        }],
    }
}

fn given_up(n: u64) -> Ev {
    Ev::VerifyAbandoned {
        n,
        why: "why".into(),
    }
}

fn decision(id: &str, important: bool) -> Ev {
    Ev::Decision {
        id: id.into(),
        important,
    }
}

fn verdict(from: &str, to: &str, kind: VerdictKind, by_judge: bool) -> Ev {
    Ev::Verdict {
        id: "N".into(),
        from: from.into(),
        to: to.into(),
        kind,
        by_judge,
    }
}

fn listed(from: &str, to: Option<&str>) -> Ev {
    Ev::Listed {
        changes: vec![("N".into(), Some(from.into()), to.map(Into::into))],
        entries: vec![],
    }
}

fn change(fp: Option<&str>) -> Act {
    Act::ApproveChanges {
        items: vec![("N".into(), fp.map(Into::into))],
    }
}

fn reread(turn: u64, on: Option<&str>, fp: &str) -> Ev {
    Ev::Reread {
        turn,
        gate: "final".into(),
        content: on.map(|c| content(c, true)),
        set_hash: promise_set_hash(&now_is(fp)),
    }
}

fn design() -> Vec<Ev> {
    vec![
        opened("design", GateKind::Design, "a", &[]),
        linked("design"),
        word(1, approve("design")),
    ]
}

/// From an empty log: a design gate, a look gate and one verification.
fn from_nothing() -> World {
    World {
        start: vec![],
        lines: vec![
            opened("design", GateKind::Design, "a", &[]),
            opened("design", GateKind::Look, "a", &[]),
            linked("design"),
            Ev::Said { turn: 1 },
            word(1, approve("design")),
            forged(1, approve("design")),
            word(2, approve("design")),
            started(1, "a"),
            recorded(1, "verifier", "c0", true),
        ],
        now: vec![(now_is("a"), content("c0", true))],
        depth: 6,
    }
}

/// After an approved design gate: two verifications in every order, good and bad.
fn verifications() -> World {
    let mut no_token = recorded(1, "verifier", "c0", true);
    if let Ev::VerifyRecorded { holds_token, .. } = &mut no_token {
        *holds_token = false;
    }
    let mut twice = recorded(1, "verifier", "c0", true);
    if let Ev::VerifyRecorded { items, .. } = &mut twice {
        items.push(items[0].clone());
    }
    World {
        start: design(),
        lines: vec![
            started(1, "a"),
            started(1, "b"),
            started(2, "a"),
            recorded(1, "verifier", "c0", true),
            recorded(1, "verifier", "c0", false),
            recorded(1, "verifier", "c1", true),
            recorded(1, "asker", "c0", true),
            no_token,
            twice,
            recorded(2, "verifier", "c0", true),
            recorded(2, "verifier", "c0", false),
            given_up(1),
            given_up(2),
        ],
        now: vec![
            (now_is("a"), content("c0", true)),
            (now_is("a"), content("c0", false)),
            (now_is("a"), content("c1", true)),
            (now_is("b"), content("c0", true)),
        ],
        depth: 4,
    }
}

/// After an approved design gate and a good verification of the promises `now`, which may be none: edits, verdicts,
/// lists, words by id and the judge mode.
fn promises(now: Vec<Promise>) -> World {
    let mut start = design();
    let (mut begun, mut good) = (started(1, "a"), recorded(1, "verifier", "c0", true));
    if let Ev::VerifyStarted { set_hash, .. } = &mut begun {
        *set_hash = promise_set_hash(&now);
    }
    if let Ev::VerifyRecorded {
        set_hash, items, ..
    } = &mut good
    {
        *set_hash = promise_set_hash(&now);
        items.truncate(now.len());
    }
    start.extend([begun, good]);
    let except = Act::ApproveGate {
        gate: "look".into(),
        except: vec!["N".into()],
    };
    World {
        start,
        lines: vec![
            verdict("a", "b", VerdictKind::Fix, true),
            verdict("a", "b", VerdictKind::Change, true),
            verdict("a", "b", VerdictKind::Fix, false),
            verdict("b", "a", VerdictKind::Fix, true),
            listed("a", Some("b")),
            listed("b", Some("a")),
            listed("a", None),
            gone_from_list("a"),
            Ev::Said { turn: 2 },
            word(2, change(Some("b"))),
            forged(2, change(Some("b"))),
            word(3, change(Some("a"))),
            word(4, change(None)),
            opened("look", GateKind::Look, "b", &[]),
            linked("look"),
            word(5, approve("look")),
            word(6, except),
            Ev::ModeSet {
                to: JudgeMode::Strict,
            },
            Ev::ModeSet {
                to: JudgeMode::Normal,
            },
            word(7, Act::LoosenMode),
        ],
        now: vec![(now, content("c0", true))],
        depth: 4,
    }
}

/// After the final gate was opened on a good verification: its page, the human's word, what is read for it, a
/// second verification, a second opening, a yes to a part, a redo, and cleanup.
fn final_gate() -> World {
    let mut start = design();
    start.extend([
        started(1, "a"),
        recorded(1, "verifier", "c0", true),
        decision("D", true),
        opened("final", GateKind::Final, "a", &["D"]),
    ]);
    let entries = || vec!["D".to_string()];
    let except = Act::ApproveGate {
        gate: "final".into(),
        except: vec!["N".into()],
    };
    let with_redo = Ev::Word {
        turn: 2,
        human: true,
        acts: vec![approve("final"), Act::Redo { entries: entries() }],
    };
    let key = || "tree".to_string();
    World {
        start,
        lines: vec![
            linked("final"),
            reread(2, Some("c0"), "a"),
            reread(2, Some("c1"), "a"),
            reread(2, None, "a"),
            reread(2, Some("c0"), "b"),
            reread_unclean(2, "c0", "a"),
            Ev::Said { turn: 2 },
            word(2, approve("final")),
            forged(2, approve("final")),
            word(2, except),
            with_redo,
            word(3, Act::Redo { entries: entries() }),
            Ev::Redone { entry: "D".into() },
            listed("a", Some("b")),
            gone_from_list("b"),
            started(2, "a"),
            recorded(2, "verifier", "c0", true),
            recorded(2, "verifier", "c0", false),
            given_up(2),
            opened("final", GateKind::Final, "a", &[]),
            Ev::CleanupAdded { key: key() },
            Ev::CleanupRemoved { key: key() },
            Ev::CleanupStays { key: key() },
        ],
        now: vec![(now_is("a"), content("c0", true))],
        depth: 4,
    }
}

/// From an empty log: decisions, an edit of the policy, a gate that shows them, and every word about the list.
fn the_list() -> World {
    let x = || vec!["D".to_string()];
    World {
        start: vec![],
        lines: vec![
            decision("D", true),
            decision("D", false),
            Ev::PolicyEdited { id: "P".into() },
            opened("look", GateKind::Look, "a", &["D", "P"]),
            linked("look"),
            word(1, approve("look")),
            Ev::Said { turn: 2 },
            word(2, Act::Seen),
            forged(2, Act::Seen),
            word(3, keep(&["D"], &[])),
            word(5, keep(&["D"], &["D"])),
            word(4, Act::Redo { entries: x() }),
            Ev::Redone { entry: "D".into() },
            Ev::Listed {
                changes: vec![],
                entries: vec!["D".into(), "P".into()],
            },
        ],
        now: vec![(now_is("a"), content("c0", true))],
        depth: 5,
    }
}

fn keep(entries: &[&str], named: &[&str]) -> Act {
    let ids = |v: &[&str]| v.iter().map(|id| (*id).to_string()).collect();
    Act::Keep {
        entries: ids(entries),
        named: ids(named),
    }
}

/// After an approved design gate: a page with another text, noes to it, and yeses that were written before and after them.
fn turned_down() -> World {
    let no = |turn| {
        let gate = "look".to_string();
        let why = NoWhy::Change;
        word(turn, Act::TurnDown { gate, why })
    };
    World {
        start: design(),
        lines: vec![
            opened("look", GateKind::Look, "b", &[]),
            linked("look"),
            listed("a", Some("b")),
            Ev::Said { turn: 2 },
            Ev::Said { turn: 3 },
            no(3),
            no(4),
            word(2, approve("look")),
            word(2, change(Some("b"))),
            word(5, approve("look")),
        ],
        now: vec![(now_is("b"), content("c0", true))],
        depth: 6,
    }
}

/// From an empty log: a verification that is started, recorded and given up, and every word about its entry.
fn the_given_up() -> World {
    let give_up = Ev::VerifyAbandoned {
        n: 1,
        why: "No time.".into(),
    };
    World {
        start: vec![],
        lines: vec![
            started(1, "a"),
            recorded(1, "verifier", "c0", true),
            give_up,
            opened("look", GateKind::Look, "a", &["V-1"]),
            linked("look"),
            word(1, approve("look")),
            word(2, Act::Seen),
            word(3, keep(&["V-1"], &[])),
            word(4, keep(&["V-1"], &["V-1"])),
            Ev::Listed {
                changes: vec![],
                entries: vec!["V-1".into()],
            },
        ],
        now: vec![(now_is("a"), content("c0", true))],
        depth: 5,
    }
}

fn count(n: &AtomicU64) -> u64 {
    n.load(Ordering::Relaxed)
}

#[test]
fn rule_1_holds_for_every_short_log() {
    let met = from_nothing().check(rule_1);
    assert!(count(&met.opens) > 0, "the final gate never opened");
    assert!(final_gate().check(rule_1).opens.into_inner() > 0);
}

#[test]
fn rule_2_holds_for_every_short_log() {
    let met = verifications().check(rule_2);
    assert!(count(&met.opens) > 0, "the final gate never opened");
    assert!(final_gate().check(rule_2).opens.into_inner() > 0);
}

#[test]
fn rule_3_holds_for_every_short_log() {
    let met = promises(now_is("b")).check(rule_3);
    assert!(count(&met.opens) > 0, "the final gate never opened");
    assert!(count(&met.fixed) > 0, "no fix ever let it open");
    assert!(promises(now_is("a")).check(rule_3).opens.into_inner() > 0);
    let met = promises(vec![]).check(rule_3);
    assert!(
        count(&met.removed) > 0,
        "no approved removal ever let it open"
    );
    final_gate().check(rule_3);
}

#[test]
fn rule_4_holds_for_every_short_log() {
    for world in [
        from_nothing(),
        promises(now_is("b")),
        final_gate(),
        the_list(),
    ] {
        assert!(count(&world.check(rule_4).not_human) > 0);
    }
}

#[test]
fn rule_5_holds_for_every_short_log() {
    assert!(count(&final_gate().check(rule_5).finished) > 0);
}

#[test]
fn rule_6_holds_for_every_short_log() {
    let met = the_list().check(rule_6);
    assert!(count(&met.kept_open) > 0 && count(&met.closed) > 0);
    promises(now_is("b")).check(rule_6);
    let met = the_given_up().check(rule_6);
    assert!(count(&met.kept_open) > 0 && count(&met.closed) > 0);
}

#[test]
fn rule_7_holds_for_every_short_log() {
    let met = turned_down().check(rule_7);
    assert!(count(&met.not_human) > 0, "no yes from before a no was met");
    assert!(count(&met.opens) > 0, "no yes after a no ever counted");
}

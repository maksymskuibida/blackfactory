//! The properties of the deciding function (one plain statement each), as tests over random
//! sequences of events. Each property is one plain function over the data and the answer of the function; none
//! of them calls an internal of `decide`, so each is also the statement to be proved later.
//!
//! The cases come from a seeded generator (`gen::scenario`): most of them tell a coherent story, so the final
//! gate opens often, and a few random damages are done to each, so every rule meets the data broken the way the
//! rule is there for. A failing case prints its seed. Each property also counts how often its "yes" side was
//! met, so no property passes by never meeting its condition.

use super::decide::*;
use super::fingerprint::{hash_pairs, promise_set_hash, Promise};
use super::gen::{content, promise, scenario, Rng, Scenario};

const CASES: u64 = 6000;

fn each(mut check: impl FnMut(u64, &Scenario)) {
    for seed in 1..=CASES {
        let mut rng = Rng::new(seed);
        check(seed, &scenario(&mut rng));
    }
}

fn final_yes(s: &Scenario) -> bool {
    answer(&s.input(), &Try::OpenGate(GateKind::Final)).is_yes()
}

/// The words of the human with their places: each turn once, at its first word.
fn human_words(events: &[Ev]) -> Vec<(usize, u64, &Vec<Act>)> {
    let mut turns = std::collections::HashSet::new();
    events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Ev::Word {
                turn,
                human: true,
                acts,
            } => turns.insert(*turn).then_some((i, *turn, acts)),
            _ => None,
        })
        .collect()
}

/// Whether the human approved the gate `gate` as it was opened at `opened`: the link of its page was recorded
/// after that opening, and a word of the human after the link approves it, before it was opened again.
fn approved_as_opened(events: &[Ev], gate: &str, opened: usize) -> bool {
    let again = events
        .iter()
        .enumerate()
        .skip(opened + 1)
        .find(|(_, e)| matches!(e, Ev::GateOpened { gate: g, .. } if g == gate))
        .map_or(events.len(), |(i, _)| i);
    let linked = events[opened..again]
        .iter()
        .position(|e| matches!(e, Ev::PageLinked { gate: g } if g == gate))
        .map(|i| opened + i);
    linked.is_some_and(|linked| {
        human_words(events).iter().any(|(i, _, acts)| {
            *i > linked
                && *i < again
                && acts
                    .iter()
                    .any(|a| matches!(a, Act::ApproveGate { gate: g, .. } if g == gate))
        })
    })
}

/// The openings of the gates of a kind: the place and the name.
fn openings(events: &[Ev], wanted: GateKind) -> Vec<(usize, &String)> {
    events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Ev::GateOpened { gate, kind, .. } if *kind == wanted => Some((i, gate)),
            _ => None,
        })
        .collect()
}

/// A verification as the log holds it: what the verifier was given and what was recorded.
struct Verified<'a> {
    n: u64,
    content: &'a Content,
    set_hash: &'a String,
    given: &'a String,
    items: &'a Vec<VerifyItem>,
}

impl Verified<'_> {
    /// Whether it is of exactly these promises, at its start and at its record, with one passing item for each.
    fn passes(&self, set: &[(String, String)]) -> bool {
        let pairs: Vec<(&str, &str)> = set.iter().map(|(i, f)| (i.as_str(), f.as_str())).collect();
        let hash = hash_pairs(&pairs);
        *self.given == hash
            && *self.set_hash == hash
            && self.items.len() == set.len()
            && set.iter().all(|(id, _)| {
                let mine: Vec<_> = self.items.iter().filter(|i| i.id == *id).collect();
                mine.len() == 1 && mine[0].pass && mine[0].receipts_ok
            })
    }
}

/// The first record of verification `n` that counts, and its place: after the start, by the holder of the token
/// who is not the asker, on the content it was started for, and before the verification was abandoned.
fn record_of(events: &[Ev], n: u64) -> Option<(usize, Verified<'_>)> {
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
                let v = Verified {
                    n,
                    content,
                    set_hash,
                    given,
                    items,
                };
                return Some((i, v));
            }
            _ => {}
        }
    }
    None
}

/// The number of the verification that was started last and is not abandoned. One is abandoned when it is given up
/// after its start and before a record of it that counts.
fn started_last(events: &[Ev]) -> Option<u64> {
    let mut order: Vec<u64> = Vec::new();
    for (i, e) in events.iter().enumerate() {
        if let Ev::VerifyStarted { n, .. } = e {
            let known = events[..i]
                .iter()
                .any(|b| matches!(b, Ev::VerifyStarted { n: m, .. } if m == n));
            if !known {
                order.push(*n);
            }
        }
    }
    order.into_iter().rev().find(|n| {
        let start = events
            .iter()
            .position(|e| matches!(e, Ev::VerifyStarted { n: m, .. } if m == n))
            .unwrap_or(0);
        let given_up = events[start..]
            .iter()
            .any(|e| matches!(e, Ev::VerifyAbandoned { n: m, .. } if m == n));
        !given_up || record_of(events, *n).is_some()
    })
}

/// The newest verification, when it is recorded: the one started last.
fn verified(events: &[Ev]) -> Option<Verified<'_>> {
    record_of(events, started_last(events)?).map(|(_, v)| v)
}

/// Whether the human's word approved the final gate `gate`, as it was opened at `opened`, on what its page showed:
/// for the word the content and the promises were read again and are those of the page, and both the verification
/// the page showed and the one that counted at the word are passing ones of exactly that. The word leaves no promise
/// of the page out, asks for no redo, and is written and recorded while none is waiting. No entry of the page was
/// filed anew or redone since.
fn final_counts(events: &[Ev], gate: &str, opened: usize) -> bool {
    let Ev::GateOpened {
        snapshot, shown, ..
    } = &events[opened]
    else {
        return false;
    };
    // The page shows only what was filed when it was made.
    let filed = |id: &&String| {
        events[..opened].iter().any(
            |e| matches!(e, Ev::Decision { id: d, .. } | Ev::PolicyEdited { id: d } if d == *id),
        )
    };
    let shown: Vec<&String> = shown.iter().filter(filed).collect();
    let pairs: Vec<(&str, &str)> = snapshot
        .iter()
        .map(|(i, f)| (i.as_str(), f.as_str()))
        .collect();
    let page_set = hash_pairs(&pairs);
    let Some(showed) = verified(&events[..opened]).filter(|v| v.passes(snapshot)) else {
        return false;
    };
    let again = events
        .iter()
        .enumerate()
        .skip(opened + 1)
        .find(|(_, e)| matches!(e, Ev::GateOpened { gate: g, .. } if g == gate))
        .map_or(events.len(), |(i, _)| i);
    human_words(events).iter().any(|(at, turn, acts)| {
        let approves = acts
            .iter()
            .any(|a| matches!(a, Act::ApproveGate { gate: g, .. } if g == gate));
        if !(approves && *at > opened && *at < again) {
            return false;
        }
        // The newest reading for the word of this turn.
        let read = events[..*at].iter().rev().find_map(|e| match e {
            Ev::Reread {
                turn: t,
                gate: g,
                content,
                set_hash,
            } if t == turn && g == gate => Some((content, set_hash)),
            _ => None,
        });
        let as_shown = read.is_some_and(|(content, set)| {
            *set == page_set
                && content
                    .as_ref()
                    .is_some_and(|c| c.clean && c.same_as(showed.content))
        });
        let whole = !acts.iter().any(|a| match a {
            Act::ApproveGate { gate: g, except } => g == gate && !except.is_empty(),
            Act::Redo { entries } => !entries.is_empty(),
            Act::RedoChanges { items } => !items.is_empty(),
            _ => false,
        });
        // The redos the human waits for at a place, by the function itself.
        let asked = |place: usize| {
            decide(&Input {
                events: &events[..place],
                promises: &[],
                content: showed.content,
                mode: JudgeMode::Normal,
            })
            .redo_asked
        };
        // The text of each promise that was shown last before the message, by a list or by a linked page, is the one
        // on the page.
        let spoken = events[..*at]
            .iter()
            .position(|e| matches!(e, Ev::Said { turn: t } if t == turn))
            .unwrap_or(*at);
        let newest = snapshot.iter().all(|(id, fp)| {
            let last = (0..spoken).rev().find_map(|k| match &events[k] {
                // A line with the same text twice only says that a difference is gone.
                Ev::Listed { changes, .. } => changes
                    .iter()
                    .rev()
                    .find(|(i, from, to)| i == id && from != to)
                    .map(|(_, _, to)| to.as_ref()),
                Ev::PageLinked { gate } => opened_before(events, gate, k)
                    .and_then(|(_, page)| page.iter().find(|(i, _)| i == id))
                    .map(|(_, f)| Some(f)),
                _ => None,
            });
            last.is_none_or(|to| to == Some(fp))
        });
        let waits = !asked(*at).is_empty() || !asked(spoken).is_empty();
        let changed = (opened..*at).any(|k| match &events[k] {
            Ev::Decision { id, .. } | Ev::PolicyEdited { id } => shown.contains(&id),
            Ev::Redone { entry } => shown.contains(&entry) && asked(k).contains(entry),
            _ => false,
        });
        as_shown
            && whole
            && newest
            && !waits
            && !changed
            && verified(&events[..*at])
                .is_some_and(|v| v.passes(snapshot) && v.content.same_as(showed.content))
    })
}

/// The line that puts every open change and entry of a standing in front of the human.
fn shown(st: &Standing) -> Ev {
    Ev::Listed {
        changes: st
            .open_changes
            .iter()
            .map(|c| (c.id.clone(), c.approved.clone(), c.now.clone()))
            .collect(),
        entries: st.unshown.clone(),
    }
}

/// The index of the latest opening of a gate before `before`, with its kind and snapshot.
fn opened_before<'a>(
    events: &'a [Ev],
    gate: &str,
    before: usize,
) -> Option<(GateKind, &'a Vec<(String, String)>)> {
    events[..before].iter().rev().find_map(|e| match e {
        Ev::GateOpened {
            gate: g,
            kind,
            snapshot,
            ..
        } if g == gate => Some((*kind, snapshot)),
        _ => None,
    })
}

/// 1. The final gate can open only if an approved design gate comes earlier in the events: opened, its page
///    linked after that, and approved by the human after the link.
#[test]
fn property_1_final_needs_an_approved_design_gate() {
    let mut yes = 0;
    each(|seed, s| {
        if final_yes(s) {
            yes += 1;
            let found = openings(&s.events, GateKind::Design)
                .iter()
                .any(|(at, gate)| approved_as_opened(&s.events, gate, *at));
            assert!(
                found,
                "seed {seed}: the final gate opens with no approved design gate"
            );
        }
    });
    assert!(yes >= 100, "the yes side was met only {yes} times");
}

/// 2. The final gate can open only if the newest verification passed with exactly one passing item for every
///    promise, on exactly the content now, for exactly the promise set now, recorded by the holder of its token,
///    who is not the identity that asked for it. The verifier was given exactly the promise set now: the hash of
///    the start is the one of now too.
#[test]
fn property_2_final_needs_a_good_verification() {
    // Cases where the promises of the start are the one thing that is wrong.
    let (mut other_start, mut second) = (0, 0);
    each(|seed, s| {
        if !final_yes(s) {
            let mut same = s.clone();
            let now = promise_set_hash(&s.promises);
            let mut differs = false;
            for e in &mut same.events {
                if let Ev::VerifyStarted { set_hash, .. } = e {
                    differs |= *set_hash != now;
                    *set_hash = now.clone();
                }
            }
            if differs && final_yes(&same) {
                other_start += 1;
            }
            return;
        }
        let now: Vec<(String, String)> = s
            .promises
            .iter()
            .map(|p| (p.id.clone(), p.fp.clone()))
            .collect();
        let Some(v) = verified(&s.events) else {
            panic!("seed {seed}: the final gate opens with no verification that counts");
        };
        assert!(
            v.content.same_as(&s.content),
            "seed {seed}: verification of other content"
        );
        assert!(
            v.passes(&now),
            "seed {seed}: verification {} does not pass exactly the promises now",
            v.n
        );
        if v.n == 2 {
            second += 1;
        }
    });
    assert!(
        second >= 20,
        "a second verification counted only {second} times"
    );
    // A later verification that failed is never passed over for an earlier one that passed.
    let (mut late, mut running, mut given_up) = (0, 0, 0);
    each(|seed, s| {
        let st = decide(&s.input());
        let newest = started_last(&s.events);
        match verified(&s.events) {
            Some(v) => {
                assert_eq!(st.under_way, None, "seed {seed}");
                assert_eq!(st.verification.map(|x| x.n), Some(v.n), "seed {seed}");
            }
            None => {
                assert_eq!(st.under_way, newest, "seed {seed}");
                if newest.is_some() {
                    running += 1;
                    assert!(!final_yes(s), "seed {seed}: opens while one is under way");
                }
            }
        }
        // What was given up is on the list for the human or was covered by a word.
        for (n, _) in &st.abandoned {
            given_up += 1;
            assert_ne!(newest, Some(*n), "seed {seed}");
            assert!(record_of(&s.events, *n).is_none(), "seed {seed}");
        }
        let starts = |n: u64| {
            s.events
                .iter()
                .position(|e| matches!(e, Ev::VerifyStarted { n: m, .. } if *m == n))
        };
        let recorded_after = |n: u64, at: usize| {
            s.events[at..]
                .iter()
                .any(|e| matches!(e, Ev::VerifyRecorded { n: m, .. } if *m == n))
        };
        if let (Some(a), Some(b)) = (starts(1), starts(2)) {
            if a < b && recorded_after(1, b) {
                late += 1;
            }
        }
    });
    assert!(
        late >= 100 && running >= 50 && given_up >= 100,
        "met {late} late, {running} under way and {given_up} given up"
    );
    assert!(
        other_start >= 20,
        "another promise set at the start was met only {other_start} times"
    );
}

/// 3. The final gate can open only if every promise now has the human's word at exactly its text, or a `fix`
///    verdict from the text that word covered, and no promise that word covered is missing without that word.
///    The check below asks for less than the function does (it forgets the order of the words), so it is a
///    condition that must hold, not the rule itself.
#[test]
fn property_3_final_needs_the_humans_word_on_every_promise() {
    // The fingerprints that a human word covered for an id: by a gate's snapshot, or by id.
    fn covered_by_words(events: &[Ev], id: &str) -> Vec<String> {
        let mut out = Vec::new();
        for (i, _, acts) in human_words(events) {
            for a in acts {
                match a {
                    Act::ApproveGate { gate, except } if !except.iter().any(|x| x == id) => {
                        if let Some((_, snap)) = opened_before(events, gate, i) {
                            out.extend(
                                snap.iter().filter(|(x, _)| x == id).map(|(_, f)| f.clone()),
                            );
                        }
                    }
                    Act::ApproveChanges { items } => {
                        out.extend(
                            items
                                .iter()
                                .filter(|(x, _)| x == id)
                                .filter_map(|(_, f)| f.clone()),
                        );
                    }
                    _ => {}
                }
            }
        }
        out
    }
    // Whether a word surely covered the id: an approval of a design or look gate that held it, written after the
    // link of the page.
    fn surely_covered(events: &[Ev], id: &str) -> bool {
        human_words(events).iter().any(|(i, turn, acts)| {
            let spoken = events[..*i]
                .iter()
                .position(|e| matches!(e, Ev::Said { turn: t } if t == turn))
                .unwrap_or(*i);
            acts.iter().any(|a| {
                let Act::ApproveGate { gate, except } = a else {
                    return false;
                };
                let opened = events[..*i]
                    .iter()
                    .rposition(|e| matches!(e, Ev::GateOpened { gate: g, .. } if g == gate));
                let Some(opened) = opened else { return false };
                let Ev::GateOpened { kind, snapshot, .. } = &events[opened] else {
                    return false;
                };
                *kind != GateKind::Final
                    && !except.iter().any(|x| x == id)
                    && snapshot.iter().any(|(x, _)| x == id)
                    && events
                        .iter()
                        .enumerate()
                        .take(spoken)
                        .skip(opened)
                        .any(|(_, e)| matches!(e, Ev::PageLinked { gate: g } if g == gate))
            })
        })
    }
    fn removed_by_word(events: &[Ev], id: &str) -> bool {
        human_words(events)
            .iter()
            .any(|(_, _, acts)| acts.iter().any(|a| matches!(a, Act::ApproveChanges { items } if items.iter().any(|(x, f)| x == id && f.is_none()))))
    }
    let (mut opens, mut by_fix, mut without) = (0, 0, 0);
    each(|seed, s| {
        if !final_yes(s) {
            return;
        }
        opens += 1;
        for p in &s.promises {
            let covered = covered_by_words(&s.events, &p.id);
            let exact = covered.contains(&p.fp);
            let fixed = s.events.iter().any(|e| {
                matches!(e, Ev::Verdict { id, from, to, kind: VerdictKind::Fix, by_judge: true }
                    if *id == p.id && *to == p.fp && covered.contains(from))
            });
            assert!(
                exact || fixed,
                "seed {seed}: promise {} has no word on its text",
                p.id
            );
            by_fix += usize::from(!exact);
        }
        // An id that a word covered and that is not in the promises now needs the word that removes it.
        let ids: Vec<&String> = s
            .events
            .iter()
            .flat_map(|e| match e {
                Ev::GateOpened { snapshot, .. } => snapshot.iter().map(|(i, _)| i).collect(),
                _ => vec![],
            })
            .collect();
        for id in ids {
            if surely_covered(&s.events, id) && !s.promises.iter().any(|p| p.id == *id) {
                assert!(
                    removed_by_word(&s.events, id),
                    "seed {seed}: promise {id} is missing with no word"
                );
                without += 1;
            }
        }
    });
    assert!(
        opens >= 100 && by_fix >= 20 && without >= 20,
        "met {opens} openings, {by_fix} texts let through by a fix and {without} approved removals"
    );
}

/// 4. A word that is not the human's changes nothing: not the approved set, not an open change, not the list.
#[test]
fn property_4_a_word_that_is_not_the_humans_changes_nothing() {
    let mut met = 0;
    each(|seed, s| {
        let kept: Vec<Ev> = s
            .events
            .iter()
            .filter(|e| !matches!(e, Ev::Word { human: false, .. }))
            .cloned()
            .collect();
        if kept.len() == s.events.len() {
            return;
        }
        met += 1;
        let without = Scenario {
            events: kept,
            ..s.clone()
        };
        assert_eq!(
            decide(&s.input()),
            decide(&without.input()),
            "seed {seed}: a word that is not the human's changed the standing"
        );
        for t in [
            Try::OpenGate(GateKind::Final),
            Try::OpenGate(GateKind::Design),
            Try::StartVerify { asker: "a".into() },
        ] {
            assert_eq!(
                answer(&s.input(), &t),
                answer(&without.input(), &t),
                "seed {seed}"
            );
        }
    });
    assert!(met >= 100, "the case was met only {met} times");
}

/// 5. Every open change is on the open list until the human's word covers it, and every fix is among the notes.
#[test]
fn property_5_open_changes_are_listed_and_fixes_are_noted() {
    let mut open = 0;
    each(|seed, s| {
        let st = decide(&s.input());
        for c in &st.open_changes {
            open += 1;
            assert!(
                st.open_list.contains(&Open::Change(c.id.clone())),
                "seed {seed}: open change {} not on the list",
                c.id
            );
        }
        for e in &s.events {
            if let Ev::Verdict {
                id,
                from,
                to,
                kind: VerdictKind::Fix,
                by_judge: true,
            } = e
            {
                assert!(
                    st.notes.contains(&Note::Fix {
                        id: id.clone(),
                        from: from.clone(),
                        to: to.clone()
                    }),
                    "seed {seed}: fix for {id} is not among the notes"
                );
            }
        }
        // The human's word at exactly those texts, by id, closes every open change and nothing else.
        let items: Vec<(String, Option<String>)> = st
            .open_changes
            .iter()
            .map(|c| (c.id.clone(), c.now.clone()))
            .collect();
        let mut events = s.events.clone();
        events.push(shown(&st));
        events.push(Ev::Word {
            turn: u64::MAX,
            human: true,
            acts: vec![Act::ApproveChanges { items }],
        });
        let after = decide(
            &Scenario {
                events,
                ..s.clone()
            }
            .input(),
        );
        assert!(
            after.open_changes.is_empty(),
            "seed {seed}: the human's word left a change open"
        );
        assert!(
            !after.open_list.iter().any(|o| matches!(o, Open::Change(_))),
            "seed {seed}: a closed change is still on the list"
        );
        // And a word that is not the human's closes none.
        let items: Vec<(String, Option<String>)> = st
            .open_changes
            .iter()
            .map(|c| (c.id.clone(), c.now.clone()))
            .collect();
        let mut events = s.events.clone();
        events.push(Ev::Word {
            turn: u64::MAX,
            human: false,
            acts: vec![Act::ApproveChanges { items }, Act::Seen],
        });
        assert_eq!(
            st.open_list,
            decide(
                &Scenario {
                    events,
                    ..s.clone()
                }
                .input()
            )
            .open_list,
            "seed {seed}"
        );
    });
    assert!(open >= 200, "an open change was met only {open} times");
}

/// 6. A verdict holds for one pair of fingerprints: after any further edit the promise is without a verdict
///    again, and an edit taken back leaves no difference.
#[test]
fn property_6_a_verdict_holds_for_one_pair() {
    let mut met = 0;
    each(|seed, s| {
        let st = decide(&s.input());
        // Differences are shown only once a gate was approved: it is the baseline.
        if !st.gates.iter().any(|g| g.approved) {
            return;
        }
        for (id, approved) in &st.approved {
            let Some(i) = s.promises.iter().position(|p| p.id == *id) else {
                continue;
            };
            met += 1;
            // A further edit to a text no verdict was given for.
            let mut edited = s.clone();
            edited.promises[i] = promise(id, "never-judged");
            let after = decide(&edited.input());
            let judged = match st.mode {
                JudgeMode::Normal => after.needs_verdict.contains(id),
                JudgeMode::Strict => after.open_changes.iter().any(|c| c.id == *id),
            };
            assert!(
                judged,
                "seed {seed}: an edited promise {id} stands without a verdict"
            );
            // The edit taken back.
            let mut back = s.clone();
            back.promises[i] = promise(id, approved);
            let after = decide(&back.input());
            assert!(
                !after.needs_verdict.contains(id),
                "seed {seed}: a promise taken back needs a verdict"
            );
            assert!(
                !after.open_changes.iter().any(|c| c.id == *id),
                "seed {seed}: a promise taken back is a change"
            );
        }
    });
    assert!(met >= 300, "the case was met only {met} times");
}

/// 7. One human turn is recorded at most once, whatever number of acts it carries.
#[test]
fn property_7_one_turn_counts_once() {
    let mut met = 0;
    each(|seed, s| {
        let st = decide(&s.input());
        if let Some((i, turn, _)) = human_words(&s.events).into_iter().next() {
            met += 1;
            // The same turn again, later, with other acts: nothing changes.
            let mut events = s.events.clone();
            events.insert(
                i + 1,
                Ev::Word {
                    turn,
                    human: true,
                    acts: vec![
                        Act::Seen,
                        Act::SetAbsent { on: !st.absent },
                        Act::ApproveChanges {
                            items: st.approved.keys().map(|k| (k.clone(), None)).collect(),
                        },
                    ],
                },
            );
            let again = decide(
                &Scenario {
                    events,
                    ..s.clone()
                }
                .input(),
            );
            assert_eq!(st, again, "seed {seed}: turn {turn} counted twice");
        }
    });
    assert!(met >= 1000, "the case was met only {met} times");
}

/// 7, as a case: one message that approves a gate, says the list was seen and says
/// that the human is away is recorded once, and all three hold.
#[test]
fn property_7_one_message_with_three_acts() {
    let base = vec![("P0".to_string(), "a0".to_string())];
    let events = vec![
        Ev::Decision {
            id: "D0".into(),
            important: true,
        },
        Ev::GateOpened {
            gate: "design".into(),
            kind: GateKind::Design,
            snapshot: base,
            shown: vec![],
        },
        Ev::PageLinked {
            gate: "design".into(),
        },
        Ev::Listed {
            changes: vec![],
            entries: vec!["D0".into()],
        },
        Ev::Word {
            turn: 7,
            human: true,
            acts: vec![
                Act::ApproveGate {
                    gate: "design".into(),
                    except: vec![],
                },
                Act::Seen,
                Act::SetAbsent { on: true },
            ],
        },
    ];
    let promises = vec![promise("P0", "a0")];
    let c = content("c0", true);
    let input = Input {
        events: &events,
        promises: &promises,
        content: &c,
        mode: JudgeMode::Normal,
    };
    let st = decide(&input);
    assert!(st.design_approved);
    assert!(
        st.open_list.is_empty(),
        "the list was seen: {:?}",
        st.open_list
    );
    assert!(st.absent);
    assert_eq!(st.approved.get("P0").map(String::as_str), Some("a0"));
    // Recorded again by a second command, it still counts once.
    let mut twice = events.clone();
    twice.push(events[3].clone());
    let again = decide(&Input {
        events: &twice,
        ..input
    });
    assert_eq!(st, again);
}

/// 8. An intent is finished only if its final gate is approved and nothing on its cleanup list is left
///    without the mark "stays". Its final gate is the one that was opened last, whatever its name, as it was
///    opened last, and the approval counts only on the content and the promises that its page showed.
#[test]
fn property_8_finished_needs_the_final_gate_and_a_clean_disk() {
    // What is left, from the events alone: the last word about each key.
    fn left(events: &[Ev]) -> Vec<String> {
        let mut keys: Vec<(String, bool)> = Vec::new();
        for e in events {
            let (key, is_left) = match e {
                Ev::CleanupAdded { key } => (key, true),
                Ev::CleanupRemoved { key } | Ev::CleanupStays { key } => (key, false),
                _ => continue,
            };
            match keys.iter_mut().find(|(k, _)| k == key) {
                Some(entry) => entry.1 = is_left,
                None => keys.push((key.clone(), is_left)),
            }
        }
        let mut out: Vec<String> = keys
            .into_iter()
            .filter(|(_, l)| *l)
            .map(|(k, _)| k)
            .collect();
        out.sort();
        out
    }
    let (mut done, mut waiting, mut reopened, mut outdated) = (0, 0, 0, 0);
    let (mut other, mut set, mut gone, mut older, mut verification) = (0, 0, 0, 0, 0);
    let (mut left_out, mut newer, mut changed, mut redo, mut unclean) = (0, 0, 0, 0, 0);
    each(|seed, s| {
        let st = decide(&s.input());
        assert_eq!(st.cleanup_left, left(&s.events), "seed {seed}");
        if st.finished {
            done += 1;
            let last = openings(&s.events, GateKind::Final).pop();
            assert!(
                last.is_some_and(|(at, gate)| approved_as_opened(&s.events, gate, at)),
                "seed {seed}: finished with no approved final gate"
            );
            assert!(
                left(&s.events).is_empty(),
                "seed {seed}: finished with cleanup left"
            );
        }
        if let Some((at, gate)) = openings(&s.events, GateKind::Final).pop() {
            assert!(
                !st.final_approved || final_counts(&s.events, gate, at),
                "seed {seed}: approved on something else than the page showed"
            );
            let info = st.gates.iter().find(|g| g.name == *gate);
            if let Some(d) = info.and_then(|g| g.outdated.clone()) {
                outdated += 1;
                assert!(!st.final_approved && !final_counts(&s.events, gate, at));
                other += usize::from(d.content);
                unclean += usize::from(d.unclean && !d.content);
                set += usize::from(d.promises);
                gone += usize::from(d.unread);
                older += usize::from(d.older);
                verification += usize::from(d.verification);
                left_out += usize::from(!d.left_out.is_empty());
                newer += usize::from(!d.newer.is_empty());
                changed += usize::from(!d.changed.is_empty());
                redo += usize::from(d.redo);
            }
        }
        if st.final_approved && !st.cleanup_left.is_empty() {
            waiting += 1;
            assert!(!st.finished, "seed {seed}: finished with cleanup left");
        }
        // An approved final gate that was opened again waits for the human again.
        let finals = openings(&s.events, GateKind::Final);
        if let Some(((at, gate), before)) = finals.split_last() {
            if !approved_as_opened(&s.events, gate, *at)
                && before
                    .iter()
                    .any(|(at, gate)| approved_as_opened(&s.events, gate, *at))
            {
                reopened += 1;
                assert!(
                    !st.final_approved,
                    "seed {seed}: approved, and opened again"
                );
            }
        }
    });
    assert!(
        done >= 100 && waiting >= 20 && reopened >= 20,
        "met {done} finished, {waiting} waiting and {reopened} opened again"
    );
    assert!(
        outdated >= 100
            && [
                other,
                set,
                gone,
                older,
                verification,
                left_out,
                newer,
                changed,
                redo,
                unclean
            ]
            .iter()
            .all(|n| *n >= 20),
        "met {outdated} outdated: {other} content, {set} promises, {gone} gone, {older} never read, {verification} verification, {left_out} left out, {newer} newer, {changed} changed, {redo} redo, {unclean} not clean"
    );
}

/// 8, as cases: a final gate that is opened again takes the intent out of finished until it is approved, under
/// its own name and under another.
#[test]
fn a_final_gate_opened_again_waits_again() {
    let c = content("c0", true);
    let promises = vec![promise("P0", "a")];
    let hash = promise_set_hash(&promises);
    let open = |gate: &str, kind| Ev::GateOpened {
        gate: gate.into(),
        kind,
        snapshot: vec![("P0".into(), "a".into())],
        shown: vec![],
    };
    let link = |gate: &str| Ev::PageLinked { gate: gate.into() };
    let read = |turn, gate: &str| Ev::Reread {
        turn,
        gate: gate.into(),
        content: Some(c.clone()),
        set_hash: hash.clone(),
    };
    let yes = |turn, gate: &str| {
        human(
            turn,
            vec![Act::ApproveGate {
                gate: gate.into(),
                except: vec![],
            }],
        )
    };
    let done = vec![
        open("design", GateKind::Design),
        link("design"),
        yes(1, "design"),
        Ev::VerifyStarted {
            n: 1,
            asker: "builder".into(),
            content: c.clone(),
            set_hash: hash.clone(),
        },
        Ev::VerifyRecorded {
            n: 1,
            holder: "verifier".into(),
            holds_token: true,
            content: c.clone(),
            set_hash: hash.clone(),
            items: vec![VerifyItem {
                id: "P0".into(),
                pass: true,
                receipts_ok: true,
            }],
        },
        open("final", GateKind::Final),
        link("final"),
        read(2, "final"),
        yes(2, "final"),
    ];
    let run = |extra: Vec<Ev>| {
        let mut events = done.clone();
        events.extend(extra);
        decide(&Input {
            events: &events,
            promises: &promises,
            content: &c,
            mode: JudgeMode::Normal,
        })
    };
    assert!(run(vec![]).finished);
    // A look or another design gate opened later takes nothing back.
    assert!(run(vec![open("extra", GateKind::Look)]).finished);
    for name in ["final", "second"] {
        let st = run(vec![open(name, GateKind::Final), link(name)]);
        assert!(!st.final_approved && !st.finished, "{name}");
        assert!(st.design_approved, "{name}");
        let st = run(vec![
            open(name, GateKind::Final),
            link(name),
            read(3, name),
            yes(3, name),
        ]);
        assert!(st.final_approved && st.finished, "{name}");
    }
}

/// 8, as cases: an approval of the final gate covers exactly what the page showed. Anything else is recorded and
/// covers the promises and the entries, and the gate does not count as approved. What moves after an approval that
/// counts takes nothing back, but a new entry on the cleanup list does take "finished" away.
#[test]
fn a_final_approval_covers_exactly_what_the_page_showed() {
    let c = content("c0", true);
    let other = content("c1", true);
    let promises = vec![promise("P0", "a"), promise("P1", "b")];
    let hash = promise_set_hash(&promises);
    let snapshot = vec![
        ("P0".to_string(), "a".to_string()),
        ("P1".to_string(), "b".to_string()),
    ];
    let open = |gate: &str, kind, snapshot: &[(String, String)]| {
        vec![
            Ev::GateOpened {
                gate: gate.into(),
                kind,
                snapshot: snapshot.to_vec(),
                shown: vec!["D0".into()],
            },
            Ev::PageLinked { gate: gate.into() },
        ]
    };
    let yes = |turn, gate: &str| {
        human(
            turn,
            vec![Act::ApproveGate {
                gate: gate.into(),
                except: vec![],
            }],
        )
    };
    let verification = |n: u64, content: &Content, pass: bool| {
        vec![
            Ev::VerifyStarted {
                n,
                asker: "builder".into(),
                content: content.clone(),
                set_hash: hash.clone(),
            },
            Ev::VerifyRecorded {
                n,
                holder: "verifier".into(),
                holds_token: true,
                content: content.clone(),
                set_hash: hash.clone(),
                items: ["P0", "P1"]
                    .iter()
                    .map(|id| VerifyItem {
                        id: (*id).into(),
                        pass,
                        receipts_ok: true,
                    })
                    .collect(),
            },
        ]
    };
    let mut before = open("design", GateKind::Design, &snapshot[..1]);
    before.push(yes(1, "design"));
    before.push(Ev::Decision {
        id: "D0".into(),
        important: true,
    });
    before.extend(verification(1, &c, true));
    before.extend(open("final", GateKind::Final, &snapshot));
    let read = |content: Option<&Content>, set: &str| Ev::Reread {
        turn: 2,
        gate: "final".into(),
        content: content.cloned(),
        set_hash: set.into(),
    };
    let stand = |extra: Vec<Ev>, now: &Content, promises: &[Promise]| {
        let mut events = before.clone();
        events.extend(extra);
        decide(&Input {
            events: &events,
            promises,
            content: now,
            mode: JudgeMode::Normal,
        })
    };
    let differs = |st: &Standing| {
        st.gates
            .iter()
            .find(|g| g.name == "final")
            .and_then(|g| g.outdated.clone())
    };

    // As shown: approved and finished, whatever changes afterwards.
    let good = vec![read(Some(&c), &hash), yes(2, "final")];
    let st = stand(good.clone(), &c, &promises);
    assert!(st.finished && differs(&st).is_none());
    let edited = [promise("P0", "later"), promise("P1", "b")];
    let st = stand(good.clone(), &other, &edited);
    assert!(st.final_approved && st.finished);
    let mut left = good.clone();
    left.push(Ev::CleanupAdded { key: "tree".into() });
    let st = stand(left, &c, &promises);
    assert!(st.final_approved && !st.finished);

    // Anything else: the word covers the promises and the entry, and the gate waits.
    let nothing = Outdated::default();
    let loose = Content {
        clean: false,
        ..c.clone()
    };
    let cases: Vec<(&str, Vec<Ev>, Outdated)> = vec![
        (
            "other files",
            vec![read(Some(&other), &hash)],
            Outdated {
                content: true,
                ..nothing.clone()
            },
        ),
        (
            "the same files, not committed",
            vec![read(Some(&loose), &hash)],
            Outdated {
                unclean: true,
                ..nothing.clone()
            },
        ),
        (
            "other promises",
            vec![read(Some(&c), "another")],
            Outdated {
                promises: true,
                ..nothing.clone()
            },
        ),
        (
            "the checkout is gone",
            vec![read(None, &hash)],
            Outdated {
                unread: true,
                ..nothing.clone()
            },
        ),
        (
            "nothing was read",
            vec![],
            Outdated {
                older: true,
                ..nothing.clone()
            },
        ),
        (
            "a later verification failed",
            {
                let mut v = verification(2, &c, false);
                v.push(read(Some(&c), &hash));
                v
            },
            Outdated {
                verification: true,
                ..nothing.clone()
            },
        ),
    ];
    for (what, mut extra, expected) in cases {
        extra.push(yes(2, "final"));
        let st = stand(extra, &c, &promises);
        assert_eq!(differs(&st), Some(expected), "{what}");
        assert!(!st.final_approved && !st.finished, "{what}");
        assert_eq!(st.approved.len(), 2, "{what}: the promises are covered");
        assert!(st.open_list.is_empty(), "{what}: {:?}", st.open_list);
    }
    // A yes that leaves a promise out, or that comes with or after a redo that is not done, covers the rest.
    let gate = |except: &[&str]| Act::ApproveGate {
        gate: "final".into(),
        except: except.iter().map(|id| (*id).to_string()).collect(),
    };
    let redo = Act::Redo {
        entries: vec!["D0".into()],
    };
    let with = |v: Vec<Ev>| [vec![read(Some(&c), &hash)], v].concat();
    let ids = |id: &str| vec![id.to_string()];
    let left_out = Outdated {
        left_out: ids("P1"),
        ..nothing.clone()
    };
    let shown_anew = Outdated {
        newer: ids("P1"),
        ..nothing.clone()
    };
    let asked = Outdated {
        redo: true,
        ..nothing.clone()
    };
    let changed = Outdated {
        changed: ids("D0"),
        ..nothing.clone()
    };
    let both = Outdated {
        changed: ids("D0"),
        ..asked.clone()
    };
    let newer = Ev::Listed {
        changes: vec![("P1".into(), None, Some("later".into()))],
        entries: vec![],
    };
    let taken_back = Act::RedoChanges {
        items: vec![("P1".into(), Some("b".into()))],
    };
    let before = human(9, vec![redo.clone()]);
    let done = Ev::Redone { entry: "D0".into() };
    let said = Ev::Said { turn: 2 };
    let entry = |id: &str| Ev::Decision {
        id: id.into(),
        important: true,
    };
    let two = |acts| vec![human(2, acts)];
    let cases: Vec<(&str, Vec<Ev>, Outdated, usize)> = vec![
        ("yes, except P1", two(vec![gate(&["P1"])]), left_out, 0),
        (
            "P1 was shown anew",
            vec![newer, yes(2, "final")],
            shown_anew,
            0,
        ),
        (
            "yes, and redo D0",
            two(vec![gate(&[]), redo.clone()]),
            asked.clone(),
            1,
        ),
        (
            "redo D0, and yes",
            two(vec![redo.clone(), gate(&[])]),
            asked.clone(),
            1,
        ),
        (
            "yes, and redo P1",
            two(vec![gate(&[]), taken_back]),
            asked.clone(),
            0,
        ),
        (
            "a redo of before",
            vec![before.clone(), yes(2, "final")],
            asked.clone(),
            1,
        ),
        (
            "redone after the page",
            vec![before.clone(), done.clone(), yes(2, "final")],
            changed.clone(),
            0,
        ),
        (
            "filed anew after the page",
            vec![entry("D0"), yes(2, "final")],
            changed,
            0,
        ),
        (
            "written while a redo was waited for",
            vec![before, said, done, yes(2, "final")],
            both,
            0,
        ),
        (
            "an entry of another machine left out",
            two(vec![gate(&["from-1"])]),
            Outdated {
                left_out: ids("from-1"),
                ..nothing
            },
            0,
        ),
    ];
    for (what, extra, expected, redos) in cases {
        let st = stand(with(extra), &c, &promises);
        assert_eq!(differs(&st), Some(expected), "{what}");
        assert!(!st.final_approved && !st.finished, "{what}");
        assert_eq!(st.redo_asked.len(), redos, "{what}");
        assert!(
            st.approved.contains_key("P0"),
            "{what}: the rest is covered"
        );
    }
    // The redo of an entry that the page did not show holds nothing back once it is recorded done.
    let redo = Act::Redo {
        entries: vec!["D7".into()],
    };
    let done = Ev::Redone { entry: "D7".into() };
    let st = stand(
        with(vec![
            entry("D7"),
            human(9, vec![redo]),
            done,
            yes(2, "final"),
        ]),
        &c,
        &promises,
    );
    assert!(st.finished);
    // What was read for the word of another turn is not what was read for this one.
    let st = stand(vec![read(Some(&c), &hash), yes(3, "final")], &c, &promises);
    assert!(differs(&st).is_some_and(|d| d.older));
    // A later verification of the same thing that passed changes nothing.
    let mut extra = verification(2, &c, true);
    extra.extend(good);
    assert!(stand(extra, &c, &promises).finished);
}

/// 2, as a case: the verification that was started last is the newest. A pass of an earlier one that is recorded
/// late does not stand in for a later one that failed.
#[test]
fn a_late_record_of_an_earlier_verification_does_not_count() {
    let c = content("c0", true);
    let promises = vec![promise("P0", "a")];
    let hash = promise_set_hash(&promises);
    let start = |n| Ev::VerifyStarted {
        n,
        asker: "builder".into(),
        content: c.clone(),
        set_hash: hash.clone(),
    };
    let record = |n, pass| Ev::VerifyRecorded {
        n,
        holder: "verifier".into(),
        holds_token: true,
        content: c.clone(),
        set_hash: hash.clone(),
        items: vec![VerifyItem {
            id: "P0".into(),
            pass,
            receipts_ok: true,
        }],
    };
    let stand = |events: &[Ev]| {
        decide(&Input {
            events,
            promises: &promises,
            content: &c,
            mode: JudgeMode::Normal,
        })
    };
    let newest = |events: &[Ev]| {
        let st = stand(events);
        (st.verification.map(|v| (v.n, v.passing)), st.under_way)
    };
    let late = [start(1), start(2), record(2, false), record(1, true)];
    assert_eq!(newest(&late), (Some((2, false)), None));
    // While the later one is under way, the earlier one is what is known, and the final gate waits.
    for events in [
        [start(1), record(1, true), start(2)],
        [start(1), start(2), record(1, true)],
    ] {
        assert_eq!(newest(&events), (Some((1, true)), Some(2)));
        let Answer::No(reasons) = answer(
            &Input {
                events: &events,
                promises: &promises,
                content: &c,
                mode: JudgeMode::Normal,
            },
            &Try::OpenGate(GateKind::Final),
        ) else {
            panic!("the final gate opens while a verification is under way");
        };
        assert!(reasons.contains(&Reason::VerificationUnderWay(2)));
        assert!(!reasons.contains(&Reason::NoVerification));
        // Given up: the one before it is the newest again, and the human is told.
        let mut events = events.to_vec();
        events.push(Ev::VerifyAbandoned {
            n: 2,
            why: "No time.".into(),
        });
        assert_eq!(newest(&events), (Some((1, true)), None));
        let st = stand(&events);
        assert_eq!(st.abandoned, [(2, "No time.".to_string())]);
        assert_eq!(st.open_list, [Open::Entry("V-2".into())]);
        // A record of it after that counts for nothing.
        events.push(record(2, false));
        assert_eq!(newest(&events), (Some((1, true)), None));
        events.push(shown(&stand(&events)));
        events.push(human(9, vec![Act::Seen]));
        assert!(stand(&events).open_list.is_empty());
    }
}

/// Which verifications can be given up: one that was started and is neither recorded nor given up.
#[test]
fn only_a_verification_under_way_can_be_abandoned() {
    let c = content("c0", true);
    let start = |n| Ev::VerifyStarted {
        n,
        asker: "builder".into(),
        content: c.clone(),
        set_hash: promise_set_hash(&[]),
    };
    let events = vec![
        start(1),
        Ev::VerifyRecorded {
            n: 1,
            holder: "verifier".into(),
            holds_token: true,
            content: c.clone(),
            set_hash: promise_set_hash(&[]),
            items: vec![],
        },
        start(2),
        Ev::VerifyAbandoned {
            n: 2,
            why: "No time.".into(),
        },
        start(3),
    ];
    let input = Input {
        events: &events,
        promises: &[],
        content: &c,
        mode: JudgeMode::Normal,
    };
    let ask = |n| answer(&input, &Try::AbandonVerify { n });
    assert_eq!(ask(1), Answer::No(vec![Reason::AlreadyRecorded]));
    assert_eq!(ask(2), Answer::No(vec![Reason::UnknownStart]));
    assert_eq!(ask(3), Answer::Yes);
    assert_eq!(ask(4), Answer::No(vec![Reason::UnknownStart]));
    // And a verification that was given up takes no record.
    let late = Try::RecordVerify {
        n: 2,
        holder: "verifier".into(),
        holds_token: true,
        folder: c.clone(),
    };
    assert_eq!(
        answer(&input, &late),
        Answer::No(vec![Reason::UnknownStart])
    );
}

/// 2, as a case: a promise edited between the start and the record of a verification was never looked at. The
/// record is taken, and it is not current, also when the promise set at the record is the one of now.
#[test]
fn a_promise_edited_after_the_start_is_not_verified() {
    let c = content("c0", true);
    let before = vec![promise("P0", "a")];
    let after = vec![promise("P0", "b")];
    let events = [
        Ev::VerifyStarted {
            n: 1,
            asker: "builder".into(),
            content: c.clone(),
            set_hash: promise_set_hash(&before),
        },
        Ev::VerifyRecorded {
            n: 1,
            holder: "verifier".into(),
            holds_token: true,
            content: c.clone(),
            set_hash: promise_set_hash(&after),
            items: vec![VerifyItem {
                id: "P0".into(),
                pass: true,
                receipts_ok: true,
            }],
        },
    ];
    for now in [&before, &after] {
        let input = Input {
            events: &events[..],
            promises: now,
            content: &c,
            mode: JudgeMode::Normal,
        };
        let st = decide(&input).verification.expect("the record is kept");
        assert!(st.passing && !st.current);
    }
    // The edit is no reason to refuse the record.
    let input = Input {
        events: &events[..1],
        promises: &after,
        content: &c,
        mode: JudgeMode::Normal,
    };
    assert!(answer(
        &input,
        &Try::RecordVerify {
            n: 1,
            holder: "verifier".into(),
            holds_token: true,
            folder: c.clone(),
        }
    )
    .is_yes());
}

/// What the final gate asks beyond the eight: no edited promise without a verdict, no open change, a clean
/// checkout. And the rules of recording a verification.
#[test]
fn the_other_noes_of_the_final_gate_and_of_the_verification() {
    each(|seed, s| {
        let st = decide(&s.input());
        if final_yes(s) {
            assert!(st.needs_verdict.is_empty(), "seed {seed}");
            assert!(st.open_changes.is_empty(), "seed {seed}");
            assert!(s.content.clean, "seed {seed}");
        }
        for t in [
            Try::OpenGate(GateKind::Design),
            Try::OpenGate(GateKind::Look),
            Try::StartVerify { asker: "x".into() },
        ] {
            let yes = answer(&s.input(), &t).is_yes();
            assert_eq!(yes, st.needs_verdict.is_empty(), "seed {seed}: {t:?}");
        }
        // Recording: the token, a holder other than the asker, the content started for, a clean folder.
        let rec = |holder: &str, token: bool, folder: Content| Try::RecordVerify {
            n: 1,
            holder: holder.into(),
            holds_token: token,
            folder,
        };
        let start = s.events.iter().find_map(|e| match e {
            Ev::VerifyStarted {
                n: 1,
                asker,
                content,
                ..
            } => Some((asker.clone(), content.clone())),
            _ => None,
        });
        // One that was given up takes no record, as one that was never started.
        let given_up = st.abandoned.iter().any(|(n, _)| *n == 1);
        match start.filter(|_| !given_up) {
            None => assert!(
                matches!(answer(&s.input(), &rec("v", true, content("c0", true))), Answer::No(r) if r == vec![Reason::UnknownStart])
            ),
            Some((asker, at)) => {
                // A verification that already has a valid record takes no second one.
                let taken = matches!(
                    answer(&s.input(), &rec("someone-else", true, at.clone())),
                    Answer::No(r) if r == vec![Reason::AlreadyRecorded]
                );
                let free = answer(&s.input(), &rec("someone-else", true, at.clone())).is_yes();
                assert!(taken || free, "seed {seed}: neither free nor taken");
                assert!(!answer(&s.input(), &rec("someone-else", false, at.clone())).is_yes());
                assert!(!answer(&s.input(), &rec(&asker, true, at.clone())).is_yes());
                assert!(!answer(
                    &s.input(),
                    &rec("someone-else", true, content("other", true))
                )
                .is_yes());
                assert!(!answer(
                    &s.input(),
                    &rec("someone-else", true, Content { clean: false, ..at })
                )
                .is_yes());
            }
        }
    });
}

/// The mode: making the judge less strict needs the human's word, making it stricter does not.
#[test]
fn only_a_looser_judge_needs_the_humans_word() {
    let c = content("c0", true);
    let input = |mode| Input {
        events: &[],
        promises: &[],
        content: &c,
        mode,
    };
    let to = |mode, to| answer(&input(mode), &Try::SetMode { to });
    assert!(to(JudgeMode::Normal, JudgeMode::Strict).is_yes());
    assert!(to(JudgeMode::Strict, JudgeMode::Strict).is_yes());
    assert!(!to(JudgeMode::Strict, JudgeMode::Normal).is_yes());

    // The permit comes from the human's word in the events, and a change spends it.
    let word = |turn, human, acts| Ev::Word { turn, human, acts };
    let looser = Ev::ModeSet {
        to: JudgeMode::Normal,
    };
    let stand = |events: &[Ev]| {
        decide(&Input {
            events,
            promises: &[],
            content: &c,
            mode: JudgeMode::Strict,
        })
    };
    // No word: the change does not count.
    let st = stand(std::slice::from_ref(&looser));
    assert_eq!(st.mode, JudgeMode::Strict);
    // A word that is not the human's: the same.
    let st = stand(&[word(1, false, vec![Act::LoosenMode]), looser.clone()]);
    assert_eq!(st.mode, JudgeMode::Strict);
    // The human's word first: the change counts once, and the permit is spent.
    let st = stand(&[
        word(1, true, vec![Act::LoosenMode]),
        looser.clone(),
        Ev::ModeSet {
            to: JudgeMode::Strict,
        },
        looser.clone(),
    ]);
    assert_eq!(st.mode, JudgeMode::Strict);
    assert!(!st.loosen_allowed);
    let st = stand(&[word(1, true, vec![Act::LoosenMode]), looser.clone()]);
    assert_eq!(st.mode, JudgeMode::Normal);
    // A permit given while the mode is normal ends when the mode is set to strict: it cannot be saved up.
    let strict = Ev::ModeSet {
        to: JudgeMode::Strict,
    };
    let st = stand(&[
        word(1, true, vec![Act::LoosenMode]),
        looser.clone(),
        word(2, true, vec![Act::LoosenMode]),
        strict.clone(),
        looser.clone(),
    ]);
    assert_eq!(st.mode, JudgeMode::Strict);
    assert!(!st.loosen_allowed);
    // With the permit held, the command says yes.
    let events = [word(1, true, vec![Act::LoosenMode])];
    let held = Input {
        events: &events,
        promises: &[],
        content: &c,
        mode: JudgeMode::Strict,
    };
    assert!(answer(
        &held,
        &Try::SetMode {
            to: JudgeMode::Normal
        }
    )
    .is_yes());
}

/// Words that the human wrote before the mode was set, or before the flag was moved, are about something else: recorded
/// later, they loosen no judge and move no flag. The next message does.
#[test]
fn words_from_before_the_mode_or_the_flag_was_set_move_neither() {
    let c = content("c0", true);
    let said = |turn| Ev::Said { turn };
    let word = |turn, act| Ev::Word {
        turn,
        human: true,
        acts: vec![act],
    };
    let mode = |to| Ev::ModeSet { to };
    let stand = |events: &[Ev]| {
        decide(&Input {
            events,
            promises: &[],
            content: &c,
            mode: JudgeMode::Normal,
        })
    };
    let mut events = vec![
        said(1),
        mode(JudgeMode::Strict),
        word(1, Act::LoosenMode),
        mode(JudgeMode::Normal),
    ];
    assert_eq!(stand(&events).mode, JudgeMode::Strict);
    events.extend([said(2), word(2, Act::LoosenMode), mode(JudgeMode::Normal)]);
    assert_eq!(stand(&events).mode, JudgeMode::Normal);

    let back = || Act::SetAbsent { on: false };
    let away = || Act::SetAbsent { on: true };
    // The flag that the hook set, and the flag that a word set.
    for set in [
        vec![Ev::Absent { on: true, turn: 2 }],
        vec![word(2, away())],
    ] {
        let mut events = vec![said(1), said(2)];
        events.extend(set);
        events.push(word(1, back()));
        let st = stand(&events);
        assert!(st.absent && st.reminder.is_none());
        events.extend([said(3), word(3, back())]);
        assert!(!stand(&events).absent);
    }
    // The other way round: the human is back, and an older message sends nobody away.
    let events = [
        said(1),
        Ev::Absent { on: true, turn: 2 },
        Ev::Absent { on: false, turn: 3 },
        word(1, away()),
    ];
    assert!(!stand(&events).absent);
}

/// The mode over the random cases: a judge that was strict is less strict now only by a word of the human that
/// wrote after the last time the mode was set, and a change after that word.
#[test]
fn a_strict_judge_stays_strict_without_a_later_word() {
    let (mut loosened, mut kept, mut early) = (0, 0, 0);
    each(|seed, s| {
        let st = decide(&s.input());
        let last = s.events.iter().rposition(|e| {
            matches!(
                e,
                Ev::ModeSet {
                    to: JudgeMode::Strict
                }
            )
        });
        if last.is_none() && s.mode == JudgeMode::Normal {
            assert_eq!(st.mode, JudgeMode::Normal, "seed {seed}");
            return;
        }
        let from = last.map_or(0, |i| i + 1);
        // The words after it, each with whether the message was written after every setting before the word.
        let words: Vec<(usize, bool)> = human_words(&s.events)
            .iter()
            .filter(|(i, _, acts)| *i >= from && acts.contains(&Act::LoosenMode))
            .map(|(i, turn, _)| {
                let written = s
                    .events
                    .iter()
                    .position(|e| matches!(e, Ev::Said { turn: t } if t == turn))
                    .map_or(*i, |at| at.min(*i));
                let set = |e: &Ev| matches!(e, Ev::ModeSet { .. });
                (*i, !s.events[written..*i].iter().any(set))
            })
            .collect();
        let normal = JudgeMode::Normal;
        let set_after = |i: usize| {
            let mut later = s.events[i..].iter();
            later.any(|e| matches!(e, Ev::ModeSet { to } if *to == normal))
        };
        let allowed = words.iter().any(|(i, after)| *after && set_after(*i));
        early += usize::from(!allowed && words.iter().any(|(i, _)| set_after(*i)));
        if allowed {
            loosened += 1;
            assert_eq!(st.mode, JudgeMode::Normal, "seed {seed}: the word is lost");
        } else {
            kept += 1;
            assert_eq!(
                st.mode,
                JudgeMode::Strict,
                "seed {seed}: less strict without a word"
            );
        }
    });
    assert!(
        loosened >= 100 && kept >= 100 && early >= 5,
        "met {loosened} loosened, {kept} kept and {early} with older words"
    );
}

/// A promise that was approved and is edited needs a verdict for exactly that pair, and a strict judge makes
/// the edit a change at once.
#[test]
fn an_edit_is_judged_by_the_pair_of_texts() {
    let c = content("c0", true);
    let approved = vec![
        Ev::GateOpened {
            gate: "d".into(),
            kind: GateKind::Design,
            snapshot: vec![("P0".into(), "a".into())],
            shown: vec![],
        },
        Ev::PageLinked { gate: "d".into() },
        Ev::Word {
            turn: 1,
            human: true,
            acts: vec![Act::ApproveGate {
                gate: "d".into(),
                except: vec![],
            }],
        },
    ];
    let now = vec![promise("P0", "b")];
    let with = |extra: Vec<Ev>, mode| {
        let mut events = approved.clone();
        events.extend(extra);
        decide(&Input {
            events: &events,
            promises: &now,
            content: &c,
            mode,
        })
    };
    let verdict = |from: &str, to: &str, kind, by_judge| Ev::Verdict {
        id: "P0".into(),
        from: from.into(),
        to: to.into(),
        kind,
        by_judge,
    };
    assert_eq!(with(vec![], JudgeMode::Normal).needs_verdict, ["P0"]);
    assert!(with(
        vec![verdict("a", "b", VerdictKind::Fix, true)],
        JudgeMode::Normal
    )
    .open_changes
    .is_empty());
    assert!(with(
        vec![verdict("a", "b", VerdictKind::Fix, true)],
        JudgeMode::Normal
    )
    .needs_verdict
    .is_empty());
    // A verdict for another pair, or from an agent that was not the judge, is no verdict.
    assert_eq!(
        with(
            vec![verdict("a", "x", VerdictKind::Fix, true)],
            JudgeMode::Normal
        )
        .needs_verdict,
        ["P0"]
    );
    assert_eq!(
        with(
            vec![verdict("a", "b", VerdictKind::Fix, false)],
            JudgeMode::Normal
        )
        .needs_verdict,
        ["P0"]
    );
    // A change is open until the word covers it; a strict judge makes every edit a change.
    assert_eq!(
        with(
            vec![verdict("a", "b", VerdictKind::Change, true)],
            JudgeMode::Normal
        )
        .open_changes
        .len(),
        1
    );
    assert_eq!(
        with(
            vec![verdict("a", "b", VerdictKind::Fix, true)],
            JudgeMode::Strict
        )
        .open_changes
        .len(),
        1
    );
    assert!(with(vec![], JudgeMode::Strict).needs_verdict.is_empty());
    // Added and removed promises need no verdict and are open changes at once.
    let mut events = approved.clone();
    events.push(Ev::Word {
        turn: 2,
        human: true,
        acts: vec![Act::Seen],
    });
    let st = decide(&Input {
        events: &events,
        promises: &[promise("P1", "n")],
        content: &c,
        mode: JudgeMode::Normal,
    });
    let kinds: Vec<_> = st
        .open_changes
        .iter()
        .map(|c| (c.id.as_str(), c.kind))
        .collect();
    assert_eq!(
        kinds,
        [("P1", ChangeKind::Added), ("P0", ChangeKind::Removed)]
    );
    assert!(st.needs_verdict.is_empty());
}

/// A gate is approved only by a word given after its page link was recorded, and only once for one opening.
#[test]
fn a_gate_needs_its_page_link_and_is_approved_once() {
    let c = content("c0", true);
    let open = |fp: &str| Ev::GateOpened {
        gate: "d".into(),
        kind: GateKind::Design,
        snapshot: vec![("P0".into(), fp.into())],
        shown: vec![],
    };
    let word = |turn| Ev::Word {
        turn,
        human: true,
        acts: vec![Act::ApproveGate {
            gate: "d".into(),
            except: vec![],
        }],
    };
    let now = vec![promise("P0", "a")];
    let run = |events: Vec<Ev>| {
        decide(&Input {
            events: &events,
            promises: &now,
            content: &c,
            mode: JudgeMode::Normal,
        })
    };
    // No page link: the word covers nothing.
    assert!(!run(vec![open("a"), word(1)]).design_approved);
    // The page is opened again after its link: the link has to be recorded again.
    assert!(
        !run(vec![
            open("a"),
            Ev::PageLinked { gate: "d".into() },
            open("b"),
            word(1)
        ])
        .design_approved
    );
    // The approval covers the last snapshot, and a second word does not bring an older one back.
    let st = run(vec![
        open("a"),
        Ev::PageLinked { gate: "d".into() },
        word(1),
        open("b"),
        Ev::PageLinked { gate: "d".into() },
        word(2),
        word(3),
    ]);
    assert_eq!(st.approved.get("P0").map(String::as_str), Some("b"));
    // A promise the word names as not approved is left out.
    let except = Ev::Word {
        turn: 1,
        human: true,
        acts: vec![Act::ApproveGate {
            gate: "d".into(),
            except: vec!["P0".into()],
        }],
    };
    let st = run(vec![open("a"), Ev::PageLinked { gate: "d".into() }, except]);
    assert!(st.design_approved && st.approved.is_empty());
}

/// The open list: an important decision stays on it until a word says it was seen or an approved gate showed it.
#[test]
fn the_open_list_is_closed_by_seen_or_by_a_gate_that_showed_it() {
    let c = content("c0", true);
    let run = |events: Vec<Ev>| {
        decide(&Input {
            events: &events,
            promises: &[],
            content: &c,
            mode: JudgeMode::Normal,
        })
    };
    let important = Ev::Decision {
        id: "D0".into(),
        important: true,
    };
    let note = Ev::Decision {
        id: "D1".into(),
        important: false,
    };
    let st = run(vec![important.clone(), note.clone()]);
    assert_eq!(st.open_list, [Open::Entry("D0".into())]);
    assert_eq!(st.notes, [Note::Decision("D1".into())]);
    let seen = |human| Ev::Word {
        turn: 1,
        human,
        acts: vec![Act::Seen],
    };
    let list = Ev::Listed {
        changes: vec![],
        entries: vec!["D0".into()],
    };
    let covered = |events: Vec<Ev>| run(events).open_list.is_empty();
    assert!(covered(vec![important.clone(), list.clone(), seen(true)]));
    assert!(!covered(vec![important.clone(), list.clone(), seen(false)]));
    // What no list and no page had shown is not covered, and a list before the entry was filed did not show it.
    assert!(!covered(vec![important.clone(), seen(true)]));
    assert!(!covered(vec![list.clone(), important.clone(), seen(true)]));
    assert!(!covered(vec![
        important.clone(),
        Ev::Said { turn: 1 },
        list.clone(),
        seen(true)
    ]));
    // A redone entry is another one: the list has to show it again.
    let redo = human(
        9,
        vec![Act::Redo {
            entries: vec!["D0".into()],
        }],
    );
    let redone = Ev::Redone { entry: "D0".into() };
    let again = vec![
        important.clone(),
        list.clone(),
        redo.clone(),
        redone.clone(),
    ];
    assert_eq!(run(again.clone()).unshown, ["D0"]);
    assert!(!covered([again.clone(), vec![seen(true)]].concat()));
    assert!(covered([again, vec![list.clone(), seen(true)]].concat()));
    // The page of a gate shows it too, once the page has a link, and only as it was when the gate was opened.
    let open = Ev::GateOpened {
        gate: "g".into(),
        kind: GateKind::Look,
        snapshot: vec![],
        shown: vec!["D0".into()],
    };
    let link = Ev::PageLinked { gate: "g".into() };
    let yes = human(
        1,
        vec![Act::ApproveGate {
            gate: "g".into(),
            except: vec![],
        }],
    );
    let page = vec![important.clone(), open.clone(), link.clone()];
    assert!(covered([page.clone(), vec![seen(true)]].concat()));
    assert!(covered([page.clone(), vec![yes.clone()]].concat()));
    assert!(!covered(vec![important.clone(), open.clone(), seen(true)]));
    let late = vec![important.clone(), open, redo.clone(), redone.clone(), link];
    for word in [seen(true), yes] {
        for events in [
            [page.clone(), vec![redo.clone(), redone.clone()]].concat(),
            late.clone(),
        ] {
            let st = run([events, vec![word.clone()]].concat());
            assert_eq!(st.open_list, [Open::Entry("D0".into())]);
        }
    }
    // A decision made after the word is not covered by it.
    assert_eq!(run(vec![seen(true), important.clone()]).open_list.len(), 1);
    // A gate closes the entries its page showed, not the ones added after it opened.
    let gate = vec![
        important.clone(),
        Ev::GateOpened {
            gate: "g".into(),
            kind: GateKind::Look,
            snapshot: vec![],
            shown: vec!["D0".into(), "D2".into()],
        },
        Ev::Decision {
            id: "D2".into(),
            important: true,
        },
        Ev::PageLinked { gate: "g".into() },
        Ev::Word {
            turn: 1,
            human: true,
            acts: vec![Act::ApproveGate {
                gate: "g".into(),
                except: vec![],
            }],
        },
    ];
    assert_eq!(run(gate).open_list, [Open::Entry("D2".into())]);
    // An edit of the policy is for the human too.
    assert_eq!(
        run(vec![Ev::PolicyEdited { id: "Pol".into() }]).open_list,
        [Open::Entry("Pol".into())]
    );
}

/// Before any gate is approved there is no baseline: promises are not changes yet.
#[test]
fn no_differences_before_the_first_gate_is_approved() {
    let c = content("c0", true);
    let promises = vec![promise("P0", "a"), promise("P1", "b")];
    let events = vec![Ev::Word {
        turn: 1,
        human: true,
        acts: vec![Act::ApproveChanges {
            items: vec![("P0".into(), Some("old".into()))],
        }],
    }];
    let st = decide(&Input {
        events: &events,
        promises: &promises,
        content: &c,
        mode: JudgeMode::Normal,
    });
    assert!(st.open_changes.is_empty());
    assert!(st.needs_verdict.is_empty());
}

/// A verification takes one record: a second one, even a passing one, is refused and does not count.
#[test]
fn a_verification_takes_one_record() {
    let c = content("c0", true);
    let promises = vec![promise("P0", "a")];
    let hash = promise_set_hash(&promises);
    let record = |pass| Ev::VerifyRecorded {
        n: 1,
        holder: "verifier".into(),
        holds_token: true,
        content: c.clone(),
        set_hash: hash.clone(),
        items: vec![VerifyItem {
            id: "P0".into(),
            pass,
            receipts_ok: true,
        }],
    };
    let events = vec![
        Ev::VerifyStarted {
            n: 1,
            asker: "builder".into(),
            content: c.clone(),
            set_hash: hash.clone(),
        },
        record(false),
        record(true),
    ];
    let input = Input {
        events: &events,
        promises: &promises,
        content: &c,
        mode: JudgeMode::Normal,
    };
    let st = decide(&input);
    assert!(!st.verification.expect("a record").passing);
    let again = answer(
        &input,
        &Try::RecordVerify {
            n: 1,
            holder: "verifier".into(),
            holds_token: true,
            folder: c.clone(),
        },
    );
    assert!(matches!(again, Answer::No(r) if r == vec![Reason::AlreadyRecorded]));
}

/// A word of the human with fresh turn number `turn`.
fn human(turn: u64, acts: Vec<Act>) -> Ev {
    Ev::Word {
        turn,
        human: true,
        acts,
    }
}

fn with(s: &Scenario, extra: Vec<Ev>) -> Standing {
    let mut events = s.events.clone();
    events.extend(extra);
    decide(
        &Scenario {
            events,
            ..s.clone()
        }
        .input(),
    )
}

/// 9. An entry the human asked to redo stays on the list as "redo asked" whatever the human says after that
///    (a Keep, "seen", a gate approved, a change approved, the flag), until it is recorded redone; then it is
///    open for the human again. The final gate does not open while a redo is asked.
#[test]
fn property_9_a_redo_asked_never_disappears_without_a_record() {
    let mut met = 0;
    each(|seed, s| {
        let st = decide(&s.input());
        let important: Vec<EntryId> = st
            .open_list
            .iter()
            .filter_map(|o| match o {
                Open::Entry(e) => Some(e.clone()),
                _ => None,
            })
            .collect();
        let Some(e) = important.first().cloned() else {
            return;
        };
        met += 1;
        let big = 1_000_000 + seed * 10;
        let redo = human(
            big,
            vec![Act::Redo {
                entries: vec![e.clone()],
            }],
        );
        let after_redo = with(s, vec![redo.clone()]);
        assert!(after_redo.redo_asked.contains(&e), "seed {seed}");
        assert!(after_redo.open_list.contains(&Open::Redo(e.clone())));
        assert!(!after_redo.open_list.contains(&Open::Entry(e.clone())));
        // Whatever the human says next, it stays.
        let later = vec![
            redo.clone(),
            human(big + 1, vec![Act::Seen]),
            human(
                big + 2,
                vec![Act::Keep {
                    entries: vec![e.clone()],
                    named: vec![e.clone()],
                }],
            ),
            human(
                big + 3,
                vec![Act::SetAbsent { on: true }, Act::SetAbsent { on: false }],
            ),
        ];
        let st2 = with(s, later.clone());
        assert!(st2.redo_asked.contains(&e), "seed {seed}: redo ask ended");
        assert!(st2.open_list.contains(&Open::Redo(e.clone())));
        // A word that is not the human's does not record it done, and neither does a different entry.
        let mut other = later.clone();
        other.push(Ev::Redone {
            entry: "no-such-entry".into(),
        });
        assert!(with(s, other).redo_asked.contains(&e));
        // The final gate does not open while it is asked.
        let mut events = s.events.clone();
        events.extend(later.clone());
        let input = Scenario {
            events: events.clone(),
            ..s.clone()
        };
        assert!(!answer(&input.input(), &Try::OpenGate(GateKind::Final)).is_yes());
        // Recorded done: no longer asked, and open for the human again.
        let mut done = later;
        done.push(Ev::Redone { entry: e.clone() });
        let st3 = with(s, done.clone());
        assert!(!st3.redo_asked.contains(&e), "seed {seed}");
        assert!(st3.open_list.contains(&Open::Entry(e.clone())));
        // The record done is only for one ask: a second Redone changes nothing.
        done.push(Ev::Redone { entry: e.clone() });
        assert_eq!(st3, with(s, done));
    });
    assert!(met >= 500, "the case was met only {met} times");
}

/// 9, as a case: "seen" means Keep for every entry the same word does not redo.
#[test]
fn seen_keeps_what_the_word_does_not_redo() {
    let c = content("c0", true);
    let events = vec![
        Ev::Decision {
            id: "D0".into(),
            important: true,
        },
        Ev::Decision {
            id: "D1".into(),
            important: true,
        },
        Ev::Decision {
            id: "D2".into(),
            important: true,
        },
        Ev::Listed {
            changes: vec![],
            entries: vec!["D0".into(), "D1".into(), "D2".into()],
        },
        human(
            1,
            vec![
                Act::Seen,
                Act::Redo {
                    entries: vec!["D1".into()],
                },
            ],
        ),
    ];
    let st = decide(&Input {
        events: &events,
        promises: &[],
        content: &c,
        mode: JudgeMode::Normal,
    });
    assert_eq!(st.open_list, vec![Open::Redo("D1".into())]);
    assert_eq!(st.redo_asked, vec!["D1".to_string()]);
}

/// 10. When the human's word ends the absent flag and the open list is not empty, one reminder is due, once for
///     each ending: not when the list is empty, not when the word is not the human's, not when the flag was not
///     set, and not again after it is recorded given.
#[test]
fn property_10_one_reminder_when_the_human_is_back() {
    let (mut with_list, mut without_list) = (0, 0);
    each(|seed, s| {
        let big = 2_000_000 + seed * 10;
        // The list as the human leaves it: close what can be closed, then the flag.
        let st = decide(&s.input());
        let close = human(
            big,
            vec![
                Act::Seen,
                Act::ApproveChanges {
                    items: st
                        .open_changes
                        .iter()
                        .map(|c| (c.id.clone(), c.now.clone()))
                        .collect(),
                },
            ],
        );
        for closed in [false, true] {
            let mut pre = Vec::new();
            if closed {
                pre.push(shown(&st));
                pre.push(close.clone());
            }
            let away = human(big + 1, vec![Act::SetAbsent { on: true }]);
            let back = human(big + 2, vec![Act::SetAbsent { on: false }]);
            let mut ended = pre.clone();
            ended.push(away.clone());
            ended.push(back.clone());
            let st = with(s, ended.clone());
            let listed = !st.open_list.is_empty();
            if listed {
                with_list += 1;
            } else {
                without_list += 1;
            }
            assert_eq!(
                st.reminder,
                if listed {
                    Some(Reminder { turn: big + 2 })
                } else {
                    None
                },
                "seed {seed}"
            );
            // Handed over: it does not come again, nor on a word that sets the flag off while it is off.
            let mut given = ended.clone();
            given.push(Ev::ReminderGiven { turn: big + 2 });
            assert_eq!(with(s, given.clone()).reminder, None, "seed {seed}");
            given.push(human(big + 3, vec![Act::SetAbsent { on: false }]));
            assert_eq!(with(s, given.clone()).reminder, None, "seed {seed}");
            // Another ending is another reminder.
            given.push(human(big + 4, vec![Act::SetAbsent { on: true }]));
            given.push(human(big + 5, vec![Act::SetAbsent { on: false }]));
            let again = with(s, given).reminder;
            assert_eq!(again.is_some(), listed, "seed {seed}");
            // A word that is not the human's ends nothing.
            let mut nothuman = pre;
            nothuman.push(away);
            let before = with(s, nothuman.clone()).reminder;
            nothuman.push(Ev::Word {
                turn: big + 2,
                human: false,
                acts: vec![Act::SetAbsent { on: false }],
            });
            let st = with(s, nothuman);
            assert!(st.absent, "seed {seed}");
            assert_eq!(st.reminder, before, "seed {seed}");
        }
    });
    assert!(with_list >= 1000, "with a list: {with_list}");
    assert!(without_list >= 1000, "without a list: {without_list}");
}

/// 11. A word covers nothing that came after the message it records: not a change shown later, not an entry
///     filed later, not a gate whose page was linked later. The same acts from a message written after all of
///     that do cover them.
#[test]
fn property_11_a_word_covers_only_what_stood_before_the_message() {
    let (mut changes, mut met) = (0, 0);
    each(|seed, s| {
        let big = 3_000_000 + seed * 10;
        let st = decide(&s.input());
        let fresh: Vec<&OpenChange> = st.open_changes.iter().filter(|c| !c.listed).collect();
        let acts = vec![
            Act::ApproveChanges {
                items: fresh
                    .iter()
                    .map(|c| (c.id.clone(), c.now.clone()))
                    .collect(),
            },
            Act::Seen,
            Act::Keep {
                entries: vec!["late".into()],
                named: vec!["late".into()],
            },
        ];
        let later = vec![
            shown(&st),
            Ev::Decision {
                id: "late".into(),
                important: true,
            },
        ];
        let mut early = vec![Ev::Said { turn: big }];
        early.extend(later.clone());
        early.push(human(big, acts.clone()));
        let after = with(s, early);
        assert!(
            after.open_list.contains(&Open::Entry("late".into())),
            "seed {seed}: a later entry was covered"
        );
        for c in &fresh {
            changes += 1;
            assert!(
                after.open_changes.iter().any(|x| x.id == c.id),
                "seed {seed}: the change of {} was approved by older words",
                c.id
            );
        }
        met += 1;
        let mut late = later;
        // The list is shown again with the new entry on it.
        late.push(shown(&with(s, late.clone())));
        late.push(Ev::Said { turn: big });
        late.push(human(big, acts));
        let after = with(s, late);
        assert!(!after.open_list.contains(&Open::Entry("late".into())));
        for c in &fresh {
            assert!(!after.open_changes.iter().any(|x| x.id == c.id));
        }
    });
    assert!(met >= 1000, "the case was met only {met} times");
    assert!(changes >= 20, "a fresh change was met only {changes} times");
}

/// 14. An entry leaves the open list only by a word of the human about what the entry is now: "seen" or
///     Keep after a list or a linked page showed it as it is now, a Keep for one the human's words name and that is
///     younger than its filing, or the approval of a gate whose page was made after it was filed or redone and showed it.
#[test]
fn property_14_an_entry_is_closed_only_as_it_was_shown() {
    let (mut closed, mut open, mut by_seen, mut by_page) = (0, 0, 0, 0);
    let mut verifications = 0;
    each(|seed, s| {
        let st = decide(&s.input());
        let ev = &s.events;
        // Where the entry got the form it has: filed, or recorded redone while a redo was asked.
        let made = |id: &str| {
            (0..ev.len()).rev().find(|k| match &ev[*k] {
                Ev::Decision { id: d, important } => d == id && *important,
                Ev::PolicyEdited { id: d } => d == id,
                Ev::Redone { entry } => {
                    let before = decide(&Input {
                        events: &ev[..*k],
                        ..s.input()
                    });
                    entry == id && before.redo_asked.contains(entry)
                }
                // Given up while it was under way.
                Ev::VerifyAbandoned { n, .. } if abandoned_entry(*n) == id => {
                    let given_up = |to: usize| {
                        let events = &ev[..to];
                        decide(&Input {
                            events,
                            ..s.input()
                        })
                        .abandoned
                        .len()
                    };
                    given_up(*k + 1) > given_up(*k)
                }
                _ => false,
            })
        };
        // The newest opening of a gate before a place, when its page was made after the entry and showed it.
        let page_of = |gate: &str, before: usize, id: &str, made: usize| {
            let at = ev[..before]
                .iter()
                .rposition(|e| matches!(e, Ev::GateOpened { gate: g, .. } if g == gate))?;
            let Ev::GateOpened { shown, .. } = &ev[at] else {
                return None;
            };
            (at > made && shown.iter().any(|x| x == id)).then_some(at)
        };
        for id in ["D0", "D1", "D2", "D9", "Pol", "V-1", "V-2"] {
            let Some(made) = made(id) else { continue };
            let on_list = |o: &Open| matches!(o, Open::Entry(e) | Open::Redo(e) if e == id);
            if st.open_list.iter().any(on_list) {
                open += 1;
                continue;
            }
            closed += 1;
            verifications += usize::from(id.starts_with("V-"));
            let (mut seen, mut page, mut keep) = (false, false, false);
            for (at, turn, acts) in human_words(ev) {
                let spoken = ev[..at]
                    .iter()
                    .position(|e| matches!(e, Ev::Said { turn: t } if *t == turn))
                    .unwrap_or(at);
                let shown = (made..spoken).any(|k| match &ev[k] {
                    Ev::Listed { entries, .. } => entries.iter().any(|e| e == id),
                    Ev::PageLinked { gate } => page_of(gate, k, id, made).is_some(),
                    _ => false,
                });
                let leaves = |a: &Act| matches!(a, Act::LeaveOpen { entries } if entries.iter().any(|e| e == id));
                let left = acts.iter().any(leaves);
                for a in acts {
                    match a {
                        Act::Seen => seen |= shown && !left,
                        Act::Keep { entries, named } => {
                            let mine = |v: &[String]| v.iter().any(|e| e == id);
                            keep |= mine(entries) && (shown || (made < spoken && mine(named)));
                        }
                        Act::ApproveGate { gate, .. } => {
                            page |= !left && at > made && page_of(gate, at, id, made).is_some()
                        }
                        _ => {}
                    }
                }
            }
            assert!(
                seen || page || keep,
                "seed {seed}: {id} was closed by no word about it"
            );
            by_seen += usize::from(seen && !page && !keep);
            by_page += usize::from(page && !seen && !keep);
        }
    });
    assert!(
        closed >= 1000 && open >= 1000 && by_seen >= 100 && by_page >= 100,
        "met {closed} closed, {by_seen} by the list, {by_page} by a page, and {open} open"
    );
    assert!(
        verifications >= 20,
        "met {verifications} closed entries of a verification given up"
    );
}

/// 11, for a gate: words written before the page was linked do not approve it, wherever they are recorded.
#[test]
fn words_older_than_the_page_link_approve_no_gate() {
    let c = content("c0", true);
    let approve = |said_first: bool| {
        let mut events = vec![Ev::GateOpened {
            gate: "g".into(),
            kind: GateKind::Design,
            snapshot: vec![],
            shown: vec![],
        }];
        let link = Ev::PageLinked { gate: "g".into() };
        let said = Ev::Said { turn: 1 };
        events.extend(if said_first {
            [said, link]
        } else {
            [link, said]
        });
        events.push(human(
            1,
            vec![Act::ApproveGate {
                gate: "g".into(),
                except: vec![],
            }],
        ));
        decide(&Input {
            events: &events,
            promises: &[],
            content: &c,
            mode: JudgeMode::Normal,
        })
        .design_approved
    };
    assert!(!approve(true));
    assert!(approve(false));
}

/// A change the human wants taken back stays open and says so, for that pair of texts, until the approved text
/// is back.
#[test]
fn a_redo_of_a_change_stands_until_the_difference_is_gone() {
    let c = content("c0", true);
    let gate = |fp: &str| {
        vec![
            Ev::GateOpened {
                gate: "g".into(),
                kind: GateKind::Design,
                snapshot: vec![("P0".into(), fp.into())],
                shown: vec![],
            },
            Ev::PageLinked { gate: "g".into() },
            human(
                1,
                vec![Act::ApproveGate {
                    gate: "g".into(),
                    except: vec![],
                }],
            ),
            Ev::Verdict {
                id: "P0".into(),
                from: fp.into(),
                to: "b".into(),
                kind: VerdictKind::Change,
                by_judge: true,
            },
            human(
                2,
                vec![Act::RedoChanges {
                    items: vec![("P0".into(), Some("b".into()))],
                }],
            ),
        ]
    };
    let events = gate("a");
    let at = |fp: &str| {
        let promises = [promise("P0", fp)];
        decide(&Input {
            events: &events,
            promises: &promises,
            content: &c,
            mode: JudgeMode::Normal,
        })
    };
    let open = at("b").open_changes;
    assert!(open.len() == 1 && open[0].redo, "{open:?}");
    assert!(at("a").open_changes.is_empty());
    assert_eq!(at("third").needs_verdict, ["P0"]);
}

/// The random cases hold the events that the rules of the flag, of a gate opened again and of the cleanup list are
/// about, often enough for a property to meet them, and the function answers to each.
#[test]
fn the_random_cases_hold_the_flag_a_second_design_gate_and_a_leftover_that_comes_back() {
    let (mut on, mut off, mut again, mut waits, mut back) = (0, 0, 0, 0, 0);
    each(|seed, s| {
        let st = decide(&s.input());
        // The flag as the hook or a word moved it last.
        let last_hook = s
            .events
            .iter()
            .rposition(|e| matches!(e, Ev::Absent { .. }));
        let last_word = human_words(&s.events)
            .iter()
            .filter(|(_, _, acts)| acts.iter().any(|a| matches!(a, Act::SetAbsent { .. })))
            .map(|w| w.0)
            .next_back();
        if let Some(at) = last_hook.filter(|h| last_word.is_none_or(|w| w < *h)) {
            let Ev::Absent { on: set, .. } = &s.events[at] else {
                unreachable!()
            };
            assert_eq!(st.absent, *set, "seed {seed}");
            on += usize::from(*set);
            off += usize::from(!*set);
        }
        // A design gate that is opened again waits again, and the approval that came before still stands.
        let designs = openings(&s.events, GateKind::Design);
        if let [.., (first, _), (second, gate)] = designs[..] {
            again += 1;
            let waiting = !approved_as_opened(&s.events, gate, second);
            if waiting && approved_as_opened(&s.events, gate, first) && st.design_approved {
                waits += 1;
                let info = st.gates.iter().find(|g| g.name == *gate);
                assert!(info.is_some_and(|g| !g.approved), "seed {seed}");
            }
        }
        // A thing that was gone or stayed and is on the disk again is left, so the intent is not finished.
        for (i, e) in s.events.iter().enumerate() {
            let Ev::CleanupAdded { key } = e else {
                continue;
            };
            let ended = |e: &Ev| matches!(e, Ev::CleanupRemoved { key: k } | Ev::CleanupStays { key: k } if k == key);
            if s.events[..i].iter().any(ended) && !s.events[i..].iter().any(ended) {
                back += 1;
                assert!(st.cleanup_left.contains(key) && !st.finished, "seed {seed}");
            }
        }
    });
    assert!(
        on >= 100 && off >= 100 && again >= 100 && waits >= 50 && back >= 100,
        "met {on} on, {off} off, {again} opened again, {waits} waiting, {back} back"
    );
}

/// 12. An approval by id holds only for the pair of texts shown last before the message: an older pair that was
///     shown and is back, and a pair that went off the list and is back, are covered only by words that come
///     after a list showed them again.
#[test]
fn property_12_an_approval_by_id_holds_only_for_the_pair_shown_last() {
    let (mut newer, mut gone) = (0, 0);
    each(|seed, s| {
        let big = 5_000_000 + seed * 10;
        let st = decide(&s.input());
        let Some(c) = st.open_changes.first() else {
            return;
        };
        // Between the two showings stands another text, or the approved one.
        let between = if seed % 2 == 0 {
            newer += 1;
            (c.id.clone(), c.approved.clone(), Some("newer".to_string()))
        } else {
            gone += 1;
            (c.id.clone(), c.approved.clone(), c.approved.clone())
        };
        let yes = |turn: u64| {
            human(
                turn,
                vec![Act::ApproveChanges {
                    items: vec![(c.id.clone(), c.now.clone())],
                }],
            )
        };
        let open = |st: &Standing| st.open_changes.iter().any(|x| x.id == c.id);
        let mut events = vec![
            shown(&st),
            Ev::Listed {
                changes: vec![between],
                entries: vec![],
            },
            Ev::Said { turn: big },
            shown(&st),
            yes(big),
        ];
        assert!(
            open(&with(s, events.clone())),
            "seed {seed}: older words covered {}",
            c.id
        );
        events.extend([Ev::Said { turn: big + 1 }, yes(big + 1)]);
        assert!(
            !open(&with(s, events)),
            "seed {seed}: newer words did not cover {}",
            c.id
        );
    });
    assert!(newer >= 100 && gone >= 100, "met {newer} and {gone} times");
}

/// 13. A change that the same word takes back is not approved by the gate of that word: it stays open and asks to be
///     taken back.
#[test]
fn property_13_a_redo_beside_a_gate_leaves_the_change_out_of_it() {
    let mut met = 0;
    each(|seed, s| {
        let big = 6_000_000 + seed * 10;
        let st = decide(&s.input());
        let Some(c) = st.open_changes.iter().find(|c| c.now.is_some()) else {
            return;
        };
        met += 1;
        let snapshot = s.promises.iter().map(|p| (p.id.clone(), p.fp.clone()));
        let events = vec![
            Ev::GateOpened {
                gate: "both".into(),
                kind: GateKind::Look,
                snapshot: snapshot.collect(),
                shown: vec![],
            },
            Ev::PageLinked {
                gate: "both".into(),
            },
            human(
                big,
                vec![
                    Act::ApproveGate {
                        gate: "both".into(),
                        except: vec![],
                    },
                    Act::RedoChanges {
                        items: vec![(c.id.clone(), c.now.clone())],
                    },
                ],
            ),
        ];
        let after = with(s, events);
        let left = after.open_changes.iter().find(|x| x.id == c.id);
        assert!(left.is_some_and(|x| x.redo), "seed {seed}: {left:?}");
        assert_eq!(
            after.approved.get(&c.id),
            c.approved.as_ref(),
            "seed {seed}"
        );
    });
    assert!(met >= 100, "met {met} times");
}

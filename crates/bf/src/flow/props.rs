//! The eight properties of the deciding function (one plain statement each), as tests over random
//! sequences of events. Each property is one plain function over the data and the answer of the function; none
//! of them calls an internal of `decide`, so each is also the statement to be proved later.
//!
//! The cases come from a seeded generator (`gen::scenario`): most of them tell a coherent story, so the final
//! gate opens often, and a few random damages are done to each, so every rule meets the data broken the way the
//! rule is there for. A failing case prints its seed. Each property also counts how often its "yes" side was
//! met, so no property passes by never meeting its condition.

use super::decide::*;
use super::fingerprint::promise_set_hash;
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

fn human_words(events: &[Ev]) -> Vec<(usize, u64, &Vec<Act>)> {
    events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Ev::Word {
                turn,
                human: true,
                acts,
            } => Some((i, *turn, acts)),
            _ => None,
        })
        .collect()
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

/// 1. The final gate can open only if an approved design gate comes earlier in the events.
#[test]
fn property_1_final_needs_an_approved_design_gate() {
    let mut yes = 0;
    each(|seed, s| {
        if final_yes(s) {
            yes += 1;
            let found = human_words(&s.events).iter().any(|(i, _, acts)| {
                acts.iter().any(|a| match a {
                    Act::ApproveGate { gate, .. } => matches!(
                        opened_before(&s.events, gate, *i),
                        Some((GateKind::Design, _))
                    ),
                    _ => false,
                })
            });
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
///    who is not the identity that asked for it.
#[test]
fn property_2_final_needs_a_good_verification() {
    each(|seed, s| {
        if !final_yes(s) {
            return;
        }
        // The newest record that was started, and is by the holder of the token and not the asker. The
        // token is single use: only the first valid record of each verification counts.
        let mut newest = None;
        let mut used: Vec<u64> = Vec::new();
        for (at, e) in s.events.iter().enumerate() {
            if let Ev::VerifyRecorded {
                n,
                holder,
                holds_token,
                content,
                ..
            } = e
            {
                // The start must come before the record.
                let start = s.events[..at].iter().find_map(|x| match x {
                    Ev::VerifyStarted {
                        n: m,
                        asker,
                        content,
                        ..
                    } if m == n => Some((asker, content)),
                    _ => None,
                });
                if let Some((asker, started)) = start {
                    if *holds_token
                        && holder != asker
                        && content.same_as(started)
                        && !used.contains(n)
                    {
                        used.push(*n);
                        newest = Some(e);
                    }
                }
            }
        }
        let Some(Ev::VerifyRecorded {
            content: recorded,
            set_hash,
            items,
            ..
        }) = newest
        else {
            panic!("seed {seed}: the final gate opens with no verification that counts");
        };
        assert!(
            recorded.same_as(&s.content),
            "seed {seed}: verification of other content"
        );
        assert_eq!(
            *set_hash,
            promise_set_hash(&s.promises),
            "seed {seed}: verification of another promise set"
        );
        assert_eq!(
            items.len(),
            s.promises.len(),
            "seed {seed}: not one item for each promise"
        );
        for p in &s.promises {
            let mine: Vec<_> = items.iter().filter(|i| i.id == p.id).collect();
            assert_eq!(
                mine.len(),
                1,
                "seed {seed}: promise {} has {} items",
                p.id,
                mine.len()
            );
            assert!(
                mine[0].pass && mine[0].receipts_ok,
                "seed {seed}: promise {} did not pass",
                p.id
            );
        }
    });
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
    fn removed_by_word(events: &[Ev], id: &str) -> bool {
        human_words(events)
            .iter()
            .any(|(_, _, acts)| acts.iter().any(|a| matches!(a, Act::ApproveChanges { items } if items.iter().any(|(x, f)| x == id && f.is_none()))))
    }
    each(|seed, s| {
        if !final_yes(s) {
            return;
        }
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
            if !covered_by_words(&s.events, id).is_empty()
                && !s.promises.iter().any(|p| p.id == *id)
            {
                assert!(
                    removed_by_word(&s.events, id),
                    "seed {seed}: promise {id} is missing with no word"
                );
            }
        }
    });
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
///    without the mark "stays".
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
    let (mut done, mut waiting) = (0, 0);
    each(|seed, s| {
        let st = decide(&s.input());
        assert_eq!(st.cleanup_left, left(&s.events), "seed {seed}");
        if st.finished {
            done += 1;
            let final_word = human_words(&s.events).iter().any(|(i, _, acts)| {
                acts.iter().any(|a| matches!(a, Act::ApproveGate { gate, .. } if matches!(opened_before(&s.events, gate, *i), Some((GateKind::Final, _)))))
            });
            assert!(
                final_word,
                "seed {seed}: finished with no approved final gate"
            );
            assert!(
                left(&s.events).is_empty(),
                "seed {seed}: finished with cleanup left"
            );
        }
        if st.final_approved && !st.cleanup_left.is_empty() {
            waiting += 1;
            assert!(!st.finished, "seed {seed}: finished with cleanup left");
        }
    });
    assert!(
        done >= 100 && waiting >= 20,
        "met {done} finished and {waiting} waiting"
    );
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
        match start {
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
    assert!(run(vec![important.clone(), seen(true)])
        .open_list
        .is_empty());
    assert_eq!(run(vec![important.clone(), seen(false)]).open_list.len(), 1);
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

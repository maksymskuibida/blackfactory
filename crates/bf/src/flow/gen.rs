//! A small seeded generator for the tests of this module. No crate: a 64-bit xorshift with a fixed
//! multiplier, so a failing seed can be replayed by number on any machine.

use super::decide::*;
use super::fingerprint::{promise_set_hash, Promise};

/// A seeded source of random numbers.
pub struct Rng(u64);

impl Rng {
    /// A generator for a seed. Seed zero is changed to a fixed odd number, since xorshift never leaves zero.
    pub fn new(seed: u64) -> Rng {
        Rng(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    /// The next 64 random bits.
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `n`, or zero when `n` is zero.
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    /// True about `percent` times in a hundred.
    pub fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    /// One of the items of a non-empty slice.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// The items in a new random order (Fisher and Yates).
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i + 1);
            items.swap(i, j);
        }
    }
}

/// One random case: the events of an intent, the promises and content now, and the judge mode.
#[derive(Clone, Debug)]
pub struct Scenario {
    pub events: Vec<Ev>,
    pub promises: Vec<Promise>,
    pub content: Content,
    pub mode: JudgeMode,
}

impl Scenario {
    pub fn input(&self) -> Input<'_> {
        Input {
            events: &self.events,
            promises: &self.promises,
            content: &self.content,
            mode: self.mode,
        }
    }
}

pub fn promise(id: &str, fp: &str) -> Promise {
    Promise {
        id: id.to_string(),
        fp: fp.to_string(),
        text: format!("text of {id}"),
        file: "records.md".to_string(),
        line: 1,
    }
}

pub fn content(tag: &str, clean: bool) -> Content {
    Content {
        repos: vec![RepoContent {
            repo: "main".to_string(),
            commit: format!("commit-{tag}"),
            files_hash: format!("files-{tag}"),
        }],
        clean,
    }
}

fn word(turn: u64, human: bool, acts: Vec<Act>) -> Ev {
    Ev::Word { turn, human, acts }
}

fn approve_gate(gate: &str, except: Vec<String>) -> Act {
    Act::ApproveGate {
        gate: gate.to_string(),
        except,
    }
}

/// The word for a final gate: mostly a plain yes, else one that leaves a promise out or asks for a redo.
fn final_acts(rng: &mut Rng, gate: &str, now: &[Promise], entries: &[String]) -> Vec<Act> {
    let except = match now.first() {
        Some(p) if rng.chance(8) => vec![p.id.clone()],
        _ => vec![],
    };
    let mut acts = vec![approve_gate(gate, except)];
    if let Some(e) = entries.first().filter(|_| rng.chance(12)) {
        acts.push(Act::Redo {
            entries: vec![e.clone()],
        });
    }
    if let Some(p) = now.first().filter(|_| rng.chance(4)) {
        acts.push(Act::RedoChanges {
            items: vec![(p.id.clone(), Some(p.fp.clone()))],
        });
    }
    acts
}

/// A random case. Most cases tell a coherent story (a design gate, edits, a verification, a final gate) so
/// that the final gate opens often; then a few random damages are done to the story, so every rule is also
/// met with the data broken in the way the rule is there for.
pub fn scenario(rng: &mut Rng) -> Scenario {
    let count = 1 + rng.below(5);
    let base: Vec<(String, String)> = (0..count)
        .map(|i| (format!("P{i}"), format!("a{i}")))
        .collect();
    let mode = if rng.chance(15) {
        JudgeMode::Strict
    } else {
        JudgeMode::Normal
    };
    let mut evs: Vec<Ev> = Vec::new();
    let mut turn = 1u64;
    let mut next_turn = || {
        turn += 1;
        turn
    };
    let mut entries: Vec<String> = Vec::new();
    for d in 0..rng.below(3) {
        let id = format!("D{d}");
        evs.push(Ev::Decision {
            id: id.clone(),
            important: rng.chance(60),
        });
        entries.push(id);
    }
    if rng.chance(25) {
        evs.push(Ev::PolicyEdited {
            id: "Pol".to_string(),
        });
        entries.push("Pol".to_string());
    }
    // The design gate.
    if rng.chance(92) {
        evs.push(Ev::GateOpened {
            gate: "design".to_string(),
            kind: GateKind::Design,
            snapshot: base.clone(),
            shown: entries.clone(),
        });
        if rng.chance(92) {
            evs.push(Ev::PageLinked {
                gate: "design".to_string(),
            });
        }
        let except = if rng.chance(15) {
            vec![base[0].0.clone()]
        } else {
            vec![]
        };
        let mut acts = vec![approve_gate("design", except)];
        if rng.chance(30) {
            acts.push(Act::Seen);
        }
        if rng.chance(20) && !entries.is_empty() {
            let left = entries[..1].to_vec();
            acts.push(Act::LeaveOpen { entries: left });
        }
        if rng.chance(20) {
            acts.push(Act::SetAbsent { on: rng.chance(50) });
        }
        evs.push(word(next_turn(), rng.chance(96), acts));
        // The design gate is opened again, with one text changed, and may be approved again or not.
        if rng.chance(12) {
            let mut snapshot = base.clone();
            if rng.chance(50) {
                snapshot[0].1.push_str("-again");
            }
            evs.push(Ev::GateOpened {
                gate: "design".to_string(),
                kind: GateKind::Design,
                snapshot,
                shown: vec![],
            });
            if rng.chance(80) {
                evs.push(Ev::PageLinked {
                    gate: "design".to_string(),
                });
            }
            if rng.chance(60) {
                evs.push(word(
                    next_turn(),
                    rng.chance(95),
                    vec![approve_gate("design", vec![])],
                ));
            }
        }
    }
    // The prompt hook sets the absent flag, and mostly releases it later.
    if rng.chance(15) {
        evs.push(Ev::Absent {
            on: true,
            turn: next_turn(),
        });
        if rng.chance(70) {
            evs.push(Ev::Absent {
                on: false,
                turn: next_turn(),
            });
        }
    }
    // Keep and redo on one line of the list, a redo that is recorded done later, and the absent flag.
    if !entries.is_empty() && rng.chance(25) {
        let e = entries[rng.below(entries.len())].clone();
        if rng.chance(50) {
            evs.push(word(
                next_turn(),
                rng.chance(95),
                vec![Act::Redo {
                    entries: vec![e.clone()],
                }],
            ));
            if rng.chance(40) {
                evs.push(Ev::Redone { entry: e });
            }
        } else {
            evs.push(word(
                next_turn(),
                rng.chance(95),
                vec![Act::Keep {
                    named: if rng.chance(50) {
                        vec![e.clone()]
                    } else {
                        vec![]
                    },
                    entries: vec![e],
                }],
            ));
        }
    }
    if rng.chance(15) {
        evs.push(word(next_turn(), true, vec![Act::SetAbsent { on: true }]));
        let back = next_turn();
        evs.push(word(
            back,
            rng.chance(90),
            vec![Act::SetAbsent { on: false }],
        ));
        if rng.chance(40) {
            evs.push(Ev::ReminderGiven { turn: back });
        }
    }
    // The judge mode changes on the way, with a human word that allows a looser judge before the strict mode,
    // after it, or not at all.
    if rng.chance(15) {
        if rng.chance(40) {
            evs.push(word(next_turn(), rng.chance(90), vec![Act::LoosenMode]));
        }
        evs.push(Ev::ModeSet {
            to: JudgeMode::Strict,
        });
        if rng.chance(50) {
            evs.push(word(next_turn(), rng.chance(90), vec![Act::LoosenMode]));
        }
        if rng.chance(80) {
            evs.push(Ev::ModeSet {
                to: JudgeMode::Normal,
            });
        }
    }
    // A list shows some of the entries, and the human says it was seen, sometimes with an entry in between.
    if rng.chance(35) {
        if rng.chance(80) {
            evs.push(Ev::Listed {
                changes: vec![],
                entries: entries.clone(),
            });
        }
        if rng.chance(30) {
            evs.push(Ev::Decision {
                id: "D9".to_string(),
                important: true,
            });
            entries.push("D9".to_string());
        }
        evs.push(word(next_turn(), rng.chance(95), vec![Act::Seen]));
    }
    // The promises now: edits, additions and removals after the approval.
    let mut now: Vec<Promise> = Vec::new();
    for (i, (id, a)) in base.iter().enumerate() {
        match rng.below(100) {
            0..=59 => now.push(promise(id, a)),
            60..=71 => {
                let e = format!("e{i}");
                now.push(promise(id, &e));
                evs.push(Ev::Verdict {
                    id: id.clone(),
                    from: a.clone(),
                    to: e,
                    kind: VerdictKind::Fix,
                    by_judge: rng.chance(95),
                });
            }
            72..=81 => {
                let c = format!("c{i}");
                now.push(promise(id, &c));
                evs.push(Ev::Verdict {
                    id: id.clone(),
                    from: a.clone(),
                    to: c.clone(),
                    kind: VerdictKind::Change,
                    by_judge: true,
                });
                // The list that shows the change. The verdict alone shows the human nothing.
                if rng.chance(95) {
                    evs.push(Ev::Listed {
                        changes: vec![(id.clone(), Some(a.clone()), Some(c.clone()))],
                        entries: vec![],
                    });
                }
                // Another text was on the list in between, and this one is back.
                if rng.chance(15) {
                    evs.push(Ev::Listed {
                        changes: vec![(id.clone(), Some(a.clone()), Some(format!("d{i}")))],
                        entries: vec![],
                    });
                }
                if rng.chance(20) {
                    // A verdict for another pair of texts, given later, does not apply to this edit.
                    evs.push(Ev::Verdict {
                        id: id.clone(),
                        from: "old".to_string(),
                        to: c.clone(),
                        kind: VerdictKind::Fix,
                        by_judge: true,
                    });
                }
                if rng.chance(60) {
                    evs.push(word(
                        next_turn(),
                        true,
                        vec![Act::ApproveChanges {
                            items: vec![(id.clone(), Some(c))],
                        }],
                    ));
                }
            }
            82..=89 => now.push(promise(id, &format!("u{i}"))),
            _ => {
                // The list that shows the removal, which a word needs before it can cover it.
                if rng.chance(90) {
                    evs.push(Ev::Listed {
                        changes: vec![(id.clone(), Some(a.clone()), None)],
                        entries: vec![],
                    });
                }
                if rng.chance(50) {
                    evs.push(word(
                        next_turn(),
                        true,
                        vec![Act::ApproveChanges {
                            items: vec![(id.clone(), None)],
                        }],
                    ));
                }
            }
        }
    }
    if rng.chance(20) {
        now.push(promise("N0", "n0"));
        if rng.chance(90) {
            evs.push(Ev::Listed {
                changes: vec![("N0".to_string(), None, Some("n0".to_string()))],
                entries: vec![],
            });
        }
        if rng.chance(50) {
            evs.push(word(
                next_turn(),
                true,
                vec![Act::ApproveChanges {
                    items: vec![("N0".to_string(), Some("n0".to_string()))],
                }],
            ));
        }
    }
    if rng.chance(20) {
        evs.push(Ev::GateOpened {
            gate: "look".to_string(),
            kind: GateKind::Look,
            snapshot: vec![],
            shown: vec![],
        });
        if rng.chance(50) {
            evs.push(Ev::PageLinked {
                gate: "look".to_string(),
            });
            evs.push(word(next_turn(), true, vec![approve_gate("look", vec![])]));
        }
    }
    // The verification.
    let at = content("c0", true);
    // Sometimes the record is of other content than the start (the folder moved on).
    let moved = rng.chance(4);
    // Sometimes a failing record comes first and a second, passing record follows: only the first counts.
    let twice = rng.chance(10);
    // Sometimes a promise was edited after the start, so the verifier was given another text of it.
    let mut given = now.clone();
    if rng.chance(8) {
        if let Some(first) = given.first_mut() {
            first.fp.push_str("-before");
        }
    }
    if rng.chance(90) {
        let first = evs.len();
        evs.push(Ev::VerifyStarted {
            n: 1,
            asker: "builder".to_string(),
            content: at.clone(),
            set_hash: promise_set_hash(&given),
        });
        let items: Vec<VerifyItem> = now
            .iter()
            .enumerate()
            .map(|(k, p)| VerifyItem {
                id: p.id.clone(),
                pass: rng.chance(97) && !(twice && k == 0),
                receipts_ok: rng.chance(97),
            })
            .collect();
        evs.push(Ev::VerifyRecorded {
            n: 1,
            holder: "verifier".to_string(),
            holds_token: rng.chance(97),
            content: if moved {
                content("c1", true)
            } else {
                at.clone()
            },
            set_hash: promise_set_hash(&now),
            items,
        });
        // The token is single use: a second record of the same verification must not count.
        if twice {
            let items: Vec<VerifyItem> = now
                .iter()
                .map(|p| VerifyItem {
                    id: p.id.clone(),
                    pass: true,
                    receipts_ok: true,
                })
                .collect();
            evs.push(Ev::VerifyRecorded {
                n: 1,
                holder: "verifier".to_string(),
                holds_token: true,
                content: at.clone(),
                set_hash: promise_set_hash(&now),
                items,
            });
        }
        // A second verification: recorded after the first, or started before the first was recorded, so that
        // the record of the first is late, or never recorded.
        if rng.chance(25) {
            let start = Ev::VerifyStarted {
                n: 2,
                asker: "builder".to_string(),
                content: at.clone(),
                set_hash: promise_set_hash(&now),
            };
            let pass = rng.chance(60);
            let record = Ev::VerifyRecorded {
                n: 2,
                holder: "verifier-2".to_string(),
                holds_token: true,
                content: at.clone(),
                set_hash: promise_set_hash(&now),
                items: now
                    .iter()
                    .map(|p| VerifyItem {
                        id: p.id.clone(),
                        pass,
                        receipts_ok: true,
                    })
                    .collect(),
            };
            let give_up = Ev::VerifyAbandoned {
                n: 2,
                why: "The machine was needed.".to_string(),
            };
            match rng.below(6) {
                0 => evs.push(start),
                4 => evs.extend([start, give_up]),
                // Given up, and recorded all the same: the record counts no more.
                5 => evs.extend([start, give_up, record]),
                1 => evs.extend([start, record]),
                2 => {
                    evs.insert(first + 1, start);
                    evs.push(record);
                }
                _ => {
                    evs.insert(first + 1, start);
                    evs.insert(first + 2, record);
                }
            }
        }
    }
    // The list is shown after the verifications, with those that were given up, and answered or not.
    if rng.chance(30) {
        let mut listed = entries.clone();
        listed.push("V-2".to_string());
        if rng.chance(80) {
            evs.push(Ev::Listed {
                changes: vec![],
                entries: listed.clone(),
            });
        }
        let act = if rng.chance(50) {
            Act::Seen
        } else {
            Act::Keep {
                entries: listed,
                named: vec![],
            }
        };
        evs.push(word(next_turn(), rng.chance(95), vec![act]));
    }
    // Cleanup.
    for k in 0..rng.below(3) {
        let key = format!("tree{k}");
        evs.push(Ev::CleanupAdded { key: key.clone() });
        match rng.below(3) {
            0 => evs.push(Ev::CleanupRemoved { key: key.clone() }),
            1 => evs.push(Ev::CleanupStays { key: key.clone() }),
            _ => continue,
        }
        // The same thing is on the disk again.
        if rng.chance(20) {
            evs.push(Ev::CleanupAdded { key });
        }
    }
    // What the command reads when the human's word for a final gate is recorded: mostly what the page showed,
    // else other files, other promises, or a checkout that is gone or not clean.
    let there = if moved {
        content("c1", true)
    } else {
        at.clone()
    };
    let read = |rng: &mut Rng, turn: u64, gate: &str| Ev::Reread {
        turn,
        gate: gate.to_string(),
        content: match rng.below(100) {
            0..=5 => Some(content("c9", true)),
            6..=10 => None,
            11..=13 => Some(Content {
                clean: false,
                ..there.clone()
            }),
            _ => Some(there.clone()),
        },
        set_hash: if rng.chance(5) {
            "another-set".to_string()
        } else {
            promise_set_hash(&now)
        },
    };
    // The final gate.
    if rng.chance(70) {
        evs.push(Ev::GateOpened {
            gate: "final".to_string(),
            kind: GateKind::Final,
            snapshot: now.iter().map(|p| (p.id.clone(), p.fp.clone())).collect(),
            shown: entries.clone(),
        });
        if rng.chance(90) {
            evs.push(Ev::PageLinked {
                gate: "final".to_string(),
            });
        }
        // A list shows another text of a promise while the page is out, or says that a difference is gone.
        if let Some(p) = now.first().filter(|_| rng.chance(4)) {
            let text = Some("nobody saw this".to_string());
            evs.push(Ev::Listed {
                changes: vec![(p.id.clone(), text.clone(), text)],
                entries: vec![],
            });
        }
        if let Some(p) = now.first().filter(|_| rng.chance(6)) {
            evs.push(Ev::Listed {
                changes: vec![(p.id.clone(), Some(p.fp.clone()), Some("newer".to_string()))],
                entries: vec![],
            });
        }
        // The human asks for a redo while the page is out, and it is recorded done before the approval.
        if let Some(e) = entries.first().filter(|_| rng.chance(10)) {
            let redo = Act::Redo {
                entries: vec![e.clone()],
            };
            evs.push(word(next_turn(), true, vec![redo]));
            evs.push(Ev::Redone { entry: e.clone() });
        }
        if rng.chance(70) {
            let turn = next_turn();
            if rng.chance(97) {
                evs.push(read(rng, turn, "final"));
            }
            let human = rng.chance(95);
            evs.push(word(turn, human, final_acts(rng, "final", &now, &entries)));
        }
        // The final gate is opened again, under its own name or another, and waits for the human again.
        if rng.chance(20) {
            let name = if rng.chance(50) { "final" } else { "final-2" };
            evs.push(Ev::GateOpened {
                gate: name.to_string(),
                kind: GateKind::Final,
                snapshot: now.iter().map(|p| (p.id.clone(), p.fp.clone())).collect(),
                shown: entries.clone(),
            });
            if rng.chance(80) {
                evs.push(Ev::PageLinked {
                    gate: name.to_string(),
                });
            }
            if rng.chance(50) {
                let turn = next_turn();
                evs.push(read(rng, turn, name));
                let human = rng.chance(95);
                evs.push(word(turn, human, final_acts(rng, name, &now, &entries)));
            }
        }
    }
    // Where the human wrote each message: mostly right before the word that records it, sometimes well before,
    // so that what came in between is not covered. A word with no such line is as old as its own line.
    let mut i = 0;
    while i < evs.len() {
        if let Ev::Word { turn, .. } = &evs[i] {
            if rng.chance(60) {
                let said = Ev::Said { turn: *turn };
                let back = if rng.chance(8) { rng.below(4) } else { 0 };
                evs.insert(i.saturating_sub(back), said);
                i += 1;
            }
        }
        i += 1;
    }
    // A verification that is given up when it is recorded already, or was never started.
    if rng.chance(6) {
        evs.push(Ev::VerifyAbandoned {
            n: 1 + rng.below(3) as u64,
            why: "Too late.".to_string(),
        });
    }
    // Damage.
    let mut content_now = if moved { content("c1", true) } else { at };
    for _ in 0..rng.below(4) {
        if evs.is_empty() {
            break;
        }
        let i = rng.below(evs.len());
        match rng.below(12) {
            0 => {
                evs.remove(i);
            }
            1 => {
                if let Ev::Word { human, .. } = &mut evs[i] {
                    *human = !*human;
                }
            }
            2 => {
                let j = (i + 1).min(evs.len() - 1);
                evs.swap(i, j);
            }
            3 => {
                if let Ev::Word { turn, .. } = &evs[i] {
                    let turn = *turn;
                    evs.insert(
                        i + 1,
                        word(turn, true, vec![Act::Seen, approve_gate("final", vec![])]),
                    );
                }
            }
            4 => {
                if !now.is_empty() {
                    let k = rng.below(now.len());
                    now[k].fp = format!("z{}", rng.below(3));
                }
            }
            5 => content_now = content(&format!("x{}", rng.below(2)), true),
            6 => content_now.clean = !content_now.clean,
            7 => {
                if let Ev::VerifyRecorded { items, .. } = &mut evs[i] {
                    match rng.below(3) {
                        0 => items.push(VerifyItem {
                            id: "extra".to_string(),
                            pass: true,
                            receipts_ok: true,
                        }),
                        1 => {
                            items.pop();
                        }
                        _ => {
                            if let Some(first) = items.first_mut() {
                                first.pass = false;
                            }
                        }
                    }
                }
            }
            8 => {
                if let Ev::VerifyRecorded { holds_token, .. } = &mut evs[i] {
                    *holds_token = false;
                }
            }
            9 => {
                if let Ev::VerifyRecorded { holder, .. } = &mut evs[i] {
                    *holder = "builder".to_string();
                }
            }
            10 => {
                if let Ev::VerifyRecorded { set_hash, .. } = &mut evs[i] {
                    set_hash.push('x');
                }
            }
            _ => {
                if let Ev::Verdict { kind, .. } = &mut evs[i] {
                    *kind = if *kind == VerdictKind::Fix {
                        VerdictKind::Change
                    } else {
                        VerdictKind::Fix
                    };
                }
            }
        }
    }
    Scenario {
        events: evs,
        promises: now,
        content: content_now,
        mode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_numbers() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        for _ in 0..100 {
            assert_eq!(a.next(), b.next());
        }
    }

    #[test]
    fn another_seed_gives_other_numbers() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(8);
        assert_ne!(a.next(), b.next());
    }

    #[test]
    fn zero_seed_still_moves() {
        let mut a = Rng::new(0);
        assert_ne!(a.next(), a.next());
    }

    #[test]
    fn shuffle_keeps_the_items() {
        let mut r = Rng::new(3);
        let mut v: Vec<u32> = (0..20).collect();
        r.shuffle(&mut v);
        v.sort();
        assert_eq!(v, (0..20).collect::<Vec<u32>>());
    }
}

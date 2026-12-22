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
        if rng.chance(20) {
            acts.push(Act::SetAbsent { on: rng.chance(50) });
        }
        evs.push(word(next_turn(), rng.chance(96), acts));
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
                vec![Act::Keep { entries: vec![e] }],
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
    if rng.chance(90) {
        evs.push(Ev::VerifyStarted {
            n: 1,
            asker: "builder".to_string(),
            content: at.clone(),
            set_hash: promise_set_hash(&now),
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
    }
    // Cleanup.
    for k in 0..rng.below(3) {
        let key = format!("tree{k}");
        evs.push(Ev::CleanupAdded { key: key.clone() });
        match rng.below(3) {
            0 => evs.push(Ev::CleanupRemoved { key }),
            1 => evs.push(Ev::CleanupStays { key }),
            _ => {}
        }
    }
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
        if rng.chance(70) {
            evs.push(word(
                next_turn(),
                rng.chance(95),
                vec![approve_gate("final", vec![])],
            ));
        }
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

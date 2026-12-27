//! Property 9 of the deciding function: a word never covers what came from another machine after the two logs
//! parted, and a joined log passes nothing that no machine alone would. The cases are the random events of
//! `gen::scenario`, cut at a random place: what stands before is common, the rest was written here, and the events of
//! another random case, written elsewhere, are put in between.

use super::decide::*;
use super::fingerprint::promise_set_hash;
use super::gen::{content, promise, scenario, Rng, Scenario};
use crate::events::event_hash;
use crate::flowcmd::events;
use crate::flowcmd::snapshot::Snap;
use crate::remote::join::{bad_seal, join, Pair};
use serde_json::json;
use std::collections::BTreeMap;

const CASES: u64 = 12_000;

/// Two logs that parted, and the one a sync makes of them.
struct Joined {
    base: Vec<Ev>,
    theirs: Vec<Ev>,
    ours: Vec<Ev>,
    /// Where the events written here begin in `all`.
    from: usize,
    all: Vec<Ev>,
    case: Scenario,
}

/// The events written here as a sync leaves them: the messages have other numbers than those written elsewhere, and an
/// id or a verification that both sides counted has the next free number.
fn renumbered(ours: &[Ev], base: &[Ev], theirs: &[Ev]) -> Vec<Ev> {
    let filed = |events: &[Ev]| -> Vec<String> {
        let id = |e: &Ev| match e {
            Ev::Decision { id, .. } | Ev::PolicyEdited { id } => Some(id.clone()),
            _ => None,
        };
        events.iter().filter_map(id).collect()
    };
    let started = |events: &[Ev]| -> Vec<u64> {
        let n = |e: &Ev| match e {
            Ev::VerifyStarted { n, .. } => Some(*n),
            _ => None,
        };
        events.iter().filter_map(n).collect()
    };
    let (known, there) = (filed(base), filed(theirs));
    let new: Vec<String> = filed(ours)
        .into_iter()
        .filter(|id| !known.contains(id) && there.contains(id))
        .collect();
    let id = |id: &String| match new.contains(id) {
        true => format!("{id}-here"),
        false => id.clone(),
    };
    let (began, began_there) = (started(base), started(theirs));
    let again: Vec<u64> = started(ours)
        .into_iter()
        .filter(|n| !began.contains(n) && began_there.contains(n))
        .collect();
    let number = |n: u64| if again.contains(&n) { n + 100 } else { n };
    let said: Vec<u64> = base
        .iter()
        .filter_map(|e| match e {
            Ev::Said { turn } | Ev::Word { turn, .. } => Some(*turn),
            _ => None,
        })
        .collect();
    let turn = |t: u64| if said.contains(&t) { t } else { t + 1_000 };
    let mut out = ours.to_vec();
    for e in &mut out {
        match e {
            Ev::Decision { id: i, .. } | Ev::PolicyEdited { id: i } | Ev::Redone { entry: i } => {
                *i = id(i)
            }
            Ev::GateOpened { shown, .. } | Ev::Listed { entries: shown, .. } => {
                shown.iter_mut().for_each(|i| *i = id(i))
            }
            Ev::VerifyStarted { n, .. }
            | Ev::VerifyRecorded { n, .. }
            | Ev::VerifyAbandoned { n, .. } => *n = number(*n),
            Ev::Said { turn: t }
            | Ev::Absent { turn: t, .. }
            | Ev::ReminderGiven { turn: t }
            | Ev::Reread { turn: t, .. } => *t = turn(*t),
            Ev::Word { turn: t, acts, .. } => {
                *t = turn(*t);
                for a in acts {
                    if let Act::Keep { entries, .. }
                    | Act::Redo { entries }
                    | Act::LeaveOpen { entries } = a
                    {
                        entries.iter_mut().for_each(|i| *i = id(i));
                    }
                    if let Act::Keep { named, .. } = a {
                        named.iter_mut().for_each(|i| *i = id(i));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn joined(seed: u64) -> Joined {
    let (base, theirs, ours, here) = parted(seed);
    let ours = renumbered(&ours, &base, &theirs);
    Joined::of(&base, &theirs, &ours, &here)
}

/// The events that both sides begin with, those written elsewhere and those written here, as each side numbered them.
fn parted(seed: u64) -> (Vec<Ev>, Vec<Ev>, Vec<Ev>, Scenario) {
    let mut rng = Rng::new(seed);
    let here = scenario(&mut rng);
    let there = scenario(&mut rng);
    let cut = rng.below(here.events.len() + 1);
    // Mostly a few events of the other machine, taken from any place of its story.
    let from = rng.below(there.events.len() + 1);
    let to = from + rng.below((there.events.len() - from).min(6) + 1);
    let mut theirs = there.events[from..to].to_vec();
    // A message of the other machine has its own number.
    for e in &mut theirs {
        match e {
            Ev::Said { turn }
            | Ev::Absent { turn, .. }
            | Ev::ReminderGiven { turn }
            | Ev::Reread { turn, .. }
            | Ev::Word { turn, .. } => *turn += 500,
            _ => {}
        }
    }
    let (base, ours) = here.events.split_at(cut);
    (base.to_vec(), theirs, ours.to_vec(), here.clone())
}

impl Joined {
    fn of(base: &[Ev], theirs: &[Ev], ours: &[Ev], case: &Scenario) -> Joined {
        let hides = match theirs.is_empty() {
            true => vec![],
            false => vec![(1, 1)],
        };
        let mut all = base.to_vec();
        all.push(Ev::Part {
            part: 1,
            hides: vec![],
        });
        all.extend(theirs.iter().cloned());
        all.push(Ev::Part { part: 2, hides });
        let from = all.len();
        all.extend(ours.iter().cloned());
        Joined {
            base: base.to_vec(),
            theirs: theirs.to_vec(),
            ours: ours.to_vec(),
            from,
            all,
            case: case.clone(),
        }
    }

    fn standing(&self, events: &[Ev]) -> Standing {
        decide(&Input {
            events,
            ..self.case.input()
        })
    }

    /// The same after a second join: the lines of a third machine come before those of the other one, which did not know
    /// them either.
    fn twice(&self, third: &[Ev]) -> Joined {
        let mut all = self.base.clone();
        let part = |part, hides| Ev::Part { part, hides };
        all.push(part(1, vec![]));
        all.extend(third.iter().cloned());
        all.push(part(2, vec![(1, 1)]));
        all.extend(self.theirs.iter().cloned());
        all.push(part(3, vec![(1, 2)]));
        let from = all.len();
        all.extend(self.ours.iter().cloned());
        Joined {
            base: self.base.clone(),
            theirs: [third, &self.theirs].concat(),
            ours: self.ours.clone(),
            from,
            all,
            case: self.case.clone(),
        }
    }

    /// Whether an event of the other machine is one of these.
    fn there(&self, of: impl Fn(&Ev) -> bool) -> bool {
        self.theirs.iter().any(of)
    }
}

/// The event that filed an entry last, by its place. A line that says it is redone files it again only when a redo of
/// it was asked, and one that gives a verification up files it only when that has an effect.
fn filed_last(j: &Joined, events: &[Ev], entry: &str) -> Option<usize> {
    let asked = |at: usize| {
        let before = j.standing(&events[..at]);
        before.redo_asked.iter().any(|e| e == entry)
    };
    (0..events.len()).rev().find(|at| match &events[*at] {
        Ev::Decision { id, .. } | Ev::PolicyEdited { id } => id == entry,
        Ev::Redone { entry: id } => id == entry && asked(*at),
        Ev::VerifyAbandoned { n, .. } => {
            let given_up = |to: usize| j.standing(&events[..to]).abandoned.len();
            abandoned_entry(*n) == entry && given_up(*at + 1) > given_up(*at)
        }
        _ => false,
    })
}

/// Whether an event puts this text of a promise in front of the human.
fn shows(e: &Ev, id: &str, fp: Option<&String>) -> bool {
    match e {
        Ev::GateOpened { snapshot, .. } => snapshot.iter().any(|(i, f)| i == id && Some(f) == fp),
        Ev::Listed { changes, .. } => changes
            .iter()
            .any(|(i, _, to)| i == id && to.as_ref() == fp),
        _ => false,
    }
}

fn sets_absent(e: &Ev) -> bool {
    match e {
        Ev::Absent { .. } => true,
        Ev::Word {
            human: true, acts, ..
        } => acts.iter().any(|a| matches!(a, Act::SetAbsent { .. })),
        _ => false,
    }
}

fn is_verification(e: &Ev) -> bool {
    matches!(
        e,
        Ev::VerifyStarted { .. } | Ev::VerifyRecorded { .. } | Ev::VerifyAbandoned { .. }
    )
}

/// 9. A word never covers what came from another machine after the two logs parted: no text, no entry and no gate
///    that first appears there. It does not loosen the judge or move the absent flag when that was set there, and it
///    does not finish an intent when anything stands there. A verification written here does not pass when one was
///    started, recorded or given up there.
fn check_moved_words(seed: u64, j: &Joined, met: &mut BTreeMap<&'static str, usize>) {
    let mut count = |what: &'static str, n: usize| *met.entry(what).or_default() += n;
    let elsewhere = j.base.len() + 1..j.from - 1;
    for (i, e) in j.all.iter().enumerate().skip(j.from) {
        let Ev::Word { human: true, .. } = e else {
            if matches!(e, Ev::Absent { .. }) && j.there(sets_absent) {
                let (was, is) = (j.standing(&j.all[..i]), j.standing(&j.all[..=i]));
                assert_eq!(was.absent, is.absent, "seed {seed}: the flag moved");
                count("flag", 1);
            }
            if matches!(e, Ev::ModeSet { .. }) && j.there(|e| matches!(e, Ev::ModeSet { .. })) {
                let (was, is) = (j.standing(&j.all[..i]), j.standing(&j.all[..=i]));
                let looser = was.mode == JudgeMode::Strict && is.mode == JudgeMode::Normal;
                assert!(!looser, "seed {seed}: the judge got looser");
                count("mode", 1);
            }
            continue;
        };
        let (was, is) = (j.standing(&j.all[..i]), j.standing(&j.all[..=i]));
        // The texts it covers were shown by something the human knew.
        let known = |id: &str, fp: Option<&String>| {
            let (before, after) = (&j.all[..j.base.len()], &j.all[j.from..i]);
            before.iter().chain(after).any(|e| shows(e, id, fp))
        };
        for id in was.approved.keys().chain(is.approved.keys()) {
            let (a, b) = (was.approved.get(id), is.approved.get(id));
            if a != b {
                count("text", 1);
                assert!(
                    known(id, b),
                    "seed {seed}: {id} was covered at a text from elsewhere"
                );
            }
        }
        // The entries it closes were filed last where the human could see them.
        for o in &was.open_list {
            let Open::Entry(id) = o else { continue };
            if !is.open_list.contains(o) && !is.redo_asked.contains(id) {
                count("entry", 1);
                let at = filed_last(j, &j.all[..i], id);
                assert!(
                    !at.is_some_and(|at| elsewhere.contains(&at)),
                    "seed {seed}: {id} came from elsewhere and was closed"
                );
            }
        }
        // The gates it approves were opened last and linked where the human could see it.
        for g in is.gates.iter().filter(|g| g.approved) {
            if was.gates.iter().any(|w| w.name == g.name && w.approved) {
                continue;
            }
            count("gate", 1);
            let opened = j.all[..i]
                .iter()
                .rposition(|e| matches!(e, Ev::GateOpened { gate, .. } if *gate == g.name))
                .unwrap();
            let known_link = |(at, e): (usize, &Ev)| {
                matches!(e, Ev::PageLinked { gate } if *gate == g.name) && !elsewhere.contains(&at)
            };
            let linked = j.all[..i].iter().enumerate().skip(opened).any(known_link);
            assert!(
                !elsewhere.contains(&opened) && linked,
                "seed {seed}: the gate {} was opened elsewhere",
                g.name
            );
            if g.kind == GateKind::Final {
                count("final", 1);
                assert!(
                    j.theirs.is_empty(),
                    "seed {seed}: a final gate approved unseen"
                );
            }
        }
        if is.loosen_allowed && !was.loosen_allowed {
            count("loosen", 1);
            assert!(!j.there(|e| matches!(e, Ev::ModeSet { .. })), "seed {seed}");
        }
        if is.absent != was.absent {
            count("absent", 1);
            assert!(
                !j.there(sets_absent),
                "seed {seed}: the word moved the flag"
            );
        }
    }
}

/// 9, for a log as a whole.
fn check_9(seed: u64, j: &Joined, met: &mut BTreeMap<&'static str, usize>) {
    check_moved_words(seed, j, met);
    let mut count = |what: &'static str, n: usize| *met.entry(what).or_default() += n;
    // What the joined log passes, one side passes alone.
    let st = j.standing(&j.all);
    let there: Vec<Ev> = j.base.iter().chain(&j.theirs).cloned().collect();
    let here: Vec<Ev> = j.base.iter().chain(&j.ours).cloned().collect();
    let (there, here) = (j.standing(&there), j.standing(&here));
    let passes = |s: &Standing| {
        let v = s.verification.as_ref().filter(|_| s.under_way.is_none());
        v.filter(|v| v.current && v.passing).map(|v| v.n)
    };
    if let Some(n) = passes(&st) {
        count("verification", 1);
        let alone =
            passes(&there) == Some(n) || (passes(&here) == Some(n) && !j.there(is_verification));
        assert!(alone, "seed {seed}: V-{n} passes only in the joined log");
    }
    if st.final_approved {
        count("approved", 1);
        assert!(there.final_approved || here.final_approved, "seed {seed}");
    }
    if j.there(is_verification) && j.ours.iter().any(is_verification) {
        count("two verifications", 1);
    }
    count(
        "joined",
        usize::from(!j.theirs.is_empty() && !j.ours.is_empty()),
    );
}

/// 9, over the random cases.
#[test]
fn property_9() {
    let mut met = BTreeMap::new();
    for seed in 1..=CASES {
        check_9(seed, &joined(seed), &mut met);
    }
    for (what, least) in [
        ("joined", 5000),
        ("text", 1000),
        ("entry", 200),
        ("gate", 200),
        ("final", 20),
        ("loosen", 20),
        ("absent", 100),
        ("flag", 5),
        ("mode", 5),
        ("verification", 500),
        ("approved", 100),
        ("two verifications", 200),
    ] {
        let n = met.get(what).copied().unwrap_or(0);
        assert!(n >= least, "{what}: met only {n} times");
    }
}

/// 9, after a second join.
#[test]
fn property_9_holds_after_a_second_join() {
    let mut met = BTreeMap::new();
    for seed in 1..=CASES / 2 {
        let j = joined(seed);
        // A third machine's events, with numbers that nobody else uses.
        let mut third = joined(seed + 1_000_000).theirs;
        for e in &mut third {
            match e {
                Ev::Said { turn }
                | Ev::Absent { turn, .. }
                | Ev::ReminderGiven { turn }
                | Ev::Reread { turn, .. }
                | Ev::Word { turn, .. } => *turn += 5_000,
                Ev::VerifyStarted { n, .. }
                | Ev::VerifyRecorded { n, .. }
                | Ev::VerifyAbandoned { n, .. } => *n += 200,
                _ => {}
            }
        }
        check_moved_words(seed, &j.twice(&third), &mut met);
    }
    assert!(met.get("text").is_some_and(|n| *n > 500), "{met:?}");
}

/// What a moved word covered before the sync it still covers, when nothing of the other machine speaks of it. A word that
/// is recorded after the join, on a message from before it, covers as much.
#[test]
fn a_moved_word_still_covers_what_it_knew() {
    let mut covered = 0;
    for seed in 1..=CASES / 4 {
        let j = joined(seed);
        let far = vec![
            Ev::Decision {
                id: "elsewhere".into(),
                important: true,
            },
            Ev::CleanupAdded {
                key: "elsewhere".into(),
            },
        ];
        let mut whole = Joined::of(&j.base, &far, &j.ours, &j.case);
        let here: Vec<Ev> = j.base.iter().chain(&j.ours).cloned().collect();
        let alone = j.standing(&here);
        let check = |st: &Standing| {
            assert_eq!(st.approved, alone.approved, "seed {seed}");
            assert_eq!(st.design_approved, alone.design_approved, "seed {seed}");
            let open: Vec<&Open> = st
                .open_list
                .iter()
                .filter(|o| **o != Open::Entry("elsewhere".into()))
                .collect();
            assert_eq!(
                open,
                alone.open_list.iter().collect::<Vec<_>>(),
                "seed {seed}"
            );
            assert!(st.open_list.contains(&Open::Entry("elsewhere".into())));
        };
        check(&whole.standing(&whole.all));
        covered += alone.approved.len();
        // The last word is recorded only after the sync.
        if let Some(Ev::Word { turn, .. }) = whole.all.last() {
            let known = whole
                .ours
                .iter()
                .any(|e| matches!(e, Ev::Said { turn: t } if t == turn));
            if known {
                let word = whole.all.pop().unwrap();
                whole.all.extend([
                    Ev::Part {
                        part: 3,
                        hides: vec![],
                    },
                    word,
                ]);
                check(&whole.standing(&whole.all));
            }
        }
    }
    assert!(covered > 1000);
}

/// 9, over every joined log of a small world: each start, up to two events of the other machine out of these, and up
/// to two written here. `BF_BOUND_EXTRA=1` checks one more written here.
#[test]
fn property_9_holds_for_every_short_joined_log() {
    let case = Scenario {
        events: vec![],
        promises: vec![promise("N", "a")],
        content: content("c0", true),
        mode: JudgeMode::Strict,
    };
    let set = promise_set_hash(&case.promises);
    let open = |kind| Ev::GateOpened {
        gate: match kind {
            GateKind::Final => "final".into(),
            _ => "design".into(),
        },
        kind,
        snapshot: vec![("N".into(), "a".into())],
        shown: vec!["D".into()],
    };
    let link = |gate: &str| Ev::PageLinked { gate: gate.into() };
    let word = |turn, act| Ev::Word {
        turn,
        human: true,
        acts: vec![act],
    };
    let approve = |gate: &str| Act::ApproveGate {
        gate: gate.into(),
        except: vec![],
    };
    let start = |n| Ev::VerifyStarted {
        n,
        asker: "asker".into(),
        content: content("c0", true),
        set_hash: set.clone(),
    };
    let record = |n, pass| Ev::VerifyRecorded {
        n,
        holder: "verifier".into(),
        holds_token: true,
        content: content("c0", true),
        set_hash: set.clone(),
        items: vec![VerifyItem {
            id: "N".into(),
            pass,
            receipts_ok: true,
        }],
    };
    let reread = |turn| Ev::Reread {
        turn,
        gate: "final".into(),
        content: Some(content("c0", true)),
        set_hash: set.clone(),
    };
    let give_up = |n| Ev::VerifyAbandoned {
        n,
        why: "why".into(),
    };
    let filed = || Ev::Decision {
        id: "D".into(),
        important: true,
    };
    let mode = |to| Ev::ModeSet { to };
    let design = vec![
        filed(),
        open(GateKind::Design),
        link("design"),
        word(1, approve("design")),
        // An entry that a list showed and no word closed.
        Ev::Decision {
            id: "E".into(),
            important: true,
        },
        Ev::Listed {
            changes: vec![],
            entries: vec!["E".into()],
        },
        start(1),
    ];
    let tested = vec![record(1, true), open(GateKind::Final), link("final")];
    let bases = [vec![], design.clone(), [design, tested].concat()];
    let theirs = [
        filed(),
        Ev::Decision {
            id: "E".into(),
            important: true,
        },
        open(GateKind::Design),
        link("design"),
        open(GateKind::Final),
        link("final"),
        record(1, false),
        record(1, true),
        start(2),
        give_up(1),
        mode(JudgeMode::Strict),
        word(20, Act::SetAbsent { on: true }),
    ];
    let ours = [
        Ev::Said { turn: 30 },
        word(30, approve("design")),
        word(31, Act::Seen),
        reread(32),
        word(32, approve("final")),
        word(33, Act::LoosenMode),
        mode(JudgeMode::Normal),
        word(34, Act::SetAbsent { on: true }),
        open(GateKind::Final),
        link("design"),
        link("final"),
        start(3),
        record(1, true),
        record(3, true),
        give_up(1),
    ];
    let up_to = |of: &[Ev], n: usize| -> Vec<Vec<Ev>> {
        let mut all: Vec<Vec<Ev>> = vec![vec![]];
        let mut last = all.clone();
        for _ in 0..n {
            let one_more = |l: &Vec<Ev>| -> Vec<Vec<Ev>> {
                let with = |e: &Ev| [l.clone(), vec![e.clone()]].concat();
                of.iter().map(with).collect()
            };
            last = last.iter().flat_map(one_more).collect();
            all.extend(last.iter().cloned());
        }
        all
    };
    let most = 2 + usize::from(std::env::var_os("BF_BOUND_EXTRA").is_some());
    let (theirs, ours) = (up_to(&theirs, 2), up_to(&ours, most));
    let mut met = BTreeMap::new();
    let mut n = 0;
    for base in &bases {
        for there in &theirs {
            for here in &ours {
                n += 1;
                check_9(n, &Joined::of(base, there, here, &case), &mut met);
            }
        }
    }
    for what in [
        "entry",
        "gate",
        "loosen",
        "absent",
        "mode",
        "verification",
        "approved",
    ] {
        let n = met.get(what).copied().unwrap_or(0);
        assert!(n > 0, "{what} was never met");
    }
}

fn of(events: &[Ev]) -> Standing {
    decide(&Input {
        events,
        promises: &[],
        content: &content("c0", true),
        mode: JudgeMode::Normal,
    })
}

fn moved() -> [Ev; 2] {
    let part = |part, hides| Ev::Part { part, hides };
    [part(1, vec![]), part(2, vec![(1, 1)])]
}

/// Without a moved line, the parts change nothing.
#[test]
fn parts_that_hide_nothing_change_nothing() {
    for seed in 1..=1500 {
        let mut rng = Rng::new(seed);
        let s = scenario(&mut rng);
        let mut events = s.events.clone();
        for part in 1..4 {
            let at = rng.below(events.len() + 1);
            events.insert(
                at,
                Ev::Part {
                    part,
                    hides: vec![],
                },
            );
        }
        let input = Input {
            events: &events,
            ..s.input()
        };
        assert_eq!(decide(&input), decide(&s.input()), "seed {seed}");
    }
}

/// The same verification recorded on both sides: with one result it counts, with two it counts as not recorded, and
/// it can be given up.
#[test]
fn a_verification_with_two_results_counts_as_not_recorded() {
    let at = content("c0", true);
    let record = |pass: bool| Ev::VerifyRecorded {
        n: 1,
        holder: "v".into(),
        holds_token: true,
        content: at.clone(),
        set_hash: String::new(),
        items: vec![VerifyItem {
            id: "N-1".into(),
            pass,
            receipts_ok: true,
        }],
    };
    let start = Ev::VerifyStarted {
        n: 1,
        asker: "a".into(),
        content: at.clone(),
        set_hash: String::new(),
    };
    let [elsewhere, here] = moved();
    let both = |there: bool, ours: bool| {
        let events = [
            start.clone(),
            elsewhere.clone(),
            record(there),
            here.clone(),
            record(ours),
        ];
        events.to_vec()
    };
    let same = of(&both(true, true));
    assert_eq!((same.under_way, same.joined_away), (None, vec![]));
    for (a, b) in [(true, false), (false, true)] {
        let mut events = both(a, b);
        let st = of(&events);
        assert_eq!((st.under_way, st.joined_away), (Some(1), vec![1]));
        assert!(st.verification.is_none());
        events.push(Ev::VerifyAbandoned {
            n: 1,
            why: "Two results.".into(),
        });
        let st = of(&events);
        assert!(st.under_way.is_none() && st.joined_away.is_empty());
    }
}

/// A redo that the human asked elsewhere is not settled by what was redone here before, and an entry of the cleanup
/// list that was added elsewhere under the same key stays.
#[test]
fn what_was_asked_elsewhere_is_not_done_by_a_moved_line() {
    let [elsewhere, here] = moved();
    let redo = |turn| Ev::Word {
        turn,
        human: true,
        acts: vec![Act::Redo {
            entries: vec!["D-1".into()],
        }],
    };
    let filed = Ev::Decision {
        id: "D-1".into(),
        important: true,
    };
    let done = Ev::Redone {
        entry: "D-1".into(),
    };
    let key = || "tree".to_string();
    let events = [
        filed,
        redo(1),
        elsewhere,
        redo(2),
        Ev::CleanupAdded { key: key() },
        here,
        done,
        Ev::CleanupRemoved { key: key() },
    ];
    let st = of(&events);
    assert_eq!(st.redo_asked, ["D-1"]);
    assert_eq!(st.cleanup_left, ["tree"]);
}

/// A verification of before the logs parted is given up here without knowing what the other machine did. Giving it
/// up twice says no more than once, so the one before it does not come to count.
#[test]
fn giving_up_a_common_verification_twice_brings_no_earlier_one_back() {
    let [elsewhere, here] = moved();
    let start = |n| Ev::VerifyStarted {
        n,
        asker: "a".into(),
        content: content("c0", true),
        set_hash: String::new(),
    };
    let give_up = |n| Ev::VerifyAbandoned {
        n,
        why: "No time.".into(),
    };
    let st = of(&[
        start(1),
        start(2),
        elsewhere.clone(),
        start(3),
        here.clone(),
        give_up(2),
        give_up(2),
    ]);
    assert!(st.abandoned.is_empty());
    assert_eq!(st.joined_away, [2]);
    // One that was started here was never known there, so it can be given up.
    let st = of(&[elsewhere, start(1), here, start(2), give_up(2)]);
    assert_eq!(st.abandoned.len(), 1);
}

// ---- the same through the lines of two logs ----

const KEY: &str = "a key for these tests";

/// One log of random events, written line by line as the engine writes them.
#[derive(Clone, Default)]
struct Lines {
    all: Vec<serde_json::Value>,
    /// The number of the line that holds each message.
    turns: BTreeMap<u64, u64>,
}

impl Lines {
    fn push(&mut self, by: &str, kind: &str, payload: serde_json::Value) -> u64 {
        let seq = self.all.len() as u64 + 1;
        let prev = self.all.last().map_or("", |l| l["h"].as_str().unwrap());
        let mut line = payload.as_object().unwrap().clone();
        for (k, v) in [
            ("seq", json!(seq)),
            ("at", json!("2026-01-01T00:00:00Z")),
            ("by", json!(by)),
            ("kind", json!(kind)),
            ("prev", json!(prev)),
        ] {
            line.insert(k.into(), v);
        }
        line.insert("h".into(), json!(event_hash(KEY, prev, &line)));
        self.all.push(line.into());
        seq
    }

    /// The line of a message. One that no event tells of was said right before the line that names it.
    fn turn(&mut self, by: &str, turn: u64) -> u64 {
        if let Some(seq) = self.turns.get(&turn) {
            return *seq;
        }
        let seq = self.push(by, "human.turn", json!({"text": "words"}));
        self.turns.insert(turn, seq);
        seq
    }

    fn write(&mut self, by: &str, events: &[Ev]) {
        let ids = |all: &[String]| -> Vec<String> { all.iter().map(|i| counted(i)).collect() };
        // What was read for the word that follows it.
        let mut read = None;
        for e in events {
            match e {
                Ev::Said { turn } => {
                    self.turn(by, *turn);
                }
                Ev::GateOpened {
                    gate,
                    kind,
                    snapshot,
                    shown,
                } => {
                    let snaps: Vec<Snap> = snapshot
                        .iter()
                        .map(|(id, fp)| Snap {
                            id: id.clone(),
                            fp: fp.clone(),
                            text: String::new(),
                        })
                        .collect();
                    let line = events::gate_opened(gate, *kind, &snaps, &ids(shown), &[], "");
                    self.push(by, events::GATE_OPENED, line);
                }
                Ev::PageLinked { gate } => {
                    let line = json!({"name": events::page_name(gate), "url": "a link"});
                    self.push(by, events::PAGE_PUBLISHED, line);
                }
                Ev::Listed { changes, entries } => {
                    let line = events::list_shown(changes, &ids(entries), &[]);
                    self.push(by, events::LIST_SHOWN, line);
                }
                Ev::Redone { entry } => {
                    self.push(
                        by,
                        events::ENTRY_REDONE,
                        events::entry_redone(&counted(entry)),
                    );
                }
                Ev::ReminderGiven { turn } => {
                    let turn = self.turn(by, *turn);
                    self.push(by, events::REMINDER_GIVEN, events::reminder_given(turn));
                }
                Ev::Absent { on, turn } => {
                    let turn = self.turn(by, *turn);
                    self.push(by, "absent.set", json!({"turn": turn, "moves": on}));
                }
                Ev::ModeSet { to } => {
                    self.push(by, events::MODE_SET, events::mode_set(*to));
                }
                Ev::Reread {
                    turn,
                    content,
                    set_hash,
                    ..
                } => {
                    let content = content.as_ref().map(|c| {
                        let mut line = events::content_json(c);
                        line["clean"] = json!(c.clean);
                        line
                    });
                    read = Some((*turn, json!({"content": content, "set_hash": set_hash})));
                }
                Ev::Word { turn, human, acts } => {
                    let acts: Vec<Act> = acts.iter().map(with_counted).collect();
                    let seq = self.turn(by, *turn);
                    let mut line = events::word_recorded(seq, "words", 0, &acts);
                    line["counts"] = json!(human);
                    if let Some((_, again)) = read.take().filter(|(of, _)| of == turn) {
                        line["final"] = again;
                    }
                    self.push(by, events::WORD_RECORDED, line);
                }
                Ev::Verdict {
                    id,
                    from,
                    to,
                    kind,
                    by_judge,
                } => {
                    let line =
                        events::verdict_given(id, from, to, *kind, "judge", *by_judge, "why");
                    self.push(by, events::VERDICT_GIVEN, line);
                }
                Ev::Decision { id, important } => {
                    let line =
                        events::decision_added(&counted(id), *important, "what", "why", "", "", by);
                    self.push(by, events::DECISION_ADDED, line);
                }
                Ev::PolicyEdited { id } => {
                    self.push(by, events::POLICY_NOTICED, json!({"id": counted(id)}));
                }
                Ev::CleanupAdded { key } => {
                    self.push(by, events::CLEANUP_ADDED, json!({"key": key}));
                }
                Ev::CleanupRemoved { key } => {
                    self.push(by, events::CLEANUP_REMOVED, json!({"key": key}));
                }
                Ev::CleanupStays { key } => {
                    self.push(by, events::CLEANUP_STAYS, json!({"key": key}));
                }
                Ev::VerifyStarted {
                    n,
                    asker,
                    content,
                    set_hash,
                } => {
                    let line = events::verify_started(*n, asker, content, set_hash);
                    self.push(by, events::VERIFY_STARTED, line);
                }
                Ev::VerifyRecorded {
                    n,
                    holder,
                    holds_token,
                    content,
                    set_hash,
                    items,
                } => {
                    let line =
                        events::verify_recorded(*n, holder, *holds_token, content, set_hash, items);
                    self.push(by, events::VERIFY_RECORDED, line);
                }
                Ev::VerifyAbandoned { n, why } => {
                    self.push(by, events::VERIFY_ABANDONED, json!({"n": n, "why": why}));
                }
                Ev::Settled { .. } => unreachable!("the random events settle no entry"),
                Ev::Part { .. } => unreachable!("a machine writes no part"),
            }
        }
    }

    fn text(&self) -> String {
        self.all.iter().map(|l| format!("{l}\n")).collect()
    }
}

/// An id of the random events as the engine counts them.
fn counted(id: &str) -> String {
    match id.strip_prefix('D').and_then(|n| n.parse::<u64>().ok()) {
        Some(n) => format!("D-{}", n + 1),
        None if id == "Pol" => "P-1".to_string(),
        None => id.to_string(),
    }
}

fn with_counted(a: &Act) -> Act {
    let ids = |all: &[String]| all.iter().map(|i| counted(i)).collect();
    match a {
        Act::Keep { entries, named } => Act::Keep {
            entries: ids(entries),
            named: ids(named),
        },
        Act::Redo { entries } => Act::Redo {
            entries: ids(entries),
        },
        other => other.clone(),
    }
}

/// The events that the lines of a log give. Whose words count and what moves the absent flag stands in the lines here.
fn events_of(lines: &[serde_json::Value]) -> Vec<Ev> {
    let seq = |l: &serde_json::Value| l["seq"].as_u64().unwrap();
    let human = lines
        .iter()
        .filter(|l| l["counts"] == true)
        .map(seq)
        .collect();
    let moves = lines
        .iter()
        .filter_map(|l| Some((seq(l), l["moves"].as_bool()?)))
        .collect();
    events::decode_with(lines, &human, &moves).events
}

/// The joined log of two sides that both wrote lines, as the sync writes it and the engine reads it.
fn through_lines(
    base: &[Ev],
    theirs: &[Ev],
    ours: &[Ev],
    case: &Scenario,
) -> Option<(Joined, Vec<Ev>)> {
    let mut both = Lines::default();
    both.write("both", base);
    let (mut there, mut here) = (both.clone(), both.clone());
    there.write("there", theirs);
    here.write("here", ours);
    if there.all.len() == both.all.len() || here.all.len() == both.all.len() {
        return None;
    }
    let pair = Pair {
        name: "log".into(),
        sealed_as: None,
        there: Some(there.text()),
        here: Some(here.text()),
        replaced: None,
    };
    let logs = join(KEY, &[pair])
        .unwrap()
        .unwrap_or_else(|_| panic!("the join stopped"));
    let lines: Vec<serde_json::Value> = logs[0]
        .text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let raw: Vec<&str> = logs[0].text.lines().collect();
    assert_eq!(bad_seal(KEY, None, &raw, 0), None);
    let mut all = events_of(&lines);
    // The last part is for what a caller adds.
    all.pop();
    let parts: Vec<usize> = (0..all.len())
        .filter(|i| matches!(all[*i], Ev::Part { .. }))
        .collect();
    let [first, second] = parts[..] else {
        panic!("{} parts", parts.len());
    };
    let joined = Joined {
        base: all[..first].to_vec(),
        theirs: all[first + 1..second].to_vec(),
        ours: all[second + 1..].to_vec(),
        from: second + 1,
        all,
        case: case.clone(),
    };
    Some((joined, events_of(&here.all)))
}

/// The random cases again, each written as lines, joined and read.
#[test]
fn what_a_join_of_lines_gives_covers_nothing_from_elsewhere() {
    let mut met = BTreeMap::new();
    for seed in 1..=CASES / 3 {
        let (base, theirs, ours, case) = parted(seed);
        if let Some((j, _)) = through_lines(&base, &theirs, &ours, &case) {
            check_9(seed, &j, &mut met);
        }
    }
    for (what, least) in [("joined", 1500), ("text", 300), ("entry", 50), ("gate", 50)] {
        let n = met.get(what).copied().unwrap_or(0);
        assert!(n >= least, "{what}: met only {n} times of {met:?}");
    }
}

/// A line of the other machine that nothing here speaks of takes nothing from what the words here covered.
#[test]
fn what_a_join_of_lines_gives_still_covers_what_was_known() {
    let far = [Ev::Decision {
        id: "D70".into(),
        important: true,
    }];
    let mut covered = 0;
    for seed in 1..=CASES / 6 {
        let (base, _, ours, case) = parted(seed);
        let Some((j, here)) = through_lines(&base, &far, &ours, &case) else {
            continue;
        };
        let (alone, st) = (j.standing(&here), j.standing(&j.all));
        assert_eq!(st.approved, alone.approved, "seed {seed}");
        assert_eq!(st.design_approved, alone.design_approved, "seed {seed}");
        covered += alone.approved.len();
    }
    assert!(covered > 500, "{covered}");
}

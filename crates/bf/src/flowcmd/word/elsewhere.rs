//! A yes that names another open intent. A session works on one intent, and the human can have the other one in mind: "Yes,
//! the shop page looks good, approved." says nothing sure of the gate of `blog`.

use super::asked::{Asked, Message};
use super::by_gate::words_of;
use crate::decisions::names::{says_to_use, Instruction};
use crate::decisions::{first_hit, holds_name, holds_space, names_intent, Naming};
use crate::flow::decide::{Act, GateKind};
use crate::flowcmd::clauses::{phrases, split_at};
use crate::flowcmd::events::gate_kind_name;
use crate::flowcmd::gather::{gather_any, Want};
use crate::refusal::{from_key, R};
use crate::standing::own;
use crate::standing::waiting::{waiting, Wait};
use crate::state::fold::Turn;
use crate::statecache::Cx;
use crate::strings::t;

/// What of an intent waits for a yes of the human.
#[derive(Default)]
struct Waits {
    gates: Vec<(String, GateKind)>,
    changes: Vec<String>,
    /// The approved designs whose build waits for the human's word.
    builds: Vec<String>,
    /// Its log or its records do not read, so nothing says that nothing waits.
    is_unread: bool,
}

impl Waits {
    fn of(cx: &Cx, space: &str, intent: &str) -> Waits {
        let read = || -> R<Waits> {
            let mut other = cx.of_intent(space, intent)?;
            // Nothing of a run of the old flow waits here.
            if !crate::store::shape::writable(other.project()) {
                return Ok(Waits::default());
            }
            let mut g = gather_any(&mut other, Want::default())?;
            let now = own::standing(&mut other, &mut g)?;
            let builds = now.builds_waiting().into_iter().map(String::from);
            let mut out = Waits {
                builds: builds.collect(),
                ..Waits::default()
            };
            for one in waiting(&now, Vec::new()) {
                match one {
                    Wait::Gate(name) => {
                        let of = now.gates.iter().find(|g| g.name == name);
                        out.gates.extend(of.map(|g| (name, g.kind)));
                    }
                    Wait::Change(id) => out.changes.push(id),
                    _ => {}
                }
            }
            Ok(out)
        };
        read().unwrap_or(Waits {
            is_unread: true,
            ..Waits::default()
        })
    }

    fn is_nothing(&self) -> bool {
        self.gates.is_empty()
            && self.changes.is_empty()
            && self.builds.is_empty()
            && !self.is_unread
    }

    /// The first of it, as a choice in a question box.
    fn choice(&self, intent: &str) -> String {
        match self.gates.first() {
            Some((gate, _)) => gate_of(gate, intent),
            None if !self.changes.is_empty() => changes_of(&self.changes, intent),
            None if !self.builds.is_empty() => gate_of(&self.builds[0], intent),
            None => t("flowcmd.word.elsewhere.work", &[("intent", intent)]),
        }
    }
}

/// An intent with its space, where another one has its name.
fn in_space(intent: &str, space: &str) -> String {
    let of = [("intent", intent), ("space", space)];
    t("flowcmd.word.elsewhere.in_space", &of)
}

fn gate_of(gate: &str, intent: &str) -> String {
    let of = [("gate", gate), ("intent", intent)];
    t("flowcmd.word.elsewhere.gate", &of)
}

fn changes_of(ids: &[String], intent: &str) -> String {
    let of = [("ids", ids.join(", ")), ("intent", intent.to_string())];
    let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
    t("flowcmd.word.elsewhere.changes", &of)
}

/// What the command approves, as a choice in a question box. None when it approves no gate and no change.
fn approved(acts: &[Act], intent: &str) -> Option<String> {
    acts.iter().find_map(|a| match a {
        Act::ApproveGate { gate, .. } | Act::Build { gate } => Some(gate_of(gate, intent)),
        Act::ApproveChanges { items } => {
            let ids: Vec<String> = items.iter().map(|(id, _)| id.clone()).collect();
            Some(changes_of(&ids, intent))
        }
        _ => None,
    })
}

/// How a text names the intent in hand. A gate can have its name: "the gate plan of plan".
fn names_own(text: &str, own: &str, known: &[&str]) -> Naming {
    let known: Vec<&str> = known.iter().filter(|w| **w != own).copied().collect();
    names_intent(text, own, &known)
}

/// The gates that the acts approve or turn down, with the words that mean them: their names and their kinds.
struct Gates {
    names: Vec<String>,
    kinds: Vec<GateKind>,
}

impl Gates {
    fn of(asked: &Asked, acts: &[Act]) -> Gates {
        let of = |a: &Act| match a {
            Act::ApproveGate { gate, .. } | Act::TurnDown { gate, .. } | Act::Build { gate } => {
                Some(gate.clone())
            }
            _ => None,
        };
        let names: Vec<String> = acts.iter().filter_map(of).collect();
        let opened = asked.before.gates.iter();
        let opened = opened.filter(|g| names.contains(&g.name));
        let kinds = opened.map(|g| g.kind).collect();
        Gates { names, kinds }
    }

    fn known(&self) -> Vec<&str> {
        let kinds = self.kinds.iter().map(|k| gate_kind_name(*k));
        self.names.iter().map(String::as_str).chain(kinds).collect()
    }
}

/// The other intents that are not archived, by space and name.
fn others(cx: &mut Cx) -> R<Vec<(String, String)>> {
    let own = (
        cx.project().space().to_string(),
        cx.project().intent().to_string(),
    );
    let all = cx.registry()?.intents.iter();
    let open = all.filter(|(at, info)| !info.archived && **at != own);
    Ok(open.map(|(at, _)| at.clone()).collect())
}

/// Another intent that a message names, where the answer to this one is in doubt: how it is named, its name, and what waits
/// there. One that is named for sure counts whatever waits there, unless this one is named for sure too.
fn named_other(cx: &mut Cx, known: &[&str], m: &Message) -> R<Option<(Naming, String, Waits)>> {
    let own = cx.project().intent().to_string();
    let open: Vec<_> = others(cx)?.into_iter().filter(|o| o.1 != own).collect();
    // An answer in a question box speaks for itself. Only one that names no intent is read with its question.
    let of = |text: &str| -> Vec<(Naming, &(String, String))> {
        let named = open.iter().map(|o| (names_intent(text, &o.1, known), o));
        named.filter(|(how, _)| *how != Naming::No).collect()
    };
    let is_own = |text: &str| names_own(text, &own, known);
    let mut text = m.text.as_str();
    if m.picked && of(text).is_empty() && is_own(text) == Naming::No {
        text = &m.about;
    }
    let mut named = of(text);
    named.sort_by_key(|(how, _)| std::cmp::Reverse(*how));
    let is_own = is_own(text) == Naming::Clearly;
    for (how, (space, name)) in named {
        // "Approve blog. The shop page comes later."
        if is_own && how == Naming::Maybe {
            continue;
        }
        let waits = Waits::of(cx, space, name);
        if waits.is_nothing() && (is_own || how == Naming::Maybe) {
            continue;
        }
        return Ok(Some((how, name.clone(), waits)));
    }
    Ok(None)
}

/// Refuse a yes that names another open intent, unless it names this one. The way on is a question box with both, so that the
/// human types no name.
pub(super) fn refuse_named(cx: &mut Cx, asked: &Asked, m: &Message) -> R<()> {
    let own = cx.project().intent().to_string();
    // The sentence of a button names its intent itself, and is held against the page that is open.
    let Some(here) = approved(&asked.acts, &own).filter(|_| !m.is_press) else {
        return Ok(());
    };
    let gates = Gates::of(asked, &asked.acts);
    let Some((how, other, waits)) = named_other(cx, &gates.known(), m)? else {
        return Ok(());
    };
    let there = waits.choice(&other);
    let of = [
        ("here", here.as_str()),
        ("there", &there),
        ("other", &other),
        ("intent", &own),
    ];
    Err(match how {
        Naming::Clearly => from_key("flowcmd.word.names_other_intent", &of),
        _ => from_key("flowcmd.word.maybe_other_intent", &of),
    })
}

/// The same for a no to the gate, before it is recorded: "No, the look of shop is not approved." is none to the page of `blog`.
pub(super) fn refuse_no_of_another(cx: &mut Cx, asked: &Asked, gate: &str, m: &Message) -> R<()> {
    let own = cx.project().intent().to_string();
    let Some((other, waits)) = no_of_another(cx, asked, gate, m)? else {
        return Ok(());
    };
    let of = [
        ("here", gate_of(gate, &own)),
        ("there", waits.choice(&other)),
        ("other", other),
        ("intent", own),
    ];
    let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
    Err(from_key("flowcmd.word.no_names_other_intent", &of))
}

fn no_of_another(
    cx: &mut Cx,
    asked: &Asked,
    gate: &str,
    m: &Message,
) -> R<Option<(String, Waits)>> {
    let act = Act::ApproveGate {
        gate: gate.to_string(),
        except: Vec::new(),
    };
    let gates = Gates::of(asked, &[act]);
    let found = named_other(cx, &gates.known(), m)?;
    Ok(found.map(|(_, other, waits)| (other, waits)))
}

/// Whether a no that a newer message holds may be meant for another intent, so that it is not recorded for the page here.
pub(super) fn may_be_of_another(cx: &mut Cx, asked: &Asked, gate: &str, no: &Turn) -> bool {
    let m = Message::of_turn(no);
    no_of_another(cx, asked, gate, &m).map_or(true, |found| found.is_some())
}

/// Refuse a message that tied its session, and so was written before the tie, unless it approves the gates of the command for
/// sure: a sentence that says nothing but the yes names the gate, or names the intent while no other gate waits there, and the
/// message names no other intent. "Go on with shop. Yes, I approve the plan." does, "Yes, work on shop." does not.
pub(super) fn refuse_carried(cx: &mut Cx, asked: &Asked, acts: &[Act], m: &Message) -> R<()> {
    if !m.carried || m.is_press {
        return Ok(());
    }
    let own = cx.project().intent().to_string();
    let gates = Gates::of(asked, acts);
    let known = gates.known();
    let is_of_other = |(_, name): &(String, String)| {
        *name != own && names_intent(&m.text, name, &known) != Naming::No
    };
    let others = others(cx)?;
    // An intent of the same name in another space is another one, unless the message names the space.
    let has_twin = others.iter().any(|(_, name)| *name == own);
    let is_unclear = has_twin && !holds_space(&m.text, cx.project().space());
    let names_another = is_unclear || others.iter().any(is_of_other);
    let waiting = asked.waiting();
    let is_approved = |a: &Act| match a {
        Act::ApproveGate { gate, except } if except.is_empty() => {
            let is_only = waiting.iter().all(|other| other == gate);
            let yes = plain_yes(&m.text, gate, &own, &known);
            yes.gate || (yes.intent && is_only)
        }
        // "Go on with shop and build it."
        Act::Build { gate } => {
            holds_name(&m.text, gate) || names_own(&m.text, &own, &known) != Naming::No
        }
        _ => false,
    };
    match !names_another && acts.iter().all(is_approved) {
        true => Ok(()),
        false => Err(from_key(
            "decisions.turn.before_the_tie",
            &[("intent", &own)],
        )),
    }
}

/// What a plain yes names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Yes {
    gate: bool,
    intent: bool,
}

/// What the sentences of a text name that are nothing but a yes. Each part of one is made of the words of such a yes and the
/// names of the gate and the intent, or says to work on the intent. A part that begins with "is" asks, also without its sign.
fn plain_yes(text: &str, gate: &str, own: &str, known: &[&str]) -> Yes {
    let of = |key: &str| phrases(&format!("flowcmd.word.carried.{key}"));
    let (words, marks, asks) = (of("words"), of("marks"), of("asks"));
    let beside_gate = of("marks_beside_gate");
    let names = known.iter().chain([&own]).map(|n| n.to_lowercase());
    let names: Vec<String> = names.collect();
    let bare = |w: &String| w.strip_suffix("'s").unwrap_or(w).to_string();
    let has = |part: &str, name: &str| {
        let name = name.to_lowercase();
        words_of(part).iter().any(|w| bare(w) == name)
    };
    let is_tie = |part: &str| says_to_use(part, own, Instruction::Use);
    let is_plain = |part: &str| {
        let said = words_of(part);
        let is_known = |w: &String| words.contains(&bare(w)) || names.contains(&bare(w));
        let is_asked = said.first().is_some_and(|w| asks.contains(w));
        is_tie(part) || (!is_asked && said.iter().all(is_known))
    };
    let mut found = Yes::default();
    for (at, sentence) in split_at(text, ".!?") {
        let parts: Vec<&str> = split_at(sentence, ",;:").iter().map(|(_, p)| *p).collect();
        let is_asked = text[at + sentence.len()..].starts_with('?');
        if is_asked || !parts.iter().all(|part| is_plain(part)) {
            continue;
        }
        for part in parts.into_iter().filter(|part| !is_tie(part)) {
            let approves = first_hit(part, &marks).is_some();
            let names_gate = has(part, gate);
            let is_yes = approves || (names_gate && first_hit(part, &beside_gate).is_some());
            found.gate |= is_yes && names_gate;
            found.intent |= is_yes && has(part, own);
        }
    }
    found
}

/// Whether a message that tied its session says itself which intent its yes is for: it says to work on it, or the sentence of
/// the yes names it. "It is broken in search. Yes, I approve the plan." does not say it of an intent `search`.
fn carried_names_own(m: &Message, own: &str, gates: &Gates) -> bool {
    let known = gates.known();
    let names_it = |gate: &String| plain_yes(&m.text, gate, own, &known).intent;
    says_to_use(&m.text, own, Instruction::Use) || gates.names.iter().all(names_it)
}

/// Whether one sentence of what a yes is about names the intent for sure and every gate. A pick is about its question too.
fn names_all(m: &Message, own: &str, gates: &Gates) -> bool {
    let known: Vec<&str> = gates.names.iter().map(String::as_str).collect();
    let does = |text: &str| {
        names_own(text, own, &known) == Naming::Clearly
            && gates.names.iter().all(|g| holds_name(text, g))
    };
    match m.picked {
        true => does(&m.about),
        false => split_at(&m.text, ".!?").iter().any(|(_, s)| does(s)),
    }
}

/// Refuse a yes in a session whose intent was read from words that do not name it, while the same step waits in another intent
/// too, unless the yes names this intent and the gate. The human can have the other one in mind.
pub(super) fn refuse_unnamed_after_a_guess(cx: &mut Cx, asked: &Asked, m: &Message) -> R<()> {
    let own = cx.project().intent().to_string();
    let acts = &asked.acts;
    let Some(here) = approved(acts, &own).filter(|_| m.by_meaning && !m.is_press) else {
        return Ok(());
    };
    let gates = Gates::of(asked, acts);
    let is_named = match m.carried {
        true => carried_names_own(m, &own, &gates),
        false => names_all(m, &own, &gates),
    };
    let own_space = cx.project().space().to_string();
    let names_space = holds_space(&m.about, &own_space);
    let builds = acts.iter().any(|a| matches!(a, Act::Build { .. }));
    let has_changes = acts.iter().any(|a| matches!(a, Act::ApproveChanges { .. }));
    for (space, name) in &others(cx)? {
        // One of the same name in another space is told apart by the space alone.
        let is_twin = *name == own;
        if is_named && (!is_twin || names_space) {
            continue;
        }
        let waits = Waits::of(cx, space, name);
        let name = &match is_twin {
            true => in_space(name, space),
            false => name.clone(),
        };
        let is_same = |gate: &String, kind: &GateKind| {
            gates.kinds.contains(kind) || gates.names.contains(gate)
        };
        let mut same = waits.gates.iter().filter(|_| !builds);
        let same = same.find(|(gate, kind)| is_same(gate, kind));
        let there = match same {
            None if builds && !waits.builds.is_empty() => gate_of(&waits.builds[0], name),
            Some((gate, _)) => gate_of(gate, name),
            None if has_changes && !waits.changes.is_empty() => changes_of(&waits.changes, name),
            None if waits.is_unread => t("flowcmd.word.elsewhere.unread", &[("intent", name)]),
            None => continue,
        };
        let here = match is_twin {
            true => approved(acts, &in_space(&own, &own_space)).unwrap_or_default(),
            false => here.clone(),
        };
        let of = [("here", here.as_str()), ("there", &there), ("intent", &own)];
        return Err(from_key("flowcmd.word.after_a_guess", &of));
    }
    Ok(())
}

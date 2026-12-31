//! When the build of an approved design starts: "Approved, build later", and later "Build it now."
//!
//! The yes is a full one, and a mark beside it says that the build waits. The engine stops no build. It keeps the mark, says so
//! in `bf next` and `bf status`, and takes it off only on words of the human.

use super::asked::{Asked, Message};
use super::press::{known_press, press_in};
use super::WordIn;
use crate::decisions::{first_hit, without};
use crate::flow::decide::{decide, Act, GateKind, Standing};
use crate::flowcmd::clauses::phrases;
use crate::flowcmd::gather::{gather_any, Want};
use crate::refusal::{from_key, Fail, R};
use crate::state::flow::acts_in;
use crate::state::fold::Turn;
use crate::state::said_when::is_newer_no;
use crate::statecache::Cx;
use crate::strings::t;
use crate::words::build_later::{split, without_the_pick, Split};
use crate::words::done::{is_approval, is_approval_with_wait};

/// Read a command on a design that is approved already: a yes to it, by the button Approve, says to build when its build waits,
/// and words that let the build wait put the mark on it. Refuse options that do not go together.
pub(super) fn sort(cx: &mut Cx, w: &mut WordIn) -> R<()> {
    if w.build.is_some() && (w.gate.is_some() || w.build_later) {
        return Err(from_key("flowcmd.word.build.with_gate", &[]));
    }
    let no_design = || Err(from_key("flowcmd.word.build_later.no_design", &[]));
    let Some((gate, except)) = &w.gate else {
        return if w.build_later { no_design() } else { Ok(()) };
    };
    let lets_wait =
        w.build_later || is_approval_with_wait(&w.quote) || split(&w.quote, &[]).is_some();
    if !(lets_wait || is_approval(&w.quote)) {
        return Ok(());
    }
    let st = decide(&gather_any(cx, Want::default())?.input());
    let Some(info) = st.gates.iter().find(|g| &g.name == gate) else {
        return Ok(());
    };
    if info.kind != GateKind::Design {
        return if w.build_later { no_design() } else { Ok(()) };
    }
    if info.approved && except.is_empty() && info.build_waits != lets_wait {
        let gate = w.gate.take().map(|(gate, _)| gate);
        match lets_wait {
            true => w.hold = gate,
            false => w.build = gate,
        }
    }
    Ok(())
}

/// The acts of the two options. Only a build that waits can be started.
pub(super) fn acts(w: &WordIn, st: &Standing) -> R<Vec<Act>> {
    let hold = w
        .hold
        .iter()
        .map(|gate| Act::BuildWaits { gate: gate.clone() });
    let mut acts: Vec<Act> = hold.collect();
    if let Some(gate) = &w.build {
        if !st.builds_waiting().contains(&gate.as_str()) {
            return Err(from_key(
                "flowcmd.word.build.not_waiting",
                &[("name", gate)],
            ));
        }
        acts.push(Act::Build { gate: gate.clone() });
    }
    Ok(acts)
}

/// The mark beside the approval of a message that lets the build wait.
pub(super) fn waits(acts: &[Act], m: &Message) -> Option<Act> {
    let gate = acts.iter().find_map(|a| match a {
        Act::ApproveGate { gate, .. } => Some(gate.clone()),
        _ => None,
    });
    gate.filter(|_| m.lets_wait)
        .map(|gate| Act::BuildWaits { gate })
}

/// Refuse words to build that are older than the ones that let the build wait.
pub(super) fn refuse_older(acts: &[Act], then: &Standing) -> R<()> {
    let still = then.builds_waiting();
    let older = acts.iter().find_map(|a| match a {
        Act::Build { gate } if still.contains(&gate.as_str()) => Some(gate),
        _ => None,
    });
    match older {
        Some(gate) => Err(from_key("flowcmd.word.build.older", &[("name", gate)])),
        None => Ok(()),
    }
}

/// The way on when it is not clear whether the human holds back the yes or only the build: a question with three answers.
pub(super) fn say_three(no: &mut Fail, gate: &str, message: &str) {
    let speaks_of_time = first_hit(message, &phrases("flowcmd.word.held_back.design_words"));
    if let (Fail::Refused(r), Some(_)) = (no, speaks_of_time) {
        r.do_this
            .push(t("flowcmd.word.held_back.design", &[("name", gate)]));
    }
}

impl Asked {
    pub(super) fn is_design(&self, gate: &str) -> bool {
        let mut gates = self.before.gates.iter();
        gates.any(|g| g.name == gate && g.kind == GateKind::Design)
    }

    /// The message without the words that say when to build, which are no word against a yes. What they say is kept beside it.
    pub(super) fn without_build(&self, w: &WordIn, mut m: Message, intent: &str) -> Message {
        if w.build.is_some() && !m.is_press {
            let plain = phrases("flowcmd.word.build.no_waiting");
            if first_hit(&m.text, &plain).is_some() {
                m.text = without(&m.text, &plain);
            }
        }
        let gate = self.acts.iter().find_map(|a| match a {
            Act::ApproveGate { gate, .. } | Act::TurnDown { gate, .. } => Some(gate),
            _ => None,
        });
        let Some(gate) = gate.filter(|gate| self.is_design(gate)) else {
            return m;
        };
        if m.by_done && !m.is_press {
            return m;
        }
        m.lets_wait = w.build_later;
        if m.is_press {
            m.lets_wait |= press_in(&m, &self.lines).is_some_and(|press| press.lets_wait);
            return m;
        }
        let said = match m.picked {
            true => without_the_pick(&m.text),
            false => m.text.as_str(),
        };
        if let Some(Split { rest, is_yes }) = split(said, &[gate, intent]) {
            if !is_yes {
                m.is_unclear = true;
                return m;
            }
            m.lets_wait = true;
            m.about = match m.picked {
                true => [m.question.as_str(), &rest].join("\n"),
                false => rest.clone(),
            };
            m.text = rest;
        }
        m
    }

    /// Refuse words on the start of a build that are not the human's last word on it: older ones than those that decided it, and to
    /// build, words that put it off.
    pub(super) fn refuse_not_the_last_word(&self, cx: &mut Cx, w: &WordIn, m: &Message) -> R<()> {
        let Some(gate) = w.build.as_ref().or(w.hold.as_ref()) else {
            return Ok(());
        };
        let name = [("name", gate.as_str())];
        if w.build.is_some() && !m.is_press && split(&m.text, &[]).is_some() {
            return Err(from_key("flowcmd.word.build.put_off", &name));
        }
        let is_on_it = |a: &Act| match a {
            Act::ApproveGate { gate: of, .. }
            | Act::BuildWaits { gate: of }
            | Act::Build { gate: of } => of == gate,
            _ => false,
        };
        let st = cx.state()?;
        let last = self.lines.iter().rev().find(|l| {
            let seq = l["seq"].as_u64();
            seq.is_some_and(|seq| st.human_words.contains(&seq)) && acts_in(l).iter().any(is_on_it)
        });
        let turn = |seq: u64| st.turns.iter().find(|x| x.seq == seq);
        let last = last.and_then(|l| turn(l["turn"].as_u64()?));
        match (last, turn(m.turn)) {
            (Some(last), Some(now)) if !is_newer_no(now, last) => {
                Err(from_key("flowcmd.word.build.older", &name))
            }
            _ => Ok(()),
        }
    }

    /// Whether a newer message of the human lets the build wait, which nobody recorded yet: "Approved.", then "But build later."
    pub(super) fn newer_lets_wait(&self, cx: &mut Cx, gate: &str, yes: u64) -> R<bool> {
        let turns = &cx.state()?.turns;
        let Some(yes) = turns
            .iter()
            .find(|x| x.seq == yes)
            .filter(|_| self.is_design(gate))
        else {
            return Ok(false);
        };
        let lets_wait = |x: &&Turn| match known_press(x, &self.lines) {
            Some(press) => press.lets_wait && press.is_open && press.gate == gate,
            None => !x.by_done() && !x.picked && split(&x.text, &[]).is_some(),
        };
        let is_newer = |x: &&Turn| {
            let is_of_session = x.session == yes.session || x.is_from_page() || yes.is_from_page();
            !x.used && !x.unsealed && is_of_session && is_newer_no(x, yes)
        };
        let mut newer = turns.iter().filter(is_newer);
        Ok(newer.any(|x| lets_wait(&x)))
    }

    /// Whether a newer message says nothing but that the build of this design is to wait. Beside any other words it can be about
    /// those, as in "Keep D-1, but do not build yet", so then it is read as any message.
    pub(super) fn is_only_of_the_build(&self, gate: &str, x: &Turn) -> bool {
        let is_read = !x.by_done() && !x.is_press() && self.is_design(gate);
        let rest = split(&x.text, &[]).filter(|_| is_read);
        rest.is_some_and(|x| !x.rest.contains(char::is_alphanumeric))
    }
}

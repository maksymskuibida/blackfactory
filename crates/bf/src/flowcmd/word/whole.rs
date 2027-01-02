//! The check of the whole message that a word rests on, whatever part of it the command quotes.

use super::acts::left_out_of;
use super::asked::Asked;
use super::elsewhere;
use super::names::{ids_ever, Names};
use super::press::{self, press_in};
use super::refusals::{refuse_other_names, refuse_part_only, refuse_refusing, refuse_unnamed};
use super::{record, WordIn};
use crate::flow::decide::{Act, GateInfo, NoWhy, Standing};
use crate::flowcmd::declined::Declined;
use crate::flowcmd::gather::Gathered;
use crate::flowcmd::yes::refused_beside;
use crate::refusal::{from_key, R};
use crate::rulefiles::list::{self as rules, joins};
use crate::statecache::Cx;
use crate::strings::t;
use std::collections::BTreeSet;

/// A message with what the command settles by it.
pub(super) struct Whole<'a> {
    pub text: &'a str,
    /// The words of refusal in it were read line by line, and what they are about is no part of the acts any more.
    pub read_by_line: bool,
    /// What a picked answer is about, its question included.
    pub about: Option<&'a String>,
    pub acts: &'a [Act],
    pub w: &'a WordIn,
    pub g: &'a Gathered,
    pub before: &'a Standing,
    pub all_ids: &'a BTreeSet<String>,
    pub names: &'a Names,
    pub waiting: &'a [String],
    pub no: &'a Declined<'a>,
}

impl Whole<'_> {
    /// Refuse words that do not settle what the command names. A message that says no to anything approves no gate, loosens no
    /// judge and sets no absent flag, also when that no is the answer to a proposed rule. The answer still counts: it is
    /// recorded first, and the refusal says so.
    pub fn judge(&self, cx: &mut Cx) -> R<()> {
        let w = self.w;
        if let Some((gate, except)) = &w.gate {
            self.refuse_half(gate, except)?;
        }
        // A no to a page is recorded for what the message asks, which was read before.
        if matches!(self.acts, [Act::TurnDown { .. }]) {
            return Ok(());
        }
        let only_words = w.gate.is_none() && !w.loosen_mode && w.absent != Some(true);
        if only_words {
            return self.refuse(cx, self.no);
        }
        let Err(mut fail) = self.refuse(cx, &self.no.as_any_other()) else {
            return Ok(());
        };
        if self.no.ids.is_empty() {
            return Err(fail);
        }
        let declined = |id: &&String| !w.decline.contains(id);
        let rest = WordIn {
            // What is declined is in both lists by now, and is put together again.
            keep: w.keep.iter().filter(declined).cloned().collect(),
            gate: None,
            loosen_mode: false,
            absent: w.absent.filter(|away| !away),
            // Without the gate nothing says any more what the list leaves open.
            seen: w.seen && left_out_of(self.acts).is_empty(),
            ..w.clone()
        };
        let done = record(cx, &rest);
        if let (Ok(done), crate::refusal::Fail::Refused(r)) = (&done, &mut fail) {
            let ids: Vec<&str> = self.no.ids.iter().map(String::as_str).collect();
            let of = [("ids", ids.join(", ")), ("because", r.because.clone())];
            let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
            r.because = t("flowcmd.word.recorded_beside.because", &of);
            r.do_this
                .insert(0, t("flowcmd.word.recorded_beside.do_this", &[]));
            fail = refused_beside(fail, &done.closed);
        }
        Err(fail)
    }

    /// There is no yes to a part of a page. Only a rule on the list can be left out, because it is on no page.
    fn refuse_half(&self, gate: &str, except: &[String]) -> R<()> {
        let half = except.iter().chain(&self.w.redo).filter(|id| !joins(id));
        let half: Vec<&str> = half.map(String::as_str).collect();
        if half.is_empty() {
            return Ok(());
        }
        let of = [("name", gate), ("ids", &half.join(", "))];
        Err(from_key("flowcmd.word.no_half", &of))
    }

    /// The checks, with what counts as a no of the command's own.
    fn refuse(&self, cx: &Cx, no: &Declined) -> R<()> {
        let human = &cx.project().policy.human;
        let (acts, g, all_ids, names) = (self.acts, self.g, self.all_ids, self.names);
        if !self.read_by_line {
            refuse_refusing(self.text, acts, self.w, all_ids, names, human, no)?;
        }
        // What the human said is judged by itself: Claude wrote the question, so its words are none of the human's. An
        // answer in a question box must fit its question too.
        for words in [Some(self.text), self.about.map(String::as_str)]
            .into_iter()
            .flatten()
        {
            refuse_other_names(words, acts, g, all_ids, names, self.waiting)?;
            refuse_unnamed(words, acts, names)?;
            let yes = &human.approval_words;
            refuse_part_only(words, acts, g, self.before, all_ids, names, yes)?;
        }
        Ok(())
    }
}

/// Whether the command takes nothing from the message but the yes to the whole page of a gate.
pub(super) fn is_gate_alone(w: &WordIn) -> bool {
    let others = WordIn {
        gate: None,
        ..w.clone()
    };
    let is_whole = w.gate.as_ref().is_some_and(|(_, except)| except.is_empty());
    is_whole && w.turn_down.is_none() && others.settles_nothing()
}

/// The ids that the command leaves out of the yes or has redone. A rule is on no page.
fn half_of(w: &WordIn) -> Vec<&String> {
    let except = w.gate.iter().flat_map(|(_, except)| except);
    except.chain(&w.redo).filter(|id| !joins(id)).collect()
}

/// Read the message for a no to the gate before anything else that the command names is looked at. A yes that comes with a change
/// to the page is one, and so is a yes held back by a word of refusal or put as a question: the page needs a new yes. The no is
/// recorded with what the message says of the list, so no quote from it and no older yes approves the page.
pub(super) fn refuse_no_to_gate(cx: &mut Cx, w: &WordIn) -> R<()> {
    let Some((gate, except)) = &w.gate else {
        return Ok(());
    };
    // Whose message it is does not depend on why it is a no.
    let of = |why| WordIn {
        quote: w.quote.clone(),
        turn_down: Some((gate.clone(), why)),
        ..WordIn::default()
    };
    let alone = of(NoWhy::Change);
    // What cannot be read here is refused by the checks of the command, which say why.
    let Ok(asked) = Asked::of(cx, &alone) else {
        return Ok(());
    };
    let is_approved = |i: &GateInfo| &i.name == gate && i.approved;
    if asked.before.gates.iter().any(is_approved) {
        return Ok(());
    }
    let Ok(m) = asked.message(cx, &alone) else {
        return Ok(());
    };
    // Whether it is a press on the page that is open is judged first, and with a yes again on the message that is taken.
    let all_ids = ids_ever(&asked.g, &asked.before, &asked.others);
    let files = rules::FileNames::of(cx.project());
    let names = Names::of(&asked.g, &asked.before, &asked.others, files);
    let human = &cx.project().policy.human;
    press::judge(&m, w, &asked.lines, (&all_ids, &names), human)?;
    match press_in(&m, &asked.lines) {
        Some(press) if press.approves => return Ok(()),
        Some(_) => {
            if press::has_younger_yes(cx, &m, gate, &asked.lines)? {
                return Err(from_key("flowcmd.press.older_no", &[("name", gate)]));
            }
            let done = record(cx, &of(NoWhy::HeldBack))?;
            let no = from_key("flowcmd.press.rejected", &[("name", gate)]);
            return Err(refused_beside(no, &done.closed));
        }
        // Done on a question page answers no gate, so a "no" in it is none to this one either.
        None if m.by_done => return Err(from_key("decisions.turn.sent_with_done", &[])),
        None => {}
    }
    // Words from before the tie record no no either, unless they answer this gate for sure.
    let act = [Act::ApproveGate {
        gate: gate.clone(),
        except: Vec::new(),
    }];
    elsewhere::refuse_carried(cx, &asked, &act, &m)?;
    let half = half_of(w);
    let human = cx.project().policy.human.clone();
    let reader = asked.reader(&all_ids, &names, &human);
    // Words that put the build off beside anything but a plain yes hold it back, also when no word of them refuses.
    let unclear = || {
        let words = m.text.trim().chars().take(300).collect();
        m.is_unclear.then_some((NoWhy::HeldBack, words))
    };
    let Some(of_whole) = reader.no_in(&m.text, &half).or_else(unclear) else {
        return Ok(());
    };
    let of_gate = match m.picked {
        true => None,
        false => Some(reader.read(&m.text, gate)).filter(|said| !said.others.is_empty()),
    };
    let own = of_gate.as_ref().map(|said| said.own.as_str());
    // A yes to this gate beside a no to another one goes on to the other checks.
    if own.is_some() && is_gate_alone(w) && reader.yes_beside(&m.text, gate).is_some() {
        return Ok(());
    }
    let plain_no = || {
        let words = reader.plain_no(of_gate.as_ref()?, gate)?;
        Some((NoWhy::HeldBack, words))
    };
    let of_own = own.and_then(|own| reader.no_in(own, &half));
    let of_own = of_own.or_else(plain_no);
    let is_no = own.is_none() || of_own.is_some();
    let (why, words) = of_own.unwrap_or(of_whole);
    // Words on another gate are no answer to this one.
    let (text, waiting) = (own.unwrap_or(&m.text), asked.waiting());
    if refuse_other_names(text, &act, &asked.g, &all_ids, &names, &waiting).is_err() {
        return Ok(());
    }
    let others = of_gate.iter().flat_map(|said| &said.others);
    if let (false, Some((other, _))) = (is_no, others.into_iter().next()) {
        let of = [("name", gate), ("other", other), ("words", &words)];
        let of = of.map(|(k, v)| (k, v.as_str()));
        // What is approved takes no no any more, so there is nothing to record for it.
        let is_approved = |i: &GateInfo| &i.name == other && i.approved;
        let key = match asked.before.gates.iter().any(is_approved) {
            true => "flowcmd.word.approved_gate",
            false => "flowcmd.word.other_gate",
        };
        return Err(from_key(key, &of));
    }
    elsewhere::refuse_no_of_another(cx, &asked, gate, &m)?;
    // One message is recorded once. The command on the gate that it approves records this no too.
    let approved = asked.yes_to_another(&reader, &m.text, gate, m.turn);
    if let Some(other) = approved.filter(|_| !m.picked) {
        let of = [("name", gate.as_str()), ("other", &other)];
        return Err(from_key("flowcmd.word.yes_beside", &of));
    }
    let alone = of(why);
    let with_the_rest = WordIn {
        keep: w.keep.clone(),
        decline: w.decline.clone(),
        redo: w.redo.clone(),
        seen: w.seen && except.is_empty(),
        absent: w.absent.filter(|away| !away),
        ..alone.clone()
    };
    let done = match record(cx, &with_the_rest) {
        Ok(done) => done,
        Err(_) => record(cx, &alone)?,
    };
    let key = match why {
        NoWhy::Change => "flowcmd.word.asks_change",
        NoWhy::HeldBack => "flowcmd.word.held_back",
        NoWhy::Question | NoWhy::TakenBack => "flowcmd.word.questioned",
    };
    let mut no = from_key(key, &[("name", gate), ("words", &words)]);
    if why == NoWhy::HeldBack && asked.is_design(gate) {
        super::build::say_three(&mut no, gate, &m.whole);
    }
    Err(refused_beside(no, &done.closed))
}

//! The check of the whole message that a word rests on, whatever part of it the command quotes.

use super::acts::left_out_of;
use super::asked::Asked;
use super::later::only_no_to_another;
use super::names::{ids_ever, Names};
use super::refusals::{
    no_to_gate, refuse_other_names, refuse_part_only, refuse_refusing, refuse_unnamed,
};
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
        refuse_refusing(self.text, acts, self.w, all_ids, names, human, no)?;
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
    let all_ids = ids_ever(&asked.g, &asked.before, &asked.others);
    let names = Names::new(all_ids.iter(), rules::FileNames::of(cx.project()));
    let half = except.iter().chain(&w.redo).filter(|id| !joins(id));
    let half: Vec<&String> = half.collect();
    let human = cx.project().policy.human.clone();
    let Some((why, words)) = no_to_gate(&m.text, &half, &all_ids, &names, &human) else {
        return Ok(());
    };
    // Words on another gate are no answer to this one.
    let of_gate = [Act::ApproveGate {
        gate: gate.clone(),
        except: Vec::new(),
    }];
    let waiting = asked.waiting();
    if refuse_other_names(&m.text, &of_gate, &asked.g, &all_ids, &names, &waiting).is_err() {
        return Ok(());
    }
    // Nor is a plain no to another gate, whatever that one waits for.
    let other = only_no_to_another(&m.text, Some(gate), &asked).filter(|_| !m.picked);
    if let Some(other) = other {
        let of = [("name", gate), ("other", &other), ("words", &words)];
        let of = of.map(|(k, v)| (k, v.as_str()));
        // What is approved takes no no any more, so there is nothing to record for it.
        let is_approved = |i: &GateInfo| i.name == other && i.approved;
        let key = match asked.before.gates.iter().any(is_approved) {
            true => "flowcmd.word.approved_gate",
            false => "flowcmd.word.other_gate",
        };
        return Err(from_key(key, &of));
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
    let no = from_key(key, &[("name", gate), ("words", &words)]);
    Err(refused_beside(no, &done.closed))
}

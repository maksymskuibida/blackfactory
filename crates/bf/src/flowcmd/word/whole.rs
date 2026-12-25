//! The check of the whole message that a word rests on, whatever part of it the command quotes.

use super::acts::left_out_of;
use super::names::Names;
use super::refusals::{refuse_other_names, refuse_part_only, refuse_refusing, refuse_unnamed};
use super::{record, WordIn};
use crate::flow::decide::{Act, Standing};
use crate::flowcmd::declined::Declined;
use crate::flowcmd::gather::Gathered;
use crate::refusal::R;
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
        if let (Ok(_), crate::refusal::Fail::Refused(r)) = (record(cx, &rest), &mut fail) {
            let ids: Vec<&str> = self.no.ids.iter().map(String::as_str).collect();
            let of = [("ids", ids.join(", ")), ("because", r.because.clone())];
            let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
            r.because = t("flowcmd.word.recorded_beside.because", &of);
            r.do_this
                .insert(0, t("flowcmd.word.recorded_beside.do_this", &[]));
        }
        Err(fail)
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

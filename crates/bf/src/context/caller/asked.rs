//! The caller of a judge's command: who asks, who gives the verdict, and the "no" to anybody else.

use super::{Caller, Lack};
use crate::refusal::{refuse_owned, Fail, R};
use crate::strings::t;

/// The identity of a caller: its session and, for an agent, its agent id.
pub fn who(session: &str, agent: &str) -> String {
    format!("{session}/{agent}")
}

/// Who a call of the judge's commands came from, or why nobody can say.
pub type Called = Result<Caller, Lack>;

/// Why there is no pass, as a sentence.
fn lack_text(lack: Lack) -> String {
    let key = match lack {
        Lack::None | Lack::NoSession | Lack::OtherCall => "flowcmd.verdict.pass.none",
        Lack::BadSignature => "flowcmd.verdict.pass.bad_signature",
        Lack::Stale => "flowcmd.verdict.pass.stale",
        Lack::Contested => "flowcmd.verdict.pass.contested",
    };
    t(key, &[])
}

/// The identity of the asker, or the refusal of an ask that nobody can be named for.
pub(crate) fn asker_of(caller: &Called) -> R<Caller> {
    caller.clone().map_err(|lack| {
        let step = match lack {
            Lack::Contested => "flowcmd.verdict.ask.step_again",
            _ => "flowcmd.verdict.ask.step",
        };
        refuse_owned(
            t("flowcmd.verdict.ask.refused", &[]),
            lack_text(lack),
            vec![t(step, &[])],
            t("flowcmd.verdict.ask.worked_when", &[]),
        )
    })
}

/// The judge that gives a verdict, or the refusal of anybody else.
pub(crate) fn judge_of(caller: &Called) -> R<Caller> {
    let judge = caller.clone().map_err(|lack| {
        let step = match lack {
            Lack::Contested => "flowcmd.verdict.give.step_again",
            _ => "flowcmd.verdict.give.step",
        };
        let mut refused = not_judge(lack_text(lack));
        if let Fail::Refused(r) = &mut refused {
            r.do_this.push(t(step, &[]));
        }
        refused
    })?;
    if judge.agent_type != super::judge::ROLE || judge.agent.is_empty() {
        return Err(not_judge(t("flowcmd.verdict.pass.not_judge", &[])));
    }
    Ok(judge)
}

pub(crate) fn not_judge(why: String) -> Fail {
    refuse_owned(
        t("flowcmd.verdict.give.refused", &[]),
        why,
        vec![t("flowcmd.verdict.give.not_judge_step", &[])],
        t("flowcmd.verdict.give.worked_when", &[]),
    )
}

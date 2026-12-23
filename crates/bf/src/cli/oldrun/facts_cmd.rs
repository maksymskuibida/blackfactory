//! `bf oldrun facts`: what the human approved and said in an old run.

use super::super::{out, Args};
use super::{facts_of, run_of};
use crate::oldrun::{check, facts};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::strings;

pub(super) fn cmd_facts(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let (run, space, intent, log) = run_of(args, p)?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let v = facts::to_json(&f);
    out(args, &v, || {
        let mut said = vec![strings::t(
            "oldrun.facts.said",
            &[
                ("run", &run),
                ("approved", &f.approved.len().to_string()),
                ("answers", &f.answers.len().to_string()),
                ("findings", &f.findings.len().to_string()),
                ("unrecorded", &f.unrecorded.len().to_string()),
            ],
        )];
        let lines = f.unread.iter().filter(|x| x.what == "line").count();
        if lines > 0 {
            let n = lines.to_string();
            said.push(strings::t("oldrun.facts.unreadable", &[("n", &n)]));
        }
        said.extend(f.unread.iter().map(check::unread_line));
        said.extend(f.by_hand.iter().map(check::by_hand_line));
        let questions = facts::questions_without_record(&f);
        if !questions.is_empty() {
            let questions = questions.join(", ");
            said.push(strings::t("oldrun.no_record", &[("questions", &questions)]));
        }
        said.join("\n")
    });
    Ok(())
}

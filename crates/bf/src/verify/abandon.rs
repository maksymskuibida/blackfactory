//! `bf verify abandon`: give up a verification that was started and not recorded. The deciding function says
//! whether that is so; the one sentence of why goes in front of the human.

use super::summary;
use crate::events::Item;
use crate::flow::decide::{answer, Answer, Try};
use crate::flowcmd::events::VERIFY_ABANDONED;
use crate::flowcmd::gather::gather_log;
use crate::flowcmd::reasons::refusal;
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::json;

/// Abandon the verification named `V-n` and give its number. Its token ends with it.
pub fn abandon(cx: &mut Cx, asked: &str, why: &str, who: &str) -> R<u64> {
    let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
    if why.is_empty() {
        return Err(from_key("verify.abandon.no_why", &[]));
    }
    let Some(n) = summary::number(asked) else {
        return Err(from_key("verify.abandon.no_number", &[]));
    };
    let known: Vec<Option<u64>> = cx.log_lines()?.iter().map(|e| e["seq"].as_u64()).collect();
    let g = gather_log(cx)?;
    if let Answer::No(reasons) = answer(&g.input(), &Try::AbandonVerify { n }) {
        return Err(refused(n, &reasons));
    }
    let mut log = crate::lock::guards::intent_log(cx, &t("verify.abandon.lock", &[]))?;
    // A record may have come in meanwhile: then there is nothing to give up.
    let lines = log.log_lines()?;
    let done = lines.iter().any(|e| {
        let kind = e["kind"].as_str().unwrap_or("");
        e["n"].as_u64() == Some(n)
            && (kind == crate::flowcmd::events::VERIFY_RECORDED || kind == VERIFY_ABANDONED)
            // A record that counted no more before this command asked is nothing that came in meanwhile.
            && !known.contains(&e["seq"].as_u64())
    });
    if done {
        return Err(refused(n, &[crate::flow::decide::Reason::AlreadyRecorded]));
    }
    log.append(vec![Item::new(
        VERIFY_ABANDONED,
        json!({"n": n, "why": why, "who": who}),
    )])?;
    drop(log);
    super::checkout::over(cx.project(), n);
    Ok(n)
}

fn refused(n: u64, reasons: &[crate::flow::decide::Reason]) -> crate::refusal::Fail {
    refusal(
        t("verify.abandon.refused", &[("n", &n.to_string())]),
        t("verify.abandon.worked_when", &[]),
        reasons,
    )
}

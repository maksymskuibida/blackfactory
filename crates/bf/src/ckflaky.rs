//! The human calls the failure of a command check of an open checkpoint flaky
//! (`bf checkpoint check <K> --flaky <X-ids> --quote "..."`). The engine writes the judgement receipt itself
//! (type `judge`, flag `flaky`, by the human, with their words), the same receipt the reviewer's
//! `bf evidence run <X> --judge flaky` writes (R-58), so a passing run after the failure counts. A check with no
//! passing run yet is offered to the verifier again. It is the human's own act: refused from a working copy and
//! while the human-absent flag is on.

use crate::events;
use crate::evidence;
use crate::plan;
use crate::refusal::{refuse_owned, R};
use crate::run;
use crate::store::{s, str_list, Project};
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};

fn stop(what: &str, because: String, step: String, k: &str) -> crate::refusal::Fail {
    refuse_owned(
        what.to_string(),
        because,
        vec![step],
        t("ckflaky.worked", &[("k", k)]),
    )
}

/// `bf checkpoint check <K> --flaky <X-ids> --quote "<their words>"`.
pub fn request(p: &Project, k: &str, spec: &str, quote: &str, in_copy: bool) -> R<Value> {
    let what = t("ckflaky.what", &[("k", k)]);
    if in_copy {
        return Err(stop(
            &what,
            t("ckflaky.because.copy", &[]),
            t("ckflaky.step.copy", &[]),
            k,
        ));
    }
    let _lock = crate::lock::engine(p, &what)?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    if crate::absent::is_on(&st) {
        return Err(stop(
            &what,
            t("ckflaky.because.absent", &[]),
            t("ckflaky.step.absent", &[]),
            k,
        ));
    }
    let pl = plan::load(p)?;
    let Some(kr) = pl.checkpoint(k) else {
        return Err(stop(
            &what,
            t("ckflaky.because.unknown", &[("k", k)]),
            t("ckflaky.step.unknown", &[]),
            k,
        ));
    };
    if st.closed.contains_key(k) {
        return Err(stop(
            &what,
            t("ckflaky.because.closed", &[("k", k)]),
            t("ckflaky.step.closed", &[]),
            k,
        ));
    }
    let mut ids: Vec<String> = Vec::new();
    for id in spec
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|x| !x.is_empty())
    {
        if !ids.iter().any(|x| x == id) {
            ids.push(id.to_string());
        }
    }
    if ids.is_empty() {
        return Err(stop(
            &what,
            t("ckflaky.because.none", &[]),
            t("ckflaky.step.none", &[("k", k)]),
            k,
        ));
    }
    let listed = str_list(kr, "checks");
    let top = p.work_dir().join(k);
    let receipts = evidence::load_receipts(p)?;
    let mut content = String::new();
    let mut again: Vec<String> = Vec::new();
    for id in &ids {
        if !listed.iter().any(|c| c == id) {
            return Err(stop(
                &what,
                t("ckflaky.because.not_listed", &[("k", k), ("id", id)]),
                t("ckflaky.step.not_listed", &[("k", k)]),
                k,
            ));
        }
        let command = pl
            .checks
            .iter()
            .any(|c| s(c, "id") == id && s(c, "how") == "command");
        if !command {
            return Err(stop(
                &what,
                t("ckflaky.because.not_command", &[("k", k), ("id", id)]),
                t("ckflaky.step.not_command", &[("k", k)]),
                k,
            ));
        }
        if !top.is_dir() {
            return Err(stop(
                &what,
                t("ckflaky.because.no_copy", &[("k", k)]),
                t("ckflaky.step.no_copy", &[("k", k), ("id", id)]),
                k,
            ));
        }
        content = p.content_hash(&top)?;
        let failed = receipts.iter().any(|r| {
            r.check() == id
                && r.content() == content
                && r.seal_ok
                && ((r.is_run() && r.v["exit"].as_i64() != Some(0)) || r.outcome() == Some("fail"))
        });
        if !failed {
            return Err(stop(
                &what,
                t("ckflaky.because.no_failure", &[("k", k), ("id", id)]),
                t("ckflaky.step.no_failure", &[("k", k), ("id", id)]),
                k,
            ));
        }
        if !receipts
            .iter()
            .any(|r| r.check() == id && r.content() == content && r.passes())
        {
            again.push(id.clone());
        }
    }
    let bound = crate::rerun::words_bound(&st, k);
    let (turn, _) = crate::decisions::decide_turn(
        p,
        &st,
        bound,
        events::Decide::Approve,
        crate::decisions::Kind::Release,
        quote,
    )?;
    let mut made: Vec<String> = Vec::new();
    for id in &ids {
        let v = evidence::write_receipt(
            p,
            json!({
                "type": "judge",
                "check": id,
                "judgement": "flaky",
                "flag": "flaky",
                "by": "human",
                "quote": quote.trim(),
                "reason": t("ckflaky.reason", &[("quote", quote.trim())]),
                "content_hash": content,
                "at": util::now(),
            }),
        )?;
        made.push(s(&v, "id").to_string());
    }
    events::append(
        p,
        "checkpoint.check.flaky",
        json!({"checkpoint": k, "checks": ids, "content": content, "receipts": made,
            "turn": turn, "quote": quote.trim()}),
    )?;
    p.write_guard()?;
    let notes: Vec<String> = again
        .iter()
        .map(|id| t("ckflaky.done.again", &[("id", id)]))
        .collect();
    Ok(json!({"checkpoint": k, "flaky": ids, "quote": quote.trim(), "notes": notes}))
}

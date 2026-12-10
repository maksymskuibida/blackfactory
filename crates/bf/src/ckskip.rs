//! The human skips a check of an open checkpoint (`bf checkpoint check <K> --skip <X-ids> --quote "..."`).
//! A skip is allowed at any time before the close, whether the check has run, is running, passed or failed.
//! The check is then not run and not demanded at that checkpoint, at any content, and a failed mark of it holds
//! nothing. It counts through the same path as the human's accept of a failed check (`evidence::accepted_at`).
//! It ends when the human asks for that check to run again (`bf checkpoint check <K> --rerun ...`) or accepts it.
//! It is the human's own act: refused from a working copy and while the human-absent flag is on.

use crate::events;
use crate::plan;
use crate::refusal::{refuse_owned, R};
use crate::rerun::{settled_by, SettledBy};
use crate::run;
use crate::store::{str_list, Project};
use crate::strings::t;
use serde_json::{json, Value};

fn stop(what: &str, because: String, step: String, k: &str) -> crate::refusal::Fail {
    refuse_owned(
        what.to_string(),
        because,
        vec![step],
        t("ckskip.worked", &[("k", k)]),
    )
}

/// `bf checkpoint check <K> --skip <X-ids> --quote "<their words>"`.
pub fn request(p: &Project, k: &str, spec: &str, quote: &str, in_copy: bool) -> R<Value> {
    let what = t("ckskip.what", &[("k", k)]);
    if in_copy {
        return Err(stop(
            &what,
            t("ckskip.because.copy", &[]),
            t("ckskip.step.copy", &[]),
            k,
        ));
    }
    let _lock = crate::lock::engine(p, &what)?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    if crate::absent::is_on(&st) {
        return Err(stop(
            &what,
            t("ckskip.because.absent", &[]),
            t("ckskip.step.absent", &[]),
            k,
        ));
    }
    let pl = plan::load(p)?;
    let Some(kr) = pl.checkpoint(k) else {
        return Err(stop(
            &what,
            t("ckskip.because.unknown", &[("k", k)]),
            t("ckskip.step.unknown", &[]),
            k,
        ));
    };
    if st.closed.contains_key(k) {
        return Err(stop(
            &what,
            t("ckskip.because.closed", &[("k", k)]),
            t("ckskip.step.closed", &[]),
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
            t("ckskip.because.none", &[]),
            t("ckskip.step.none", &[("k", k)]),
            k,
        ));
    }
    let listed = str_list(kr, "checks");
    for id in &ids {
        if !listed.iter().any(|c| c == id) {
            return Err(stop(
                &what,
                t("ckskip.because.not_listed", &[("k", k), ("id", id)]),
                t("ckskip.step.not_listed", &[("k", k)]),
                k,
            ));
        }
        let (because, step) = match settled_by(&pl, k, id) {
            SettledBy::Human => ("ckskip.because.human", "ckskip.step.human"),
            SettledBy::Other => ("ckskip.because.design", "ckskip.step.design"),
            SettledBy::Review => ("ckskip.because.review", "ckskip.step.review"),
            SettledBy::Audit | SettledBy::Verifier => continue,
        };
        return Err(stop(
            &what,
            t(because, &[("k", k), ("id", id)]),
            t(step, &[("id", id)]),
            k,
        ));
    }
    // A checkpoint with no working copy has run nothing yet: nothing is recorded and the words stay unused.
    if !p.work_dir().join(k).is_dir() {
        return Ok(json!({"checkpoint": k, "skipped": ids, "recorded": false,
            "notes": [t("ckskip.not_yet", &[("k", k)])]}));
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
    events::append(
        p,
        "checkpoint.check.human_skip",
        json!({"checkpoint": k, "checks": ids, "turn": turn, "quote": quote.trim()}),
    )?;
    p.write_guard()?;
    let mut notes: Vec<String> = Vec::new();
    for id in &ids {
        notes.push(t("ckskip.note.rerun", &[("id", id)]));
    }
    Ok(json!({"checkpoint": k, "skipped": ids, "quote": quote.trim(), "notes": notes}))
}

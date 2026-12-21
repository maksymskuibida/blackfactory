//! `bf review token|split|brief|finding|release`: the tokens and briefs of the design reviewer and of the
//! stage agents of an amendment, the general designer's split, and the human's answers to a review
//! (accepting findings, releasing a parked review).

use super::{out, pretty, project, real_zone, Args};
use crate::checks::review as rules;
use crate::events;
use crate::refusal::{refuse, R};
use crate::roles::design;
use crate::store::{s, Project};
use crate::strings::t;
use serde_json::json;

/// A gate that has a design review, or an amendment.
fn check_subject(what: &str, subject: &str) -> R<()> {
    if rules::GATES.contains(&subject) || (subject.starts_with("A-") && subject.len() > 2) {
        return Ok(());
    }
    Err(refuse(
        what,
        t("cli.review.bad_subject.because", &[("subject", subject)]),
        &[t("cli.review.bad_subject.do_this.1", &[]).as_str()],
        t("cli.review.bad_subject.worked_when", &[]),
    ))
}

/// The human's answers are given from the main checkout, never from a working copy.
fn refuse_in_copy(p: &Project, what: &str) -> R<()> {
    if real_zone(p).is_some() {
        return Err(refuse(
            what,
            t("cli.review.in_copy.because", &[]),
            &[t("cli.review.in_copy.do_this.1", &[]).as_str()],
            t("cli.review.in_copy.worked_when", &[]),
        ));
    }
    Ok(())
}

/// `bf review finding <subject> --accept <F-ids> --quote <words>`.
fn finding(p: &Project, args: &Args) -> R<serde_json::Value> {
    let subject = args.pos_at(2, &super::what("review_gate_or_amendment"))?;
    let what = t("cli.review.accept_what", &[("subject", subject)]);
    check_subject(&what, subject)?;
    refuse_in_copy(p, &what)?;
    let ids: Vec<String> = args
        .need("accept", &super::what("review_accept"))?
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|x| !x.is_empty())
        .map(|x| x.to_string())
        .collect();
    let quote = args.flag("quote").unwrap_or("").trim().to_string();
    // Each finding belongs to the subject named: the answer is for one review.
    for id in &ids {
        if let Some(rec) = p.get_record(id)?.filter(|r| r["kind"] == "finding") {
            let (gate, amend) = (s(&rec, "gate"), s(&rec, "amendment"));
            let mine = if subject.starts_with("A-") {
                amend == subject
            } else {
                amend.is_empty() && gate == subject
            };
            if !mine {
                return Err(refuse(
                    what,
                    t(
                        "cli.review.not_mine.because",
                        &[("id", id), ("subject", subject)],
                    ),
                    &[t("cli.review.not_mine.do_this.1", &[]).as_str()],
                    t("cli.review.not_mine.worked_when", &[]),
                ));
            }
        }
    }
    let turn = rules::check_accept(p, &ids, &quote)?;
    let why = crate::unitaccept::why::read(
        p,
        &t("accept_why.form.review", &[]),
        args.flag("reason").unwrap_or(""),
        args.flag("follow-up").unwrap_or(""),
    )?;
    events::append(
        p,
        rules::ACCEPT_EVENT,
        json!({"subject": subject, "ids": ids, "turn": turn, "quote": quote,
               "reason": why.stored(), "read_as": ids}),
    )?;
    for id in &ids {
        let mut rec = p.require_record(id)?;
        rec["outcome"] = json!("accepted");
        why.keep(&mut rec);
        p.write_record(&rec)?;
    }
    p.write_guard()?;
    Ok(json!({"subject": subject, "accepted": ids, "quote": quote,
              "reason": why.reason, "follow_up": why.follow_up}))
}

/// `bf review release <subject> --quote <words>`.
fn release(p: &Project, args: &Args) -> R<serde_json::Value> {
    let subject = args.pos_at(2, &super::what("review_gate_or_amendment"))?;
    let what = t("cli.review.release_what", &[("subject", subject)]);
    check_subject(&what, subject)?;
    refuse_in_copy(p, &what)?;
    let quote = args.flag("quote").unwrap_or("").trim().to_string();
    let turn = rules::check_release(p, subject, &quote)?;
    events::append(
        p,
        rules::RELEASE_EVENT,
        json!({"subject": subject, "turn": turn, "quote": quote}),
    )?;
    Ok(json!({"subject": subject, "released": true, "quote": quote}))
}

pub(crate) fn cmd_review(args: &Args) -> R<()> {
    let p = project(args)?;
    let subject = args.flag("subject");
    let v = match args.pos.get(1).map(|x| x.as_str()) {
        Some("token") => {
            if let Some(stage) = args.flag("stage") {
                let amend = args.need("subject", &super::what("review_subject"))?;
                let role = args.need("role", &super::what("review_role"))?;
                design::issue_stage_token(&p, amend, stage, role)?
            } else {
                design::issue_kind_token(&p, args.pos_at(2, &super::what("review_kind"))?, subject)?
            }
        }
        Some("split") => {
            let amend = args.pos_at(2, &super::what("amendment_id"))?;
            let stages = args.multi.get("stage").cloned().unwrap_or_default();
            // A split handed in with the designer's token is an artifact of the table (C-31, D-202).
            if args.flag("token").is_some() {
                crate::artifacts::require(
                    &p,
                    crate::artifacts::REVIEW_SPLIT,
                    &json!({"stages": stages}),
                )?;
            }
            design::split(&p, amend, &stages, args.flag("token"))?
        }
        Some("finding") => finding(&p, args)?,
        Some("release") => release(&p, args)?,
        Some("brief") => {
            let what = args.pos_at(2, &super::what("review_kind_or_stage"))?;
            let path = if args.flag("role").is_some() || design::stage_only(what) {
                let amend = args.need("subject", &super::what("review_subject"))?;
                design::brief_stage(&p, what, amend, args.flag("role"))?
            } else {
                design::brief_kind(&p, what, subject)?
            };
            crate::run::stamp_place(&p, &path)?;
            json!({"path": path.to_string_lossy()})
        }
        _ => return Err(crate::refusal::from_key("cli.review.usage", &[])),
    };
    out(args, &v, || match v["path"].as_str() {
        Some(path) => path.to_string(),
        None => pretty(&v),
    });
    Ok(())
}

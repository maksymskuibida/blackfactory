//! `bf amend open|revise|narrow|approve|judge|seen|withdraw`.

use super::{out, pretty, project, read_data_in, Args};
use crate::gates;
use crate::refusal::{refuse_owned, R};
use crate::strings;

/// The checkpoint a repair is opened from (`--from-design <K>`, or `--from-design=<K>`), and the
/// positional IDs without it. The flag is not a value flag of the parser, so its value is read from the
/// command line itself when it came as a separate word.
fn from_design(args: &Args) -> (Option<String>, Vec<String>) {
    let ids: Vec<String> = args.pos[2..].to_vec();
    if let Some(v) = args.flag("from-design") {
        return (Some(v.to_string()), ids);
    }
    if !args.has("from-design") {
        return (None, ids);
    }
    let raw: Vec<String> = std::env::args().collect();
    let value = raw
        .iter()
        .position(|x| x == "--from-design")
        .and_then(|i| raw.get(i + 1))
        .filter(|x| !x.starts_with("--"))
        .cloned();
    match value {
        Some(v) => {
            let mut rest = ids;
            if let Some(i) = rest.iter().position(|x| *x == v) {
                rest.remove(i);
            }
            (Some(v), rest)
        }
        None => (Some(String::new()), ids),
    }
}

pub(crate) fn cmd_amend(args: &Args) -> R<()> {
    let p = project(args)?;
    let v = match args.pos.get(1).map(|x| x.as_str()) {
        Some("open") => {
            let (from, ids) = from_design(args);
            gates::amend_open_answering(
                &p,
                &ids,
                args.has("repair"),
                from.as_deref(),
                args.flag("answers").unwrap_or(""),
                args.flag("title"),
            )?
        }
        Some("judge") => {
            crate::artifacts::require(&p, crate::artifacts::VERDICT_AMEND, &serde_json::json!({}))?;
            crate::judge::judge(
                &p,
                args.pos.get(2).map(|x| x.as_str()).unwrap_or(""),
                args.need("file", &strings::t("cli.judge.need_file", &[]))?,
                args.flag("token"),
                args.need("model", &strings::t("cli.judge.need_model", &[]))?,
            )?
        }
        Some("seen") => crate::judge::seen(
            &p,
            &args.pos[2..],
            args.has("all"),
            args.flag("quote").unwrap_or(""),
        )?,
        Some("checkpoint") => {
            gates::amend_checkpoint(&p, &args.pos[2..], args.flag("title"), args.has("replace"))?
        }
        Some("title") => {
            // `title <A-n> "<sentence>"`, or `title "<sentence>"` for the open amendment.
            let first = args.pos.get(2).map(|x| x.as_str());
            let is_id = first.is_some_and(|f| {
                f.strip_prefix("A-")
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
            });
            if args.pos.len() >= 4 || is_id {
                gates::amend_title(&p, first, args.pos.get(3).map(|x| x.as_str()).unwrap_or(""))?
            } else {
                gates::amend_title(&p, None, first.unwrap_or(""))?
            }
        }
        Some("revise") => gates::amend_revise_answering(&p, &args.pos[2..], args.flag("answers"))?,
        Some("narrow") if args.flag("again").is_some() || args.bools.contains("again") => {
            gates::amend_narrow_again(&p, args.pos.get(2).map(|x| x.as_str()))?
        }
        Some("narrow") => gates::amend_narrow(
            &p,
            &read_data_in(&p, args.need("file", &super::what("narrowing_file"))?)?,
        )?,
        Some("withdraw") => gates::amend_withdraw(
            &p,
            args.pos.get(2).map(|x| x.as_str()),
            args.flag("reason").unwrap_or(""),
        )?,
        Some("approve") => gates::amend_approve(
            &p,
            args.pos.get(2).map(|x| x.as_str()),
            args.flag("quote").unwrap_or(""),
        )?,
        _ => {
            return Err(refuse_owned(
                strings::t("cli.amend.unknown.refused", &[]),
                strings::t("cli.amend.unknown.because", &[]),
                vec![strings::t("cli.amend.unknown.do_this", &[])],
                strings::t("cli.amend.unknown.worked_when", &[]),
            ))
        }
    };
    out(args, &v, || {
        if v["withdrawn"] == true {
            crate::amend::withdraw_text(&v)
        } else if v["approved"] == true && args.pos.get(1).map(|x| x.as_str()) == Some("approve") {
            approved_text(args, &p, &v)
        } else {
            pretty(&v)
        }
    });
    Ok(())
}

/// What an approved amendment prints (S-17): the context, the amendment approved, the quoted words
/// and the checks it re-opened. The group of other intents whose records link to a changed record
/// (`cli.decision.amend.linked`) comes with the unit that brings the list of what waits.
fn approved_text(args: &Args, p: &crate::store::Project, v: &serde_json::Value) -> String {
    let aid = v["amend"].as_str().unwrap_or("");
    let ctx = args.context().ok();
    let (space, intent) = match &ctx {
        Some(c) => (c.space.clone(), c.intent.clone().unwrap_or_default()),
        None => (p.space().to_string(), p.intent().to_string()),
    };
    let mut lines = vec![
        strings::t(
            "cli.decision.context",
            &[("space", &space), ("intent", &intent)],
        ),
        strings::t("cli.decision.amend.approved", &[("amend", aid)]),
    ];
    if let Some(q) = args.flag("quote").filter(|q| !q.trim().is_empty()) {
        lines.push(strings::t("cli.decision.quote", &[("quote", q.trim())]));
    }
    if let Ok(st) = crate::events::replay(p) {
        let ids: Vec<&str> = st
            .reopen_by
            .iter()
            .filter(|(_, a)| a.as_str() == aid)
            .map(|(c, _)| c.as_str())
            .collect();
        if !ids.is_empty() {
            lines.push(strings::t(
                "cli.decision.amend.reopened",
                &[("ids", &ids.join(", "))],
            ));
        }
    }
    lines.extend(super::gate::next_step_line(p));
    lines.join("\n")
}

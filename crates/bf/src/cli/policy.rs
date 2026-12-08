//! `bf policy accept|diff`, for one space (C-8, R-16).

use super::{out, project_unchecked, start_dir, Args};
use crate::gates;
use crate::policy::space;
use crate::refusal::R;
use crate::store::layout::DEFAULT_SPACE;
use crate::store::Project;
use crate::strings::t;
use serde_json::json;

/// The project to act on and the space the command is about: the space named with `--space` when no
/// intent is named, else the space of the intent in hand.
fn place(args: &Args) -> R<(Project, String)> {
    // The space of the command: `--space` when no intent is named, else the space the session is tied to.
    let named = args
        .flag("space")
        .filter(|_| args.flag("intent").is_none())
        .map(str::to_string)
        .or_else(|| {
            super::session_without_intent(args)
                .then(|| args.ctx.as_ref().map(|c| c.space.clone()))
                .flatten()
        });
    match named {
        Some(s) if s != DEFAULT_SPACE => {
            let p = Project::discover_workspace(&start_dir(args))?;
            super::enforce_zone(&p, args)?;
            Ok((p, s))
        }
        _ => {
            let p = project_unchecked(args)?;
            let s = named.unwrap_or_else(|| p.space().to_string());
            Ok((p, s))
        }
    }
}

pub(crate) fn cmd_policy(args: &Args) -> R<()> {
    // A policy is accepted only in a space the session works in; the diff only reads (D-52).
    if args.pos.get(1).map(|x| x.as_str()) == Some("accept") {
        super::refuse_no_intent(args)?;
    }
    let sub = args.pos.get(1).map(|x| x.as_str());
    if sub.is_none() {
        // A session in a space with no intent reads the policy of that space: `project_unchecked`
        // opens it so (D-51, R-15).
        let p = project_unchecked(args)?;
        return cmd_work(args, &p);
    }
    let (p, sp) = match sub {
        Some("accept") | Some("diff") => place(args)?,
        _ => (project_unchecked(args)?, String::new()),
    };
    match sub {
        Some("accept") => {
            let quote = args.flag("quote").unwrap_or("");
            let v = if sp == DEFAULT_SPACE {
                space::accept_default(&p, quote)?
            } else {
                space::accept(&p, &args.context()?, &sp, quote)?
            };
            out(args, &v, || {
                let mut text = t("cli.policy.accepted", &[("space", &sp)]);
                text.push('\n');
                text.push_str(&t("cli.decision.quote", &[("quote", quote.trim())]));
                text.push('\n');
                text.push_str(&t("cli.policy.accepted.goes_on", &[("space", &sp)]));
                if v["reinstall_hook"].as_bool() == Some(true) {
                    text.push('\n');
                    text.push_str(&t("guard_absent.policy.reinstall", &[]));
                }
                text
            });
        }
        Some("diff") => {
            let r = space::diff(&p, &sp)?;
            let hold = unknown_hold_line(&p, &sp);
            let tail = hold.as_ref().map(|(l, _)| l.clone());
            let mut v = space::report_json(&r);
            if let Some((_, d)) = &hold {
                v["unknown_hold"] = d.clone();
            }
            if sp == DEFAULT_SPACE {
                // The lines that differ, as before, then what a change holds.
                let d = gates::policy_diff(&p);
                v["diff"] = json!(d);
                out(args, &v, || {
                    format!("{d}{}", space::report_text(&r, tail.as_deref()))
                });
            } else {
                out(args, &v, || space::report_text(&r, tail.as_deref()));
            }
        }
        _ => return Err(crate::refusal::from_key("cli.policy.usage", &[])),
    }
    Ok(())
}

/// The line of a space held for unknown costs: the number of pieces of work with an unknown cost, the
/// limit the accepted policy holds and the limit the file holds (S-16, D-58, TH-12). Empty when the
/// space is not held that way.
fn unknown_hold_line(p: &Project, space: &str) -> Option<(String, serde_json::Value)> {
    let h = crate::waits::holds(p).ok()?.into_iter().find(|h| {
        h.space == space && h.kind == crate::waits::Kind::BudgetCap && h.variant == "unknown"
    })?;
    let file_limit = std::fs::read_to_string(space::file_of(p, space))
        .ok()
        .and_then(|s| s.parse::<toml::Table>().ok())
        .and_then(|t| t.get("budget")?.get("unknown_limit")?.as_integer())
        .map(|n| n.max(0) as u64)
        .unwrap_or(crate::policy::defaults::UNKNOWN_LIMIT as u64);
    let line = t(
        "cli.policy.diff.unknown_hold",
        &[
            ("count", &h.unknown.to_string()),
            ("accepted", &h.limit.to_string()),
            ("file", &file_limit.to_string()),
        ],
    );
    Some((
        line,
        json!({"unknown": h.unknown, "accepted_limit": h.limit, "file_limit": file_limit}),
    ))
}

/// The policy in force: the kinds of work with their tier, effort and any model. Advising has no
/// directive and no token; this is where the conductor reads its entry.
fn cmd_work(args: &Args, p: &Project) -> R<()> {
    let w = crate::run::work_policy(p);
    let notes = space::notes(p);
    let mut data = json!({"work": w});
    if !notes.is_empty() {
        data["policy_notes"] = space::notes_json(&notes);
    }
    out(args, &data, || {
        let mut t = String::new();
        for k in crate::store::WORK_KINDS {
            let e = &w[k];
            t.push_str(&crate::strings::t(
                "cli.policy.work_row",
                &[
                    ("kind", k),
                    ("tier", e["tier"].as_str().unwrap_or("")),
                    ("effort", e["effort"].as_str().unwrap_or("")),
                ],
            ));
            if let Some(m) = e["model"].as_object() {
                for (h, name) in m {
                    t.push_str(&crate::strings::t(
                        "cli.policy.work_model",
                        &[("harness", h), ("name", name.as_str().unwrap_or(""))],
                    ));
                }
            }
            t.push('\n');
        }
        for l in space::notes_lines(&notes) {
            t.push_str(&l);
            t.push('\n');
        }
        t
    });
    Ok(())
}

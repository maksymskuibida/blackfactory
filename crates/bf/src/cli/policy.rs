//! `bf policy accept|diff`, for one space (C-8, R-16).

use super::{out, project_unchecked, start_dir, Args};
use crate::gates;
use crate::policy::space;
use crate::refusal::{refuse, R};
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
        // A session in a space with no intent reads the policy of that space, never the first intent's
        // (D-51, R-15): the space's own accepted sections, composed over the default's.
        if super::session_without_intent(args) {
            let space = args
                .ctx
                .as_ref()
                .map(|c| c.space.clone())
                .unwrap_or_default();
            if space != DEFAULT_SPACE {
                let mut p = Project::discover_workspace(&start_dir(args))?;
                super::enforce_zone(&p, args)?;
                p.layout.space = space;
                p.layout.intent = None;
                let (pol, state) = space::load_space(&p)?;
                p.policy = pol;
                p.policy_state = state;
                return cmd_work(args, &p);
            }
        }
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
                let mut text = t("policy.space.accepted", &[("space", &sp)]);
                if v["reinstall_hook"].as_bool() == Some(true) {
                    text.push('\n');
                    text.push_str(&t("guard_absent.policy.reinstall", &[]));
                }
                text
            });
        }
        Some("diff") => {
            let r = space::diff(&p, &sp)?;
            if sp == DEFAULT_SPACE {
                // The lines that differ, as before, then what a change holds.
                let d = gates::policy_diff(&p);
                let mut v = space::report_json(&r);
                v["diff"] = json!(d);
                out(args, &v, || format!("{d}{}", space::report_text(&r)));
            } else {
                let v = space::report_json(&r);
                out(args, &v, || space::report_text(&r));
            }
        }
        _ => {
            return Err(refuse(
                "run `bf policy`",
                "only `accept` and `diff` exist",
                &["`bf policy diff` shows what changed; `bf policy accept --quote \"<the human's words>\"` takes it."],
                "`bf status` runs again.",
            ))
        }
    }
    Ok(())
}

/// The policy in force: the kinds of work with their tier, effort and any model. Advising has no
/// directive and no token; this is where the conductor reads its entry.
fn cmd_work(args: &Args, p: &Project) -> R<()> {
    let w = crate::run::work_policy(p);
    out(args, &json!({"work": w}), || {
        let mut t = String::new();
        for k in crate::store::WORK_KINDS {
            let e = &w[k];
            t.push_str(&format!(
                "{k}: tier {} effort {}",
                e["tier"].as_str().unwrap_or(""),
                e["effort"].as_str().unwrap_or("")
            ));
            if let Some(m) = e["model"].as_object() {
                for (h, name) in m {
                    t.push_str(&format!(" model {h}={}", name.as_str().unwrap_or("")));
                }
            }
            t.push('\n');
        }
        t
    });
    Ok(())
}

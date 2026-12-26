//! `bf head accept`.

use super::{out, project_unchecked, Args};
use crate::events;
use crate::hook::MakeCx;
use crate::refusal::R;
use crate::store::Project;

/// After a lost key a session cannot be tied to an intent until the workspace log verifies again. So a session
/// with no intent can take that one log, on the human's words to it. With a workspace log that verifies there is
/// nothing to take, and the command is refused as any other that needs an intent.
fn take_workspace(args: &Args, make_cx: &MakeCx) -> R<bool> {
    if args.pos.get(1).map(|x| x.as_str()) != Some("accept") || !super::has_no_intent(args) {
        return Ok(false);
    }
    let mut p = Project::discover_workspace(&super::start_dir(args))?;
    p.layout.intent = None;
    if crate::reader::is_reader(&p) || crate::upkeep::take::workspace_problem(&p)?.is_none() {
        return Ok(false);
    }
    let _ = crate::context::drain::drain_all(&p);
    let v =
        crate::upkeep::take::accept_workspace_log(&make_cx(&p), args.flag("quote").unwrap_or(""))?;
    out(args, &v, || {
        let accepted = crate::strings::t(
            "cli.head.accepted_workspace_only",
            &[("events", &v["workspace_events"].to_string())],
        );
        let ended = beside_lines(&v);
        std::iter::once(accepted)
            .chain(ended)
            .collect::<Vec<_>>()
            .join("\n")
    });
    Ok(true)
}

/// What taking the log did beside it, for the human: the entries of the hook table that it ended, and the rule files
/// that came into force with it.
fn beside_lines(v: &serde_json::Value) -> Vec<String> {
    let of = |k: &str| -> String {
        let all = v[k].as_array().into_iter().flatten();
        all.filter_map(|e| e.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut out = Vec::new();
    let wrong: Vec<&str> = match v["logs"].is_array() {
        // The other form prints them itself.
        true => Vec::new(),
        false => {
            let all = v["problems"].as_array().into_iter().flatten();
            all.filter_map(|e| e.as_str()).collect()
        }
    };
    if !wrong.is_empty() {
        let key = "cli.head.accepted_wrong";
        out.push(crate::strings::t(key, &[("all", &wrong.join(". "))]));
    }
    let (entries, files) = (of("hooks_ended"), of("rules_taken"));
    if !entries.is_empty() {
        let key = "rebuild.hooks.ended_with_the_log";
        out.push(crate::strings::t(key, &[("entries", &entries)]));
    }
    let checks = of("checks_ended");
    if !checks.is_empty() {
        let key = "checks.ended_with_the_log";
        out.push(crate::strings::t(key, &[("names", &checks)]));
    }
    if !files.is_empty() {
        let key = "rebuild.rules.taken_with_the_log";
        out.push(crate::strings::t(key, &[("files", &files)]));
    }
    let later = of("rules_later");
    if !later.is_empty() {
        let key = "rebuild.rules.taken_elsewhere";
        out.push(crate::strings::t(key, &[("files", &later)]));
    }
    let damaged = v[events::DAMAGED].as_u64().unwrap_or(0);
    if damaged > 0 {
        let key = "rebuild.damaged";
        out.push(crate::strings::t(key, &[("n", &damaged.to_string())]));
    }
    out
}

/// The state folder cannot be made again from the logs, and the human takes them as they stand.
fn take_unrebuilt(args: &Args, make_cx: &MakeCx) -> R<bool> {
    if args.pos.get(1).map(|x| x.as_str()) != Some("accept")
        || !crate::upkeep::rebuild::may_be_taken()
    {
        return Ok(false);
    }
    let p = Project::discover_workspace(&super::start_dir(args))?;
    let v = crate::upkeep::rebuild::take(&make_cx(&p), args.flag("quote").unwrap_or(""))?;
    out(args, &v, || {
        let of = |k: &str| {
            let all = v[k].as_array().into_iter().flatten();
            let all: Vec<&str> = all.filter_map(|l| l.as_str()).collect();
            all.join("; ")
        };
        let (logs, problems) = (of("logs"), of("problems"));
        let said = [("logs", logs.as_str()), ("problems", problems.as_str())];
        let taken = crate::strings::t("rebuild.taken", &said);
        let then = match v["sync"] == true {
            true => "rebuild.taken.sync",
            false => "rebuild.taken.done",
        };
        std::iter::once(format!("{taken} {}", crate::strings::t(then, &[])))
            .chain(beside_lines(&v))
            .collect::<Vec<_>>()
            .join("\n")
    });
    Ok(true)
}

pub(crate) fn cmd_head(args: &Args, make_cx: &MakeCx) -> R<()> {
    if take_unrebuilt(args, make_cx)? {
        return Ok(());
    }
    if take_workspace(args, make_cx)? {
        return Ok(());
    }
    super::refuse_no_intent(args, make_cx)?;
    let mut p = project_unchecked(args)?;
    if args.pos.get(1).map(|x| x.as_str()) != Some("accept") {
        return Err(crate::refusal::from_key("cli.head.usage", &[]));
    }
    let v = crate::upkeep::take::accept_head(&make_cx(&p), args.flag("quote").unwrap_or(""))?;
    // The log that was taken may have changed what the policy may set.
    p.reload_policy()?;
    p.write_guard()?;
    out(args, &v, || {
        let mut lines = vec![crate::strings::t(
            "cli.head.accepted",
            &[("events", &v["events"].to_string())],
        )];
        if !v["workspace_events"].is_null() {
            lines.push(crate::strings::t(
                "cli.head.accepted_workspace",
                &[("events", &v["workspace_events"].to_string())],
            ));
        }
        lines.extend(beside_lines(&v));
        lines.join("\n")
    });
    Ok(())
}

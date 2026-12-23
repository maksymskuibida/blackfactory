//! `bf pulse` and `bf pulse record`: how the build of the intent in hand is doing, in numbers, and the record of
//! a check that ran on a remote machine.

use super::{out, Args};
use crate::around::pulse::{self, FAILED, PASSED};
use crate::around::wake;
use crate::events::{Item, REMOTE_CHECK};
use crate::lock::guards;
use crate::refusal::{err, R};
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::json;
use std::collections::BTreeMap;

/// The longest name of a recorded check, in characters.
const MAX_NAME: usize = 200;

pub(crate) fn cmd_pulse(args: &Args, cx: &mut Cx) -> R<()> {
    match args.pos.get(1).map(String::as_str) {
        None => {
            let found = pulse::gather(cx, &BTreeMap::new())?;
            let who = super::views_cmd::who_runs(args);
            let mut data = found.json();
            data["wake"] = json!(wake::peek(cx.project(), &who));
            out(args, &data, || {
                let lines = [Some(found.text()), wake::tell(cx.project(), &who)];
                lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
            });
            Ok(())
        }
        Some("record") => record(args, cx),
        _ => Err(err(t("around.pulse.usage", &[]))),
    }
}

/// A flag that takes a number of minutes.
pub(super) fn minutes(args: &Args, flag: &str, bad: &str) -> R<Option<f64>> {
    if args.has(flag) {
        return Err(err(t(bad, &[("given", "")])));
    }
    let Some(given) = args.flag(flag) else {
        return Ok(None);
    };
    let n = given.trim().parse::<f64>().ok();
    match n.filter(|n| n.is_finite() && *n >= 0.0) {
        Some(n) => Ok(Some(n)),
        None => Err(err(t(bad, &[("given", given)]))),
    }
}

/// The repository of the check: the one named, or the only one there is.
fn repo_of(args: &Args, cx: &Cx) -> R<String> {
    let repos = &cx.project().repos;
    let found = match (args.flag("repo"), repos.as_slice()) {
        (Some(name), all) => all.iter().find(|r| r.name == name),
        (None, [only]) => Some(only),
        _ => None,
    };
    found.map(|r| r.name.clone()).ok_or_else(|| {
        let names: Vec<&str> = repos.iter().map(|r| r.name.as_str()).collect();
        err(t(
            "around.pulse.record.repo",
            &[("repos", &names.join(", "))],
        ))
    })
}

fn record(args: &Args, cx: &mut Cx) -> R<()> {
    let [_, _, name, result] = args.pos.as_slice() else {
        return Err(err(t("around.pulse.usage", &[])));
    };
    let name = name.trim();
    if name.is_empty() || name.contains('\n') || name.chars().count() > MAX_NAME {
        return Err(err(t("around.pulse.record.name", &[])));
    }
    if ![PASSED, FAILED].contains(&result.as_str()) {
        return Err(err(t("around.pulse.usage", &[])));
    }
    let minutes = minutes(args, "minutes", "around.pulse.record.minutes")?;
    let repo = repo_of(args, cx)?;
    let mut line = json!({
        "name": name,
        "result": result,
        "repo": repo,
        "by": super::views_cmd::who_runs(args).session,
    });
    if let Some(m) = minutes {
        line["minutes"] = json!(m);
    }
    let many = cx.project().repos.len() > 1;
    let mut log = guards::intent_log(cx, &t("lock.step.write_run_log", &[]))?;
    log.append(vec![Item::new(REMOTE_CHECK, line.clone())])?;
    drop(log);
    out(args, &line, || {
        let at = if many {
            t("around.pulse.in", &[("repo", &repo)])
        } else {
            String::new()
        };
        t(
            "around.pulse.recorded",
            &[("name", name), ("result", result), ("in", &at)],
        )
    });
    Ok(())
}

//! `bf plan check`.

use super::{out, project, Args};
use crate::plan;
use crate::refusal::R;
use crate::statecache::Cx;
use serde_json::json;

/// The entry of `bf plan`: until the dispatch of `cli.rs` hands the one context down (C-66), it builds the
/// command's own here, named in the pending list of U-215.
pub(crate) fn cmd_plan(args: &Args) -> R<()> {
    let p = project(args)?;
    let mut cx = Cx::new(&p);
    plan_check(args, &mut cx)
}

fn plan_check(args: &Args, cx: &mut Cx) -> R<()> {
    if args.pos.get(1).map(|x| x.as_str()) != Some("check") {
        return Err(crate::refusal::from_key("cli.plan.usage", &[]));
    }
    let policy = cx.project().policy.clone();
    let pl = cx.plan()?;
    let waves = pl.waves();
    let v = json!({"ok": pl.problems.is_empty(), "problems": pl.problems, "waves": waves, "notes": pl.notes});
    if args.has("json") && !pl.problems.is_empty() {
        println!("{}", super::data_pretty(args, &v));
        std::process::exit(2);
    }
    plan::check_or_refuse(pl)?;
    let targets = plan::standing::readings(&policy, pl, None);
    plan::standing::refuse_if_missed(&targets, None)?;
    let mut v = v;
    if !targets.is_empty() {
        v["targets"] = serde_json::Value::Array(targets.iter().map(|r| r.json()).collect());
    }
    out(args, &v, || {
        let mut line = crate::strings::t(
            "cli.plan.ok",
            &[
                ("units", &pl.units.len().to_string()),
                ("waves", &waves.len().to_string()),
                ("checkpoints", &pl.checkpoints.len().to_string()),
            ],
        );
        for n in &pl.notes {
            line.push('\n');
            line.push_str(n);
        }
        if !targets.is_empty() {
            line.push('\n');
            line.push_str(&crate::strings::t("standing_targets.heading", &[]));
            for r in &targets {
                line.push('\n');
                line.push_str(&r.line());
            }
        }
        line
    });
    Ok(())
}

//! `bf plan check`.

use super::{out, project, Args};
use crate::plan;
use crate::refusal::R;
use serde_json::json;

pub(crate) fn cmd_plan(args: &Args) -> R<()> {
    let p = project(args)?;
    if args.pos.get(1).map(|x| x.as_str()) != Some("check") {
        return Err(crate::refusal::from_key("cli.plan.usage", &[]));
    }
    let pl = plan::load(&p)?;
    let waves = pl.waves();
    let v = json!({"ok": pl.problems.is_empty(), "problems": pl.problems, "waves": waves, "notes": pl.notes});
    if args.has("json") && !pl.problems.is_empty() {
        println!("{}", super::data_pretty(args, &v));
        std::process::exit(2);
    }
    plan::check_or_refuse(&pl)?;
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
        line
    });
    Ok(())
}

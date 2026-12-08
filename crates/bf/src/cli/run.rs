//! `bf run start|stop`.

use super::{out, project, Args};
use crate::refusal::R;
use crate::{enforce, run};
use serde_json::Value;

pub(crate) fn cmd_run(args: &Args) -> R<()> {
    let p = project(args)?;
    let v = match args.pos.get(1).map(|x| x.as_str()) {
        Some("start") => run::run_start(&p)?,
        Some("stop") => run::run_stop(&p)?,
        _ => return Err(crate::refusal::from_key("cli.run.usage", &[])),
    };
    out(args, &v, || {
        let mut t = crate::strings::t(
            if v["test_mode"] == true {
                "cli.run.line_test_mode"
            } else {
                "cli.run.line"
            },
            &[("run", v["run"].as_str().unwrap_or(""))],
        );
        let un: Vec<Value> = v["unproven_off"].as_array().cloned().unwrap_or_default();
        if !un.is_empty() {
            t.push('\n');
            t.push_str(&crate::strings::t(
                "cli.checkpoint.close.unproven",
                &[("checks", &enforce::unproven_text(&un))],
            ));
        }
        if let Some(l) = v["cost_summary"].as_str() {
            t.push('\n');
            t.push_str(l);
        }
        t
    });
    Ok(())
}

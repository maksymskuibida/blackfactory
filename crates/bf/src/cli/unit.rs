//! `bf unit start|land|release|unblock|scope|pause|resume|accept|restore|format|sync`.

use super::{out, project, Args};
use crate::refusal::R;
use crate::run;
use crate::strings::t;

pub(crate) fn cmd_unit(args: &Args) -> R<()> {
    let p = project(args)?;
    let sub = args.pos_at(1, &t("cli.unit_accept.subcommands", &[]))?;
    if sub == "accept" && args.has("seen-judged") {
        let v = crate::judge::findings::seen(
            &p,
            args.pos.get(2).map(|x| x.as_str()),
            args.has("all"),
            args.flag("quote").unwrap_or(""),
        )?;
        out(args, &v, || v["line"].as_str().unwrap_or("").to_string());
        return Ok(());
    }
    if sub == "owns" {
        // From a working copy the unit is the copy's own; from anywhere it can be named first.
        let (subject, path) = if args.pos.len() >= 4 {
            (
                Some(args.pos_at(2, &super::what("unit_id"))?),
                args.pos_at(3, &super::what("path"))?,
            )
        } else {
            (None, args.pos_at(2, &super::what("path"))?)
        };
        let v = crate::scope::owns::owns(&p, subject, path)?;
        out(args, &v, || v["line"].as_str().unwrap_or("").to_string());
        return Ok(());
    }
    let unit = args.pos_at(2, &super::what("unit_id"))?;
    let paths: Vec<String> = args.pos.iter().skip(3).cloned().collect();
    let v = match sub {
        "start" => run::unit_start(&p, unit)?,
        "land" => {
            // Several units land together: one turn on their checkpoint, one run of the checks.
            let ids: Vec<String> = args
                .pos
                .iter()
                .skip(2)
                .flat_map(|x| x.split(',').map(str::to_string).collect::<Vec<_>>())
                .filter(|x| !x.is_empty())
                .collect();
            run::unit_land_all(&p, &ids)?
        }
        "release" if args.has("judge") => {
            super::judge_release(&p, args, crate::judge::release::CMD_UNIT, unit)?
        }
        "release" => run::unit_release(&p, unit, args.flag("quote").unwrap_or(""))?,
        "scope" => {
            let n = args
                .need("revert", &super::what("unit_revert"))?
                .trim()
                .parse::<u32>()
                .map_err(|_| crate::refusal::from_key("cli.unit.bad_revert", &[]))?;
            crate::scope::revert(&p, unit, n, args.flag("quote").unwrap_or(""))?
        }
        "unblock" => {
            let why = args.flag("why").unwrap_or("");
            run::unit_unblock(&p, unit, why, args.has("wait"), args.has("human"))?
        }
        "pause" => run::pause::unit_pause(&p, unit)?,
        "resume" => run::pause::unit_resume(&p, unit)?,
        "accept" if args.has("judge") => {
            super::judge_findings(&p, args, crate::judge::findings::CMD_UNIT, unit)?
        }
        "accept" => {
            let ids: Vec<String> = paths
                .iter()
                .flat_map(|x| x.split(',').map(str::to_string).collect::<Vec<_>>())
                .filter(|x| !x.is_empty())
                .collect();
            crate::unitaccept::accept(
                &p,
                unit,
                &ids,
                args.flag("quote").unwrap_or(""),
                args.flag("reason").unwrap_or(""),
                args.flag("follow-up").unwrap_or(""),
            )?
        }
        "restore" => {
            // A restore handed in with a builder's token is an artifact of the table (C-31, D-202).
            if args.flag("token").is_some() {
                crate::artifacts::require(
                    &p,
                    crate::artifacts::UNIT_RESTORE,
                    &serde_json::json!({"paths": paths}),
                )?;
            }
            crate::scope::restore::restore(&p, unit, &paths, args.flag("token"))?
        }
        "format" => crate::scope::fmtproof::format(&p, unit, &paths)?,
        "sync" => run::unit_sync::unit_sync(&p, unit)?,
        _ => return Err(crate::refusal::from_key("cli.unit.usage", &[])),
    };
    out(args, &v, || match sub {
        "start" => {
            let mut line = t(
                "cli.unit.working_copy",
                &[
                    ("unit", unit),
                    ("path", v["working_copy"].as_str().unwrap_or("")),
                ],
            );
            if let Some(w) = v["disk_warning"].as_str() {
                line.push('\n');
                line.push_str(w);
            }
            line
        }
        "release" if v["line"].is_string() => v["line"].as_str().unwrap_or("").to_string(),
        "release" => t(
            "cli.unit.released",
            &[("unit", unit), ("state", v["state"].as_str().unwrap_or(""))],
        ),
        "unblock" | "pause" | "resume" | "accept" | "restore" | "format" | "sync" => {
            v["line"].as_str().unwrap_or("").to_string()
        }
        "scope" => t(
            "cli.unit.withdrawn",
            &[
                ("grant", &v["withdrawn"].to_string()),
                ("unit", unit),
                ("state", v["state"].as_str().unwrap_or("")),
            ],
        ),
        _ => match v["line"].as_str() {
            Some(line) => line.to_string(),
            None => match v["branch"].as_str() {
                Some(branch) => t("cli.unit.landed", &[("unit", unit), ("branch", branch)]),
                None => t("cli.unit.landed_no_branch", &[("unit", unit)]),
            },
        },
    });
    Ok(())
}

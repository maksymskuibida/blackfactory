//! `bf report <unit> --result ...`.

use super::{out, project, read_data_in, read_stdin, Args};
use crate::refusal::R;
use crate::run;
use serde_json::Value;
use std::fs;
use std::path::Path;

pub(crate) fn cmd_report(args: &Args) -> R<()> {
    let p = project(args)?;
    let unit = args.pos_at(1, &super::what("unit_id"))?;
    let result = args.need("result", &super::what("report_result"))?;
    let need_files = match args.flag("need-files") {
        Some(f) => {
            let raw = if f == "-" {
                read_stdin()
            } else {
                let safe = p.safe_input(Path::new(f))?;
                fs::read_to_string(safe).map_err(|e| {
                    crate::refusal::from_key(
                        "cli.report.files_unreadable",
                        &[("file", f), ("error", &e.to_string())],
                    )
                })?
            };
            Some(serde_json::from_str::<Value>(&raw).map_err(|e| {
                crate::refusal::from_key("cli.report.files_not_json", &[("error", &e.to_string())])
            })?)
        }
        None => None,
    };
    let findings_flag = args.flag("findings").or(args.flag("verdict"));
    let findings = match findings_flag {
        Some("-") => Some(serde_json::from_str::<Value>(&read_stdin()).map_err(|e| {
            crate::refusal::from_key("cli.report.findings_not_json", &[("error", &e.to_string())])
        })?),
        Some(f) => Some(read_data_in(&p, f)?),
        None => None,
    };
    // The spend is the conductor's to report, from the session's real usage. With a budget cap
    // a report without it is refused, and text that is not a number never counts as zero.
    let cost = match args.flag("cost") {
        Some(c) => c
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x >= 0.0)
            .ok_or_else(|| crate::refusal::from_key("cli.report.bad_cost", &[("cost", c)]))?,
        // The engine reads the cost from the harness's transcripts at the next step (R-66); a cost
        // below zero says none was passed, and it counts as unknown until that reading.
        None => -1.0,
    };
    // A report handed in with a role's token is an artifact of the table (C-31, D-202).
    if args.flag("token").is_some() {
        crate::artifacts::require(
            &p,
            crate::artifacts::REPORT,
            &serde_json::json!({"result": result, "note": args.flag("note")}),
        )?;
    }
    if let Some(list) = &need_files {
        if result != "blocked" {
            return Err(crate::refusal::from_key(
                "cli.report.files_need_blocked",
                &[],
            ));
        }
        if unit.starts_with("K-") {
            let v = crate::fixscope::request(
                &p,
                unit,
                args.flag("role"),
                args.flag("token"),
                args.flag("note").unwrap_or(""),
                list,
            )?;
            out(args, &v, || {
                let files: Vec<String> = v["scope_request"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect();
                let refused: Vec<String> = v["refused"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| {
                        format!(
                            "{}: {}",
                            r["path"].as_str().unwrap_or(""),
                            r["rule"].as_str().unwrap_or("")
                        )
                    })
                    .collect();
                if refused.is_empty() {
                    crate::strings::t(
                        "fix.scope.request.asked",
                        &[("k", unit), ("files", &files.join(", "))],
                    )
                } else {
                    crate::strings::t(
                        "fix.scope.request.asked_gap",
                        &[
                            ("k", unit),
                            ("files", &files.join(", ")),
                            ("refused", &refused.join("; ")),
                        ],
                    )
                }
            });
            return Ok(());
        }
        let v = crate::scope::request(
            &p,
            unit,
            args.flag("note").unwrap_or(""),
            cost,
            args.flag("token"),
            list,
        )?;
        out(args, &v, || {
            let refused: Vec<String> = v["refused"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| {
                    format!(
                        "{}: {}",
                        r["path"].as_str().unwrap_or(""),
                        r["rule"].as_str().unwrap_or("")
                    )
                })
                .collect();
            if refused.is_empty() {
                crate::strings::t(
                    "cli.report.files_asked",
                    &[("unit", unit), ("state", v["state"].as_str().unwrap_or(""))],
                )
            } else {
                crate::strings::t(
                    "cli.report.files_refused",
                    &[
                        ("unit", unit),
                        ("state", v["state"].as_str().unwrap_or("")),
                        ("refused", &refused.join("; ")),
                    ],
                )
            }
        });
        return Ok(());
    }
    if unit.starts_with("K-") && args.flag("role") == Some(crate::ckfix::design::ROLE) {
        let v = run::design_checked(
            &p,
            unit,
            result,
            args.flag("word"),
            args.flag("why").unwrap_or(""),
            findings.as_ref(),
            args.flag("note").unwrap_or(""),
            cost,
            args.flag("token"),
        )?;
        out(args, &v, || {
            v["message"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| crate::strings::t("accept.report.no_state", &[("unit", unit)]))
        });
        return Ok(());
    }
    if let Some(stage) = args.flag("stage") {
        let role = args.need(
            "role",
            &crate::strings::t("sweep_cli.join.a_stage_role", &[]),
        )?;
        let v = run::stage_report(
            &p,
            unit,
            stage,
            result,
            role,
            args.flag("note").unwrap_or(""),
            cost,
            args.flag("token"),
        )?;
        out(args, &v, || {
            crate::strings::t("accept.report.stage", &[("unit", unit), ("stage", stage)])
        });
        return Ok(());
    }
    let v = run::report_checked(
        &p,
        unit,
        result,
        args.flag("role"),
        args.flag("check"),
        args.flag("note").unwrap_or(""),
        findings.as_ref(),
        cost,
        args.flag("token"),
    )?;
    out(args, &v, || {
        if v["taken"] == true {
            return v["note"].as_str().unwrap_or("").to_string();
        }
        // A checkpoint's report answers with the phase of its fix, not a unit's state.
        let state = ["state", "phase"]
            .iter()
            .find_map(|key| v[*key].as_str().filter(|x| !x.is_empty()))
            .unwrap_or("");
        if state.is_empty() {
            crate::strings::t("accept.report.no_state", &[("unit", unit)])
        } else {
            crate::strings::t("accept.report.now", &[("unit", unit), ("state", state)])
        }
    });
    Ok(())
}

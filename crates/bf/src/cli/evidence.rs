//! `bf evidence run|attach|verify|fail|unreachable`.

use super::{out, project, Args};
use crate::evidence;
use crate::refusal::R;
use crate::store::s;
use serde_json::json;
use std::path::Path;

pub(crate) fn cmd_evidence(args: &Args) -> R<()> {
    let p = project(args)?;
    let t = crate::strings::t;
    match args.pos_at(1, &super::what("evidence_sub"))? {
        "run" => {
            let check = args.pos_at(2, &super::what("check_id"))?;
            // The checkpoint reviewer's two other acts go through the same command, which every
            // working copy may run: a probe run, and the judgement of a check that failed, then passed.
            if args.has("probe") {
                let v = crate::ckreview::probe(&p, check, &args.rest)?;
                out(args, &v, || {
                    t(
                        "cli.evidence.probe",
                        &[("id", s(&v, "id")), ("exit", &v["exit"].to_string())],
                    )
                });
                return Ok(());
            }
            if let Some(j) = args.flag("judge") {
                crate::artifacts::require(
                    &p,
                    crate::artifacts::EVIDENCE_JUDGE,
                    &json!({"judgment": j, "reason": args.flag("reason")}),
                )?;
                let v = crate::ckreview::judge(
                    &p,
                    check,
                    j,
                    args.flag("reason").unwrap_or(""),
                    args.flag("token"),
                )?;
                out(args, &v, || {
                    t(
                        "cli.evidence.judged",
                        &[("id", s(&v, "id")), ("check", check), ("judgment", j)],
                    )
                });
                return Ok(());
            }
            let repeat = match args.flag("attempt") {
                Some(a) => Some((
                    a.trim().parse::<u64>().map_err(|_| {
                        crate::refusal::from_key("cli.evidence.bad_attempt", &[("attempt", a)])
                    })?,
                    args.flag("reason").unwrap_or(""),
                )),
                None => None,
            };
            let v = evidence::run_with(
                &p,
                check,
                args.flag("unit"),
                &args.rest,
                &p.top.clone(),
                repeat,
            )?;
            let ok = v["exit"].as_i64() == Some(0);
            out(args, &v, || {
                let mut line = t(
                    "cli.evidence.run_line",
                    &[
                        ("id", s(&v, "id")),
                        ("check", check),
                        ("exit", &v["exit"].to_string()),
                        (
                            "content",
                            &s(&v, "content_hash")[..12.min(s(&v, "content_hash").len())],
                        ),
                    ],
                );
                let load = evidence::load_line(&v);
                if !load.is_empty() {
                    line.push_str(&format!("\n{load}"));
                }
                line
            });
            if !ok {
                std::process::exit(1);
            }
        }
        "attach" => {
            let check = args.pos_at(2, &super::what("check_id"))?;
            let file = args.pos_at(3, &super::what("file"))?;
            if args.flag("token").is_some() {
                crate::artifacts::require(
                    &p,
                    crate::artifacts::EVIDENCE_ATTACH,
                    &json!({"outcome": args.flag("outcome"), "says": args.flag("says")}),
                )?;
            }
            let v = evidence::attach(
                &p,
                check,
                Path::new(file),
                args.flag("unit"),
                &evidence::Judgment {
                    outcome: args.flag("outcome"),
                    says: args.flag("says").unwrap_or(""),
                    token: args.flag("token"),
                    amendment: args.flag("amendment"),
                    kind: args.flag("kind"),
                },
            )?;
            out(args, &v, || {
                t(
                    "cli.evidence.attached",
                    &[("id", s(&v, "id")), ("file", file), ("check", check)],
                )
            });
        }
        kind @ ("fail" | "unreachable") => {
            let check = args.pos_at(2, &super::what("check_id"))?;
            let reason = args.flag("reason").unwrap_or("");
            let v = evidence::outcome(&p, check, kind, reason, args.flag("unit"))?;
            out(args, &v, || {
                let mut line = t(
                    "cli.evidence.recorded",
                    &[
                        ("id", s(&v, "id")),
                        ("check", check),
                        ("kind", kind),
                        ("reason", reason),
                    ],
                );
                if kind == "unreachable" {
                    line.push('\n');
                    line.push_str(&crate::strings::t(
                        "cli.evidence.unreachable_not_load",
                        &[("check", check)],
                    ));
                }
                line
            });
        }
        "verify" => {
            let v = evidence::verify_full(&p, args.flag("unit"), args.flag("checkpoint"))?;
            let (rows, ok) = (&v.rows, v.ok);
            let marks: Vec<_> = v
                .pass_after_failure
                .iter()
                .map(|m| json!({"check": m.check, "failing": m.failing, "passing": m.passing}))
                .collect();
            let mut j = json!({"ok": ok, "receipts": rows.iter().map(|r| json!({"receipt": r.receipt, "load": r.load, "check": r.check, "seal_ok": r.seal_ok, "content_ok": r.content_ok, "exit": r.exit, "put_out_by": r.put_out})).collect::<Vec<_>>()});
            if args.flag("unit").is_some() && args.flag("checkpoint").is_none() {
                j["pass_after_failure"] = json!(marks);
                j["unmet"] = json!(v
                    .unmet
                    .iter()
                    .map(|(c, l)| json!({"check": c, "line": l}))
                    .collect::<Vec<_>>());
            }
            if args.has("json") {
                println!("{}", super::data_pretty(args, &j));
            } else {
                super::print_context_line(args);
                for r in rows {
                    if !r.load.is_empty() {
                        println!("{}", r.load);
                    }
                    let mark = |k: &str| t(&format!("cli.evidence.mark.{k}"), &[]);
                    println!(
                        "{}",
                        t(
                            "cli.evidence.verify_row",
                            &[
                                ("receipt", &r.receipt),
                                ("check", &r.check),
                                ("seal", &mark(if r.seal_ok { "ok" } else { "bad" })),
                                (
                                    "content",
                                    &mark(match r.content_ok {
                                        Some(true) => "ok",
                                        Some(false) => "other",
                                        None => "none",
                                    })
                                ),
                                (
                                    "exit",
                                    &r.exit
                                        .map(|e| e.to_string())
                                        .unwrap_or_else(|| mark("none"))
                                ),
                            ]
                        )
                    );
                    if let Some(by) = &r.put_out {
                        let key = if by.is_empty() {
                            "cli.evidence.put_out.row_other"
                        } else {
                            "cli.evidence.put_out.row"
                        };
                        println!(
                            "{}",
                            crate::strings::t(key, &[("receipt", &r.receipt), ("amend", by)])
                        );
                    }
                }
                for m in &v.pass_after_failure {
                    println!(
                        "{}",
                        t(
                            "cli.evidence.pass_after_fail",
                            &[
                                ("check", &m.check),
                                ("failing", &m.failing.to_string()),
                                ("passing", &m.passing.to_string()),
                            ]
                        )
                    );
                }
                for (c, l) in &v.unmet {
                    println!(
                        "{}",
                        t("cli.evidence.not_met", &[("check", c), ("line", l)])
                    );
                }
                println!(
                    "{}",
                    t(
                        if ok {
                            "cli.evidence.ok"
                        } else {
                            "cli.evidence.not_ok"
                        },
                        &[]
                    )
                );
            }
            if !ok {
                std::process::exit(2);
            }
        }
        _ => return Err(crate::refusal::from_key("cli.evidence.usage", &[])),
    }
    Ok(())
}

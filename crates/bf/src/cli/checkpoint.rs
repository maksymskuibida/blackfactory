//! `bf checkpoint close|sync|fix|wave-check|finding|review`.

use super::{out, project, Args};
use crate::refusal::{refuse_owned, R};
use crate::store::s;
use crate::{enforce, run};
use serde_json::Value;

pub(crate) fn cmd_checkpoint(args: &Args) -> R<()> {
    let p = project(args)?;
    // A landing turn holds the checkpoint's working copy and the content its suite runs on: one test of
    // its lock keeps a sync, a fix and a close out until it ends.
    // The command takes the turn lock itself and keeps it to its end, so a turn cannot start between
    // the test and the work.
    let mut _turn = None;
    if let (Some(sub @ ("sync" | "fix" | "close")), Some(k)) = (
        args.pos.get(1).map(|x| x.as_str()),
        args.pos.get(2).map(|x| x.as_str()),
    ) {
        match crate::lock::turn(&p, k)? {
            Some(g) => _turn = Some(g),
            None => {
                return Err(crate::refusal::from_key(
                    "land_merge.turn.refused",
                    &[("sub", sub), ("k", k)],
                ));
            }
        }
        run::land::hold_point("checkpoint-command", k);
    }
    if args.pos.get(1).map(|x| x.as_str()) == Some("sync") {
        let k = args.pos_at(2, &super::what("checkpoint_id"))?;
        if args.has("unblock") {
            let v = run::sync_unblock(
                &p,
                k,
                args.flag("judgment").unwrap_or(""),
                args.flag("reason").unwrap_or(""),
            )?;
            out(args, &v, || v["line"].as_str().unwrap_or("").to_string());
            return Ok(());
        }
        let v = run::checkpoint_sync(
            &p,
            k,
            args.flag("quote").unwrap_or(""),
            run::SyncMode {
                resolved: args.has("resolved"),
                abort: args.has("abort"),
                release: args.has("release"),
                local: args.has("local"),
            },
        )?;
        out(args, &v, || {
            let t = crate::strings::t;
            if v["synced"] == true {
                t("cli.checkpoint.sync.took", &[("k", k)])
            } else if v["sync_open"] == true {
                let files = v["conflicted"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                t("cli.checkpoint.sync.conflict", &[("files", &files)])
            } else if v["aborted"] == true {
                t("cli.checkpoint.sync.aborted", &[("k", k)])
            } else if v["released"] == true {
                t("cli.checkpoint.sync.released", &[("k", k)])
            } else {
                t("cli.checkpoint.sync.nothing", &[])
            }
        });
        return Ok(());
    }
    if args.pos.get(1).map(|x| x.as_str()) == Some("release") {
        // Only the judge's form exists: the human releases with `bf checkpoint review|fix <K> --release`.
        let k = args.pos_at(2, &crate::strings::t("sweep_cli.join.a_checkpoint_id", &[]))?;
        let v = super::judge_release(&p, args, crate::judge::release::CMD_CHECKPOINT, k)?;
        out(args, &v, || v["line"].as_str().unwrap_or("").to_string());
        return Ok(());
    }
    if args.pos.get(1).map(|x| x.as_str()) == Some("fix") {
        let k = args.pos_at(2, &super::what("checkpoint_id"))?;
        if args.has("design-yes") || args.has("design-redo") {
            let v = crate::ckfix::design::decide(
                &p,
                k,
                args.flag("quote").unwrap_or(""),
                args.has("design-yes"),
            )?;
            out(args, &v, || v["message"].as_str().unwrap_or("").to_string());
            return Ok(());
        }
        let v = crate::ckfix::command(
            &p,
            k,
            args.flag("quote").unwrap_or(""),
            args.has("abort"),
            args.has("release"),
            args.has("open"),
        )?;
        out(args, &v, || {
            if v["opened"] == true {
                let named: Vec<&str> = v["failed_checks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str())
                    .collect();
                crate::strings::t(
                    "cli.ckfix.open.done",
                    &[("k", k), ("checks", &named.join(", "))],
                )
            } else if v["aborted"] == true {
                match v["saved"].as_str().filter(|x| !x.is_empty()) {
                    Some(saved) => crate::strings::t(
                        "fix.scope.saved.abort_done",
                        &[("k", k), ("saved", saved)],
                    ),
                    None => crate::strings::t("cli.ckfix.abort.done", &[("k", k)]),
                }
            } else if let Some(m) = v["message"].as_str() {
                m.to_string()
            } else {
                crate::strings::t("cli.ckfix.release.done", &[("k", k)])
            }
        });
        return Ok(());
    }
    if args.pos.get(1).map(|x| x.as_str()) == Some("scope") {
        let k = args.pos_at(2, &super::what("checkpoint_id"))?;
        let list = match args.flag("verdict") {
            Some("-") => serde_json::from_str::<Value>(&super::read_stdin()).map_err(|e| {
                refuse_owned(
                    crate::strings::t("cli.ckscope.stdin.what", &[]),
                    crate::strings::t("cli.ckscope.stdin.because", &[("e", &e.to_string())]),
                    vec![crate::strings::t("cli.ckscope.stdin.step", &[])],
                    crate::strings::t("cli.ckscope.done_when", &[]),
                )
            })?,
            Some(f) => super::read_data_in(&p, f)?,
            None => {
                return Err(refuse_owned(
                    crate::strings::t("cli.ckscope.need.what", &[]),
                    crate::strings::t("cli.ckscope.need.because", &[]),
                    vec![crate::strings::t("cli.ckscope.need.step", &[])],
                    crate::strings::t("cli.ckscope.done_when", &[]),
                ))
            }
        };
        // A scope verdict handed in with the fix designer's token is an artifact of the table (C-31, D-202).
        if args.flag("token").is_some() {
            crate::artifacts::require(
                &p,
                crate::artifacts::CHECKPOINT_SCOPE,
                &serde_json::json!({"verdict": list}),
            )?;
        }
        let v = crate::fixscope::verdict(&p, k, &list, args.flag("token"))?;
        out(args, &v, || {
            let files: Vec<String> = v["granted"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(
                    v["refused"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|r| &r["path"]),
                )
                .filter_map(|x| x.as_str().map(String::from))
                .collect();
            if v["granted"].as_array().is_none_or(|a| a.is_empty())
                && (v["refusal"] == "extension" || v["refusal"] == "retry_spent")
            {
                // Each file by its own verdict: an extension or a spent retry is not granted and goes by a
                // gap report; any other retry file may be asked for again.
                let spent = v["refusal"] == "retry_spent";
                let (stuck, again): (Vec<&serde_json::Value>, Vec<&serde_json::Value>) = v
                    ["refused"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .partition(|r| {
                        r["verdict"] == "extension" || (spent && r["verdict"] == "retry_spent")
                    });
                let names = |l: &[&serde_json::Value]| {
                    l.iter()
                        .filter_map(|r| r["path"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let mut lines = vec![crate::strings::t(
                    "fix.retry.verdict.not_granted",
                    &[("k", k), ("files", &names(&stuck))],
                )];
                if !again.is_empty() {
                    lines.push(crate::strings::t(
                        "fix.scope.verdict.retry",
                        &[("k", k), ("files", &names(&again))],
                    ));
                }
                return lines.join("\n");
            }
            let key = if !v["granted"].as_array().is_none_or(|a| a.is_empty()) {
                "fix.scope.verdict.granted"
            } else if v["phase"] == "gap" {
                "fix.scope.verdict.human"
            } else {
                "fix.scope.verdict.retry"
            };
            crate::strings::t(key, &[("k", k), ("files", &files.join(", "))])
        });
        return Ok(());
    }
    if args.pos.get(1).map(|x| x.as_str()) == Some("wave-check") {
        let k = args.pos_at(2, &super::what("checkpoint_id"))?;
        let wave = crate::wavecheck::parse_wave(args.flag("wave"))?;
        let v = crate::wavecheck::run_step(&p, k, wave)?;
        out(args, &v, || {
            crate::strings::t(
                "cli.checkpoint.wave_check",
                &[
                    ("wave", &wave.to_string()),
                    ("k", k),
                    ("state", s(&v, "state")),
                ],
            )
        });
        return Ok(());
    }
    if args.pos.get(1).map(|x| x.as_str()) == Some("finding") && args.has("seen-judged") {
        let v = crate::judge::findings::seen(
            &p,
            args.pos.get(2).map(|x| x.as_str()),
            args.has("all"),
            args.flag("quote").unwrap_or(""),
        )?;
        out(args, &v, || v["line"].as_str().unwrap_or("").to_string());
        return Ok(());
    }
    // One message that settles several named findings of any reviews of this intent (R-30).
    if args.pos.get(1).map(|x| x.as_str()) == Some("finding") && args.has("message") {
        let v = crate::findings_message::settle(
            &p,
            args.flag("accept").unwrap_or(""),
            args.flag("decline").unwrap_or(""),
            args.flag("reason").unwrap_or(""),
            args.flag("follow-up").unwrap_or(""),
            args.flag("fix-findings").unwrap_or(""),
            args.flag("quote").unwrap_or(""),
        )?;
        out(args, &v, || crate::findings_message::text(&v));
        return Ok(());
    }
    if args.pos.get(1).map(|x| x.as_str()) == Some("finding") {
        let k = args.pos_at(2, &super::what("checkpoint_id"))?;
        if args.has("judge") {
            let v = super::judge_findings(&p, args, crate::judge::findings::CMD_CHECKPOINT, k)?;
            out(args, &v, || v["line"].as_str().unwrap_or("").to_string());
            return Ok(());
        }
        let quote = args.flag("quote").unwrap_or("");
        let reason = args.flag("reason").unwrap_or("");
        if args.has("human") && args.flag("resolve").is_some() {
            let v =
                crate::ckhuman::resolve(&p, k, args.flag("resolve").unwrap_or(""), reason, quote)?;
            out(args, &v, || crate::ckhuman::resolve_line(k, &v));
            return Ok(());
        }
        if args.has("human") && args.flag("edit").is_some() {
            let v = crate::ckhuman::edit(
                &p,
                k,
                args.flag("edit").unwrap_or(""),
                args.flag("text"),
                args.flag("severity"),
                quote,
            )?;
            out(args, &v, || crate::ckhuman::edit_line(k, &v));
            return Ok(());
        }
        if args.has("human") {
            let items = human_items(&p, args, k)?;
            let v = crate::ckhuman::file(
                &p,
                k,
                &items,
                args.has("fix"),
                args.flag("fix-quote").unwrap_or(""),
            )?;
            out(args, &v, || crate::ckhuman::done_line(k, &v));
            return Ok(());
        }
        let v = if let Some(ids) = args.flag("fix-findings") {
            crate::ckreview::fix_chosen(&p, k, ids, quote)?
        } else if let Some(ids) = args.flag("accept") {
            crate::ckreview::settle(
                &p,
                k,
                ids,
                "accepted",
                reason,
                args.flag("follow-up").unwrap_or(""),
                quote,
            )?
        } else if let Some(ids) = args.flag("decline") {
            crate::ckreview::settle(&p, k, ids, "declined", reason, "", quote)?
        } else {
            return Err(crate::refusal::from_key(
                "cli.checkpoint.finding_usage",
                &[],
            ));
        };
        out(args, &v, || {
            if v["fix_opened"] == true {
                let named: Vec<&str> = v["findings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str())
                    .collect();
                crate::strings::t(
                    "cli.checkpoint.finding.fix_opened",
                    &[("k", k), ("findings", &named.join(", "))],
                )
            } else {
                let mut line = crate::strings::t("cli.checkpoint.finding.settled", &[("k", k)]);
                // What the human gave with an accept, beside the outcome (R-109).
                for l in crate::unitaccept::why::lines(
                    v["reason"].as_str().unwrap_or(""),
                    v["follow_up"].as_str().unwrap_or(""),
                ) {
                    line.push('\n');
                    line.push_str(&l);
                }
                line
            }
        });
        return Ok(());
    }
    if args.pos.get(1).map(|x| x.as_str()) == Some("check") {
        let k = args.pos_at(2, &super::what("checkpoint_id"))?;
        if let Some(ids) = args.flag("rerun") {
            let v = crate::rerun::request(
                &p,
                k,
                ids,
                args.has("person-asked"),
                args.flag("quote").unwrap_or(""),
                super::real_zone(&p).is_some(),
            )?;
            out(args, &v, || {
                let checks: Vec<&str> = v["checks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str())
                    .collect();
                let mut lines: Vec<String> = Vec::new();
                if v["recorded"] != false {
                    lines.push(crate::strings::t(
                        "rerun.done",
                        &[("k", k), ("checks", &checks.join(", "))],
                    ));
                }
                for n in v["notes"].as_array().into_iter().flatten() {
                    lines.push(crate::strings::t(
                        "rerun.done.note",
                        &[("note", n.as_str().unwrap_or(""))],
                    ));
                }
                lines.join("\n")
            });
            return Ok(());
        }
        if let Some(ids) = args.flag("flaky") {
            let v = crate::ckflaky::request(
                &p,
                k,
                ids,
                args.flag("quote").unwrap_or(""),
                super::real_zone(&p).is_some(),
            )?;
            out(args, &v, || {
                let checks: Vec<&str> = v["flaky"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str())
                    .collect();
                let mut lines = vec![crate::strings::t(
                    "ckflaky.done",
                    &[("k", k), ("checks", &checks.join(", "))],
                )];
                for n in v["notes"].as_array().into_iter().flatten() {
                    lines.push(n.as_str().unwrap_or("").to_string());
                }
                lines.join("\n")
            });
            return Ok(());
        }
        if let Some(ids) = args.flag("skip") {
            let v = crate::ckskip::request(
                &p,
                k,
                ids,
                args.flag("quote").unwrap_or(""),
                super::real_zone(&p).is_some(),
            )?;
            out(args, &v, || {
                let checks: Vec<&str> = v["skipped"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str())
                    .collect();
                let mut lines = Vec::new();
                if v["recorded"] != false {
                    lines.push(crate::strings::t(
                        "ckskip.done",
                        &[("k", k), ("checks", &checks.join(", "))],
                    ));
                }
                for n in v["notes"].as_array().into_iter().flatten() {
                    lines.push(crate::strings::t(
                        "ckskip.done.note",
                        &[("note", n.as_str().unwrap_or(""))],
                    ));
                }
                lines.join("\n")
            });
            return Ok(());
        }
        let ids = args.flag("accept").unwrap_or("");
        let v = run::checkpoint_check_accept(
            &p,
            k,
            ids,
            args.flag("quote").unwrap_or(""),
            super::real_zone(&p).is_some(),
        )?;
        out(args, &v, || {
            crate::strings::t(
                "check_accept.done",
                &[("k", k), ("checks", &ids.replace(',', ", "))],
            )
        });
        return Ok(());
    }
    if args.pos.get(1).map(|x| x.as_str()) == Some("review") {
        let k = args.pos_at(2, &super::what("checkpoint_id"))?;
        if args.has("ask") && !args.has("release") && !args.has("abort") {
            let v = crate::ckreview::ask(&p, k, args.flag("quote").unwrap_or(""))?;
            out(args, &v, || {
                crate::strings::t("ck_recovery.ask.done", &[("k", k)])
            });
            return Ok(());
        }
        if args.has("abort") && !args.has("release") {
            let v = crate::ckreview::abort(&p, k, args.flag("quote").unwrap_or(""))?;
            out(args, &v, || {
                crate::strings::t("ckreview.abort.done", &[("k", k)])
            });
            return Ok(());
        }
        if !args.has("release") {
            return Err(crate::refusal::from_key("cli.checkpoint.review_usage", &[]));
        }
        let v = crate::ckreview::release(&p, k, args.flag("quote").unwrap_or(""))?;
        out(args, &v, || {
            crate::strings::t("cli.checkpoint.review.released", &[("k", k)])
        });
        return Ok(());
    }
    if args.pos.get(1).map(|x| x.as_str()) != Some("close") {
        return Err(refuse_owned(
            crate::strings::t("check_accept.usage.what", &[]),
            crate::strings::t("check_accept.usage.because", &[]),
            vec![
                crate::strings::t("check_accept.usage.step", &[]),
                crate::strings::t("check_accept.usage.step_page", &[]),
            ],
            crate::strings::t("check_accept.usage.worked", &[]),
        ));
    }
    let k = args.pos_at(2, &super::what("checkpoint_id"))?;
    let v = run::checkpoint_close(&p, k, args.has("merge"))?;
    out(args, &v, || {
        let mut t = crate::strings::t(
            if v["merged"] == true {
                "cli.checkpoint.close.line_merged"
            } else {
                "cli.checkpoint.close.line"
            },
            &[("k", k)],
        );
        let un: Vec<Value> = v["unproven_off"].as_array().cloned().unwrap_or_default();
        if !un.is_empty() {
            t.push('\n');
            t.push_str(&crate::strings::t(
                "cli.checkpoint.close.unproven",
                &[("checks", &enforce::unproven_text(&un))],
            ));
        }
        for r in v["reruns"].as_array().into_iter().flatten() {
            let checks: Vec<&str> = r["checks"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c.as_str())
                .collect();
            t.push('\n');
            t.push_str(&crate::strings::t(
                "rerun.close.line",
                &[
                    ("checks", &checks.join(", ")),
                    ("quote", r["quote"].as_str().unwrap_or("")),
                ],
            ));
        }
        for f in v["flaky_checks"].as_array().into_iter().flatten() {
            t.push('\n');
            t.push_str(&crate::strings::t(
                "ckflaky.close.line",
                &[("check", s(f, "check")), ("quote", s(f, "quote"))],
            ));
        }
        for a in v["accepted_checks"].as_array().into_iter().flatten() {
            t.push('\n');
            if s(a, "mark") == "skipped" {
                t.push_str(&crate::strings::t(
                    "ckskip.close.line",
                    &[("check", s(a, "check")), ("quote", s(a, "quote"))],
                ));
                continue;
            }
            t.push_str(&crate::strings::t(
                "check_accept.close.line",
                &[
                    ("check", s(a, "check")),
                    ("mark", s(a, "mark")),
                    ("quote", s(a, "quote")),
                ],
            ));
        }
        t
    });
    Ok(())
}

/// The findings a human filing names: `--quote` with an optional `--severity`, or `--findings -` (standard
/// input) or `--findings <file>` with a JSON list of `{quote, severity}`.
fn human_items(p: &crate::store::Project, args: &Args, k: &str) -> R<Vec<crate::ckhuman::Item>> {
    let bad = |e: String| {
        refuse_owned(
            crate::strings::t("ck_human.what", &[("k", k)]),
            crate::strings::t("ck_human.stdin.why", &[("e", &e)]),
            vec![crate::strings::t("ck_human.stdin.step", &[])],
            crate::strings::t("ck_human.check", &[]),
        )
    };
    let Some(src) = args.flag("findings") else {
        let Some(q) = args.flag("quote") else {
            return Err(refuse_owned(
                crate::strings::t("ck_human.what", &[("k", k)]),
                crate::strings::t("ck_human.usage.why", &[]),
                vec![crate::strings::t("ck_human.usage.step", &[])],
                crate::strings::t("ck_human.check", &[]),
            ));
        };
        return Ok(vec![(
            q.to_string(),
            args.flag("severity").map(String::from),
            args.flag("text").map(String::from),
        )]);
    };
    let v: Value = if src == "-" {
        serde_json::from_str(&super::read_stdin()).map_err(|e| bad(e.to_string()))?
    } else {
        super::read_data_in(p, src)?
    };
    let Some(list) = v.as_array() else {
        return Err(bad(String::new()));
    };
    list.iter()
        .map(|x| {
            if !x.is_object() {
                return Err(bad(String::new()));
            }
            Ok((
                s(x, "quote").to_string(),
                x.get("severity").and_then(|v| v.as_str()).map(String::from),
                x.get("text").and_then(|v| v.as_str()).map(String::from),
            ))
        })
        .collect()
}

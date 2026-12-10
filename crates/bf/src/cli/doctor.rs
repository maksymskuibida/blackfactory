//! `bf doctor [--perf]`.

use super::{out, project_unchecked, Args};
use crate::doctor;
use crate::refusal::{err, R};

pub(crate) fn cmd_doctor(args: &Args) -> R<()> {
    // A command with no session id while none of the open intents is current names no intent and
    // prints the lines of `none-chosen-no-id` (S-11, D-51).
    let none_chosen = args
        .ctx
        .as_ref()
        .is_some_and(|c| c.session_id.is_none() && c.intent.is_none() && !c.from_flags());
    let p = match project_unchecked(args) {
        Ok(p) => p,
        Err(e) if none_chosen => {
            crate::store::Project::discover_workspace(&super::start_dir(args)).map_err(|_| e)?
        }
        Err(e) => return Err(e),
    };
    let open: Vec<(String, String, String)> = if none_chosen {
        crate::session::notice::open_intents(&p)
            .unwrap_or_default()
            .into_iter()
            .map(|(s, i)| {
                let st = crate::intents::derive(&p, &s, &i)
                    .map(|d| super::intent::state_text(d.state))
                    .unwrap_or_default();
                (s, i, st)
            })
            .collect()
    } else {
        Vec::new()
    };
    if args.has("perf") {
        let exe = std::env::current_exe().map_err(|e| {
            err(crate::strings::t(
                "cli.doctor.no_exe",
                &[("error", &e.to_string())],
            ))
        })?;
        let v = doctor::perf(&p, &exe)?;
        out(args, &v, || {
            v["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    crate::strings::t(
                        "cli.doctor.perf_row",
                        &[
                            (
                                "command",
                                &format!("{:<24}", r["command"].as_str().unwrap_or("")),
                            ),
                            (
                                "median",
                                &format!("{:>8.2}", r["median_ms"].as_f64().unwrap_or(0.0)),
                            ),
                            (
                                "p99",
                                &format!("{:>8.2}", r["p99_ms"].as_f64().unwrap_or(0.0)),
                            ),
                        ],
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        });
    } else {
        let mut v = doctor::doctor(&p)?;
        // The workspace the engine acts on comes first: information, never a problem.
        let (rows, checkout) = doctor::checkout(&p, &super::start_dir(args));
        if let Some(checks) = v["checks"].as_array_mut() {
            for (i, (name, note)) in rows.into_iter().enumerate() {
                checks.insert(
                    i,
                    serde_json::json!({"check": name, "ok": true, "note": note}),
                );
            }
        }
        v["checkout"] = checkout;
        // Named, never a problem: it does not change `ok`.
        let notes = crate::policy::space::notes(&p);
        if !notes.is_empty() {
            v["policy_notes"] = crate::policy::space::notes_json(&notes);
        }
        if !open.is_empty() {
            v["state"] = serde_json::json!("none-chosen-no-id");
            v["intents"] = serde_json::json!(open
                .iter()
                .map(|(s, i, st)| serde_json::json!({"space": s, "intent": i, "state": st}))
                .collect::<Vec<_>>());
        }
        out(args, &v, || {
            let mut lines: Vec<String> = v["checks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| {
                    let state = crate::strings::t(
                        if c["ok"] == true {
                            "cli.doctor.state.ok"
                        } else {
                            "cli.doctor.state.problem"
                        },
                        &[],
                    );
                    crate::strings::t(
                        "cli.doctor.row",
                        &[
                            ("check", c["check"].as_str().unwrap_or("")),
                            ("state", &state),
                            ("note", c["note"].as_str().unwrap_or("")),
                        ],
                    )
                })
                .collect();
            if !open.is_empty() {
                let tt = crate::strings::t;
                lines.push(tt("cli.status.no_intent_chosen.no_id", &[]));
                for (s, i, st) in &open {
                    lines.push(tt(
                        "cli.status.no_intent_chosen.item",
                        &[("name", i), ("space", s), ("state", st)],
                    ));
                }
                lines.push(tt("cli.status.no_intent_chosen.no_id.way", &[]));
            }
            lines.extend(crate::policy::space::notes_lines(&notes));
            lines.extend(
                v["heavy_waits"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|l| l.as_str().map(str::to_string)),
            );
            lines.join("\n")
        });
        if v["ok"] != true {
            std::process::exit(2);
        }
    }
    Ok(())
}

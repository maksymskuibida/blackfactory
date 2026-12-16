//! `bf next`.

use super::{out, project, Args};
use crate::refusal::R;
use crate::run;

pub(crate) fn cmd_next(args: &Args) -> R<()> {
    let p = project(args)?;
    // Steps after a human message that its hook had no time for are done first (`turn_spool`).
    let (said, _) = crate::turn_spool::catch_up(&p, crate::turn_spool::Budget::of_ms(60_000));
    let mut v = run::next_ending_leftovers(&p)?;
    // What the flag's part of a caught-up message says to the human, which its hook had no time to say.
    if !said.human.is_empty() {
        v["absent_said"] = serde_json::json!(said.human);
    }
    // Other intents that wait are one information line, read from their summaries (R-14, T-3).
    v["others_wait"] = serde_json::json!(crate::waits::others_waiting(&p));
    out(args, &v, || {
        let mut t = match v["run"].as_str() {
            Some(r) if !r.is_empty() => {
                format!("{}\n", crate::strings::t("cli.next.run", &[("run", r)]))
            }
            _ => String::new(),
        };
        for line in v["absent_said"].as_array().into_iter().flatten() {
            t.push_str(&format!("{}\n", line.as_str().unwrap_or("")));
        }
        if let Some(a) = v["human_absent"].as_object() {
            t.push_str(&format!(
                "{}\n",
                crate::strings::t(
                    "absent_briefs.next.line",
                    &[
                        ("since", a["since"].as_str().unwrap_or("")),
                        ("session", a["session"].as_str().unwrap_or("")),
                        (
                            "instruction",
                            &crate::absent::instruction().replace('\n', " ")
                        ),
                    ]
                )
            ));
        }
        if let Some(a) = v["human_absent"].as_object() {
            let list = a["returning"]
                .as_array()
                .map(|x| {
                    x.iter()
                        .filter_map(|y| y.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            if !list.is_empty() {
                t.push_str(&format!(
                    "{}\n",
                    crate::strings::t("absent_briefs.next.returning", &[("sessions", &list)])
                ));
            }
            if let Some(step) = a["waits_at"].as_str().filter(|x| !x.is_empty()) {
                t.push_str(&format!(
                    "{}\n",
                    crate::strings::t("absent_briefs.next.waits_at", &[("step", step)])
                ));
            }
        }
        for d in v["directives"].as_array().into_iter().flatten() {
            t.push_str(&format!(
                "  {} {} {} {} {}\n",
                d["role"].as_str().unwrap_or(""),
                d["action"].as_str().unwrap_or(""),
                d["unit"]
                    .as_str()
                    .or(d["checkpoint"].as_str())
                    .or(d["gate"].as_str())
                    .or(d["gate_kind"].as_str())
                    .unwrap_or(""),
                d["tier"].as_str().unwrap_or(""),
                d["effort"].as_str().unwrap_or("")
            ));
            // Units that land together: the sentence with the one command that lands them.
            if d["action"] == "land" {
                if let Some(note) = d["note"].as_str().filter(|x| !x.is_empty()) {
                    t.push_str(&format!("    {note}\n"));
                }
            }
            if d["waits"] == true {
                t.pop();
                t.push_str(&format!(
                    " {}\n",
                    crate::strings::t("absent_briefs.next.waits", &[])
                ));
            }
            // The step of the human, in the sentence of its kind: the one `bf waiting` shows (R-14).
            if d["role"] == "human" && d["info"] != true {
                if let Some(step) = d["step"].as_str().filter(|x| !x.is_empty()) {
                    t.push_str(&format!(
                        "    {}\n",
                        crate::strings::t("cli.next.human_step", &[("step", step)])
                    ));
                }
            }
            if d["action"] == crate::reposync::ACTION {
                t.push_str(&format!(
                    "    {}\n",
                    crate::strings::t(
                        "repo_sync.next.line",
                        &[
                            ("repo", d["repo"].as_str().unwrap_or("")),
                            ("command", d["command"].as_str().unwrap_or("")),
                        ]
                    )
                ));
            }
            if d["action"] == "publish-gate-page" {
                t.push_str(&format!(
                    "{}\n",
                    crate::strings::t(
                        "pages.publish_gate.line",
                        &[
                            ("render", d["render_command"].as_str().unwrap_or("")),
                            ("record", d["record_command"].as_str().unwrap_or("")),
                        ]
                    )
                ));
            }
            if d["action"] == "publish-map" {
                t.push_str(&format!(
                    "{}\n",
                    crate::strings::t(
                        if d["page_url"].as_str().unwrap_or("").is_empty() {
                            "pages.publish_map.first_line"
                        } else {
                            "pages.publish_map.line"
                        },
                        &[
                            ("render", d["render_command"].as_str().unwrap_or("")),
                            ("url", d["page_url"].as_str().unwrap_or("")),
                            ("record", d["record_command"].as_str().unwrap_or("")),
                        ]
                    )
                ));
            }
        }
        if let Some(n) = v["others_wait"].as_u64().filter(|n| *n > 0) {
            t.push_str(&format!(
                "{}\n",
                crate::strings::info(&crate::strings::t(
                    "cli.status.note.others_wait",
                    &[("count", &n.to_string())]
                ))
            ));
        }
        if let Some(l) = v["proposals"]["line"].as_str() {
            t.push_str(&format!("{l}\n"));
        }
        for w in v["waiting"].as_array().into_iter().flatten() {
            t.push_str(&format!(
                "{}\n",
                crate::strings::t("cli.next.waiting", &[("wait", w.as_str().unwrap_or(""))])
            ));
        }
        t
    });
    Ok(())
}

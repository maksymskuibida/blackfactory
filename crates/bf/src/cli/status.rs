//! `bf status` and `bf progress`.

use super::{out, project, Args};
use crate::refusal::R;
use crate::run;
use serde_json::{json, Value};

pub(crate) fn cmd_status(args: &Args) -> R<()> {
    let p = project(args)?;
    // The sessions' own work is read first, so the status shows what the cap check sees (D-58).
    // On the spared path (the id refused, run with the id unknown) no session's state is read or
    // written (D-51, TH-5).
    let spared = crate::session::current()
        .refusal
        .as_ref()
        .is_some_and(|r| r.spared());
    if !spared {
        crate::cost::take_for_sessions(&p);
    }
    let mut v = run::status(&p)?;
    // The links of this intent's records to records of other intents, and whether each points at
    // content that changed since it was checked (R-28, D-68).
    let (rows, bad) = crate::intent_links::follow_soft(&p);
    if !rows.is_empty() || !bad.is_empty() {
        v["links"] = serde_json::json!(rows.iter().map(|r| r.json()).collect::<Vec<_>>());
        v["links_changed"] = serde_json::json!(rows.iter().filter(|r| r.changed()).count());
        v["links_refused"] = serde_json::json!(bad);
        v["links_notes"] = serde_json::json!(rows.iter().map(|r| r.note()).collect::<Vec<_>>());
    }
    // What this intent waits for: one entry for each step the engine asks of the human, from the same
    // function as `bf waiting`; other intents that wait are one information line (R-14, S-11).
    if p.layout.has_intent() {
        // The position of the main branch was read for the status already: it is not read again.
        let main = if v["main"]["ok"] == false {
            Some((
                v["repos"][0]["name"].as_str().unwrap_or("").to_string(),
                v["main"]["detail"].as_str().unwrap_or("").to_string(),
            ))
        } else {
            None
        };
        let entries = crate::waits::intent_entries(&p, Some(main))?;
        v["waits"] = serde_json::json!(entries.iter().map(|e| e.to_json()).collect::<Vec<_>>());
        v["others_wait"] = serde_json::json!(crate::waits::others_waiting(&p));
        // A check of this intent that waited over ten minutes for a place of the heavy checks is
        // information with its holders, no entry of what waits (R-63, D-59).
        let heavy: Vec<crate::evidence::HeavyWait> = crate::evidence::long_wait_rows(&p)
            .into_iter()
            .filter(|w| w.intent == p.intent() && (w.space.is_empty() || w.space == p.space()))
            .collect();
        v["heavy_waits"] = serde_json::json!(heavy.iter().map(|w| w.to_json()).collect::<Vec<_>>());
        v["heavy_wait_lines"] = serde_json::json!(heavy
            .iter()
            .map(crate::waits::heavy_status_line)
            .collect::<Vec<_>>());
        let state = crate::summary::read_state(&p, p.space(), p.intent())
            .map(|s| s.state)
            .unwrap_or_default();
        v["space"] = serde_json::json!(p.space());
        v["intent"] = serde_json::json!(p.intent());
        v["intent_state"] = serde_json::json!(state);
    }
    out(args, &v, || status_text(&v));
    Ok(())
}

/// The lines of the space and the intent, after the line of the project.
fn context_lines(v: &Value) -> String {
    let (Some(space), Some(intent)) = (v["space"].as_str(), v["intent"].as_str()) else {
        return String::new();
    };
    let state = crate::strings::t(
        &format!(
            "cli.intent.state.{}",
            v["intent_state"].as_str().unwrap_or("")
        ),
        &[],
    );
    format!(
        "{}: {}\n{}: {}{}\n",
        crate::strings::t("cli.label.space", &[]),
        crate::strings::clean(space),
        crate::strings::t("cli.label.intent", &[]),
        crate::strings::clean(intent),
        if state.is_empty() {
            String::new()
        } else {
            format!(" ({state})")
        }
    )
}

/// The group of what the intent waits for and the line for the other intents that wait.
fn waits_lines(v: &Value) -> String {
    let mut t = String::new();
    let list = v["waits"].as_array().cloned().unwrap_or_default();
    if !list.is_empty() {
        t.push_str(&format!(
            "{}\n",
            crate::strings::t("cli.status.waits.heading", &[])
        ));
        for e in &list {
            let word = e["word"]
                .as_str()
                .filter(|w| !w.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| crate::strings::t("cli.waits.other", &[]));
            t.push_str(&format!(
                "  {}  {}\n",
                crate::strings::clean(&word),
                crate::strings::clean(e["sentence"].as_str().unwrap_or(""))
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
    for l in v["heavy_wait_lines"].as_array().into_iter().flatten() {
        t.push_str(&format!(
            "{}\n",
            crate::strings::clean(l.as_str().unwrap_or(""))
        ));
    }
    t
}

pub(crate) fn cmd_progress(args: &Args) -> R<()> {
    // The session is the one the harness names in its input, so its own file names the intent the
    // line speaks of, also in a workspace with several intents and none chosen (S-23, R-4).
    let root = crate::store::layout::project_root(&super::start_dir(args));
    let mut args = args.clone();
    if let (Some(id), Some(c), Some(root)) = (
        crate::statusline::payload_session(),
        args.ctx.as_mut(),
        root,
    ) {
        if !c.from_flags() {
            let named = crate::store::Project::state_dir_of_root(&root)
                .and_then(|d| crate::session::files::read_in(&d, &id).ok().flatten());
            if let Some(f) = named {
                if let (Some(sp), Some(i)) = (f.space, f.intent) {
                    c.space = sp;
                    c.intent = Some(i);
                    c.named = crate::session::Named::Session;
                }
            }
        }
    }
    let args = &args;
    let p = project(args)?;
    let l = crate::statusline::line_for(&p, args.ctx.as_ref())?;
    if args.has("json") {
        out(args, &json!({"line": l}), || l.clone());
    } else {
        // One line and no second one: the harness draws it under the chat (S-23).
        println!("{l}");
    }
    Ok(())
}

fn status_text(v: &Value) -> String {
    let mut t = format!(
        "project: {}\nrun: {}\ntest mode: {}\nlog: {} events, chain {}\n",
        v["project"].as_str().unwrap_or(""),
        v["run"].as_str().unwrap_or("none"),
        v["test_mode"].as_str().unwrap_or(""),
        v["events"],
        if v["chain_ok"] == true {
            "ok"
        } else {
            "BROKEN"
        }
    );
    t.insert_str(
        t.find('\n').map(|i| i + 1).unwrap_or(t.len()),
        &context_lines(v),
    );
    if v["absent"]["on"] == true {
        let a = &v["absent"];
        let list = a["returning"]
            .as_array()
            .map(|x| {
                x.iter()
                    .filter_map(|y| y.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|x| !x.is_empty())
            .unwrap_or_else(|| crate::strings::t("absent_briefs.status.none", &[]));
        t.push_str(&format!(
            "{}\n",
            crate::strings::t(
                "absent_briefs.status.line",
                &[
                    ("since", a["since"].as_str().unwrap_or("")),
                    ("session", a["session"].as_str().unwrap_or("")),
                    ("sessions", &list),
                ]
            )
        ));
    }
    if let Some(list) = v["judged_unseen"].as_array().filter(|l| !l.is_empty()) {
        let items: Vec<String> = list
            .iter()
            .map(|u| {
                let f = |k: &str| u[k].as_str().unwrap_or("").to_string();
                crate::strings::t(
                    "judge_findings_flow.status.item",
                    &[
                        ("subject", &f("subject")),
                        ("finding", &f("finding")),
                        ("level", &f("level")),
                        ("reason", &f("reason")),
                    ],
                )
            })
            .collect();
        t.push_str(&format!(
            "{}\n",
            crate::strings::t(
                "judge_findings_flow.status.line",
                &[
                    ("count", &list.len().to_string()),
                    ("list", &items.join("; ")),
                ]
            )
        ));
    }
    for n in v["links_notes"].as_array().into_iter().flatten() {
        t.push_str(&format!("{}\n", n.as_str().unwrap_or("")));
    }
    for n in v["links_refused"].as_array().into_iter().flatten() {
        t.push_str(&format!("{}\n", n.as_str().unwrap_or("")));
    }
    if let Some(n) = v["main"]["note"].as_str().filter(|n| !n.is_empty()) {
        t.push_str(&format!("note: {n}\n"));
    }
    for r in v["report_taken"].as_array().into_iter().flatten() {
        t.push_str(&format!("note: {}\n", r["note"].as_str().unwrap_or("")));
    }
    if let Some(n) = v["human_turns_note"].as_str().filter(|n| !n.is_empty()) {
        t.push_str(&format!("note: {n}\n"));
    }
    if let Some(o) = v["sync_open"].as_object() {
        t.push_str(&format!(
            "note: a sync of the main branch into {} is open ({}); conflicted: {}; `bf next` gives the directive, `bf checkpoint sync {} --abort` goes back\n",
            o["checkpoint"].as_str().unwrap_or(""),
            o["phase"].as_str().unwrap_or(""),
            o["files"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
            o["checkpoint"].as_str().unwrap_or(""),
        ));
    }
    for m in v["main_ahead"].as_array().into_iter().flatten() {
        t.push_str(&format!(
            "note: the main branch of {} holds {} commit(s) that {} lacks; `bf checkpoint sync {} --quote \"<the human's words>\"` takes them in\n",
            m["repo"].as_str().unwrap_or(""),
            m["commits"],
            m["checkpoint"].as_str().unwrap_or(""),
            m["checkpoint"].as_str().unwrap_or(""),
        ));
    }
    for c in v["checkpoint_reviews"].as_array().into_iter().flatten() {
        if let Some(l) = c["recovery_line"].as_str().filter(|l| !l.is_empty()) {
            t.push_str(&format!("{l}\n"));
        }
        for f in c["findings"].as_array().into_iter().flatten() {
            let state = f["state"].as_str().unwrap_or("");
            let field = |k: &str| f[k].as_str().unwrap_or("").to_string();
            let line = match state {
                "open" => crate::strings::t(
                    "status.finding.line",
                    &[
                        ("id", &field("id")),
                        ("severity", &field("severity")),
                        ("title", &field("title")),
                        ("state", state),
                        ("source", &field("source_text")),
                    ],
                ),
                "answered" => crate::strings::t(
                    "status.finding.answered",
                    &[
                        ("id", &field("id")),
                        ("severity", &field("severity")),
                        ("title", &field("title")),
                        ("fate", &field("fate")),
                    ],
                ),
                "wants_fix" => {
                    let waits = f["waits_text"].as_str().unwrap_or("").to_string();
                    crate::strings::t(
                        if waits.is_empty() {
                            "status.finding.wants_fix_plain"
                        } else {
                            "status.finding.wants_fix"
                        },
                        &[
                            ("id", &field("id")),
                            ("severity", &field("severity")),
                            ("title", &field("title")),
                            ("waits", &waits),
                            ("source", &field("source_text")),
                        ],
                    )
                }
                _ => String::new(),
            };
            if !line.is_empty() {
                t.push_str(&format!("{line}\n"));
            }
        }
    }
    for pg in v["pages"].as_array().into_iter().flatten() {
        t.push_str(&format!(
            "page {}: {}\n",
            pg["name"].as_str().unwrap_or(""),
            pg["url"].as_str().unwrap_or("")
        ));
    }
    for b in v["bad_records"].as_array().into_iter().flatten() {
        t.push_str(&format!(
            "record file {} cannot be read: {}\n",
            b["file"].as_str().unwrap_or(""),
            b["error"].as_str().unwrap_or("")
        ));
    }
    if v["workspace"] == true {
        for r in v["repos"].as_array().into_iter().flatten() {
            t.push_str(&format!(
                "repository {}: {} at {} ({}){}\n",
                r["name"].as_str().unwrap_or(""),
                r["branch"].as_str().unwrap_or(""),
                r["tip"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(10)
                    .collect::<String>(),
                r["path"].as_str().unwrap_or(""),
                if r["ok"] == false { " - MOVED" } else { "" }
            ));
        }
    }
    if v["main"]["ok"] == false {
        t.push_str(&format!(
            "main: MOVED - {}\n",
            v["main"]["detail"].as_str().unwrap_or("")
        ));
    }
    for u in v["units"].as_array().into_iter().flatten() {
        t.push_str(&format!(
            "  {} {}\n",
            u["id"].as_str().unwrap_or(""),
            u["state"].as_str().unwrap_or("")
        ));
        for (field, key) in [
            ("sync_conflicts", "status.unit.sync_conflicts"),
            ("sync_aborted", "status.unit.sync_aborted"),
        ] {
            let files: Vec<&str> = u[field]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str())
                .collect();
            if !files.is_empty() {
                t.push_str(&format!(
                    "    {}\n",
                    crate::strings::t(key, &[("files", &files.join(", "))])
                ));
            }
        }
    }
    for g in v["gates"].as_array().into_iter().flatten() {
        t.push_str(&format!(
            "  gate {} {}\n",
            g["id"].as_str().unwrap_or(""),
            g["status"].as_str().unwrap_or("")
        ));
    }
    for a in v["amendments"].as_array().into_iter().flatten() {
        t.push_str(&format!(
            "  amendment {} {}\n",
            a["id"].as_str().unwrap_or(""),
            a["status"].as_str().unwrap_or("")
        ));
    }
    t.push_str(&waits_lines(v));
    t
}

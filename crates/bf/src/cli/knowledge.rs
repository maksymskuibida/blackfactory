//! `bf knowledge put|show|refresh` (C-14, D-24, D-66): the note of code knowledge of a repository.

use super::{out, project, Args};
use crate::knowledge;
use crate::refusal::{from_key, R};
use crate::strings::t;
use serde_json::Value;

pub(crate) fn cmd_knowledge(args: &Args) -> R<()> {
    let p = project(args)?;
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    match sub {
        "put" => {
            let repo = args.pos.get(2).map(|x| x.as_str()).unwrap_or("");
            let cost = args.flag("cost").and_then(|c| c.parse::<f64>().ok());
            let read = args.multi.get("read").cloned().unwrap_or_default();
            let v = knowledge::put(
                &p,
                repo,
                args.flag("file"),
                args.flag("token"),
                cost,
                &read,
                args.has("full"),
            )?;
            out(args, &v, || v["said"].as_str().unwrap_or("").to_string());
        }
        "refresh" => {
            let Some(repo) = args.pos.get(2) else {
                return Err(from_key("knowledge.refresh.need_repo", &[]));
            };
            let v = knowledge::refresh(&p, repo)?;
            out(args, &v, || v["said"].as_str().unwrap_or("").to_string());
        }
        "show" => {
            let v = knowledge::show(&p, args.pos.get(2).map(|x| x.as_str()))?;
            out(args, &v, || human_show(&v));
        }
        _ => return Err(from_key("knowledge.usage", &[])),
    }
    Ok(())
}

fn human_show(v: &Value) -> String {
    let notes = v["notes"].as_array().cloned().unwrap_or_default();
    if notes.is_empty() {
        return t(
            "knowledge.show.none",
            &[("space", v["space"].as_str().unwrap_or(""))],
        );
    }
    let mut lines = Vec::new();
    for n in notes {
        lines.push(n["line"].as_str().unwrap_or("").to_string());
        if n["marked"] == true {
            lines.push(t("knowledge.line.marked", &[]));
        }
        if let Some(a) = n.get("asked") {
            lines.push(t(
                "knowledge.line.asked",
                &[
                    ("intent", a["intent"].as_str().unwrap_or("")),
                    ("commit", a["commit"].as_str().unwrap_or("")),
                ],
            ));
        }
        for l in n["stale_lines"].as_array().into_iter().flatten() {
            lines.push(l.as_str().unwrap_or("").to_string());
        }
        if let Some(text) = n["text"].as_str() {
            lines.push(String::new());
            lines.push(text.to_string());
        }
    }
    lines.join("\n")
}

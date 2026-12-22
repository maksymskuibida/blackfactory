//! `bf space show` (S-14): what a space holds and the writes put back. It prints the layers, the
//! templates, the documents read or not read, the notes of code knowledge and the change that waits.
//! `--put-back <n>` goes to the put-back of `spacefiles::edit`.

use super::super::{enforce_zone, out, start_dir, Args};
use crate::intents::Registry;
use crate::refusal::R;
use crate::spacefiles::{self, layers};
use crate::store::Project;
use crate::strings::t;
use serde_json::json;

pub(crate) fn cmd_show(args: &Args) -> R<()> {
    let p = Project::discover_workspace(&start_dir(args))?;
    if args.flag("put-back").is_some() {
        // The text found was written by another hand: no worker reads it (D-65, TH-1).
        if super::super::real_zone(&p).is_some()
            || args.flag("token").is_some()
            || super::super::token_place(args).is_some()
        {
            crate::artifacts::require(&p, crate::artifacts::SPACE_SHOW, &json!({}))?;
            return Err(crate::refusal::from_key(
                "cli.refusal.put_back.workers",
                &[],
            ));
        }
    }
    enforce_zone(&p, args)?;
    let ctx = args.context()?;
    if let Some(n) = args.flag("put-back") {
        let mut v = spacefiles::edit::put_back(&p, n)?;
        // The context line names the space the event belongs to, not the calling session's (S-14).
        v["intent"] = serde_json::Value::Null;
        if args.has("json") {
            println!("{}", super::super::data_pretty(args, &v));
        } else {
            let ctx = crate::strings::context_line(v["space"].as_str(), None);
            if !ctx.is_empty() {
                println!("{ctx}");
            }
            let lines: Vec<&str> = v["lines"]
                .as_array()
                .map(|l| l.iter().filter_map(|x| x.as_str()).collect())
                .unwrap_or_default();
            println!("{}", lines.join("\n"));
        }
        return Ok(());
    }
    let look = spacefiles::look(&p);
    let space = ctx.space.clone();
    let acc = spacefiles::accepted(&p, &space).unwrap_or_default();
    let layer_rows: Vec<(String, u64)> = spacefiles::LAYERS
        .iter()
        .map(|l| {
            let rel = spacefiles::layer_path(l).unwrap_or_default();
            (l.to_string(), acc.get(&rel).map(|a| a.size).unwrap_or(0))
        })
        .collect();
    let mut used: Vec<(String, u64)> = Vec::new();
    let mut unused: Vec<(String, String)> = Vec::new();
    for (path, a) in acc.iter().filter(|(k, _)| k.starts_with("templates/")) {
        match layers::template_kind(path) {
            Some(k) if layers::TEMPLATE_KINDS.contains(&k) => used.push((path.clone(), a.size)),
            _ => {
                let kind = layers::template_kind(path)
                    .unwrap_or(path.trim_start_matches("templates/"))
                    .to_string();
                unused.push((path.clone(), kind));
            }
        }
    }
    let docs = layers::documents(&p, &space);
    let notes = crate::knowledge::space_show_notes(&p, &space);
    let waits = Registry::load(&p)
        .map(|r| r.change_waits.contains(&space))
        .unwrap_or(false);
    let v = json!({
        "space": space,
        "layers": layer_rows.iter().map(|(l, s)| json!({"layer": l, "bytes": s, "empty": *s == 0})).collect::<Vec<_>>(),
        "templates": used.iter().map(|(p, s)| json!({"path": p, "bytes": s})).collect::<Vec<_>>(),
        "templates_not_used": unused.iter().map(|(p, _)| p).collect::<Vec<_>>(),
        "documents": docs.iter().map(|d| json!({"path": d.path, "bytes": d.size, "read": d.not_read.is_none()})).collect::<Vec<_>>(),
        "notes": notes,
        "change_waits": waits,
        "put_back": look,
    });
    out(args, &v, || {
        let none = t("spacefiles.show.none", &[]);
        let mut lines: Vec<String> = vec![t("spacefiles.show.title", &[("space", &space)])];
        lines.push(t("spacefiles.show.layers", &[]));
        for (l, size) in &layer_rows {
            let state = if *size == 0 {
                t("spacefiles.show.layer_empty", &[])
            } else {
                t("spacefiles.show.layer_full", &[("size", &size.to_string())])
            };
            let name = t(&format!("spacefiles.layers.heading.{l}"), &[]);
            lines.push(format!(
                "  {}",
                t(
                    "spacefiles.show.layer_row",
                    &[("layer", &name), ("state", &state)]
                )
            ));
        }
        lines.push(t("spacefiles.show.templates", &[]));
        if used.is_empty() && unused.is_empty() {
            lines.push(format!("  {none}"));
        }
        for (path, size) in &used {
            lines.push(format!(
                "  {}",
                t(
                    "spacefiles.templates.used",
                    &[("path", path), ("size", &size.to_string())]
                )
            ));
        }
        for (path, kind) in &unused {
            lines.push(format!(
                "  {}",
                t(
                    "spacefiles.templates.not_used",
                    &[("path", path), ("kind", kind)]
                )
            ));
        }
        lines.push(t("spacefiles.show.documents", &[]));
        if docs.is_empty() {
            lines.push(format!("  {none}"));
        }
        for d in &docs {
            lines.push(format!(
                "  {}",
                layers::doc_line(d).trim_start_matches("- ")
            ));
        }
        if !notes.is_empty() {
            lines.push(t("spacefiles.show.notes", &[]));
            lines.extend(notes.iter().map(|n| format!("  {n}")));
        } else {
            lines.push(t("knowledge.show.none", &[("space", &space)]));
        }
        if waits {
            lines.push(t("spacefiles.show.waits", &[]));
            lines.push(format!("  {}", t("cli.spaces.change_waits", &[])));
        }
        lines.extend(look.iter().cloned());
        lines.join("\n")
    });
    Ok(())
}

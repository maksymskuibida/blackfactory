//! `bf map stale`.

use super::{out, project, project_unchecked, Args};
use crate::refusal::{refuse, R};
use crate::store::s;
use serde_json::json;
use std::io::Write;

pub(crate) fn cmd_map(args: &Args) -> R<()> {
    match args.pos_at(1, "`stale`")? {
        "stale" => {
            let p = project_unchecked(args)?;
            let v = crate::mapstale::answer(&p)?;
            let stale = v["stale"].as_bool().unwrap_or(false);
            out(args, &v, || {
                if !stale {
                    return "fresh".to_string();
                }
                let first = v["first"].as_bool().unwrap_or(false);
                let url = if first {
                    "a new private artifact"
                } else {
                    s(&v, "page_url")
                };
                let push = if v["push"].as_bool().unwrap_or(false) {
                    "\npush instead: bf map data --out .bf/pages/map-data (the step is in build-loop.md)"
                } else {
                    ""
                };
                format!(
                    "stale{}\n{}\nrender: {}\npublish to: {}\nthen: {}{push}",
                    if first { " (first publish)" } else { "" },
                    s(&v, "note"),
                    s(&v, "render_command"),
                    url,
                    s(&v, "record_command")
                )
            });
            if stale {
                let _ = std::io::stdout().flush();
                std::process::exit(1);
            }
            Ok(())
        }
        "data" => cmd_data(args),
        "pushed" => cmd_pushed(args),
        _ => Err(refuse(
            "run `bf map`",
            "unknown subcommand",
            &["Use `bf map stale`, `bf map data --out <folder>` or `bf map pushed --covers <n>`."],
            "The command prints its result.",
        )),
    }
}

/// The most bytes of page data one database row holds (a row may hold 256 KiB serialized; the text of a
/// part is escaped inside it, so the part stays well under that).
const ROW_TEXT_BYTES: usize = 100_000;

/// `bf map data --out <folder>`: write the map's page data as database rows, one file per row, the
/// head row last. The engine writes files only; the conductor puts them into the page's database.
fn cmd_data(args: &Args) -> R<()> {
    let p = project(args)?;
    let dir = args.need("out", "a folder for the row files")?;
    // The position the data is built at is read first, so an event that lands while it is built is
    // never counted as covered.
    let covers = crate::events::read_head(&p).map(|h| h.count).unwrap_or(0);
    let v = crate::view::build(&p, "map", None)?;
    let text = serde_json::to_string(&v)?;
    let rev = crate::util::now();
    let mut chunks: Vec<&str> = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let mut cut = ROW_TEXT_BYTES.min(rest.len());
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        chunks.push(&rest[..cut]);
        rest = &rest[cut..];
    }
    let mut rows = Vec::new();
    let mut put = |name: &str, path: String, body: serde_json::Value| -> R<()> {
        let rel = format!("{}/{name}.json", dir.trim_end_matches('/'));
        let target = p.safe_output(std::path::Path::new(&rel))?;
        crate::util::atomic_write(&target, body.to_string().as_bytes())?;
        rows.push(json!({"path": path, "file": rel}));
        Ok(())
    };
    for (i, c) in chunks.iter().enumerate() {
        put(
            &format!("p{i}"),
            format!("map-data/p{i}"),
            json!({"rev": rev, "i": i, "text": c}),
        )?;
    }
    put(
        "head",
        "map-data/head".to_string(),
        json!({"rev": rev, "live_rev": crate::events::MAP_LIVE_REV, "parts": chunks.len(), "covers": covers}),
    )?;
    let v = json!({"covers": covers, "rev": rev, "rows": rows,
        "record_command": format!("bf map pushed --covers {covers}")});
    out(args, &v, || {
        let mut l: Vec<String> = rows
            .iter()
            .map(|r| format!("write {} into row {}", s(r, "file"), s(r, "path")))
            .collect();
        l.push(format!("then: {}", s(&v, "record_command")));
        l.join("\n")
    });
    Ok(())
}

/// `bf map pushed --covers <n>`: record that the map's data was pushed, built at log position `n`.
fn cmd_pushed(args: &Args) -> R<()> {
    let p = project(args)?;
    let covers: u64 = args
        .need("covers", "the position `bf map data` printed")?
        .parse()
        .map_err(|_| {
            refuse(
                "record a map push",
                "`--covers` is not a number",
                &["Pass the position `bf map data` printed."],
                "`bf map stale` answers fresh.",
            )
        })?;
    let st = crate::events::replay(&p)?;
    let count = crate::events::read_head(&p).map(|h| h.count).unwrap_or(0);
    if !st.pages.contains_key("map")
        || st.map_live_rev != crate::events::MAP_LIVE_REV
        || covers > count
    {
        return Err(refuse(
            "record a map push",
            "no live map page is recorded, or the position is past the end of the log",
            &[
                "Publish the map whole: `bf render map ...`, publish the file, then `bf page set map <url>`.",
                "Then push data with `bf map data --out <folder>` and record it with the position it printed.",
            ],
            "`bf map stale` shows whether a push is enough.",
        ));
    }
    crate::events::append(&p, "map.pushed", json!({"covers": covers}))?;
    out(args, &json!({"covers": covers}), || {
        format!("recorded a map push covering position {covers}")
    });
    Ok(())
}

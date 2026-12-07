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
                    crate::strings::t("sweep_cli.join.map.new_artifact", &[])
                } else {
                    s(&v, "page_url").to_string()
                };
                let push = if v["push"].as_bool().unwrap_or(false) {
                    crate::strings::t("sweep_cli.join.map.push_instead", &[])
                } else {
                    String::new()
                };
                let first_mark = if first {
                    crate::strings::t("sweep_cli.join.map.first_publish", &[])
                } else {
                    String::new()
                };
                crate::strings::t(
                    "sweep_cli.join.map.stale",
                    &[
                        ("first", &first_mark),
                        ("note", s(&v, "note")),
                        ("render", s(&v, "render_command")),
                        ("url", &url),
                        ("then", s(&v, "record_command")),
                        ("push", &push),
                    ],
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
            crate::strings::t("sweep_cli.join.map.run", &[]),
            crate::strings::t("sweep_cli.join.map.unknown", &[]),
            &[&crate::strings::t("sweep_cli.join.map.use", &[])],
            crate::strings::t("sweep_cli.join.result_printed", &[]),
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
    let dir = args.need("out", &crate::strings::t("sweep_cli.join.map.folder", &[]))?;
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
        let rel = [dir.trim_end_matches('/'), "/", name, ".json"].concat();
        let target = p.safe_output(std::path::Path::new(&rel))?;
        crate::util::atomic_write(&target, body.to_string().as_bytes())?;
        rows.push(json!({"path": path, "file": rel}));
        Ok(())
    };
    for (i, c) in chunks.iter().enumerate() {
        put(
            &["p", &i.to_string()].concat(),
            ["map-data/p", &i.to_string()].concat(),
            json!({"rev": rev, "i": i, "text": c}),
        )?;
    }
    put(
        "head",
        "map-data/head".to_string(),
        json!({"rev": rev, "live_rev": crate::events::MAP_LIVE_REV, "parts": chunks.len(), "covers": covers}),
    )?;
    let v = json!({"covers": covers, "rev": rev, "rows": rows,
        "record_command": crate::strings::t("sweep_cli.join.map.pushed_command", &[("covers", &covers.to_string())])});
    out(args, &v, || {
        let mut l: Vec<String> = rows
            .iter()
            .map(|r| {
                crate::strings::t(
                    "sweep_cli.join.map.write",
                    &[("file", s(r, "file")), ("path", s(r, "path"))],
                )
            })
            .collect();
        l.push(crate::strings::t(
            "sweep_cli.join.map.then",
            &[("command", s(&v, "record_command"))],
        ));
        l.join("\n")
    });
    Ok(())
}

/// `bf map pushed --covers <n>`: record that the map's data was pushed, built at log position `n`.
fn cmd_pushed(args: &Args) -> R<()> {
    let p = project(args)?;
    let covers: u64 = args
        .need(
            "covers",
            &crate::strings::t("sweep_cli.join.map.position", &[]),
        )?
        .parse()
        .map_err(|_| {
            refuse(
                crate::strings::t("sweep_cli.join.map.push.1", &[]),
                crate::strings::t("sweep_cli.join.map.push.2", &[]),
                &[&crate::strings::t("sweep_cli.join.map.push.3", &[])],
                crate::strings::t("sweep_cli.join.map.push.4", &[]),
            )
        })?;
    let st = crate::events::replay(&p)?;
    let count = crate::events::read_head(&p).map(|h| h.count).unwrap_or(0);
    if !st.pages.contains_key("map")
        || st.map_live_rev != crate::events::MAP_LIVE_REV
        || covers > count
    {
        return Err(refuse(
            crate::strings::t("sweep_cli.join.map.push.1", &[]),
            crate::strings::t("sweep_cli.join.map.push.5", &[]),
            &[
                &crate::strings::t("sweep_cli.join.map.push.6", &[]),
                &crate::strings::t("sweep_cli.join.map.push.7", &[]),
            ],
            crate::strings::t("sweep_cli.join.map.push.8", &[]),
        ));
    }
    crate::events::append(&p, "map.pushed", json!({"covers": covers}))?;
    out(args, &json!({"covers": covers}), || {
        crate::strings::t(
            "sweep_cli.join.map.recorded",
            &[("covers", &covers.to_string())],
        )
    });
    Ok(())
}

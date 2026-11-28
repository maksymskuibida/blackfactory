//! `bf mockup attach|check` (C-14, R-23). The caller's file is only read; the engine names the stored
//! file by the hash it computes (TH-6).

use super::{out, project, Args};
use crate::refusal::{from_key, R};
use crate::{mockup, strings};
use serde_json::json;

pub(crate) fn cmd_mockup(args: &Args) -> R<()> {
    match args.pos.get(1).map(|x| x.as_str()) {
        Some("attach") => attach(args),
        Some("settle") => settle(args),
        // The check runs in the engine's own process under `bf evidence run` (U-6); this is its word.
        Some("check") => Err(from_key("mockup.check_direct", &[])),
        other => Err(from_key("mockup.unknown", &[("word", other.unwrap_or(""))])),
    }
}

/// `bf mockup settle --quote <words>`: records the human's words that settle an unreadable canvas (R-26).
/// The engine takes the quote from a human turn after the hold; a working copy never reaches this word.
fn settle(args: &Args) -> R<()> {
    let p = project(args)?;
    let quote = match args.flag("quote") {
        Some(q) if !q.trim().is_empty() => q,
        _ => return Err(from_key("mockup.no_quote", &[])),
    };
    let v = mockup::settle_unreadable(&p, quote)?;
    out(args, &v, || strings::t("mockup.settled", &[]));
    Ok(())
}

fn attach(args: &Args) -> R<()> {
    let p = project(args)?;
    let file = match args.pos.get(2) {
        Some(f) => f.as_str(),
        None => return Err(from_key("mockup.no_file", &[])),
    };
    let canvas = match args.flag("canvas") {
        Some(c) => c,
        None => return Err(from_key("mockup.no_canvas", &[])),
    };
    let safe = p.safe_input(std::path::Path::new(file))?;
    let bytes = std::fs::read(&safe)
        .map_err(|e| from_key("mockup.unreadable", &[("error", &e.to_string())]))?;
    let a = mockup::attach(&p, &bytes, canvas)?;
    out(
        args,
        &json!({"hash": a.hash, "canvas": canvas, "new_file": a.new_file}),
        || {
            let key = if a.new_file {
                "mockup.attached"
            } else {
                "mockup.attached_again"
            };
            strings::t(key, &[("hash", &a.hash)])
        },
    );
    Ok(())
}

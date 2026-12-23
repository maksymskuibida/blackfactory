//! `bf oldrun check`: whether the new files account for everything the human approved and said.

use super::super::{out, Args};
use super::files::{is_record, new_files};
use super::outside::outside_git_of;
use super::{facts_of, reading_cmd, run_of};
use crate::oldrun::reading::Readings;
use crate::oldrun::{check, facts, readback, rules};
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// The space of the intent whose records lie in `dir`, or nothing for a folder that belongs to no intent.
fn space_of_records(p: &Project, dir: &str) -> Option<String> {
    let real = |x: &Path| fs::canonicalize(x).ok();
    let (dir, factory) = (real(Path::new(dir))?, real(&p.factory())?);
    let below = dir.strip_prefix(factory).ok()?;
    let parts: Vec<String> = below
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    match parts.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["spaces", space, "intents", _, ..] => Some(space.to_string()),
        ["records", ..] => Some(crate::store::layout::DEFAULT_SPACE.to_string()),
        _ => None,
    }
}

/// What the check finds in these files, and how their readings stand.
pub(super) fn look(
    cx: &Cx,
    f: &facts::Facts,
    dir: &str,
    texts: &[(String, String)],
) -> R<(check::Report, Readings)> {
    let p = cx.project();
    let files: Vec<check::File> = texts
        .iter()
        .map(|(name, text)| check::File {
            name,
            text,
            is_record: is_record(Path::new(dir), name),
        })
        .collect();
    // A folder outside every intent says nothing, but the start of the move names the intent.
    let moves_to = || crate::oldrun::moves_to(p, &f.run);
    let to_space =
        space_of_records(p, dir).or_else(|| Some(moves_to()?.split('/').next()?.to_string()));
    let report = check::run(f, &files, &rules::Standing::of(p, to_space.as_deref())?);
    // Files that cannot be parsed are gaps already, and nobody can read them before that is mended.
    let pages = crate::flowcmd::gather::parse_records(texts);
    let mut items = pages
        .map(|(pages, _)| readback::items(f, &pages, &[]))
        .unwrap_or_default();
    let readings = reading_cmd::stand(cx, &f.run, &mut items)?;
    Ok((report, readings))
}

pub(super) fn cmd_check(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let (run, space, intent, log) = run_of(args, p)?;
    let (dir, texts) = new_files(args, &run)?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let (report, readings) = look(cx, &f, &dir, &texts)?;
    let ids_only = strings::t(
        "oldrun.check.ids_only",
        &[
            ("run", &run),
            ("dir", &crate::remote::shown_dir(dir.as_ref())),
        ],
    );
    let mut lines = report.lines();
    lines.extend(readings.lines());
    lines.push(ids_only.clone());
    let outside = outside_git_of(cx, &f, &log);
    lines.extend(outside.lines());
    let rules: Vec<Value> = report
        .rules
        .iter()
        .map(|(id, now)| json!({"rule": id, "now": now}))
        .collect();
    let v = json!({"run": run, "ok": report.ok() && readings.complete(), "total": report.total, "accounted": report.accounted(), "gaps": report.gaps.len(), "unrecorded": report.unrecorded, "no_record": report.no_record, "rules": rules, "partial": report.partial, "readings": readings.json(), "outside_git": outside, "note": ids_only});
    out(args, &v, || lines.join("\n"));
    if !report.ok() {
        return Err(from_key(
            "oldrun.check.open",
            &[("gaps", &report.gaps.len().to_string())],
        ));
    }
    if !readings.complete() {
        return Err(reading_cmd::open("oldrun.check", &run, &readings));
    }
    Ok(())
}

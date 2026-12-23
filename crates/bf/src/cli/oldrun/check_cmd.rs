//! `bf oldrun check`: whether the new files account for everything the human approved and said.

use super::super::{out, Args};
use super::files::{is_record, new_files};
use super::{facts_of, run_of};
use crate::oldrun::{check, rules};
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

pub(super) fn cmd_check(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let (run, space, intent, log) = run_of(args, p)?;
    let (dir, texts) = new_files(args, &run)?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let files: Vec<check::File> = texts
        .iter()
        .map(|(name, text)| check::File {
            name,
            text,
            is_record: is_record(Path::new(&dir), name),
        })
        .collect();
    let report = check::run(
        &f,
        &files,
        &rules::Standing::of(p, space_of_records(p, &dir).as_deref())?,
    );
    let ids_only = strings::t(
        "oldrun.check.ids_only",
        &[
            ("run", &run),
            ("dir", &crate::remote::shown_dir(dir.as_ref())),
        ],
    );
    let mut lines = report.lines();
    lines.push(ids_only.clone());
    let rules: Vec<Value> = report
        .rules
        .iter()
        .map(|(id, now)| json!({"rule": id, "now": now}))
        .collect();
    let v = json!({"run": run, "ok": report.ok(), "total": report.total, "accounted": report.accounted(), "gaps": report.gaps.len(), "unrecorded": report.unrecorded, "no_record": report.no_record, "rules": rules, "note": ids_only});
    out(args, &v, || lines.join("\n"));
    if !report.ok() {
        return Err(from_key(
            "oldrun.check.open",
            &[("gaps", &report.gaps.len().to_string())],
        ));
    }
    Ok(())
}

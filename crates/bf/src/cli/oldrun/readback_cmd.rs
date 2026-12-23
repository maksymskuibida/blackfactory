//! `bf oldrun readback`: each new item beside the approved text of its sources.

use super::super::{out, Args};
use super::files::new_files;
use super::{facts_of, run_of};
use crate::oldrun::readback;
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::strings;
use serde_json::json;

/// Print each new item beside the approved text of the old ids it stands on: all of them, or those named.
pub(super) fn cmd_readback(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let (run, space, intent, log) = run_of(args, p)?;
    let (_, texts) = new_files(args, &run)?;
    let (pages, _) = crate::flowcmd::gather::parse_records(&texts)?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let only = args.pos.get(3..).unwrap_or_default();
    let items = readback::items(&f, &pages, only);
    if let Some(id) = only.iter().find(|id| !items.iter().any(|i| i.id == **id)) {
        return Err(from_key("oldrun.readback.no_item", &[("id", id)]));
    }
    out(args, &json!({"run": run, "items": items}), || {
        if items.is_empty() {
            strings::t("oldrun.readback.none", &[])
        } else {
            let texts: Vec<String> = items.iter().map(|i| i.lines().join("\n")).collect();
            texts.join("\n\n")
        }
    });
    Ok(())
}

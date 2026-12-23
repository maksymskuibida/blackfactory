//! `bf oldrun readback`: each new item beside the approved text of its sources, whole or in parts for several readers.

use super::super::{out, Args};
use super::files::new_files;
use super::{facts_of, reading_cmd, run_of};
use crate::oldrun::readback;
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::strings;
use serde_json::json;

/// `--part N/M`, when it is given.
fn part_of(args: &Args) -> R<Option<(usize, usize)>> {
    let Some(named) = args.flag("part") else {
        return Ok(None);
    };
    let read = |x: &str| x.trim().parse::<usize>().ok();
    let both = named.split_once('/');
    let both = both.and_then(|(n, of)| Some((read(n)?, read(of)?)));
    let both = both.filter(|(n, of)| (1..=*of).contains(n));
    both.map(Some)
        .ok_or_else(|| from_key("oldrun.readback.bad_part", &[("part", named)]))
}

/// Print each new item beside the approved text of the old ids it stands on: all of them, or those named.
pub(super) fn cmd_readback(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let (run, space, intent, log) = run_of(args, p)?;
    let asked = part_of(args)?;
    let (_, texts) = new_files(args, &run)?;
    let (pages, _) = crate::flowcmd::gather::parse_records(&texts)?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let only = args.pos.get(3..).unwrap_or_default();
    let mut items = readback::items(&f, &pages, only);
    let missing: Vec<&str> = only
        .iter()
        .filter(|id| !items.iter().any(|i| i.id == **id))
        .map(String::as_str)
        .collect();
    // The read-back shows the texts, also when nobody can say how the readings stand. The check says why.
    let _ = reading_cmd::stand(cx, &run, &mut items);
    let (mut n, mut of) = (1, 1);
    if let Some((part, parts)) = asked {
        let mut split = readback::split(items);
        // The files may have changed since the parts were counted, and then a part holds other items.
        if split.len() != parts {
            let now = split.len().to_string();
            let named = format!("{part}/{parts}");
            let words = [("part", named.as_str()), ("now", &now)];
            return Err(from_key("oldrun.readback.other_parts", &words));
        }
        (n, of) = (part, parts);
        items = split.swap_remove(part - 1);
    }
    if !items.is_empty() || missing.is_empty() {
        let damaged = readback::damaged(&f);
        let v = json!({"run": run, "part": n, "parts": of, "items": items, "damaged": damaged});
        out(args, &v, || {
            let mut said = damaged.clone();
            said.push(match items.is_empty() {
                true => strings::t("oldrun.readback.none", &[]),
                false => readback::text(&items),
            });
            said.join("\n\n")
        });
    }
    if !missing.is_empty() {
        let ids = missing.join(", ");
        return Err(from_key("oldrun.readback.no_item", &[("id", &ids)]));
    }
    Ok(())
}

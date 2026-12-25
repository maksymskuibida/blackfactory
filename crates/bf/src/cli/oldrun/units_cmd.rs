//! `bf oldrun units`: the numbered units of the approved texts, for whoever writes the new records.

use super::super::{out, Args};
use super::{facts_of, run_of};
use crate::oldrun::coverage::is_machinery;
use crate::oldrun::units::{pin, titled};
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::{json, Value};

/// Print the units of every approved text that is carried, or of those named.
pub(super) fn cmd_units(args: &Args, cx: &mut Cx) -> R<()> {
    let (run, space, intent, log) = run_of(args, cx.project())?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let only = args.pos.get(3..).unwrap_or_default();
    let carried: Vec<_> = f
        .approved
        .iter()
        .filter(|a| !is_machinery(&a.kind))
        .collect();
    let missing: Vec<&str> = only
        .iter()
        .filter(|id| !carried.iter().any(|a| a.id == **id))
        .map(String::as_str)
        .collect();
    if !missing.is_empty() {
        let of = [("ids", missing.join(", "))];
        let of = of.each_ref().map(|(name, ids)| (*name, ids.as_str()));
        return Err(from_key("oldrun.units.unknown", &of));
    }
    let asked = carried
        .iter()
        .filter(|a| only.is_empty() || only.contains(&a.id));
    let mut said = Vec::new();
    let mut all: Vec<Value> = Vec::new();
    for a in asked {
        let units = titled(a, &f);
        let (pin, n) = (pin(&units), units.len().to_string());
        let of = [
            ("id", a.id.as_str()),
            ("kind", &a.kind),
            ("pin", &pin),
            ("n", &n),
        ];
        let key = if units.is_empty() {
            "oldrun.units.none"
        } else {
            "oldrun.units.head"
        };
        said.push(t(key, &of));
        said.extend(units.iter().map(|u| {
            let n = u.n.to_string();
            let of = [("n", n.as_str()), ("field", &u.field), ("text", &u.told())];
            t("oldrun.units.unit", &of)
        }));
        let pin = (!units.is_empty()).then_some(pin);
        all.push(json!({"id": a.id, "kind": a.kind, "pin": pin, "units": units}));
    }
    out(args, &json!({"run": run, "texts": all}), || said.join("\n"));
    Ok(())
}

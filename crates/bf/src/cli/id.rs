//! `bf id new <kind> [--count <n>]`: reserve the next record ID, or the next n of them in one call.

use super::{kind_arg, out, project, Args};
use crate::refusal::{from_key, R};
use serde_json::json;

/// The most IDs one call reserves: a step's records are far fewer (TH-33).
const MAX_COUNT: usize = 50;

pub(crate) fn cmd_id(args: &Args) -> R<()> {
    let p = project(args)?;
    let sub = args.pos_at(1, &super::what("id_sub"))?;
    if sub != "new" {
        return Err(from_key("cli.id.usage", &[("sub", sub)]));
    }
    let k = kind_arg(args.pos_at(2, &super::what("record_kind"))?)?;
    let Some(given) = args.flag("count") else {
        let ids = super::record::reserve_ids_locked(&p, k, 1)?;
        let id = ids[0].clone();
        out(args, &json!({"id": id}), || id.clone());
        return Ok(());
    };
    let count = match given.trim().parse::<usize>() {
        Ok(n) if (1..=MAX_COUNT).contains(&n) => n,
        _ => {
            return Err(from_key(
                "record_batch.count_range",
                &[("count", given), ("max", &MAX_COUNT.to_string())],
            ))
        }
    };
    let ids = super::record::reserve_ids_locked(&p, k, count)?;
    out(args, &json!({"ids": ids}), || ids.join("\n"));
    Ok(())
}

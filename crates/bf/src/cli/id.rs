//! `bf id new <kind>`: reserve the next record ID.

use super::{kind_arg, out, project, Args};
use crate::refusal::R;
use serde_json::json;

pub(crate) fn cmd_id(args: &Args) -> R<()> {
    let p = project(args)?;
    let sub = args.pos_at(1, &super::what("id_sub"))?;
    if sub != "new" {
        return Err(crate::refusal::from_key("cli.id.usage", &[("sub", sub)]));
    }
    let k = kind_arg(args.pos_at(2, &super::what("record_kind"))?)?;
    let id = p.reserve_id(k)?;
    out(args, &json!({"id": id}), || id.clone());
    Ok(())
}

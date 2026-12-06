//! `bf head accept`.

use super::{out, project_unchecked, Args};
use crate::events;
use crate::refusal::R;

pub(crate) fn cmd_head(args: &Args) -> R<()> {
    super::refuse_no_intent(args)?;
    let p = project_unchecked(args)?;
    if args.pos.get(1).map(|x| x.as_str()) != Some("accept") {
        return Err(crate::refusal::from_key("cli.head.usage", &[]));
    }
    let v = events::accept_head(&p, args.flag("quote").unwrap_or(""))?;
    p.write_guard()?;
    out(args, &v, || {
        crate::strings::t("cli.head.accepted", &[("events", &v["events"].to_string())])
    });
    Ok(())
}

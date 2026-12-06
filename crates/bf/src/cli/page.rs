//! `bf page set|list`.

use super::{out, project, Args};
use crate::refusal::R;
use crate::store::s;
use crate::{events, run};
use serde_json::json;

pub(crate) fn cmd_page(args: &Args) -> R<()> {
    let p = project(args)?;
    match args.pos_at(1, &super::what("page_sub"))? {
        "set" => {
            let v = run::page_set(
                &p,
                args.pos_at(2, &super::what("page_name"))?,
                args.pos_at(3, &super::what("page_url"))?,
            )?;
            out(args, &v, || {
                crate::strings::t(
                    "cli.page.set",
                    &[("name", s(&v, "name")), ("url", s(&v, "url"))],
                )
            });
        }
        "list" => {
            let st = events::replay(&p)?;
            let v = json!(run::pages_json(&st));
            out(args, &v, || {
                run::pages_json(&st)
                    .iter()
                    .map(|r| format!("{} {}", s(r, "name"), s(r, "url")))
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        }
        _ => return Err(crate::refusal::from_key("cli.page.usage", &[])),
    }
    Ok(())
}

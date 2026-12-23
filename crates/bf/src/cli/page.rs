//! `bf page set|list`.

use super::{checked, out, Args};
use crate::hook::MakeCx;
use crate::refusal::R;
use crate::run;
use crate::store::s;
use serde_json::json;

pub(crate) fn cmd_page(args: &Args, make_cx: &MakeCx) -> R<()> {
    let mut cx = checked(args, make_cx)?;
    let p = cx.project().clone();
    match args.pos_at(1, &super::what("page_sub"))? {
        "set" => {
            let v = run::page_set_cx(
                &mut cx,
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
            let st = cx.state_now()?.clone();
            let mut v = json!(run::pages_json(&st));
            let checked = crate::reader::holds_key(&p);
            for row in v.as_array_mut().into_iter().flatten() {
                row["checked"] = json!(checked);
            }
            out(args, &v, || {
                run::pages_json(&st)
                    .iter()
                    .map(|r| {
                        let line = format!("{} {}", s(r, "name"), s(r, "url"));
                        crate::reader::mark(&p, &line)
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        }
        _ => return Err(crate::refusal::from_key("cli.page.usage", &[])),
    }
    Ok(())
}

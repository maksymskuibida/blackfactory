//! `bf page set|list`.

use super::{checked, out, Args};
use crate::flowcmd::{built, in_chat};
use crate::hook::MakeCx;
use crate::refusal::R;
use crate::run;
use crate::store::s;
use serde_json::json;

pub(crate) fn cmd_page(args: &Args, make_cx: &MakeCx) -> R<()> {
    let mut cx = checked(args, make_cx)?;
    let p = cx.project().clone();
    match args.pos_at(1, &super::what("page_sub"))? {
        "set" if args.has("chat") => {
            if args.pos.len() > 3 || args.flag("built").is_some() || args.has("built") {
                return Err(crate::refusal::from_key("cli.page.usage", &[]));
            }
            let page = args.pos_at(2, &super::what("page_name"))?;
            let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
            let (v, warning) = in_chat::set(&mut cx, page, session)?;
            out(args, &v, || {
                let line = crate::strings::t("flowcmd.chat.set", &[("page", page)]);
                std::iter::once(line)
                    .chain(warning)
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        }
        "set" if args.flag("built").is_some() || args.has("built") => {
            let dir = args.need("built", &super::what("page_built"))?;
            let (page, url) = (
                args.pos_at(2, &super::what("page_name"))?,
                args.pos_at(3, &super::what("page_url"))?,
            );
            let dir = super::start_dir(args).join(dir);
            let (v, said) = built::set(&mut cx, page, url, &dir)?;
            out(args, &v, || {
                let set = crate::strings::t("cli.page.set", &[("name", page), ("url", url)]);
                let lines: Vec<String> = std::iter::once(set).chain(said).collect();
                lines.join("\n")
            });
        }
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
                        let line = match s(r, "url") {
                            in_chat::IN_CHAT => {
                                crate::strings::t("flowcmd.chat.listed", &[("page", s(r, "name"))])
                            }
                            url => format!("{} {}", s(r, "name"), url),
                        };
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

//! `bf glossary`: every id of the intent with its kind and its title, for a page that a session writes itself.

use super::{out, Args};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::Value;

pub(crate) fn cmd_glossary(args: &Args, cx: &mut Cx) -> R<()> {
    let who = super::views_cmd::who_runs(args);
    let mut names = crate::around::view::view(cx, &who)?.names;
    names.add_runs(&cx.receipts()?);
    let v = names.json();
    out(args, &v, || {
        let ids = v["ids"].as_object().into_iter().flatten();
        let line = |id: &str, of: &Value| {
            let text = |key: &str| of[key].as_str().unwrap_or("");
            let values = [
                ("label", text("label")),
                ("id", id),
                ("title", text("title")),
            ];
            t("glossary.line", &values)
        };
        let lines = ids.map(|(id, of)| line(id, of));
        let lines: Vec<String> = lines.collect();
        match lines.is_empty() {
            true => t("glossary.none", &[]),
            false => lines.join("\n"),
        }
    });
    Ok(())
}

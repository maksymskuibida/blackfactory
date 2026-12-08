//! `bf view` and `bf render`.

use super::{out, project, Args};
use crate::refusal::R;
use crate::{util, view};
use serde_json::json;
use std::path::Path;

/// The page data of a kind: the workspace, space and rules kinds come from `view/workspace.rs`, every other
/// kind from the intent's own pages (U-33 routes, U-32 fills the module).
fn page_data(p: &crate::store::Project, kind: &str, arg: Option<&str>) -> R<serde_json::Value> {
    if view::workspace::handles(kind) {
        view::workspace::build(p, kind, arg)
    } else {
        view::build(p, kind, arg)
    }
}

pub(crate) fn cmd_view(args: &Args) -> R<()> {
    let p = project(args)?;
    let kind = args.pos_at(1, &super::what("page_kind"))?;
    let v = page_data(&p, kind, args.pos.get(2).map(|x| x.as_str()))?;
    // A page of no intent carries no context fields of the session (D-32): the data holds its own.
    if view::workspace::handles(kind) {
        println!("{}", super::pretty(&v));
    } else {
        println!("{}", super::data_pretty(args, &v));
    }
    Ok(())
}

pub(crate) fn cmd_render(args: &Args) -> R<()> {
    let p = project(args)?;
    let kind = args.pos_at(1, &super::what("page_kind"))?;
    let tpl = args.need("template", &super::what("html_template"))?;
    let outp = args.need("out", &super::what("out_file"))?;
    let v = page_data(&p, kind, args.pos.get(2).map(|x| x.as_str()))?;
    let html = view::render(&v, &p.safe_input(Path::new(tpl))?)?;
    let target = p.safe_output(Path::new(outp))?;
    util::atomic_write(&target, html.as_bytes())?;
    out(args, &json!({"out": outp, "bytes": html.len()}), || {
        crate::strings::t(
            "cli.view.wrote",
            &[("out", outp), ("bytes", &html.len().to_string())],
        )
    });
    Ok(())
}

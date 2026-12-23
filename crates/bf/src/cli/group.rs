//! The command group `scan`, served by a module of its own.

use super::{out, pretty, project, Args};
use crate::hook::MakeCx;
use crate::refusal::R;

pub(crate) fn cmd_scan(args: &Args, make_cx: &MakeCx) -> R<()> {
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    let rest: Vec<String> = args.pos.iter().skip(2).cloned().collect();
    let p = project(args, make_cx)?;
    let v = crate::scan::run_in(&p, sub, &rest)?;
    out(args, &v, || pretty(&v));
    Ok(())
}

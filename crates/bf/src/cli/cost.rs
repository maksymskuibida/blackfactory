//! `bf cost status`: the cap, the spend and the unknown parts of the space and of the intent (S-16).

use super::{out, project, Args};
use crate::refusal::R;
use crate::run;

pub(crate) fn cmd_cost(args: &Args) -> R<()> {
    let p = project(args)?;
    let v = run::cost_status(&p)?;
    out(args, &v, || crate::cost::status_text(&v));
    Ok(())
}

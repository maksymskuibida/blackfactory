//! The engine's hook command for the harness's other hooks: the event's payload on standard input, the
//! answer on standard output. It never fails the harness: every error ends in exit 0 with no output.

use super::Args;
pub(crate) use crate::context::open::open_project;
use crate::hook::MakeCx;
use crate::refusal::R;

pub(crate) fn cmd_hook(args: &Args, make_cx: &MakeCx, warm: &MakeCx) -> R<()> {
    crate::hook::run(args, make_cx, warm)
}

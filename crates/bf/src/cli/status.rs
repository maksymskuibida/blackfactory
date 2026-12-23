//! `bf status` and `bf progress`.

use super::{checked, Args};
use crate::hook::MakeCx;
use crate::refusal::R;
use crate::statecache::Cx;

/// The context the status line speaks of: the session is the one the harness names in its input, so its
/// own file names the intent, also in a workspace with several intents and none chosen (S-23, R-4).
pub(crate) fn line_context(args: &Args, make_cx: &MakeCx) -> R<Cx> {
    checked(&line_args(args), make_cx)
}

/// The arguments of the status line's command, with the intent of the session the harness names.
pub(crate) fn line_args(args: &Args) -> Args {
    let root = crate::store::layout::project_root(&super::start_dir(args));
    let mut args = args.clone();
    if let (Some(id), Some(c), Some(root)) = (
        crate::statusline::payload_session(),
        args.ctx.as_mut(),
        root,
    ) {
        if !c.from_flags() {
            let named = crate::store::Project::state_dir_of_root(&root)
                .and_then(|d| crate::session::files::read_in(&d, &id).ok().flatten());
            if let Some(f) = named {
                if let (Some(sp), Some(i)) = (f.space, f.intent) {
                    c.space = sp;
                    c.intent = Some(i);
                    c.named = crate::session::Named::Session;
                }
            }
        }
    }
    args
}

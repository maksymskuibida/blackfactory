//! `bf repair copy <K> [--dry-run] [--json]`: discard the edits nobody committed in a checkpoint's
//! working copy, after the log names every file and its content hash. `bf repair copy <U|K> --move`
//! makes a unit's or checkpoint's copy again where the session that runs it writes (`copyplace`).

use super::{out, project, Args};
use crate::refusal::R;

pub(crate) fn cmd_repair(args: &Args) -> R<()> {
    let p = project(args)?;
    match args.pos_at(1, &super::what("repair_sub"))? {
        "copy" if args.has("move") => {
            let id = args.pos_at(2, &super::what("copy_id"))?;
            let v = crate::copyplace::move_here(&p, id)?;
            out(args, &v, || crate::copyplace::text(&v));
            Ok(())
        }
        "copy" => {
            let k = args.pos_at(2, &super::what("checkpoint_id"))?;
            let done = crate::repaircopy::repair(&p, k, args.has("dry-run"))?;
            out(args, &done.json(), || done.text());
            Ok(())
        }
        other => Err(crate::refusal::from_key(
            "repair_copy.unknown_sub",
            &[("sub", other)],
        )),
    }
}

//! `bf repair copy <K> [--dry-run] [--json]`: discard the edits nobody committed in a checkpoint's
//! working copy, after the log names every file and its content hash.

use super::{out, project, Args};
use crate::refusal::R;

pub(crate) fn cmd_repair(args: &Args) -> R<()> {
    let p = project(args)?;
    match args.pos_at(1, &super::what("repair_sub"))? {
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

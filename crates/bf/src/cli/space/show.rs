//! `bf space show` (S-14): what a space holds and the writes put back. Built by unit U-28 and
//! unit U-29; here it looks at the files, asks the code knowledge for its notes and answers with the
//! not-built refusal of C-1 until they land. `--put-back <n>` goes to the put-back of `spacefiles::edit`.

use super::super::{not_built, start_dir, Args};
use crate::refusal::R;
use crate::store::Project;

pub(crate) fn cmd_show(args: &Args) -> R<()> {
    let p = Project::discover_workspace(&start_dir(args))?;
    super::super::enforce_zone(&p, args)?;
    let ctx = args.context()?;
    if let Some(n) = args.flag("put-back") {
        let v = crate::spacefiles::edit::put_back(&p, n)?;
        super::super::out(args, &v, || v.to_string());
        return Ok(());
    }
    let _look = crate::spacefiles::look(&p);
    let _notes = crate::knowledge::space_show_notes(&p, &ctx.space);
    Err(not_built("space show"))
}
